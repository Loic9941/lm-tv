import { Component, HostListener, OnDestroy, OnInit } from "@angular/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { ToastrService } from "ngx-toastr";
import { DownloadService } from "./download.service";
import { DECODER_ERROR_EVENT, DecoderError } from "./models/decoderError";

@Component({
  selector: "app-root",
  templateUrl: "./app.component.html",
  styleUrl: "./app.component.css",
})
export class AppComponent implements OnInit, OnDestroy {
  title = "open-tv";
  private unlisten?: UnlistenFn;

  constructor(
    private download: DownloadService,
    private toastr: ToastrService,
  ) {}

  /**
   * Un décodeur mpv manquant est signalé quelle que soit la page d'où la lecture
   * a été lancée (tuile, fiche film, restream) : écoute au niveau racine.
   */
  async ngOnInit(): Promise<void> {
    this.unlisten = await listen<DecoderError>(DECODER_ERROR_EVENT, (event) => {
      const error = event.payload;
      const options = { timeOut: 15000, extendedTimeOut: 5000 };
      if (error.kind == "video") {
        this.toastr.error(error.message, "Playback stopped", options);
      } else {
        this.toastr.warning(error.message, "Missing decoder", options);
      }
    });
  }

  ngOnDestroy(): void {
    this.unlisten?.();
  }

  @HostListener("document:contextmenu", ["$event"])
  onRightClick(event: MouseEvent) {
    const target = event.target as HTMLElement;
    if (this.isInsideMenuTrigger(target)) {
      return;
    }
    event.preventDefault();
  }

  private isInsideMenuTrigger(element: HTMLElement): boolean {
    return !!element.closest("[mat-menu-trigger-for], [matMenuTriggerFor]");
  }

  showDownloadManager() {
    return this.download.Downloads.size > 0;
  }
}
