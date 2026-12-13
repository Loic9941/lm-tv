import {
  AfterViewInit,
  Component,
  ElementRef,
  Input,
  OnDestroy,
  Renderer2,
  ViewChild,
} from "@angular/core";
import { MatMenuTrigger } from "@angular/material/menu";
import { Channel } from "../models/channel";
import { MemoryService } from "../memory.service";
import { MediaType } from "../models/mediaType";
import { invoke } from "@tauri-apps/api/core";
import { ToastrService } from "ngx-toastr";
import { ErrorService } from "../error.service";
import { NgbModal } from "@ng-bootstrap/ng-bootstrap";
import { EditChannelModalComponent } from "../edit-channel-modal/edit-channel-modal.component";
import { EditGroupModalComponent } from "../edit-group-modal/edit-group-modal.component";
import { DeleteGroupModalComponent } from "../delete-group-modal/delete-group-modal.component";
import { EpgModalComponent } from "../epg-modal/epg-modal.component";
import { EPG } from "../models/epg";
import { RestreamModalComponent } from "../restream-modal/restream-modal.component";
import { DownloadService } from "../download.service";
import { Download } from "../models/download";
import { Subscription, take } from "rxjs";
import { save } from "@tauri-apps/plugin-dialog";
import { CHANNEL_EXTENSION, GROUP_EXTENSION, RECORD_EXTENSION } from "../models/extensions";
import { getDateFormatted, getExtension, sanitizeFileName } from "../utils";
import { NodeType } from "../models/nodeType";

import { ViewMode } from "../models/viewMode";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Router } from "@angular/router";

@Component({
  selector: "app-channel-tile",
  templateUrl: "./channel-tile.component.html",
  styleUrl: "./channel-tile.component.css",
})
export class ChannelTileComponent implements OnDestroy, AfterViewInit {
  constructor(
    public memory: MemoryService,
    private toastr: ToastrService,
    private error: ErrorService,
    private modal: NgbModal,
    private el: ElementRef,
    private renderer: Renderer2,
    private download: DownloadService,
    private router: Router,
  ) { }
  @Input() channel?: Channel;
  @Input() id!: number;
  @Input() viewMode: number = 0;
  /** Format affiche 2:3 (films/séries), décidé par le conteneur pour que toute
   *  une grille ou une rangée garde le même format. */
  @Input() poster = false;
  // Référence nommée : la tuile a aussi un déclencheur pour le menu des versions.
  @ViewChild("contextTrigger", { static: true, read: MatMenuTrigger }) matMenuTrigger!: MatMenuTrigger;
  /** Versions du film (chargées à l'ouverture du sélecteur). */
  variants: Channel[] = [];
  menuTopLeftPosition = { x: 0, y: 0 };
  showImage: boolean = true;
  starting: boolean = false;
  alreadyExistsInFav = false;
  alreadyHidden = false;
  downloading = false;
  mediaTypeEnum = MediaType;
  viewModeEnum = ViewMode;
  subscriptions: Subscription[] = [];
  fade = false;

  ngAfterViewInit(): void {
    this.getExistingDownload();
  }

  setDownloadGradient(progress: number) {
    let element = this.el.nativeElement.querySelector(`#tile-${this.id}`);
    let background = `linear-gradient(to right, green ${progress}%, #343a40 ${progress}%)`;
    this.renderer.setStyle(element, "background", background);
  }

  clearDownloadGradient() {
    let element = this.el.nativeElement.querySelector(`#tile-${this.id}`);
    let background = "#343a40";
    this.renderer.setStyle(element, "background", background);
  }

  async play(record = false) {
    if (this.starting === true) {
      try {
        await invoke("cancel_play", { sourceId: this.channel?.source_id, channelId: this.channel?.id });
      } catch (e) {
        this.error.handleError(e);
      }
      return;
    }
    let file = undefined;
    if (record && (this.memory.IsContainer || this.memory.AlwaysAskSave)) {
      file = await save({
        canCreateDirectories: true,
        title: "Select where to save recording",
        defaultPath: `${sanitizeFileName(this.channel?.name!)}_${getDateFormatted()}${RECORD_EXTENSION}`,
      });
      if (!file) return;
    }
    this.starting = true;
    this.memory.SetFocus.next(this.id);
    try {
      await invoke("play", { channel: this.channel, record: record, recordPath: file });
    } catch (e) {
      this.error.handleError(e);
    }
    // Épisodes : datés par le backend au fil de la playlist (la série doit
    // savoir quel épisode a été vu en dernier, pas celui lancé).
    if (this.channel?.series_id == null) {
      invoke("add_last_watched", { id: this.channel?.id }).catch((e) => {
        console.error(e);
        this.error.handleError(e);
      });
    }
    this.starting = false;
  }

