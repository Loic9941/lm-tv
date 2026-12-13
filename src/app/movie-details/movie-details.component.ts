import { Component, HostListener, OnDestroy, OnInit } from "@angular/core";
import { ActivatedRoute, Router } from "@angular/router";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "../models/channel";
import { MovieMetadata } from "../models/movieMetadata";
import { WatchProgress } from "../models/watchProgress";
import { ErrorService } from "../error.service";
import { ToastrService } from "ngx-toastr";
import { Subscription } from "rxjs";
import { MediaType } from "../models/mediaType";
import { EpisodeProgress, SeriesEpisodes, SeriesNext, SeriesSeason } from "../models/seriesSeason";

/**
 * Page de détail d'un film (route `/movie/:id`) ou d'une série (`/series/:id`).
 *
 * Mode série (`isSeries`, déduit du `media_type` du canal) : pas de lecture
 * ni de progression au niveau de la série ; la section « Episodes » liste les
 * saisons (puces) et leurs épisodes, lus directement depuis la page.
 *
 * Affiche les métadonnées résolues par la commande `get_movie_metadata`
 * (phase 1 backend : Xtream provider d'abord, TMDB en repli, cache SQLite)
 * avec un bouton Lecture proéminent. Les flux live, séries et épisodes
 * gardent leur comportement existant (la redirection est faite par la tuile).
 */
@Component({
  selector: "app-movie-details",
  templateUrl: "./movie-details.component.html",
  styleUrl: "./movie-details.component.css",
})
export class MovieDetailsComponent implements OnInit, OnDestroy {
  channel?: Channel;
  metadata?: MovieMetadata;
  /** Progression de lecture (phase 4) : undefined tant que non chargée. */
  progress?: WatchProgress;
  loading = true;
  /** Toutes les versions du film (langues/qualités), dont `channel`. */
  variants: Channel[] = [];
  /** Vrai tant que mpv tourne (`invoke("play")` non résolu). */
  playing = false;
  metadataError = false;
  channelError?: string;
  showPoster = true;
  showBackdrop = true;
  /** Séries : saisons et épisodes (`get_series_episodes`). */
  seasons: SeriesSeason[] = [];
  selectedSeason = 0;
  /** Progression par épisode (id du canal → progression). */
  episodeProgress = new Map<number, EpisodeProgress>();
  /** Épisode à proposer (bouton principal), calculé par le backend. */
  next?: SeriesNext;
  episodesLoading = false;
  episodesError?: string;
  /** Épisode en cours de lecture (mpv ouvert) : un seul à la fois. */
  playingEpisodeId?: number;
  /** Vignettes d'épisodes qui n'ont pas pu être chargées. */
  brokenThumbs = new Set<number>();
  private subscriptions: Subscription[] = [];

  constructor(
    private route: ActivatedRoute,
    private router: Router,
    private error: ErrorService,
    private toastr: ToastrService,
  ) { }

  ngOnInit(): void {
    this.subscriptions.push(
      this.route.paramMap.subscribe(async (params) => {
        const id = params.get("id");
        if (!id) {
          this.channelError = "Invalid movie id";
          this.loading = false;
          return;
        }
        await this.load(parseInt(id, 10));
      }),
    );
  }

  async load(id: number): Promise<void> {
    this.loading = true;
    this.channelError = undefined;
    this.metadataError = false;
    try {
      this.channel = (await invoke("get_channel_by_id", { id })) as Channel;
    } catch (e) {
      this.channelError = typeof e === "string" ? e : "Channel not found";
      this.loading = false;
      return;
    }
    if (!this.channel?.id) {
      this.channelError = "Channel not found";
      this.loading = false;
      return;
    }
    // La tuile ne redirige que les vrais films ; on se protège quand même.
    if (this.channel.series_id != null || this.channel.episode_num != null) {
      this.channelError = "This title is an episode, not a movie";
      this.loading = false;
      return;
    }
    // Progression chargée à l'ouverture, puis à la fin de chaque lecture
    // (`startPlayback`). Pas de mise à jour pendant la lecture.
    if (this.isSeries) this.loadEpisodes();
    else this.loadProgress();
    this.loadVariants();
    await this.loadMetadata(false);
    this.loading = false;
  }

