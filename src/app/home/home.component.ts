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
import { MediaType, isPosterType } from "../models/mediaType";
import { Category } from "../models/category";
import { CategoryFilterComponent } from "./category-filter/category-filter.component";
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
import { MovieMetadata } from "../models/movieMetadata";
import { HeroBannerComponent, HeroItem } from "./hero-banner/hero-banner.component";

import { BulkActionType } from '../models/bulkActionType';

/** Rangée de l'accueil « browse » (redesign phase 4). */
interface BrowseRow {
  key: string;
  title: string;
  channels: Channel[];
  /** ViewMode transmis aux cartes (menu contextuel History / Favorites). */
  viewMode: ViewMode;
}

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
  @ViewChild(CategoryFilterComponent) categoryFilter?: CategoryFilterComponent;
  /** Catégories du filtre (sources et types de média courants). */
  categories: Category[] = [];
  /** Catégorie choisie dans le filtre (≠ group_id d'un node ouvert depuis une tuile). */
  selectedCategory?: number;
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

  // —— Mode browse « style Netflix » (phase 4) : carrousel + rangées ——
  browseRows: BrowseRow[] = [];
  /** Films du carrousel (voir docs/recommendations.md). */
  heroItems: HeroItem[] = [];
  @ViewChild(HeroBannerComponent) heroBanner?: HeroBannerComponent;
  /** Suggestions, calculées une fois par visite de l'accueil (null : à charger). */
  private recommendations: Channel[] | null = null;
  /** Sources/types pour lesquels `recommendations` a été calculé. */
  private recommendationsKey = "";
  /** Taille de la rangée « Recommended for You ». */
  readonly RECOMMENDED_SIZE = 30;
  /** Films du carrousel, et candidats dont la fiche est demandée pour y arriver. */
  readonly HERO_SIZE = 6;
  readonly HERO_CANDIDATES = 10;
  /**
   * Position du focus clavier dans le browse (zone Tiles) : `row` -1 désigne
   * le carrousel, 0..n les rangées.
   */
  browseFocus = { row: 0, col: 0 };
  /** Accueil : vrai quand le focus clavier est dans la grille sous les rangées. */
  browseInGrid = false;
  /** Décalage des IDs `tile-N` des rangées, pour ne pas croiser ceux de la grille. */
  readonly ROW_TILE_OFFSET = 100000;
  /** Nombre maximal de cartes par rangée (limite client pour la perf). */
  readonly BROWSE_ROW_SIZE = 36;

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
            // L'onglet Categories n'existe plus (remplacé par le filtre Category).
            view_type:
              settings.default_view == undefined ||
              settings.default_view == ViewMode.Categories ||
              settings.default_view == ViewMode.History ||
              settings.default_view == ViewMode.Favorites
                ? ViewMode.All
                : settings.default_view,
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
              // Onglets Categories / History / Favorites supprimés : retour sur l'Accueil.
              view_type: context.view_type == ViewMode.Hidden ? ViewMode.Hidden : ViewMode.All,
              page: 1,
            };
            this.memory.currentFilters = this.filters;
            this.chkMovie = this.filters.media_types.includes(MediaType.movie);
            this.chkSerie = this.filters.media_types.includes(MediaType.serie);
            this.chkLiveStream = this.filters.media_types.includes(MediaType.livestream);
            this.restoreSearch = this.filters.query;
            this.selectedCategory = this.filters.group_id;
          }
          this.ensureSingleTypeSelected();
          this.loadCategories();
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
            // « Episodes » depuis une fiche série : ouvrir ses saisons. Le nœud
            // mémorise la recherche restaurée, Échap y revient.
            const pending = this.memory.PendingNode;
            if (pending) {
              this.memory.PendingNode = undefined;
              this.memory.SetNode.next(pending);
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
    await this.memory.tryIPC(
      "Successfully refreshed all sources (refresh on start enabled)",
      "Failed to refresh all sources (refresh on start enabled)",
      async () => {
        await invoke("refresh_all");
      },
      "Refreshing all sources... (refresh on start enabled)",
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

  /** Croix du champ de recherche : vide la recherche, recharge, garde le focus. */
  async resetSearch() {
    this.clearSearch();
    this.search.nativeElement.focus();
    await this.load();
    this.refreshBrowseIfActive();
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
        description: "Opens the category filter (type to search)",
        preventDefault: true,
        allowIn: [AllowIn.Input],
        command: async (_) => this.categoryFilter?.openCategories(),
      },
      {
        key: ["ctrl + d", "cmd + d"],
        label: "Switching modes",
        description: "Jumps to the history row of the home page",
        command: async (_) => await this.jumpToRow("history"),
      },
      {
        key: ["ctrl + r", "cmd + r"],
        label: "Switching modes",
        description: "Jumps to the favorites row of the home page",
        command: async (_) => await this.jumpToRow("favorites"),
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
    this.loadCategories();
    this.load();
    this.refreshBrowseIfActive();
  }

  filtersVisible() {
    return !this.filters?.series_id;
  }

  /** Liste du filtre Category (non bloquant). */
  async loadCategories() {
    if (!this.filters) return;
    try {
      this.categories = await invoke("get_categories", { filters: { ...this.filters, page: 1 } });
    } catch (e) {
      console.error(e);
      this.categories = [];
    }
    // Catégorie choisie devenue vide (type de média décoché) : on la retire.
    if (this.selectedCategory != undefined && !this.categories.some((c) => c.id == this.selectedCategory)) {
      await this.onGroupChange(undefined);
    }
  }

  async onLanguageChange(language?: string) {
    this.filters!.language = language;
    // Une catégorie d'une autre langue n'a plus de sens.
    const current = this.categories.find((c) => c.id == this.selectedCategory);
    if (language && current && current.language != language) {
      this.selectedCategory = undefined;
      this.filters!.group_id = undefined;
    }
    await this.applyCategoryFilters();
  }

  async onGroupChange(groupId?: number) {
    this.selectedCategory = groupId;
    this.filters!.group_id = groupId;
    await this.applyCategoryFilters();
  }

  private async applyCategoryFilters() {
    this.focus = 0;
    await this.load();
    this.refreshBrowseIfActive();
  }

  async switchMode(viewMode: ViewMode) {
    if (viewMode == this.filters?.view_type) return;
    this.filters!.series_id = undefined;
    // Le filtre Category suit l'utilisateur d'un onglet à l'autre.
    this.filters!.group_id = this.selectedCategory;
    this.filters!.view_type = viewMode;
    this.filters!.season = undefined;
    this.clearSearch();
    this.nodeStack.clear();
    await this.load();
    this.refreshBrowseIfActive();
  }

  categoryFilterFocused(): boolean {
    return !!document.activeElement?.closest("app-category-filter");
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
    if (node.type == NodeType.Category) this.filters!.group_id = this.selectedCategory;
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
    if (this.searchFocused() || this.categoryFilterFocused()) return;
    if (this.memory.currentContextMenu?.menuOpen || this.memory.ModalRef) {
      return;
    }
    // Accueil : rangées (History, Favorites) puis grille ; Bas depuis la
    // dernière rangée entre dans la grille, Haut depuis sa 1re ligne y revient.
    if (this.hasBrowseContent() && this.focusArea == FocusArea.Tiles && !this.browseInGrid) {
      this.navBrowse(key);
      return;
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
    if (tmpFocus < 0 && this.focusArea == FocusArea.Tiles && this.hasBrowseContent()) {
      this.browseInGrid = false;
      // Dernière rangée, ou le carrousel s'il n'y a pas de rangée (-1).
      this.browseFocus = { row: this.browseRows.length - 1, col: 0 };
      this.focusRowTile();
    } else if (tmpFocus < 0) {
      this.changeFocusArea(false);
    } else if (tmpFocus > goOverSize && this.focusArea == FocusArea.Filters) {
      this.changeFocusArea(true);
    } else if (tmpFocus > this.LAST_TAB_INDEX && this.focusArea == FocusArea.ViewMode) {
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

  /** Grille au format affiche (2:3) : seulement des films/séries à l'écran. */
  get posterGrid(): boolean {
    return this.channels.length > 0 && this.channels.every((c) => isPosterType(c));
  }

  /** Zone clavier ViewMode : un seul élément, le bouton Hidden (viewMode-0). */
  readonly LAST_TAB_INDEX = 0;

  /** Icône « œil barré » : entre dans la vue Hidden ou revient à l'accueil. */
  async toggleHidden() {
    await this.switchMode(
      this.filters?.view_type == ViewMode.Hidden ? ViewMode.All : ViewMode.Hidden,
    );
  }

  /**
   * Raccourcis Ctrl+D / Ctrl+R : Accueil sans recherche ni filtre, focus sur la
   * rangée History ou Favorites (remplacent les anciens onglets).
   */
  async jumpToRow(key: "continue" | "history" | "favorites") {
    if (this.filters!.view_type != ViewMode.All) await this.switchMode(ViewMode.All);
    if (this.filters!.query) {
      this.clearSearch();
      await this.load();
    }
    if (this.filters!.language || this.filters!.group_id != undefined) {
      this.filters!.language = undefined;
      await this.onGroupChange(undefined);
    }
    await this.loadBrowse();
    const row = this.browseRows.findIndex((r) => r.key == key);
    if (row == -1) return;
    this.focusArea = FocusArea.Tiles;
    this.browseInGrid = false;
    this.browseFocus = { row, col: 0 };
    this.focusRowTile();
    setTimeout(() => {
      const id = `${FocusAreaPrefix[FocusArea.Tiles]}${this.ROW_TILE_OFFSET + this.rowStartIndex(row)}`;
      document.getElementById(id)?.scrollIntoView({ block: "center", behavior: "smooth" });
    }, 50);
  }

  /** Rangées affichées au-dessus de la grille de l'Accueil. */
  hasBrowseRows(): boolean {
    return this.isBrowseMode() && this.browseRows.length > 0;
  }

  /** Focus sur la carte `browseFocus` des rangées. */
  private focusRowTile() {
    if (this.browseFocus.row === -1) {
      setTimeout(() => {
        this.heroBanner?.focus();
        window.scrollTo({ top: 0, behavior: "smooth" });
      }, 0);
      return;
    }
    const flatIndex =
      this.ROW_TILE_OFFSET + this.rowStartIndex(this.browseFocus.row) + this.browseFocus.col;
    setTimeout(() => {
      document.getElementById(`${FocusAreaPrefix[FocusArea.Tiles]}${flatIndex}`)?.focus();
    }, 0);
  }

  /** Onglet Accueil, sans recherche, filtre ni node ouvert → hero + rangées + grille. */
  isBrowseMode(): boolean {
    return (
      this.filters?.view_type == ViewMode.All &&
      !this.filters?.query &&
      !this.filters?.language &&
      this.filters?.group_id == undefined &&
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
      const [continuing, favorites, history] = (await Promise.all([
        invoke("get_continue_watching", { filters: rowFilters(ViewMode.All) }),
        invoke("search", { filters: rowFilters(ViewMode.Favorites) }),
        invoke("search", { filters: rowFilters(ViewMode.History) }),
      ])) as Channel[][];
      const recommended = await this.loadRecommendations();
      // Ordre : en cours, suggestions, favoris, puis historique (films
      // terminés, live, épisodes).
      const rows: BrowseRow[] = [];
      if (continuing.length > 0)
        rows.push({
          key: "continue",
          title: "Continue Watching",
          channels: continuing.slice(0, this.BROWSE_ROW_SIZE),
          viewMode: ViewMode.All,
        });
      if (recommended.length > 0)
        rows.push({
          key: "recommended",
          title: "Recommended for You",
          channels: recommended,
          viewMode: ViewMode.All,
        });
      if (favorites.length > 0)
        rows.push({
          key: "favorites",
          title: "Favorites",
          channels: favorites.slice(0, this.BROWSE_ROW_SIZE),
          viewMode: ViewMode.Favorites,
        });
      if (history.length > 0)
        rows.push({
          key: "history",
          title: "History",
          channels: history.slice(0, this.BROWSE_ROW_SIZE),
          viewMode: ViewMode.History,
        });
      this.browseRows = rows;
      this.browseFocus = { row: 0, col: 0 };
    } catch (e) {
      this.error.handleError(e);
    }
  }

  /**
   * Suggestions de films (backend `get_recommendations`), calculées une fois
   * par visite de l'accueil : les recharger à chaque rafraîchissement des
   * rangées (favori, masquage…) remélangerait la rangée et le carrousel.
   * Recalculées si les sources ou les types de média affichés changent.
   */
  private async loadRecommendations(): Promise<Channel[]> {
    const filters = this.filters!;
    if (!filters.media_types.includes(MediaType.movie)) {
      this.heroItems = [];
      return [];
    }
    const key = `${filters.source_ids.join(",")}|${filters.media_types.join(",")}`;
    if (this.recommendations && this.recommendationsKey == key) return this.recommendations;
    this.recommendationsKey = key;
    try {
      this.recommendations = (await invoke("get_recommendations", {
        sourceIds: filters.source_ids,
        limit: this.RECOMMENDED_SIZE,
        language: navigator.language?.toLowerCase() ?? "en",
      })) as Channel[];
    } catch (e) {
      this.recommendations = [];
      this.error.handleError(e);
    }
    this.loadHero(this.recommendations);
    return this.recommendations;
  }

  /**
   * Carrousel : fiches des premiers films suggérés, demandées en parallèle
   * (cache SQLite, sinon Xtream/TMDB). Les films avec backdrop passent en
   * premier ; un film arrive dans le carrousel dès que sa fiche est connue.
   */
  private async loadHero(candidates: Channel[]) {
    const key = this.recommendationsKey;
    const language = navigator.language?.toLowerCase() ?? "en";
    const withBackdrop: HeroItem[] = [];
    const withoutBackdrop: HeroItem[] = [];
    const publish = () => {
      if (key != this.recommendationsKey) return;
      this.heroItems = [...withBackdrop, ...withoutBackdrop].slice(0, this.HERO_SIZE);
    };
    this.heroItems = [];
    await Promise.allSettled(
      candidates.slice(0, this.HERO_CANDIDATES).map(async (channel) => {
        const metadata = (await invoke("get_movie_metadata", {
          channelId: channel.id,
          language,
        })) as MovieMetadata;
        if (metadata.source == "none" && !channel.image) return;
        const item = { channel, metadata };
        if (metadata.backdrop_url) {
          if (withBackdrop.length < this.HERO_SIZE) withBackdrop.push(item);
        } else withoutBackdrop.push(item);
        // Sans backdrop, on attend la fin pour ne pas les montrer en premier.
        if (metadata.backdrop_url) publish();
      }),
    );
    publish();
  }

  /** Accueil : carrousel ou rangées à parcourir au clavier avant la grille. */
  hasBrowseContent(): boolean {
    return this.isBrowseMode() && (this.browseRows.length > 0 || this.heroItems.length > 0);
  }

  /** Navigation clavier/télécommande dans le carrousel et les rangées du browse. */
  navBrowse(key: string) {
    const hasHero = this.heroItems.length > 0;
    if (this.browseRows.length === 0 && !hasHero) return;
    if (this.browseFocus.row === -1) {
      this.navHero(key);
      return;
    }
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
    // Haut depuis la première rangée : carrousel, sinon zone au-dessus
    if (rowDelta === -1 && this.browseFocus.row === 0) {
      if (hasHero) {
        this.browseFocus = { row: -1, col: 0 };
        this.focusRowTile();
      } else this.changeFocusArea(false);
      return;
    }
    // Bas depuis la dernière rangée : entrée dans la grille du catalogue
    if (rowDelta === 1 && this.browseFocus.row === this.browseRows.length - 1) {
      if (this.channels.length == 0) return;
      this.browseInGrid = true;
      this.focus = 0;
      setTimeout(() => document.getElementById(`${FocusAreaPrefix[FocusArea.Tiles]}0`)?.focus(), 0);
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
    this.focusRowTile();
  }

  /** Carrousel : Gauche/Droite changent de film, Haut sort, Bas descend. */
  private navHero(key: string) {
    switch (key) {
      case "ShiftTab":
      case "ArrowLeft":
        this.heroBanner?.prev();
        return;
      case "Tab":
      case "ArrowRight":
        this.heroBanner?.next();
        return;
      case "ArrowUp":
        this.changeFocusArea(false);
        return;
      case "ArrowDown":
        if (this.browseRows.length > 0) {
          this.browseFocus = { row: 0, col: 0 };
          this.focusRowTile();
        } else if (this.channels.length > 0) {
          this.browseInGrid = true;
          this.focus = 0;
          setTimeout(() => document.getElementById(`${FocusAreaPrefix[FocusArea.Tiles]}0`)?.focus(), 0);
        }
        return;
    }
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
      // Colonnes réellement rendues (la largeur minimale dépend du format et de la fenêtre).
      const columns = getComputedStyle(grid).gridTemplateColumns.split(" ").filter(Boolean).length;
      if (columns > 0) return columns;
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
      (!this.filtersVisible() || !this.filterBarVisible())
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
        : this.LAST_TAB_INDEX;
    // Entrée dans la zone tuiles par le haut : repartir du début des rangées
    if (down && this.focusArea == FocusArea.Tiles) {
      // Entrée par le haut : le carrousel d'abord, puis les rangées.
      this.browseFocus = { row: this.heroItems.length > 0 ? -1 : 0, col: 0 };
      this.browseInGrid = false;
      if (this.hasBrowseContent()) {
        this.focusRowTile();
        return;
      }
    }
    let id = FocusAreaPrefix[this.focusArea] + this.focus;
    document.getElementById(id)?.focus();
  }

  //Temporary solution because the ng-keyboard-shortcuts library doesn't seem to support ESC
  @HostListener("document:keydown", ["$event"])
  onKeyDown(event: KeyboardEvent) {
    // Menus Language / Category : Échap, Tab et la saisie leur appartiennent.
    if (this.categoryFilterFocused()) return;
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
    this.browseFocus = { row: 0, col: 0 };
    this.browseInGrid = false;
    if (this.hasBrowseRows()) {
      this.focusRowTile();
      return;
    }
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