  /** Ouvre la page de détail d'un film (`/movie/:id`) ou d'une série (`/series/:id`).
   *  Le contexte de recherche est sauvegardé pour pouvoir y revenir. */
  openDetails() {
    // Sauvegarder une copie des filtres courants pour le retour
    if (this.memory.currentFilters) {
      this.memory.MovieContext = { ...this.memory.currentFilters };
    }
    const route = this.channel!.media_type == MediaType.serie ? "/series" : "/movie";
    this.router.navigate([route, this.channel!.id]);
  }

  async click(record = false) {
    // Série : fiche avec ses saisons et épisodes (`/series/:id`).
    if (this.channel?.media_type == MediaType.serie && !record) {
      this.openDetails();
      return;
    }
    // Catégorie : on entre dedans (nœud de l'accueil).
    if (this.channel?.media_type == MediaType.group) {
      this.memory.SetNode.next({
        id: this.channel.id!,
        name: this.displayName,
        type: NodeType.Category,
      });
      return;
    }
    // Vrai film (pas un épisode Xtream, qui porte series_id/episode_num) :
    // ouverture de la page de détail au lieu de lancer la lecture directement.
    if (!record && this.isMovie() && !this.channel?.series_id && !this.channel?.episode_num) {
      this.openDetails();
      return;
    }
    await this.play(record);
  }

  onRightClick(event: MouseEvent) {
    this.alreadyExistsInFav = this.channel!.favorite!;
    this.alreadyHidden = this.channel!.hidden!;
    this.downloading = this.isDownloading();
    event.preventDefault();
    this.menuTopLeftPosition.x = event.clientX;
    this.menuTopLeftPosition.y = event.clientY;
    if (this.memory.currentContextMenu?.menuOpen) this.memory.currentContextMenu.closeMenu();
    this.memory.currentContextMenu = this.matMenuTrigger;
    this.matMenuTrigger.openMenu();
  }

  /** Film proposé en plusieurs versions (langues/qualités). */
  /** Titre affiché : nom nettoyé pour les films, nom brut sinon (infobulle = nom brut). */
  get displayName(): string {
    return this.channel?.display_name || this.channel?.name || "";
  }

  /** Titre sous l'affiche, sans l'année (affichée en sous-titre). */
  get captionTitle(): string {
    return this.splitYear()[0];
  }

  /** Sous-titre sous l'affiche : année, sinon type pour les séries. */
  get captionSubtitle(): string | undefined {
    // Continue Watching : épisode où reprendre la série.
    if (this.channel?.progress_label) return this.channel.progress_label;
    const year = this.splitYear()[1];
    if (year) return year;
    return this.channel?.media_type == MediaType.serie ? "Series" : undefined;
  }

  private splitYear(): [string, string | undefined] {
    const match = /^(.*\S)\s+\((\d{4})\)$/.exec(this.displayName);
    return match ? [match[1], match[2]] : [this.displayName, undefined];
  }

  hasVariants(): boolean {
    // Films et séries (une série Xtream par langue) ; le clic ouvre la version choisie.
    const groupable = this.isMovie() || this.channel?.media_type == MediaType.serie;
    return groupable && (this.channel?.variant_count ?? 0) > 1;
  }

  /** Ouvre le sélecteur sans déclencher le clic de la tuile (fiche/lecture). */
  async openVariants(event: Event) {
    event.stopPropagation();
    if (!this.channel?.id) return;
    try {
      this.variants = await invoke("get_movie_variants", { channelId: this.channel.id });
    } catch (e) {
      this.error.handleError(e, "Failed to load the versions of this movie");
    }
  }

  /**
   * La carte représente désormais la version choisie : son clic ouvre la fiche
   * (et la lecture) de cette version. Le choix n'est pas mémorisé (hors périmètre).
   */
  selectVariant(variant: Channel) {
    this.channel = {
      ...variant,
      variant_count: this.channel?.variant_count,
    };
    this.showImage = true;
  }

  onError(event: Event) {
    this.showImage = false;
  }

  async favorite() {
    let call = "favorite_channel";
    const wasFavorite = this.channel!.favorite;
    let msg = `Added "${this.displayName}" to favorites`;
    if (wasFavorite) {
      call = "unfavorite_channel";
      msg = `Removed "${this.displayName}" from favorites`;
    }
    try {
      await invoke(call, { channelId: this.channel!.id });
      this.channel!.favorite = !wasFavorite;
      if (wasFavorite) {
        if (this.viewMode == ViewMode.Favorites)
          this.fade = true;
        this.toastr.success(`${msg} (updates on reload)`);
      } else {
        if (this.viewMode == ViewMode.Favorites)
          this.fade = false;
        this.toastr.success(msg);
      }
    } catch (e) {
      this.error.handleError(e, `Failed to add/remove "${this.displayName}" to/from favorites`);
    }
  }

