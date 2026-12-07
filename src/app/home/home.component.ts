import {
  AfterViewInit,
  Component,
  ElementRef,
  HostListener,
  OnDestroy,
  ViewChild,
} from "@angular/core";
import { Router } from "@angular/router";
import { AllowIn, ShortcutInput } from "ng-keyboard-shortcuts";
import {
  Subscription,
  debounceTime,
  distinctUntilChanged,
  filter,
  fromEvent,
  map,
  skip,
} from "rxjs";
import { MemoryService } from "../memory.service";
import { Channel } from "../models/channel";
import { ViewMode } from "../models/viewMode";
import { MediaType } from "../models/mediaType";
import { ToastrService } from "ngx-toastr";
import { FocusArea, FocusAreaPrefix } from "../models/focusArea";
import { invoke } from "@tauri-apps/api/core";
import { Source } from "../models/source";
import { Filters } from "../models/filters";
import { SourceType } from "../models/sourceType";
import { animate, state, style, transition, trigger } from "@angular/animations";
import { ErrorService } from "../error.service";
import { Settings } from "../models/settings";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { SortType } from "../models/sortType";
import { getVersion } from "@tauri-apps/api/app";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { WhatsNewModalComponent } from "../whats-new-modal/whats-new-modal.component";
import { LAST_SEEN_VERSION } from "../models/localStorage";
import { isInputFocused } from "../utils";
import { Node } from "../models/node";
import { NodeType } from "../models/nodeType";
import { Stack } from "../models/stack";

import { BulkActionType } from '../models/bulkActionType';

/** Rangée de l'accueil « browse » (redesign phase 4). */
interface BrowseRow {
  key: string;
  title: string;
  channels: Channel[];
  /** ViewMode transmis aux cartes (menu contextuel History / Favorites). */
  viewMode: ViewMode;
}

/** Largeur minimale d'une carte de la grille — DOIT rester alignée avec le
 *  minmax(…, 220px) de .channels-grid (home.component.css) pour que
 *  gridColumns() corresponde au nombre de colonnes réellement rendu. */
const GRID_MIN_CARD_WIDTH_PX = 220;

@Component({
  selector: "app-home",
  templateUrl: "./home.component.html",
  styleUrl: "./home.component.css",
  animations: [
    trigger("fadeInOut", [
      transition(":enter", [
        style({ opacity: 0, height: 0, padding: "0", margin: "0" }),
        animate("250ms", style({ opacity: 1, height: "*", padding: "*", margin: "*" })),
      ]),
      transition(":leave", [
        style({ opacity: 1, height: "*", padding: "*", margin: "*" }),
        animate("250ms", style({ opacity: 0, height: 0, padding: "0", margin: "0" })),
      ]),
    ]),
    trigger("fade", [
      state(
        "visible",
        style({
          opacity: 1,
        }),
      ),
      state(
        "hidden",
        style({
          opacity: 0,
        }),
      ),
      transition("visible => hidden", [animate("250ms ease-out")]),
      transition("hidden => visible", [animate("250ms ease-in")]),
    ]),
  ],
})
export class HomeComponent implements AfterViewInit, OnDestroy {
  channels: Channel[] = [];
  readonly viewModeEnum = ViewMode;
  bulkActionType = BulkActionType;
  readonly mediaTypeEnum = MediaType;
  @ViewChild("search") search!: ElementRef;
  /** Grille des tuiles (#channelsGrid) : mesurée par gridColumns(). */
  @ViewChild("channelsGrid", { static: false }) channelsGrid?: ElementRef<HTMLElement>;
  shortcuts: ShortcutInput[] = [];
  focus: number = 0;
  focusArea = FocusArea.Tiles;
  viewType = ViewMode.All;
  currentWindowSize: number = window.innerWidth;
  subscriptions: Subscription[] = [];
  filters?: Filters;
  chkLiveStream = true;
  chkMovie = true;
  chkSerie = true;
  /** Réglages généraux « Show livestreams » / « Show movies » (page Settings).
   *  Type désactivé : puce masquée, raccourci inactif. Le backend le retire aussi
   *  de chaque recherche. */
  liveStreamsEnabled = true;
  moviesEnabled = true;
  reachedMax = false;
  readonly PAGE_SIZE = 36;
  channelsVisible = true;
  prevSearchValue: String = "";
  loading = false;
  nodeStack: Stack = new Stack();
  showScrollTop = false;
  /** Query à restaurer dans le champ de recherche (retour page de détail film). */
  private restoreSearch?: string;
  // Fond opaque de la topbar sticky dès que le contenu passe dessous (phase 3)
  scrolled = false;