  /** Versions du film (non bloquant). Vide ou une seule = pas de sélecteur. */
  async loadVariants(): Promise<void> {
    if (!this.channel?.id) return;
    try {
      this.variants = await invoke("get_movie_variants", { channelId: this.channel.id });
    } catch (e) {
      console.error(e);
      this.variants = [];
    }
  }

  /**
   * Change la version lancée par Play/Restart. Métadonnées, favori et
   * progression sont partagés par toutes les versions : rien à recharger.
   */
  selectVariant(variant: Channel): void {
    if (this.playing || this.playingEpisodeId != null || variant.id == this.channel?.id) return;
    this.channel = {
      ...variant,
      favorite: this.channel?.favorite ?? variant.favorite,
      watch_later: this.channel?.watch_later ?? variant.watch_later,
    };
    // Série : chaque langue a ses propres épisodes.
    if (this.isSeries) this.loadEpisodes();
  }

  /** Progression de lecture (phase 4) : jamais bloquante. */
  async loadProgress(): Promise<void> {
    if (!this.channel?.id) return;
    try {
      this.progress = ((await invoke("get_watch_progress", {
        channelId: this.channel.id,
      })) as WatchProgress | null) ?? undefined;
    } catch (e) {
      console.error(e);
      this.progress = undefined;
    }
  }

  /** `refresh: true` contourne le cache backend (30 jours). */
  async loadMetadata(refresh: boolean): Promise<void> {
    if (!this.channel?.id) return;
    this.loading = true;
    try {
      // Le backend mappe aussi la langue (map_tmdb_language) ; passe simple.
      const language = navigator.language?.toLowerCase() ?? "en";
      this.metadata = (await invoke("get_movie_metadata", {
        channelId: this.channel.id,
        refresh,
        language,
      })) as MovieMetadata;
      this.metadataError = this.metadata.source == "none";
    } catch (e) {
      // Jamais bloquant : la lecture reste possible sans métadonnées.
      console.error(e);
      this.metadataError = true;
      this.metadata = { channel_id: this.channel.id, source: "none", title: this.channel.display_name || this.channel.name || "" };
    } finally {
      this.loading = false;
    }
  }

  /** Vrai pour une série Xtream (fiche sans lecture directe). */
  get isSeries(): boolean {
    return this.channel?.media_type == MediaType.serie;
  }

  /**
   * Saisons et épisodes (non bloquant). Le backend récupère les épisodes chez
   * le fournisseur au premier appel, puis lit la base.
   */
  async loadEpisodes(keepSeason = false): Promise<void> {
    const channelId = this.channel?.id;
    if (!channelId) return;
    this.episodesLoading = true;
    this.episodesError = undefined;
    try {
      const result = (await invoke("get_series_episodes", { channelId })) as SeriesEpisodes;
      if (this.channel?.id != channelId) return; // version changée entre-temps
      this.seasons = result.seasons;
      this.next = result.next;
      this.episodeProgress = new Map(result.progress.map((p) => [p.channel_id, p]));
      // À l'ouverture : saison de l'épisode à reprendre.
      if (!keepSeason || this.selectedSeason >= this.seasons.length) {
        const index = this.seasons.findIndex((s) => s.episodes.some((e) => e.id == this.next?.channel_id));
        this.selectedSeason = Math.max(index, 0);
      }
    } catch (e) {
      console.error(e);
      if (this.channel?.id != channelId) return;
      this.seasons = [];
      this.next = undefined;
      this.episodeProgress.clear();
      this.episodesError = typeof e === "string" ? e : "Failed to load the episodes";
    } finally {
      if (this.channel?.id == channelId) this.episodesLoading = false;
    }
  }

  get currentSeason(): SeriesSeason | undefined {
    return this.seasons[this.selectedSeason];
  }