  /** Films (hors épisodes) et séries : seuls titres proposés pour « Watch Later ». */
  canWatchLater(): boolean {
    if (this.channel?.media_type == MediaType.serie) return true;
    return this.isMovie() && !this.channel?.series_id && !this.channel?.episode_num;
  }

  async toggleWatchLater() {
    const wasListed = !!this.channel!.watch_later;
    const call = wasListed ? "remove_from_watch_later" : "add_to_watch_later";
    try {
      await invoke(call, { channelId: this.channel!.id });
      this.channel!.watch_later = !wasListed;
      this.toastr.success(
        wasListed
          ? `Removed "${this.displayName}" from Watch Later`
          : `Added "${this.displayName}" to Watch Later`,
      );
      // Rangées de l'accueil : la carte apparaît / disparaît de « Watch Later ».
      this.memory.Refresh.next(false);
    } catch (e) {
      this.error.handleError(e, `Failed to update Watch Later for "${this.displayName}"`);
    }
  }

  async removeFromHistory() {
    try {
      await invoke("remove_from_history", { id: this.channel!.id });
      this.memory.Refresh.next(false);
      this.toastr.success(`Removed "${this.displayName}" from history`);
    } catch (e) {
      this.error.handleError(e, `Failed to remove "${this.displayName}" from history`);
    }
  }

  async hide() {
    const isGroup = this.channel?.media_type === MediaType.group;
    const hide = !this.channel!.hidden;

    const command = isGroup ? "hide_group" : "hide_channel";
    const args = { id: this.channel!.id, hidden: hide };

    const action = hide ? "Hidden" : "Unhidden";
    const type = isGroup ? "group " : "";
    const msg = `${action} ${type}"${this.displayName}"`;

    try {
      await invoke(command, args);
      this.channel!.hidden = hide;
      this.fade = this.viewMode == ViewMode.Hidden ? !hide : hide;
      this.toastr.success(`${msg} (updates on reload)`);
    } catch (e) {
      this.error.handleError(e, `Failed to hide/unhide "${this.displayName}"`);
    }
  }

  async record() {
    await this.play(true);
  }

  isMovie() {
    return this.channel?.media_type == MediaType.movie;
  }

  isLivestream() {
    return this.channel?.media_type == MediaType.livestream;
  }

  isCustom(): boolean {
    return this.memory.CustomSourceIds!.has(this.channel?.source_id!);
  }

  showEPG(): boolean {
    return (
      this.channel?.media_type == MediaType.livestream &&
      !this.isCustom() &&
      this.memory.XtreamSourceIds.has(this.channel.source_id!)
    );
  }

  async showEPGModal() {
    try {
      let data: EPG[] = await invoke("get_epg", { channel: this.channel });
      if (data.length == 0) {
        this.toastr.info("No EPG data for this channel");
        return;
      }
      this.memory.ModalRef = this.modal.open(EpgModalComponent, {
        backdrop: "static",
        size: "xl",
        keyboard: false,
      });
      this.memory.ModalRef.result.then((_) => (this.memory.ModalRef = undefined));
      this.memory.ModalRef.componentInstance.epg = data;
      this.memory.ModalRef.componentInstance.name = this.channel?.name;
      this.memory.ModalRef.componentInstance.channelId = this.channel?.id;
      this.memory.ModalRef.componentInstance.sourceId = this.channel?.source_id;
    } catch (e) {
      this.error.handleError(
        e,
        "Missing stream id. Please refresh your sources (Settings -> Refresh All) to enable the EPG feature",
      );
    }
  }

  edit() {
    if (this.channel?.media_type == MediaType.group) this.edit_group();
    else {
      this.edit_channel();
    }
  }

  edit_group() {
    this.memory.ModalRef = this.modal.open(EditGroupModalComponent, {
      backdrop: "static",
      size: "xl",
      keyboard: false,
    });
    this.memory.ModalRef.result.then((_) => (this.memory.ModalRef = undefined));
    this.memory.ModalRef.componentInstance.name = "EditCustomGroupModal";
    this.memory.ModalRef.componentInstance.editing = true;
    this.memory.ModalRef.componentInstance.group = {
      id: this.channel!.id,
      name: this.channel!.name,
      image: this.channel!.image,
      source_id: this.channel!.source_id,
    };
    this.memory.ModalRef.componentInstance.originalName = this.channel!.name;
  }