  // —— Mode browse « style Netflix » (phase 4) : hero décoratif + rangées ——
  browseRows: BrowseRow[] = [];
  heroChannel: Channel | null = null;
  /** Position du focus clavier dans les rangées (zone Tiles du browse). */
  browseFocus = { row: 0, col: 0 };
  /** Nombre maximal de cartes par rangée (limite client pour la perf). */
  readonly BROWSE_ROW_SIZE = 24;

  scrollToTop() {
    window.scrollTo({ top: 0, behavior: "smooth" });
  }

  constructor(
    private router: Router,
    public memory: MemoryService,
    public toast: ToastrService,
    private error: ErrorService,
    private modal: NgbModal,
  ) {
    this.getSources();
  }

  getSources() {
    let get_settings = invoke("get_settings");
    let get_sources = invoke("get_sources");
    Promise.all([get_settings, get_sources])
      .then((data) => {
        let settings = data[0] as Settings;
        let sources = data[1] as Source[];
        if (settings.zoom) getCurrentWebview().setZoom(Math.trunc(settings.zoom! * 100) / 10000);
        this.memory.trayEnabled = settings.enable_tray_icon ?? true;
        this.memory.AlwaysAskSave = settings.always_ask_save ?? false;
        this.memory.Sources = new Map(sources.filter((x) => x.enabled).map(s => [s.id!, s]));
        if (sources.length == 0) this.reset();
        else {
          getVersion().then((version) => {
            if (localStorage.getItem(LAST_SEEN_VERSION) != version) {
              this.memory.AppVersion = version;
              this.memory.ModalRef = this.modal.open(WhatsNewModalComponent, {
                backdrop: "static",
                size: "xl",
                keyboard: false,
              });
              this.memory.ModalRef.componentInstance.name = "WhatsNewModal";
            }
          });
          sources
            .filter((x) => x.source_type == SourceType.Custom)
            .map((x) => x.id!)
            .forEach((x) => this.memory.CustomSourceIds?.add(x));
          sources
            .filter((x) => x.source_type == SourceType.Xtream)
            .map((x) => x.id!)
            .forEach((x) => this.memory.XtreamSourceIds.add(x));
          if (
            this.memory.XtreamSourceIds.size > 0 &&
            !sessionStorage.getItem("epgCheckedOnStart")
          ) {
            sessionStorage.setItem("epgCheckedOnStart", "true");
            invoke("on_start_check_epg");
          }
          this.liveStreamsEnabled = settings.enable_livestreams ?? true;
          this.moviesEnabled = settings.enable_movies ?? true;
          this.chkLiveStream = this.liveStreamsEnabled;
          this.chkMovie = this.moviesEnabled;
          this.filters = {
            source_ids: Array.from(this.memory.Sources.keys()),
            view_type: settings.default_view ?? ViewMode.All,
            media_types: [MediaType.livestream, MediaType.movie, MediaType.serie].filter((t) =>
              this.isMediaTypeEnabled(t),
            ),
            page: 1,
            use_keywords: false,
            sort: SortType.provider,
          };
          if (settings.default_sort != undefined && settings.default_sort != SortType.provider) {
            this.memory.Sort.next([settings.default_sort, false]);
            this.filters.sort = settings.default_sort;
          }
          this.chkSerie = this.anyXtream();
          // Retour depuis la page de détail d'un film : restaurer le contexte
          // de recherche préfiltré (query, médias, vue, tri) d'avant l'ouverture.
          const context = this.memory.MovieContext;
          if (context) {
            this.memory.MovieContext = undefined;
            this.filters = {
              ...this.filters,
              ...context,
              media_types: context.media_types.filter((t) => this.isMediaTypeEnabled(t)),
              page: 1,
            };
            this.memory.currentFilters = this.filters;
            this.chkMovie = this.filters.media_types.includes(MediaType.movie);
            this.chkSerie = this.filters.media_types.includes(MediaType.serie);
            this.chkLiveStream = this.filters.media_types.includes(MediaType.livestream);
            this.restoreSearch = this.filters.query;
          }
          this.ensureSingleTypeSelected();
          if (settings.refresh_on_start === true && !sessionStorage.getItem("refreshedOnStart")) {
            sessionStorage.setItem("refreshedOnStart", "true");
            this.refreshOnStart().then((_) => _);
          }
          this.load().then(() => {
            // Onglet Accueil par défaut : charger aussi les rangées du browse
            this.refreshBrowseIfActive();
            // Remplir le champ de recherche après le premier rendu
            if (this.restoreSearch && this.search?.nativeElement) {
              this.search.nativeElement.value = this.restoreSearch;
              this.prevSearchValue = this.restoreSearch;
              this.restoreSearch = undefined;
            }
          });
        }
      })
      .catch((e) => {
        this.error.handleError(e);
        this.reset();
      });
  }