  selectSeason(index: number): void {
    if (index < 0 || index >= this.seasons.length) return;
    this.selectedSeason = index;
  }

  /** Épisode proposé par le bouton principal (dans les saisons chargées). */
  get nextEpisode(): Channel | undefined {
    const id = this.next?.channel_id;
    if (id == null) return undefined;
    for (const season of this.seasons) {
      const episode = season.episodes.find((e) => e.id == id);
      if (episode) return episode;
    }
    return undefined;
  }

  /** « S1 · E3 » (« E3 » pour « Uncategorized »). */
  episodeLabel(episode: Channel): string {
    const season = this.seasons.find((s) => s.episodes.some((e) => e.id == episode.id));
    if (!season) return "";
    const number = episode.episode_num ?? season.episodes.indexOf(episode) + 1;
    return season.season_number < 0 ? `E${number}` : `S${season.season_number} · E${number}`;
  }

  /** Libellé du bouton principal d'une série. */
  get nextLabel(): string {
    const episode = this.nextEpisode;
    if (!episode) return "Play";
    if (this.next?.finished) return `Watch again ${this.episodeLabel(episode)}`;
    const verb = this.next?.position_sec != null ? "Resume" : "Play";
    return `${verb} ${this.episodeLabel(episode)}`;
  }

  /** Bouton principal : lance (ou reprend) l'épisode proposé ; Stop s'il joue. */
  async playNext(): Promise<void> {
    if (this.playingEpisodeId != null) {
      const playing = this.seasons.flatMap((s) => s.episodes).find((e) => e.id == this.playingEpisodeId);
      if (playing) await this.playEpisode(playing);
      return;
    }
    const episode = this.nextEpisode;
    if (!episode) return;
    await this.playEpisode(episode, this.next?.finished ? undefined : this.next?.position_sec);
  }

  /** Avancement 0..1 d'un épisode en cours (barre sur la vignette). */
  episodeRatio(episode: Channel): number | undefined {
    const p = episode.id != null ? this.episodeProgress.get(episode.id) : undefined;
    if (!p?.duration_sec || p.position_sec == null || p.position_sec <= 0) return undefined;
    const ratio = p.position_sec / p.duration_sec;
    return ratio >= 0.95 ? undefined : ratio;
  }

  /** Épisode vu : terminé (≥ 95 %) ou vu avant le suivi des épisodes. */
  isWatched(episode: Channel): boolean {
    const p = episode.id != null ? this.episodeProgress.get(episode.id) : undefined;
    if (!p) return false;
    if (p.position_sec == null) return p.last_watched != null;
    return !!p.duration_sec && p.position_sec >= p.duration_sec * 0.95;
  }

  /** Bouton « Episodes » du hero : descend à la liste et y place le focus. */
  openEpisodes(): void {
    document.getElementById("episodes")?.scrollIntoView({ behavior: "smooth", block: "start" });
    this.focusElement(this.seasons.length > 1 ? `season-${this.selectedSeason}` : "episode-0");
  }

  /**
   * Lecture d'un épisode : `play` ajoute les épisodes suivants de la saison à
   * la playlist mpv (`find_all_episodes_after`). Second clic = Stop, comme sur
   * la fiche film (une seule instance mpv).
   */
  async playEpisode(episode: Channel, startFromSec?: number): Promise<void> {
    if (this.playingEpisodeId != null) {
      if (this.playingEpisodeId == episode.id) {
        try {
          await invoke("cancel_play", { sourceId: episode.source_id, channelId: episode.id });
        } catch (e) {
          this.error.handleError(e);
        }
      }
      return;
    }
    this.playingEpisodeId = episode.id;
    try {
      // `last_watched` et progression : posés par le backend pour chaque
      // épisode atteint dans la playlist.
      await invoke("play", {
        channel: episode,
        record: false,
        recordPath: null,
        startFromSec: startFromSec ?? null,
      });
    } catch (e) {
      this.error.handleError(e);
    } finally {
      this.playingEpisodeId = undefined;
    }
    await this.loadEpisodes(true);
    await this.refreshWatchLater();
  }