  edit_channel() {
    this.memory.ModalRef = this.modal.open(EditChannelModalComponent, {
      backdrop: "static",
      size: "xl",
      keyboard: false,
    });
    this.memory.ModalRef.result.then((_) => (this.memory.ModalRef = undefined));
    this.memory.ModalRef.componentInstance.name = "EditCustomChannelModal";
    this.memory.ModalRef.componentInstance.editing = true;
    this.memory.ModalRef.componentInstance.channel.data = { ...this.channel };
  }

  async share() {
    let entityName = this.channel?.media_type == MediaType.group ? "group" : "channel";
    let file = await save({
      canCreateDirectories: true,
      title: `Select where to export ${entityName}`,
      defaultPath:
        sanitizeFileName(this.channel?.name!) +
        (this.channel?.media_type == MediaType.group ? GROUP_EXTENSION : CHANNEL_EXTENSION),
    });
    if (!file) {
      return;
    }
    if (this.channel?.media_type == MediaType.group) {
      this.memory.tryIPC(
        `Successfully exported category to ${file}`,
        "Failed to export channel",
        () => invoke("share_custom_group", { group: this.channel, path: file }),
      );
    } else {
      this.memory.tryIPC(
        `Successfully exported channel to ${file}`,
        "Failed to export channel",
        () => invoke("share_custom_channel", { channel: this.channel, path: file }),
      );
    }
  }

  async delete() {
    if (this.channel?.media_type == MediaType.group) this.deleteGroup();
    else await this.deleteChannel();
  }

  async deleteGroup() {
    try {
      if (await invoke("group_not_empty", { id: this.channel?.id })) {
        this.openDeleteGroupModal();
      } else await this.deleteGroupNoReplace();
    } catch (e) {
      this.error.handleError(e);
    }
  }

  async deleteGroupNoReplace() {
    try {
      await invoke("delete_custom_group", {
        id: this.channel?.id,
        doChannelsUpdate: false,
      });
      this.memory.Refresh.next(true);
      this.error.success("Successfully deleted category");
    } catch (e) {
      this.error.handleError(e);
    }
  }

  openDeleteGroupModal() {
    this.memory.ModalRef = this.modal.open(DeleteGroupModalComponent, {
      backdrop: "static",
      size: "xl",
      keyboard: false,
    });
    this.memory.ModalRef.result.then((_) => (this.memory.ModalRef = undefined));
    this.memory.ModalRef.componentInstance.name = "DeleteGroupModal";
    this.memory.ModalRef.componentInstance.group = { ...this.channel };
  }

  openRestreamModal() {
    this.memory.ModalRef = this.modal.open(RestreamModalComponent, {
      backdrop: "static",
      size: "xl",
      keyboard: false,
    });
    this.memory.ModalRef.componentInstance.channel = this.channel;
    this.memory.ModalRef.componentInstance.name = "RestreamModalComponent";
    this.memory.ModalRef.result.then((_) => (this.memory.ModalRef = undefined));
  }

  async deleteChannel() {
    await this.memory.tryIPC("Successfully deleted channel", "Failed to delete channel", () =>
      invoke("delete_custom_channel", { id: this.channel?.id }),
    );
    this.memory.Refresh.next(true);
  }

  isDownloading() {
    return this.download.Downloads.has(this.channel!.id!.toString());
  }

  async downloadVod() {
    let file = undefined;
    if (this.memory.IsContainer || this.memory.AlwaysAskSave) {
      file = await save({
        canCreateDirectories: true,
        title: "Select where to download movie",
        defaultPath: `${sanitizeFileName(this.channel?.name!)}.${getExtension(this.channel?.url!)}`,
      });
      if (!file) {
        return;
      }
    }
    let download = await this.download.addDownload(
      this.channel!.id!.toString(),
      this.channel!,
    );
    this.downloadSubscribe(download);
    await this.download.download(download.id, file);
  }

  async cancelDownload() {
    await this.download.abortDownload(this.channel!.id!.toString());
  }

  getExistingDownload() {
    let download = this.download.Downloads.get(this.channel!.id!.toString());
    if (download) {
      this.setDownloadGradient(download.progress);
      this.downloadSubscribe(download);
    }
  }

  downloadSubscribe(download: Download) {
    let progressUpdate = download.progressUpdate.subscribe((progress) => {
      this.setDownloadGradient(progress);
      if (progress == 100) progressUpdate.unsubscribe();
    });
    this.subscriptions.push(progressUpdate);
    this.subscriptions.push(
      download.complete.pipe(take(1)).subscribe((_) => {
        progressUpdate.unsubscribe();
        this.clearDownloadGradient();
      }),
    );
  }

  async copyURL() {
    try {
      await writeText(this.channel?.url ?? "");
      this.error.success("Copied channel URL");
    }
    catch (e) {
      this.error.handleError(e);
    }
  }

  ngOnDestroy() {
    this.subscriptions.forEach((x) => x.unsubscribe());
  }
}