  async refreshOnStart() {
    this.toast.info("Refreshing all sources... (refresh on start enabled)");
    await this.memory.tryIPC(
      "Successfully refreshed all sources (refresh on start enabled)",
      "Failed to refresh all sources (refresh on start enabled)",
      async () => {
        await invoke("refresh_all");
      },
    );
  }

  async reload() {
    await this.load();
    this.refreshBrowseIfActive();
  }

  reset() {
    this.router.navigateByUrl("setup");
  }

  async addEvents() {
    this.subscriptions.push(
      this.memory.HideChannels.subscribe((val) => {
        this.channelsVisible = val;
      }),
    );
    this.subscriptions.push(
      this.memory.SetFocus.subscribe((focus) => {
        this.focus = focus;
      }),
    );
    this.subscriptions.push(
      this.memory.SetNode.subscribe(async (dto) => {
        this.nodeStack.add(
          new Node(
            dto.id,
            dto.name,
            dto.type,
            this.filters?.query,
            this.filters?.view_type,
          ),
        );
        if (dto.type == NodeType.Category) this.filters!.group_id = dto.id;
        else if (dto.type == NodeType.Series) {
          this.filters!.series_id = dto.id;
          this.filters!.source_ids = [dto.sourceId!];
        } else if (dto.type == NodeType.Season) this.filters!.season = dto.id;

        if (this.filters!.view_type == ViewMode.Hidden) {
          this.filters!.view_type = ViewMode.Categories;
        }

        this.clearSearch();
        await this.load();
        if (this.focusArea == FocusArea.Tiles) this.selectFirstChannelDelayed(100);
      }),
    );
    this.subscriptions.push(
      this.memory.Refresh.subscribe((scroll) => {
        this.load();
        this.refreshBrowseIfActive();
        if(scroll)
          window.scrollTo({ top: 0, behavior: "instant" });
      }),
    );
    this.subscriptions.push(
      this.memory.Sort.pipe(skip(1)).subscribe(async ([sort, load]) => {
        if (!this.filters || !load) return;
        this.filters!.sort = sort;
        await this.load();
        this.refreshBrowseIfActive();
      }),
    );
  }

  clearSearch() {
    this.search.nativeElement.value = "";
    this.prevSearchValue = "";
    this.filters!.query = "";
  }

  async loadMore() {
    this.load(true);
  }

  async load(more = false) {
    this.loading = true;
    if (more) {
      this.filters!.page++;
    } else {
      this.filters!.page = 1;
    }
    // Partager les filtres courants avec les tuiles (contexte de retour
    // depuis la page de détail d'un film).
    this.memory.currentFilters = this.filters;
    try {
      let channels: Channel[] = await invoke("search", { filters: this.filters });
      if (!more) {
        this.channels = channels;
        this.channelsVisible = true;
        // prevent flicker of hiding opacity
        this.viewType = this.filters!.view_type;
      } else {
        this.channels = this.channels.concat(channels);
      }
      this.reachedMax = channels.length < this.PAGE_SIZE;
    } catch (e) {
      this.error.handleError(e);
    }
    this.loading = false;
  }