  /**
   * Titre lisible : la partie après « S01E02 » (« Dark - S01E02 - Lies » →
   * « Lies »), « Episode 2 » s'il ne reste rien, sinon le nom tel quel.
   */
  episodeTitle(episode: Channel): string {
    const name = episode.name ?? "";
    const match = /S\d{1,3}\s*[ ._-]?\s*E\d{1,4}\s*[-–:|.]*\s*(.*)$/i.exec(name);
    if (!match) return name;
    return match[1].trim() || (episode.episode_num != null ? `Episode ${episode.episode_num}` : name);
  }

  /** Vignette : image de l'épisode, sinon celle de la saison. */
  episodeImage(episode: Channel): string | undefined {
    if (episode.id != null && this.brokenThumbs.has(episode.id)) return undefined;
    return episode.image || this.currentSeason?.image;
  }

  onThumbError(episode: Channel): void {
    if (episode.id != null) this.brokenThumbs.add(episode.id);
  }

  /** Gauche/Droite entre les saisons, Bas vers le premier épisode. */
  onSeasonKey(event: KeyboardEvent, index: number): void {
    let target: string | undefined;
    if (event.key == "ArrowRight" && index + 1 < this.seasons.length) {
      this.selectSeason(index + 1);
      target = `season-${index + 1}`;
    } else if (event.key == "ArrowLeft" && index > 0) {
      this.selectSeason(index - 1);
      target = `season-${index - 1}`;
    } else if (event.key == "ArrowDown") {
      target = "episode-0";
    }
    if (target) {
      event.preventDefault();
      this.focusElement(target);
    }
  }

  /** Haut/Bas entre les épisodes ; Haut depuis le premier remonte aux saisons. */
  onEpisodeKey(event: KeyboardEvent, index: number): void {
    const count = this.currentSeason?.episodes.length ?? 0;
    let target: string | undefined;
    if (event.key == "ArrowDown" && index + 1 < count) target = `episode-${index + 1}`;
    else if (event.key == "ArrowUp" && index > 0) target = `episode-${index - 1}`;
    else if (event.key == "ArrowUp" && this.seasons.length > 1) target = `season-${this.selectedSeason}`;
    if (target) {
      event.preventDefault();
      this.focusElement(target);
    }
  }

  /** Focus après le rendu (la liste change quand on change de saison). */
  private focusElement(id: string): void {
    setTimeout(() => {
      const element = document.getElementById(id);
      element?.focus();
      element?.scrollIntoView({ block: "nearest" });
    });
  }

  /** « 3 seasons » (saisons proposées par le fournisseur, sinon TMDB). */
  get seasonText(): string | undefined {
    const count = this.metadata?.season_count;
    if (!count) return undefined;
    return count == 1 ? "1 season" : `${count} seasons`;
  }

  /** Statut TMDB lisible (« Returning Series » → « Ongoing »). */
  get statusText(): string | undefined {
    const status = this.metadata?.status;
    if (!status) return undefined;
    return status == "Returning Series" ? "Ongoing" : status;
  }

  async refreshMetadata(): Promise<void> {
    await this.loadMetadata(true);
  }

  /**
   * Lecture : même flux que la tuile (mpv externe + historique). Pendant la
   * lecture, le bouton devient « Stop » : un second clic ferme mpv au lieu de
   * lancer une autre instance (deux connexions sur le même compte font souvent
   * refuser la lecture par le fournisseur).
   */
  async play(): Promise<void> {
    if (this.playing) {
      await this.stopPlayback();
      return;
    }
    await this.startPlayback();
  }

  private async stopPlayback(): Promise<void> {
    if (!this.channel) return;
    try {
      await invoke("cancel_play", { sourceId: this.channel.source_id, channelId: this.channel.id });
    } catch (e) {
      this.error.handleError(e);
    }
  }

  /** Lecture depuis le début (ignore la reprise mpv). */
  async playFromStart(): Promise<void> {
    await this.startPlayback(0);
  }

