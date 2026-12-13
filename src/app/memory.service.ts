import { Injectable } from "@angular/core";
import { Source } from "./models/source";
import { BehaviorSubject, Subject } from "rxjs";
import { MatMenuTrigger } from "@angular/material/menu";
import { ToastrService } from "ngx-toastr";
import { ErrorService } from "./error.service";
import { NgbModalRef } from "@ng-bootstrap/ng-bootstrap";
import { invoke } from "@tauri-apps/api/core";
import { SortType } from "./models/sortType";
import { LAST_SEEN_VERSION } from "./models/localStorage";
import { SetNodeDTO } from "./models/setNodeDTO";
import { Filters } from "./models/filters";

/**
 * Service pour partager le contexte de recherche entre l'accueil et la page de détail.
 * Permet de restaurer la recherche préfiltrée quand on revient de la page de détail.
 */
@Injectable({
  providedIn: "root",
})
export class MemoryService {
  constructor(
    private toastr: ToastrService,
    private error: ErrorService,
  ) {
    invoke("is_container").then((val) => (this.IsContainer = val as boolean));
  }
  public SetNode: Subject<SetNodeDTO> = new Subject();
  public SetFocus: Subject<number> = new Subject();
  public Sort: BehaviorSubject<[number, boolean]> = new BehaviorSubject<[number, boolean]>([
    SortType.provider,
    false,
  ]);
  public Sources: Map<number, Source> = new Map();
  public currentContextMenu?: MatMenuTrigger;
  public Loading = false;
  public Refresh: Subject<boolean> = new Subject();
  public RefreshSources: Subject<boolean> = new Subject();
  public AddingAdditionalSource = false;
  public SeriesRefreshed: Map<number, boolean> = new Map();
  public HideChannels: Subject<boolean> = new Subject();
  public CustomSourceIds: Set<number> = new Set();
  public XtreamSourceIds: Set<number> = new Set();
  public ModalRef?: NgbModalRef;
  public Watched_epgs: Set<string> = new Set();
  /** Filtres de recherche courants de l'accueil (mis à jour par HomeComponent).
   *  Permet aux tuiles de sauvegarder le contexte avant d'ouvrir une page de détail. */
  public currentFilters?: Filters;
  /** Contexte de recherche sauvegardé avant d'ouvrir la page de détail d'un film.
   *  Consommé (et vidé) par HomeComponent au retour pour restaurer la recherche. */
  public MovieContext?: Filters;
  /** Nœud à ouvrir au retour sur l'accueil (bouton « Episodes » de la fiche
   *  série). Consommé (et vidé) par HomeComponent après le premier chargement. */
  public PendingNode?: SetNodeDTO;
  private downloadingChannels: Map<number, [number, Subject<boolean>]> = new Map();
  public LoadingNotification: boolean = false;
  public AppVersion?: string;
  public trayEnabled?: boolean;
  public IsContainer?: boolean;
  public AlwaysAskSave?: boolean;

  async tryIPC<T>(
    successMessage: string,
    errorMessage: string,
    action: () => Promise<T>,
    pendingMessage?: string,
  ): Promise<boolean> {
    this.Loading = true;
    let error = false;
    // Toast persistant affiché pendant toute la durée de l'action (ex: refresh d'une source).
    const pendingToast = pendingMessage
      ? this.toastr.info(pendingMessage, undefined, {
          disableTimeOut: true,
          tapToDismiss: false,
        })
      : undefined;
    try {
      await action();
      if (pendingToast) this.toastr.remove(pendingToast.toastId);
      this.toastr.success(successMessage);
    } catch (e) {
      if (pendingToast) this.toastr.remove(pendingToast.toastId);
      this.error.handleError(e, errorMessage);
      error = true;
    }
    this.Loading = false;
    return error;
  }

  async get_epg_ids() {
    let data = await invoke("get_epg_ids");
    let set = new Set(data as Array<string>);
    this.Watched_epgs = set;
  }

  addDownloadingChannel(id: number) {
    this.downloadingChannels.set(id, [0, new Subject()]);
  }

  notifyDownloadFinished(id: number) {
    this.downloadingChannels.get(id)?.[1].next(true);
  }

  removeDownloadingChannel(id: number) {
    this.downloadingChannels.delete(id);
  }

  downloadExists(id: number) {
    return this.downloadingChannels.has(id);
  }

  getDownload(id: number) {
    return this.downloadingChannels.get(id);
  }

  setLastDownloadProgress(id: number, progress: number) {
    this.downloadingChannels.get(id)![0] = progress;
  }

  updateVersion() {
    if (this.AppVersion) localStorage.setItem(LAST_SEEN_VERSION, this.AppVersion);
  }
}