  checkScrollTop() {
    const scrollPosition =
      window.pageYOffset || document.documentElement.scrollTop || document.body.scrollTop || 0;
    this.showScrollTop = scrollPosition > 300;
    this.scrolled = scrollPosition > 16;
  }

  async checkScrollEnd() {
    if (this.reachedMax === true || this.loading === true) return;
    // Pas d'infinite scroll en mode browse (les rangées sont bornées)
    if (this.isBrowseMode()) return;
    const scrollHeight = document.documentElement.scrollHeight;
    const scrollTop = window.scrollY || document.documentElement.scrollTop;
    const clientHeight = window.innerHeight || document.documentElement.clientHeight;
    if (scrollTop + clientHeight >= scrollHeight * 0.75) {
      await this.loadMore();
    }
  }

  @HostListener("window:scroll", ["$event"])
  async scroll(event: any) {
    this.checkScrollTop();
    await this.checkScrollEnd();
  }

  // Recalcul de la largeur de fenêtre (colonnes de la grille, nav())
  @HostListener("window:resize")
  onResize() {
    this.currentWindowSize = window.innerWidth;
  }

  ngAfterViewInit(): void {
    this.addEvents().then((_) => _);
    this.subscriptions.push(
      fromEvent(this.search.nativeElement, "keyup")
        .pipe(
          filter((event: any) => event.key !== "Escape"),
          map((event: any) => {
            this.focus = 0;
            this.focusArea = FocusArea.Tiles;
            if (this.channelsVisible && event.target.value != this.prevSearchValue)
              this.channelsVisible = false;
            this.prevSearchValue = event.target.value;
            return event.target.value;
          }),
          debounceTime(300),
        )
        .subscribe(async (term: string) => {
          this.filters!.query = term;
          // Bascule browse ↔ grille : recherche vide + vue Accueil → rangées
          // (la vue « tous les canaux » est resynchronisée pour la vedette du
          // hero), sinon grille de résultats (comportement existant).
          if (this.isBrowseMode()) {
            await this.load();
            await this.loadBrowse();
          } else {
            await this.load();
          }
        }),
    );

    this.shortcuts.push(
      {
        key: ["ctrl + f", "ctrl + space", "cmd + f"],
        label: "Search",
        description: "Go to search",
        preventDefault: true,
        allowIn: [AllowIn.Input],
        command: (_) => this.focusSearch(),
      },
      {
        key: ["ctrl + a", "cmd + a"],
        label: "Switching modes",
        description: "Selects the all channels view",
        preventDefault: true,
        command: async (_) => await this.switchMode(this.viewModeEnum.All),
      },
      {
        key: ["ctrl + s", "cmd + s"],
        label: "Switching modes",
        description: "Selects the categories view",
        command: async (_) => await this.switchMode(this.viewModeEnum.Categories),
      },
      {
        key: ["ctrl + d", "cmd + d"],
        label: "Switching modes",
        description: "Selects the history view",
        command: async (_) => await this.switchMode(this.viewModeEnum.History),
      },
      {
        key: ["ctrl + r", "cmd + r"],
        label: "Switching modes",
        description: "Selects the favorites view",
        command: async (_) => await this.switchMode(this.viewModeEnum.Favorites),
      },
      {
        key: "ctrl + q",
        label: "Media Type Filters",
        description: "Enable/Disable livestreams",
        preventDefault: true,
        allowIn: [AllowIn.Input],
        command: async (_) => {
          if (!this.canToggleMediaType(MediaType.livestream)) return;
          this.chkLiveStream = !this.chkLiveStream;
          this.updateMediaTypes(MediaType.livestream);
        },
      },
      {
        key: "ctrl + w",
        label: "Media Type Filters",
        description: "Enable/Disable movies",
        preventDefault: true,
        allowIn: [AllowIn.Input],
        command: async (_) => {
          if (!this.canToggleMediaType(MediaType.movie)) return;
          this.chkMovie = !this.chkMovie;
          this.updateMediaTypes(MediaType.movie);
        },
      },
      {
        key: "ctrl + e",
        label: "Media Type Filters",
        description: "Enable/Disable series",
        preventDefault: true,
        allowIn: [AllowIn.Input],
        command: async (_) => {
          if (!this.canToggleMediaType(MediaType.serie)) return;
          this.chkSerie = !this.chkSerie;
          this.updateMediaTypes(MediaType.serie);
        },
      },
      {
        key: "left",
        label: "Navigation",
        description: "Go left",
        allowIn: [AllowIn.Input],
        command: async (_) => await this.nav("ArrowLeft"),
      },
      {
        key: "right",
        label: "Navigation",
        description: "Go right",
        allowIn: [AllowIn.Input],
        command: async (_) => await this.nav("ArrowRight"),
      },
      {
        key: "up",
        label: "Navigation",
        description: "Go up",
        allowIn: [AllowIn.Input],
        preventDefault: true,
        command: async (_) => await this.nav("ArrowUp"),
      },
      {
        key: "down",
        label: "Navigation",
        description: "Go down",
        allowIn: [AllowIn.Input],
        preventDefault: true,
        command: async (_) => await this.nav("ArrowDown"),
      },
    );
  }

