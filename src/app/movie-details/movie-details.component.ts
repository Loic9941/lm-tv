import { Component, HostListener, OnDestroy, OnInit } from "@angular/core";
import { ActivatedRoute, Router } from "@angular/router";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "../models/channel";
import { MovieMetadata } from "../models/movieMetadata";
import { ErrorService } from "../error.service";
import { ToastrService } from "ngx-toastr";
import { Subscription } from "rxjs";

/**
 * Page de détail d'un film (route `/movie/:id`).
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
  loading = true;
  metadataError = false;
  channelError?: string;
  showPoster = true;
  showBackdrop = true;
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
    await this.loadMetadata(false);
    this.loading = false;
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
      this.metadata = { channel_id: this.channel.id, source: "none", title: this.channel.name ?? "" };
    } finally {
      this.loading = false;
    }
  }

  async refreshMetadata(): Promise<void> {
    await this.loadMetadata(true);
  }

  /** Lecture : même flux que la tuile (mpv externe + historique). */
  async play(): Promise<void> {
    if (!this.channel) return;
    try {
      await invoke("play", { channel: this.channel, record: false, recordPath: null });
      invoke("add_last_watched", { id: this.channel.id }).catch((e) => console.error(e));
    } catch (e) {
      this.error.handleError(e);
    }
  }

  async favorite(): Promise<void> {
    if (!this.channel?.id) return;
    const wasFavorite = this.channel.favorite;
    const call = wasFavorite ? "unfavorite_channel" : "favorite_channel";
    const msg = wasFavorite
      ? `Removed "${this.channel.name}" from favorites`
      : `Added "${this.channel.name}" to favorites`;
    try {
      await invoke(call, { channelId: this.channel.id });
      this.channel.favorite = !wasFavorite;
      this.toastr.success(`${msg} (updates on reload)`);
    } catch (e) {
      this.error.handleError(e, `Failed to update "${this.channel.name}" favorites`);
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
  get title(): string {
    return this.metadata?.title ?? this.channel?.name ?? "";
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
