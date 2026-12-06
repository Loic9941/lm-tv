import { Component, Input } from "@angular/core";
import { Channel } from "../../models/channel";

/**
 * Bandeau « en vedette » décoratif de l'accueil (redesign phase 4).
 * Purement visuel : aria-hidden, aucun élément focusable ou clicable,
 * il ne prend donc pas part à la navigation clavier / télécommande.
 */
@Component({
  selector: "app-hero-banner",
  templateUrl: "./hero-banner.component.html",
  styleUrl: "./hero-banner.component.css",
})
export class HeroBannerComponent {
  @Input() channel: Channel | null = null;
  showImage = true;

  onImageError() {
    this.showImage = false;
  }
}