  updateMediaTypes(mediaType: MediaType) {
    let index = this.filters!.media_types.indexOf(mediaType);
    if (index == -1) this.filters!.media_types.push(mediaType);
    else this.filters!.media_types.splice(index, 1);
    this.load();
    this.refreshBrowseIfActive();
  }

  filtersVisible() {
    return !this.filters?.series_id;
  }

  async switchMode(viewMode: ViewMode) {
    if (viewMode == this.filters?.view_type) return;
    this.filters!.series_id = undefined;
    this.filters!.group_id = undefined;
    this.filters!.view_type = viewMode;
    this.filters!.season = undefined;
    this.clearSearch();
    this.nodeStack.clear();
    await this.load();
    this.refreshBrowseIfActive();
  }

  searchFocused(): boolean {
    return document.activeElement?.id == "search";
  }

  focusSearch() {
    if (this.searchFocused()) {
      this.selectFirstChannel();
      return;
    } else {
      this.focus = 0;
      this.focusArea = FocusArea.Tiles;
    }
    window.scrollTo({ top: 0, behavior: "smooth" });
    this.search.nativeElement.focus({
      preventScroll: true,
    });
  }

  async goBackHotkey() {
    if (this.memory.ModalRef) {
      if (
        this.memory.ModalRef.componentInstance.name != "RestreamModalComponent" ||
        !this.memory.ModalRef.componentInstance.started
      )
        this.memory.ModalRef.close("close");
      return;
    } else if (this.memory.currentContextMenu?.menuOpen) {
      this.closeContextMenu();
    } else if (this.searchFocused()) {
      this.selectFirstChannel();
    } else if (this.filters?.query) {
      if (this.filters?.query) {
        this.clearSearch();
        await this.load();
        this.refreshBrowseIfActive();
      }
      this.selectFirstChannelDelayed(100);
    } else if (this.nodeStack.hasNodes()) {
      await this.goBack();
      this.selectFirstChannelDelayed(100);
    } else {
      this.selectFirstChannel();
    }
  }

  selectFirstChannelDelayed(milliseconds: number) {
    setTimeout(() => this.selectFirstChannel(), milliseconds);
  }

  async goBack() {
    var node = this.nodeStack.pop();
    if (node.type == NodeType.Category) this.filters!.group_id = undefined;
    else if (node.type == NodeType.Series) {
      this.filters!.series_id = undefined;
      this.filters!.source_ids = Array.from(this.memory.Sources.keys());
    } else if (node.type == NodeType.Season) {
      this.filters!.season = undefined;
    }
    if (node.query) {
      this.search.nativeElement.value = node.query;
      this.filters!.query = node.query;
    }
    if (node.fromViewType && this.filters!.view_type !== node.fromViewType) {
      this.filters!.view_type = node.fromViewType;
    }
    await this.load();
  }

