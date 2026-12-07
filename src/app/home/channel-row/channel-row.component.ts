import { Component, ElementRef, Input, ViewChild } from "@angular/core";
import { Channel } from "../../models/channel";
import { isPosterType } from "../../models/mediaType";

/**
 * Rangée horizontale défilante de l'accueil « style Netflix » (redesign phase 4).
 *
 * Les cartes réutilisent <app-channel-tile> avec un index plat global
 * (`startIndex + i`) pour conserver les IDs de focus existants (`tile-N`) ;
 * la toute première carte du browse porte aussi `id="first"`.
 */
@Component({
  selector: "app-channel-row",
  templateUrl: "./channel-row.component.html",
  styleUrl: "./channel-row.component.css",
})
export class ChannelRowComponent {
  @Input() title!: string;
  @Input() channels: Channel[] = [];
  /** ViewMode transmis aux cartes (menu contextuel adapté : History / Favorites). */
  @Input() viewMode: number = 0;
  /** Index plat de la première carte de la rangée (offset global dans le browse). */
  @Input() startIndex: number = 0;

  /** Rangée au format affiche si elle ne contient que des films/séries. */
  get poster(): boolean {
    return this.channels.length > 0 && this.channels.every((c) => isPosterType(c));
  }

  @ViewChild("scrollContainer") scrollContainer?: ElementRef<HTMLDivElement>;

  /** Défile la rangée à la souris (flèches gauche/droite), ~80% de la largeur. */
  scroll(direction: number) {
    const el = this.scrollContainer?.nativeElement;
    if (!el) return;
    el.scrollBy({ left: direction * el.clientWidth * 0.8, behavior: "smooth" });
  }
}