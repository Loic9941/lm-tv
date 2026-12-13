import { Component, ElementRef, Input, OnDestroy, ViewChild } from "@angular/core";
import { Router } from "@angular/router";
import { invoke } from "@tauri-apps/api/core";
import { Channel } from "../../models/channel";
import { MovieMetadata } from "../../models/movieMetadata";
import { MemoryService } from "../../memory.service";
import { ErrorService } from "../../error.service";

/** Film du carrousel : canal (version suggérée) + fiche résolue. */
export interface HeroItem {
  channel: Channel;
  metadata: MovieMetadata;
}

/** Délai entre deux films du carrousel. */
const SLIDE_INTERVAL_MS = 9000;

/**
 * Carrousel « en vedette » de l'accueil : films suggérés par
 * `get_recommendations` (voir docs/recommendations.md), backdrop TMDB en fond,
 * affiche à droite. Clic ou Entrée → page du film ; Play → lecture directe.
 * Navigation clavier pilotée par HomeComponent (rangée -1 du browse) :
 * Gauche/Droite changent de film via `prev()` / `next()`.
 */
@Component({
  selector: "app-hero-banner",
  templateUrl: "./hero-banner.component.html",
  styleUrl: "./hero-banner.component.css",
})
export class HeroBannerComponent implements OnDestroy {
  @ViewChild("banner") banner?: ElementRef<HTMLElement>;
  @Input() set items(value: HeroItem[]) {
    this._items = value ?? [];
    if (this.index >= this._items.length) this.index = 0;
    this.restartTimer();
  }
  get items(): HeroItem[] {
    return this._items;
  }
  private _items: HeroItem[] = [];
  index = 0;
  /** Images en échec (clé : url), masquées. */
  failedImages = new Set<string>();
  starting = false;
  private paused = false;
  private timer?: ReturnType<typeof setInterval>;

  constructor(
    private router: Router,
    private memory: MemoryService,
    private error: ErrorService,
  ) {}

  get current(): HeroItem | undefined {
    return this._items[this.index];
  }

  title(item: HeroItem): string {
    return item.metadata.title || item.channel.display_name || item.channel.name || "";
  }

  backdrop(item: HeroItem): string | undefined {
    const url = item.metadata.backdrop_url;
    return url && !this.failedImages.has(url) ? url : undefined;
  }

  poster(item: HeroItem): string | undefined {
    const url = item.metadata.poster_url || item.channel.image;
    return url && !this.failedImages.has(url) ? url : undefined;
  }

  /** « 2019 · ★ 7.4 · Action, Comedy · 1h 52 » (éléments absents omis). */
  details(item: HeroItem): string {
    const m = item.metadata;
    const parts: string[] = [];
    if (m.year) parts.push(String(m.year));
    if (m.rating) parts.push(`★ ${m.rating.toFixed(1)}`);
    if (m.genres?.length) parts.push(m.genres.slice(0, 3).join(", "));
    if (m.runtime) parts.push(`${Math.floor(m.runtime / 60)}h ${String(m.runtime % 60).padStart(2, "0")}`);
    return parts.join(" · ");
  }

  onImageError(url?: string) {
    if (url) this.failedImages.add(url);
  }

  next() {
    this.go(this.index + 1);
  }

  prev() {
    this.go(this.index - 1);
  }

  go(index: number) {
    const count = this._items.length;
    if (count == 0) return;
    this.index = (index + count) % count;
    this.restartTimer();
  }

  focus() {
    this.banner?.nativeElement.focus();
  }

  /** Survol ou focus : le carrousel ne défile pas pendant qu'on le regarde. */
  pause(paused: boolean) {
    this.paused = paused;
    this.restartTimer();
  }

  openDetails() {
    const item = this.current;
    if (!item) return;
    // Même contrat que la tuile : contexte de recherche pour le retour.
    if (this.memory.currentFilters) {
      this.memory.MovieContext = { ...this.memory.currentFilters };
    }
    this.router.navigate(["/movie", item.channel.id]);
  }

  async play(event: Event) {
    event.stopPropagation();
    const channel = this.current?.channel;
    if (!channel || this.starting) return;
    this.starting = true;
    try {
      await invoke("play", { channel, record: false, recordPath: null });
    } catch (e) {
      this.error.handleError(e);
    }
    invoke("add_last_watched", { id: channel.id }).catch((e) => this.error.handleError(e));
    // Commencé (≥ 1 min) : le backend l'a retiré de « Watch Later ».
    invoke("get_channel_by_id", { id: channel.id })
      .then((fresh) => (channel.watch_later = (fresh as Channel).watch_later))
      .catch((e) => console.error(e));
    this.starting = false;
  }

  /** Ajoute / retire le film courant de « Watch Later » (rangée rechargée). */
  async toggleWatchLater(event: Event) {
    event.stopPropagation();
    const channel = this.current?.channel;
    if (!channel?.id) return;
    const wasListed = !!channel.watch_later;
    try {
      await invoke(wasListed ? "remove_from_watch_later" : "add_to_watch_later", {
        channelId: channel.id,
      });
      channel.watch_later = !wasListed;
      this.memory.Refresh.next(false);
    } catch (e) {
      this.error.handleError(e, "Failed to update Watch Later");
    }
  }

  onDotClick(event: Event, index: number) {
    event.stopPropagation();
    this.go(index);
  }

  onArrowClick(event: Event, delta: number) {
    event.stopPropagation();
    this.go(this.index + delta);
  }

  private restartTimer() {
    if (this.timer) clearInterval(this.timer);
    this.timer = undefined;
    if (this.paused || this._items.length < 2) return;
    this.timer = setInterval(() => {
      this.index = (this.index + 1) % this._items.length;
    }, SLIDE_INTERVAL_MS);
  }

  ngOnDestroy() {
    if (this.timer) clearInterval(this.timer);
  }
}