  openSettings() {
    this.router.navigateByUrl("settings");
  }

  async nav(key: string) {
    if (this.searchFocused()) return;
    if (this.memory.currentContextMenu?.menuOpen || this.memory.ModalRef) {
      return;
    }
    // Mode browse : navigation par rangées (zone Tiles)
    if (this.isBrowseMode()) {
      if (this.focusArea == FocusArea.Tiles) {
        this.navBrowse(key);
        return;
      }
      if (this.focusArea == FocusArea.ViewMode) {
        if (key == "ArrowDown" || key == "Tab") {
          this.changeFocusArea(true);
          return;
        }
        if (key == "ArrowUp" || key == "ShiftTab") {
          this.changeFocusArea(false);
          return;
        }
        // Gauche/droite : déplacement entre onglets (logique grille ci-dessous)
      } else {
        // Zone Filters masquée en browse : on réentre dans une zone voisine
        this.changeFocusArea(key == "ArrowUp" || key == "ShiftTab" ? false : true);
        return;
      }
    }
    let tmpFocus = 0;
    const columns = this.gridColumns();
    switch (key) {
      case "ArrowUp":
        tmpFocus -= columns;
        break;
      case "ArrowDown":
        tmpFocus += columns;
        break;
      case "ShiftTab":
      case "ArrowLeft":
        tmpFocus -= 1;
        break;
      case "Tab":
      case "ArrowRight":
        tmpFocus += 1;
        break;
    }
    let goOverSize = this.visibleFilterTypes().length - 1;
    tmpFocus += this.focus;
    if (tmpFocus < 0) {
      this.changeFocusArea(false);
    } else if (tmpFocus > goOverSize && this.focusArea == FocusArea.Filters) {
      this.changeFocusArea(true);
    } else if (tmpFocus > 4 && this.focusArea == FocusArea.ViewMode) {
      this.changeFocusArea(true);
    } else if (
      this.focusArea == FocusArea.Tiles &&
      tmpFocus >= this.filters!.page * 36 &&
      !this.reachedMax
    )
      await this.loadMore();
    else {
      if (tmpFocus >= this.channels.length && this.focusArea == FocusArea.Tiles)
        tmpFocus = (this.channels.length == 0 ? 1 : this.channels.length) - 1;
      this.focus = tmpFocus;
      setTimeout(() => {
        document.getElementById(`${FocusAreaPrefix[this.focusArea]}${this.focus}`)?.focus();
      }, 0);
    }
  }

  isMediaTypeEnabled(mediaType: MediaType): boolean {
    if (mediaType == MediaType.livestream) return this.liveStreamsEnabled;
    if (mediaType == MediaType.movie) return this.moviesEnabled;
    return true;
  }

  /**
   * Puces de filtre affichées, dans l'ordre. Leurs IDs de focus `filter-N` sont
   * contigus (voir `filterId`) pour que la navigation clavier reste valide quand
   * un type est désactivé dans les réglages.
   */
  visibleFilterTypes(): MediaType[] {
    const types: MediaType[] = [];
    if (this.liveStreamsEnabled) types.push(MediaType.livestream);
    if (this.moviesEnabled) types.push(MediaType.movie);
    if (this.anyXtream()) types.push(MediaType.serie);
    return types;
  }

  /**
   * La barre de filtres n'a de sens qu'avec au moins deux types : avec un seul
   * type disponible (réglages + sources), elle est retirée entièrement.
   */
  filterBarVisible(): boolean {
    return this.visibleFilterTypes().length > 1;
  }

  /** Raccourcis Ctrl+Q/W/E : uniquement pour une puce réellement affichée. */
  canToggleMediaType(mediaType: MediaType): boolean {
    return this.filterBarVisible() && this.visibleFilterTypes().includes(mediaType);
  }

  /**
   * Barre retirée = plus aucun moyen de recocher le type restant. On le force
   * donc dans les filtres, même si un contexte restauré l'avait décoché.
   */
  private ensureSingleTypeSelected() {
    const types = this.visibleFilterTypes();
    if (types.length != 1 || !this.filters) return;
    const only = types[0];
    if (!this.filters.media_types.includes(only)) this.filters.media_types.push(only);
    if (only == MediaType.livestream) this.chkLiveStream = true;
    if (only == MediaType.movie) this.chkMovie = true;
    if (only == MediaType.serie) this.chkSerie = true;
  }