  /**
   * `invoke("play")` ne rend la main qu'à la fermeture de mpv. On recharge alors
   * la progression écrite pendant la lecture (libellé Resume, barre).
   */
  private async startPlayback(startFromSec?: number): Promise<void> {
    if (!this.channel || this.playing) return;
    // Progression enregistrée sur une autre version : mpv ne la connaît pas (sa
    // reprise est indexée par URL), on lui passe donc la position.
    if (
      startFromSec == undefined &&
      this.canResume &&
      this.progress?.channel_id != this.channel.id
    ) {
      startFromSec = this.progress?.position_sec;
    }
    this.playing = true;
    try {
      await invoke("play", {
        channel: this.channel,
        record: false,
        recordPath: null,
        startFromSec: startFromSec ?? null,
      });
      invoke("add_last_watched", { id: this.channel.id }).catch((e) => console.error(e));
    } catch (e) {
      this.error.handleError(e);
    } finally {
      this.playing = false;
    }
    await Promise.all([this.loadProgress(), this.refreshWatchLater()]);
  }

  /**
   * Après une lecture : le backend retire le titre de « Watch Later » dès qu'il
   * entre dans Continue Watching (≥ 1 min). On relit l'état pour le bouton.
   */
  private async refreshWatchLater(): Promise<void> {
    if (!this.channel?.id) return;
    try {
      const fresh = (await invoke("get_channel_by_id", { id: this.channel.id })) as Channel;
      this.channel.watch_later = fresh.watch_later;
    } catch (e) {
      console.error(e);
    }
  }

  async toggleWatchLater(): Promise<void> {
    if (!this.channel?.id) return;
    const wasListed = !!this.channel.watch_later;
    try {
      await invoke(wasListed ? "remove_from_watch_later" : "add_to_watch_later", {
        channelId: this.channel.id,
      });
      this.channel.watch_later = !wasListed;
      this.toastr.success(
        wasListed
          ? `Removed "${this.displayName}" from Watch Later`
          : `Added "${this.displayName}" to Watch Later`,
      );
    } catch (e) {
      this.error.handleError(e, `Failed to update Watch Later for "${this.displayName}"`);
    }
  }

  /**
   * Bande-annonce (phase 5) : YouTube résolu par yt-dlp dans mpv.
   *
   * Limite connue v1 : la lecture n'est pas suivie par `cancel_play` (aucun
   * jeton source/canal) — elle s'arrête en fermant la fenêtre mpv. Pas
   * d'historique non plus : `add_last_watched` n'est appelé que par `play()`.
   */
  async playTrailer(): Promise<void> {
    const key = this.metadata?.trailer_key;
    if (!key || !this.hasTrailer) return;
    try {
      await invoke("play_trailer", {
        url: `https://www.youtube.com/watch?v=${key}`,
        title: `${this.title} (Trailer)`,
      });
    } catch (e) {
      this.error.handleError(e, `Failed to play the trailer of "${this.title}"`);
    }
  }

  /** Bouton « Play trailer » : uniquement pour les bandes-annonces YouTube. */
  get hasTrailer(): boolean {
    const trailer = this.metadata;
    return !!trailer?.trailer_key && trailer.trailer_site == "YouTube";
  }

  async favorite(): Promise<void> {
    if (!this.channel?.id) return;
    const wasFavorite = this.channel.favorite;
    const call = wasFavorite ? "unfavorite_channel" : "favorite_channel";
    const msg = wasFavorite
      ? `Removed "${this.displayName}" from favorites`
      : `Added "${this.displayName}" to favorites`;
    try {
      await invoke(call, { channelId: this.channel.id });
      this.channel.favorite = !wasFavorite;
      this.toastr.success(`${msg} (updates on reload)`);
    } catch (e) {
      this.error.handleError(e, `Failed to update "${this.displayName}" favorites`);
    }
  }

  goBack(): void {
    this.router.navigate(["/"]);
  }

  /** URL de l'affiche : poster TMDB, sinon image du canal. */
  get posterUrl(): string | undefined {
    return this.metadata?.poster_url ?? this.channel?.image;
  }

