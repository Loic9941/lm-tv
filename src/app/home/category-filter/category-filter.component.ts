import { Component, ElementRef, EventEmitter, Input, Output, ViewChild } from "@angular/core";
import { NgbDropdown } from "@ng-bootstrap/ng-bootstrap";
import { Category } from "../../models/category";

interface LanguageOption {
  code: string;
  label: string;
  categories: number;
}

/** Libellés des préfixes courants ; les autres codes s'affichent tels quels. */
const LANGUAGE_LABELS: Record<string, string> = {
  MULTI: "Multi-language",
  FR: "French",
  EN: "English",
  IT: "Italian",
  ES: "Spanish",
  DE: "German",
  GE: "German",
  AR: "Arabic",
  TR: "Turkish",
  NL: "Dutch",
  PT: "Portuguese",
  BR: "Brazilian",
  IN: "Indian",
  CA: "Canadian",
  EU: "Europe",
  AM: "Americas",
  AS: "Asia",
  AF: "Africa",
  "24/7": "24/7",
};

/**
 * Filtres Langue + Catégorie de l'accueil (remplacent l'onglet Categories).
 * La liste des catégories vient de `get_categories` (noms nettoyés, langue
 * extraite du préfixe fournisseur, nombre de cartes). La saisie filtre la liste
 * (insensible à la casse et aux accents) ; Entrée choisit la première.
 */
@Component({
  selector: "app-category-filter",
  templateUrl: "./category-filter.component.html",
  styleUrl: "./category-filter.component.css",
})
export class CategoryFilterComponent {
  @Input() categories: Category[] = [];
  @Input() language?: string;
  @Input() groupId?: number;
  @Output() languageChange = new EventEmitter<string | undefined>();
  @Output() groupChange = new EventEmitter<number | undefined>();

  @ViewChild("categoryDropdown") categoryDropdown?: NgbDropdown;
  @ViewChild("categorySearch") categorySearch?: ElementRef<HTMLInputElement>;

  text = "";

  get languages(): LanguageOption[] {
    const counts = new Map<string, number>();
    for (const c of this.categories) {
      if (c.language) counts.set(c.language, (counts.get(c.language) ?? 0) + 1);
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1])
      .map(([code, categories]) => ({ code, label: this.languageLabel(code), categories }));
  }

  /** Catégories de la langue choisie, filtrées par le texte saisi. */
  get filtered(): Category[] {
    const needle = normalize(this.text.trim());
    return this.categories.filter(
      (c) =>
        (!this.language || c.language == this.language) &&
        (!needle || normalize(c.display_name).includes(needle) || normalize(c.name).includes(needle)),
    );
  }

  get selectedCategory(): Category | undefined {
    return this.categories.find((c) => c.id == this.groupId);
  }

  languageLabel(code?: string): string {
    if (!code) return "All";
    return LANGUAGE_LABELS[code] ?? code;
  }

  /** Ouvre le menu des catégories et place le curseur dans la saisie (Ctrl+S). */
  openCategories() {
    this.categoryDropdown?.open();
  }

  onCategoryOpen(open: boolean) {
    if (!open) return;
    this.text = "";
    setTimeout(() => this.categorySearch?.nativeElement.focus(), 0);
  }

  onSearchKey(event: KeyboardEvent) {
    if (event.key == "Enter") {
      const first = this.filtered[0];
      if (first) this.selectGroup(first.id);
      event.preventDefault();
    }
    // Les flèches restent dans la saisie (pas de navigation des tuiles).
    event.stopPropagation();
  }

  selectLanguage(code?: string) {
    if (code == this.language) return;
    this.languageChange.emit(code);
  }

  selectGroup(id?: number) {
    this.categoryDropdown?.close();
    if (id == this.groupId) return;
    this.groupChange.emit(id);
  }

  clear() {
    if (this.groupId != undefined) this.groupChange.emit(undefined);
    if (this.language) this.languageChange.emit(undefined);
  }
}

function normalize(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase();
}