  filterId(mediaType: MediaType): string {
    return `filter-${this.visibleFilterTypes().indexOf(mediaType)}`;
  }

  anyXtream() {
    return Array.from(this.memory.Sources.values()).findIndex((x) => x.source_type == SourceType.Xtream) != -1;
  }

  // ==========================================================================
  // Mode browse « style Netflix » (phase 4) : hero + rangées horizontales
  // ==========================================================================

  /** Onglet Accueil, aucune recherche, aucun node ouvert → hero + rangées. */
  isBrowseMode(): boolean {
    return (
      this.filters?.view_type == ViewMode.All &&
      !this.filters?.query &&
      !this.nodeStack.hasNodes()
    );
  }

  /** Index plat de la première carte de la rangée `rowIndex` (IDs tile-N). */
  rowStartIndex(rowIndex: number): number {
    let offset = 0;
    for (let i = 0; i < rowIndex; i++) offset += this.browseRows[i].channels.length;
    return offset;
  }

  /** Recharge les rangées seulement si le mode browse est affiché. */
  private refreshBrowseIfActive() {
    if (this.isBrowseMode()) this.loadBrowse();
  }

  /**
   * Charge les données des rangées : deux recherches (Historique + Favoris)
   * avec les filtres courants, page 1, bornées côté client (BROWSE_ROW_SIZE).
   * Aucune commande backend nouvelle.
   */
  async loadBrowse() {
    if (!this.filters) return;
    const base = this.filters;
    const rowFilters = (viewType: ViewMode): Filters => ({
      ...base,
      query: "",
      group_id: undefined,
      series_id: undefined,
      season: undefined,
      view_type: viewType,
      page: 1,
    });
    try {
      const [history, favorites] = (await Promise.all([
        invoke("search", { filters: rowFilters(ViewMode.History) }),
        invoke("search", { filters: rowFilters(ViewMode.Favorites) }),
      ])) as Channel[][];
      const rows: BrowseRow[] = [];
      if (history.length > 0)
        rows.push({
          key: "continue",
          title: "Continue Watching",
          channels: history.slice(0, this.BROWSE_ROW_SIZE),
          viewMode: ViewMode.History,
        });
      if (favorites.length > 0)
        rows.push({
          key: "favorites",
          title: "My Favorites",
          channels: favorites.slice(0, this.BROWSE_ROW_SIZE),
          viewMode: ViewMode.Favorites,
        });
      // TODO: Recommended for You — slot réservé, à activer plus tard en
      // poussant une troisième entrée dans `rows`.
      this.browseRows = rows;
      // Vedette : premier « Continue Watching », sinon premier favori,
      // sinon premier canal chargé (vue Accueil) ; null → hero masqué.
      this.heroChannel = rows[0]?.channels[0] ?? this.channels[0] ?? null;
      this.browseFocus = { row: 0, col: 0 };
    } catch (e) {
      this.error.handleError(e);
    }
  }

  /** Navigation clavier/télécommande dans les rangées du browse. */
  navBrowse(key: string) {
    if (this.browseRows.length === 0) return;
    let rowDelta = 0;
    let colDelta = 0;
    switch (key) {
      case "ArrowUp":
        rowDelta = -1;
        break;
      case "ArrowDown":
        rowDelta = 1;
        break;
      case "ShiftTab":
      case "ArrowLeft":
        colDelta = -1;
        break;
      case "Tab":
      case "ArrowRight":
        colDelta = 1;
        break;
      default:
        return;
    }
    // Haut depuis la première rangée : retour vers la zone ViewMode
    if (rowDelta === -1 && this.browseFocus.row === 0) {
      this.changeFocusArea(false);
      return;
    }
    this.browseFocus.row = Math.min(
      Math.max(this.browseFocus.row + rowDelta, 0),
      this.browseRows.length - 1,
    );
    const row = this.browseRows[this.browseFocus.row];
    this.browseFocus.col = Math.min(
      Math.max(this.browseFocus.col + colDelta, 0),
      row.channels.length - 1,
    );
    const flatIndex = this.rowStartIndex(this.browseFocus.row) + this.browseFocus.col;
    setTimeout(() => {
      document.getElementById(`${FocusAreaPrefix[FocusArea.Tiles]}${flatIndex}`)?.focus();
    }, 0);
  }