  /** Backdrop TMDB (peut absent : le dégradé du hero sert alors de fond). */
  get backdropUrl(): string | undefined {
    return this.metadata?.backdrop_url ?? (this.showPoster ? undefined : this.channel?.image);
  }

  /** Titre affiché : titre résolu, sinon nom du canal. */
  /** Nom nettoyé du canal (toasts) ; le titre TMDB peut différer de la version. */
  get displayName(): string {
    return this.channel?.display_name || this.channel?.name || "";
  }

  get title(): string {
    return this.metadata?.title || this.channel?.display_name || this.channel?.name || "";
  }

  onPosterError(): void {
    this.showPoster = false;
  }

  onBackdropError(): void {
    this.showBackdrop = false;
  }

  /** Durée lisible : runtime en minutes → « 2h 05min ». */
  get runtimeText(): string | undefined {
    const minutes = this.metadata?.runtime;
    if (minutes == null || minutes <= 0) return undefined;
    const h = Math.floor(minutes / 60);
    const m = minutes % 60;
    if (h == 0) return `${m}min`;
    return m == 0 ? `${h}h` : `${h}h ${m.toString().padStart(2, "0")}min`;
  }

  /** Note sur 10, arrondie à une décimale. */
  get ratingText(): string | undefined {
    const rating = this.metadata?.rating;
    if (rating == null || rating <= 0) return undefined;
    return rating.toFixed(1);
  }

  /**
   * Progression affichable : undefined si inconnue ou film terminé (> 95 %).
   * Le backend fige déjà la position à la fin, on se protège quand même.
   */
  get progressRatio(): number | undefined {
    const { position_sec, duration_sec } = this.progress ?? {};
    if (
      position_sec == null ||
      duration_sec == null ||
      duration_sec <= 0 ||
      position_sec <= 0
    ) {
      return undefined;
    }
    const ratio = position_sec / duration_sec;
    return ratio >= 0.95 ? undefined : Math.min(ratio, 1);
  }

  /** Pourcentage pour la barre de progression. */
  get progressPercent(): number | undefined {
    const ratio = this.progressRatio;
    return ratio == null ? undefined : Math.round(ratio * 1000) / 10;
  }

  /** « HH:MM:SS / HH:MM:SS » (position / durée) à côté de la barre. */
  get progressTimeText(): string | undefined {
    if (this.progressRatio == null) return undefined;
    const { position_sec, duration_sec } = this.progress!;
    return `${MovieDetailsComponent.formatTime(position_sec)} / ${MovieDetailsComponent.formatTime(duration_sec)}`;
  }

  /** Vrai si le bouton doit afficher « Resume » plutôt que « Play ». */
  get canResume(): boolean {
    return this.progressRatio != null;
  }

  /** « from HH:MM:SS » (ou « H:MM:SS ») pour l'étiquette Resume. */
  get resumeHint(): string | undefined {
    const position = this.progress?.position_sec;
    if (position == null) return undefined;
    return `from ${MovieDetailsComponent.formatTime(position)}`;
  }

  /** Secondes → « HH:MM:SS » (helper local, phase 4). */
  static formatTime(seconds: number): string {
    const total = Math.max(0, Math.floor(seconds));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    const pad = (n: number) => n.toString().padStart(2, "0");
    return `${pad(h)}:${pad(m)}:${pad(s)}`;
  }

  /** Initiales (2 lettres max) pour le fallback des photos de casting. */
  initials(name: string): string {
    return name
      .split(/\s+/)
      .filter((part) => part.length > 0)
      .slice(0, 2)
      .map((part) => part[0].toUpperCase())
      .join("");
  }

  // Échap / touche Back de la télécommande → retour accueil.
  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent): void {
    if (event.key == "Escape" || event.key == "BrowserBack") {
      this.goBack();
      event.preventDefault();
    }
  }

  ngOnDestroy(): void {
    this.subscriptions.forEach((s) => s.unsubscribe());
  }
}
