# Phase 3 — Header type Netflix (topbar, onglets, recherche extensible, chips)

**Prérequis** : phase 1 (tokens/typographie).
**Parallélisable avec** : phase 2.
**Note de coordination** : cette phase touche `home.component.html/css` ; la phase 4
touchera les mêmes fichiers APRÈS elle (séquence 3 → 4 obligatoire).

## Objectif

Remplacer le bloc actuel (recherche centrale + boutons `btn-primary` + filtre rectangulaire)
par une barre supérieure sticky de type Netflix : marque à gauche, navigation textuelle,
actions à droite, filtres en chips.

## Contexte (bloc actuel dans `home.component.html`)

- `svg.settings` (click `openSettings()`) en absolu haut-droite ;
- `.search-box` : `input#search` (placeholder "Type to search..."), icônes
  `toggleKeywords()`, `reload()`, `bulk-action-icon` (+ `mat-menu #bulkMenu`),
  `<app-sort-button>` ;
- `div.btn-group` avec 5 boutons `#viewMode-0..4` (`switchMode(viewModeEnum.*)`,
  classes `btn btn-primary` + `active`) : All, Categories, History, Favorites, Hidden ;
- `.filterBox` : 3 switches `#filter-0..2` (Livestreams / Movies / Series) ;
- flèche `goBack()` + titre `nodeStack` ;
- `home.component.ts` : `nav()` parcourt les zones via `FocusAreaPrefix`
  (`viewMode-`, `filter-`, `tile-`) ; raccourcis Ctrl+F etc. ; `focusSearch()` met le focus
  sur `#search`.

## Fichiers autorisés

- `src/app/home/home.component.html`
- `src/app/home/home.component.css`
- `src/app/home/sort-button/sort-button.component.{html,css}` (ajustements CSS/icône uniquement)
- `src/app/home/home.component.ts` : uniquement l'ajout d'un listener/toggle de classe pour
  le fond sticky au scroll (le `@HostListener("window:scroll")` existe déjà : `scroll()`).

## Tâches

1. **Topbar sticky** : conteneur `position: sticky; top: 0; z-index: 100` ;
   fond transparent par défaut, `var(--bg)` + légère ombre quand on scroll (classe
   `.scrolled` posée depuis `scroll()` existante) ; hauteur ~64px ; padding horizontal
   3-4%.
2. **Marque** : « Fred TV » à gauche, police `var(--font-display)`, weight 800, taille
   ~1.4rem, couleur `var(--accent)`.
3. **Onglets de vue** (remplacent le `btn-group`) : liens textuels horizontaux,
   `font-weight: 600`, `color: var(--text-muted)`, actif = `var(--text)` + soulignement
   2px `var(--accent)` ; **conserver** `id="viewMode-0..4"`, `(click)="switchMode(...)"`,
   l'état actif, et renommer le libellé « All » en **« Accueil »** (décision actée).
4. **Recherche extensible** : à droite de la topbar ; input `#search` stylé pill sombre
   (`var(--surface)`, radius `var(--radius-pill)`) étroit par défaut (~40px, icône loupe)
   et qui s'étend (~260px) sur `:focus-within` ou contenu non vide — transition CSS,
   **jamais `display: none`** (le focus programme `Ctrl+F` / `focusSearch()` doit continuer
   à fonctionner). Conserver les icônes `toggleKeywords()`, `reload()`, `bulk-action-icon`
   et `mat-menu #bulkMenu`, `app-sort-button` : les regrouper en icônes ghost à côté ou
   dans l'input, en conservant leurs `(click)` et leurs classes actives (`disabled`).
5. **Engrenage settings** : déplacer l'icône existante dans la topbar (à droite),
   conserver `(click)="openSettings()"` et l'animation hover.
6. **Chips filtres** : remplacer `.filterBox` rectangulaire par des pills
   (`border-radius: var(--radius-pill)`, fond `var(--surface)`, hover `#2f2f2f`) ;
   **conserver** `id="filter-0..2"`, `[(ngModel)]`, `(ngModelChange)="updateMediaTypes(...)"`
   et le `*ngIf="filtersVisible()"`.
7. **Flèche retour + titre nodeStack** : restyle (flèche `var(--text-muted)`, hover blanc,
   titre en `var(--font-display)` 700) sans changer bindings.

## Garde-fous

- Ne pas renommer les IDs `viewMode-N`, `filter-N`, `search` ; ne pas changer la signature
  des méthodes appelées.
- Ordre de tabulation/focus conservé : onglets puis chips puis tuiles (zones `FocusArea`).
- La recherche doit rester fonctionnelle au clavier (saisie, debounce existant, Escape).
- Pas de modification des composants hors périmètre (channel-tile interdit dans cette phase).

## Critères d'acceptation

- `ng build` réussit.
- Topbar sticky qui devient opaque au scroll ; marque, onglets, recherche extensible,
  engrenage visibles et alignés.
- Changement d'onglet au clic ET au clavier (zone ViewMode, raccourcis Ctrl+A/S/D/R) :
  actif visible, vue changée.
- Ctrl+F focus la recherche et l'étend ; la saisie filtre toujours.
- Chips fonctionnelles (toggle media types) ; menu bulk, tri, reload, keywords inchangés.