  /**
   * Nombre de colonnes réellement rendu par la grille : mesuré sur le DOM
   * (repeat(auto-fill, minmax(...)) de .channels-grid) pour que la navigation
   * clavier ±colonnes reste exacte quelle que soit la taille de la fenêtre.
   * Repli sur la largeur viewport quand la grille n'est pas rendue
   * (mode browse, où navBrowse() est utilisé à la place).
   */
  gridColumns(): number {
    const grid = this.channelsGrid?.nativeElement;
    if (grid && grid.clientWidth > 0) {
      const gap = parseFloat(getComputedStyle(grid).columnGap) || 0;
      return Math.max(
        1,
        Math.floor((grid.clientWidth + gap) / (GRID_MIN_CARD_WIDTH_PX + gap)),
      );
    }
    const width = this.currentWindowSize;
    if (width >= 1400) return 6;
    if (width >= 1200) return 5;
    if (width >= 992) return 4;
    if (width >= 768) return 3;
    if (width >= 576) return 2;
    return 1;
  }

  changeFocusArea(down: boolean) {
    let increment = down ? 1 : -1;
    this.focusArea += increment;
    // Sauter la zone Filters si elle est masquée (série en cours, ou mode browse)
    if (
      this.focusArea == FocusArea.Filters &&
      (!this.filtersVisible() || this.isBrowseMode() || !this.filterBarVisible())
    )
      this.focusArea += increment;
    if (this.focusArea < 0) this.focusArea = 0;
    this.applyFocusArea(down);
  }

  applyFocusArea(down: boolean) {
    this.focus = down
      ? 0
      : this.focusArea == FocusArea.Filters
        ? this.visibleFilterTypes().length - 1
        : 4;
    // Entrée dans la zone tuiles par le haut : repartir du début des rangées
    if (down && this.focusArea == FocusArea.Tiles) this.browseFocus = { row: 0, col: 0 };
    let id = FocusAreaPrefix[this.focusArea] + this.focus;
    document.getElementById(id)?.focus();
  }

  //Temporary solution because the ng-keyboard-shortcuts library doesn't seem to support ESC
  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent) {
    if (
      event.key == "Escape" ||
      event.key == "BrowserBack" ||
      (event.key == "Backspace" && !isInputFocused())
    ) {
      this.goBackHotkey();
      event.preventDefault();
    }
    if (event.key == "Tab" && !this.memory.ModalRef) {
      event.preventDefault();
      this.nav(event.shiftKey ? "ShiftTab" : "Tab");
    }
    if (event.key == "Enter" && this.focusArea == FocusArea.Filters)
      (document.activeElement as any).click();
  }

  selectFirstChannel() {
    this.focusArea = FocusArea.Tiles;
    this.focus = 0;
    (document.getElementById("first")?.firstChild as HTMLElement)?.focus();
  }

  closeContextMenu() {
    if (this.memory.currentContextMenu?.menuOpen) {
      this.memory.currentContextMenu?.closeMenu();
    }
  }

  ngOnDestroy() {
    this.subscriptions.forEach((x) => x.unsubscribe());
  }

  async toggleKeywords() {
    this.filters!.use_keywords = !this.filters!.use_keywords;
    await this.load();
  }

  async bulkAction(action: BulkActionType) {
    if (this.filters?.series_id && !this.filters?.season) {
      return;
    }
    const actionName = BulkActionType[action].toLowerCase();
    try {
      await invoke("bulk_update", { filters: this.filters, action: action });
      await this.load();
      this.refreshBrowseIfActive();
      this.toast.success(`Successfully executed bulk update: ${actionName}`);
    } catch (e) {
      this.error.handleError(e);
    }
  }
}
