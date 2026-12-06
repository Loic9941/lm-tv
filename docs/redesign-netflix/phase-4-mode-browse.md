# Phase 4 — Mode browse : hero décoratif + rangées horizontales + navigation

**Prérequis** : phases 1, 2, 3.
**Dépend de** : cartes (phase 2, réutilisées dans les rangées) et header (phase 3).
**Séquence** : après la phase 3 (mêmes fichiers `home.component.*`).

## Objectif

À l'arrivée (onglet « Accueil », aucune recherche) : hero décoratif + rangées horizontales
défilantes. Dès qu'une recherche est saisie : bascule en grille. C'est la phase la plus
substantielle (template + TS + navigation clavier).

## Décisions actées

- Rangées : **« Continue Watching »** (= `ViewMode.History`), **« My Favorites »**
  (= `ViewMode.Favorites`), slot **« Recommended for You » NON affiché** (code réservé :
  l'ajouter plus tard = pousser une entrée dans le tableau `browseRows`).
- Hero : **décoratif**, non focusable (`aria-hidden="true"`, pas de `tabindex`, pas de
  clic) : plus grand élément vedette (logo) sur grand dégradé sombre.
- Onglet « All » (libellé « Accueil » depuis phase 3) = mode browse ; les autres onglets =
  grilles enrichies (comportements actuels).
- Chaînes d'interface en anglais.

## Contexte technique

- `home.component.ts` : `load()` appelle `invoke("search", { filters })` ; `filters.view_type`
  est un `ViewMode` ; `PAGE_SIZE = 36` ; recherche : `keyup` debounced 300ms sur `#search` ;
  `nav()` gère le focus clavier avec `±3` par ligne (3 colonnes codées en dur),
  `FocusArea` = ViewMode/Filters/Tiles, `FocusAreaPrefix` = `viewMode-`/`filter-`/`tile-` ;
  `selectFirstChannel()` cible `#first` ; `changeFocusArea()` saute Filters si
  `!filtersVisible()`.
- Cartes : `<app-channel-tile [id]="i" [channel]="..." [viewMode]="...">` (phase 2 = cartes
  16:9 responsives).
- Commandes Tauri existantes réutilisables telles quelles (pas de backend).

## Fichiers autorisés

- `src/app/home/home.component.{ts,html,css}`
- nouveaux composants `src/app/home/hero-banner/*` et `src/app/home/channel-row/*`
  (déclarés dans `src/app/app.module.ts` — seule ligne autorisée hors home)
- `src/app/models/focusArea.ts` (si un membre d'enum est ajouté ; sinon gérer en TS local)

## Tâches

### 4.1 Mode browse / grille

1. Propriété dérivée `isBrowseMode()` : `view_type == ViewMode.All && !filters?.query &&
   !nodeStack.hasNodes()`.
2. Template : `*ngIf="isBrowseMode()"` → hero + rangées ; `*ngIf="!isBrowseMode()"` →
   grille existante (`row gy-*` + `app-channel-tile` + `Load More` + infinite scroll).
3. Bascule recherche : dans le handler `keyup` existant, si la valeur devient non vide →
   la grille s'affiche avec les résultats `load()` (comportement actuel) ; si elle redevient
   vide et vue = Accueil → recharger le browse (`loadBrowse()`).
4. `Load More` / infinite scroll : uniquement en mode grille.

### 4.2 Chargement des rangées

1. `loadBrowse()` : `Promise.all` de deux `invoke("search")` avec les filtres courants mais
   `view_type: History` et `view_type: Favorites` (page 1), puis `slice(0, 24)` par rangée
   (limite côté client pour la perf).
2. Tableau `browseRows: { key: string, title: string, channels: Channel[] }[]` :
   `[ {key: "continue", title: "Continue Watching", ...}, {key: "favorites", title: "My
   Favorites", ...} ]` ; ne pas pousser de rangée vide (masquer si liste vide).
   Commentaire `// TODO: Recommended for You` pour le slot futur.
3. Rafraîchir le browse quand `memory.Refresh` émet (abonnement existant) et après un
   `switchMode` vers Accueil.

### 4.3 Composant rangée (`channel-row`)

- Inputs : `title: string`, `channels: Channel[]`, `viewMode`, et un index global de départ
  pour les IDs (voir 4.4).
- Template : titre de rangée en `var(--font-display)` 700 (~1.2rem) ; conteneur
  `overflow-x: auto`, cartes en largeur fixe (~240px, `45vw` sur mobile), `scroll-snap-type:
  x proximity` ; masque la scrollbar (`.row-scroll::-webkit-scrollbar { display: none }`).
- Flèches gauche/droite pour la souris : boutons overlay, **`tabindex="-1"` et
  `aria-hidden="true"`** pour ne pas polluer le focus clavier ; scroll de ~80% de la largeur.
- Les cartes sont des `<app-channel-tile>` (phase 2) ; conserver `id="tile-{flatIndex}"`
  avec un index plat global (`rowOffset + i`) pour réutiliser le mécanisme de focus existant ;
  conserver le marqueur `id="first"` sur la toute première carte du browse.

### 4.4 Hero (`hero-banner`)

- Input : `channel: Channel | null`.
- Grand bloc (~40-50vh) : dégradé sombre + image du channel en `object-fit: contain`
  agrandie à droite (ou centrée), titre du channel en `var(--font-display)` 800 ;
  purement décoratif : `aria-hidden="true"`, aucun élément focusable/clicable.
- Choix de la vedette côté home : premier « Continue Watching », sinon premier favori,
  sinon premier canal chargé ; `null` → hero masqué.

### 4.5 Navigation clavier / télécommande (le point délicat)

1. **Grille** : remplacer le `3` codé en dur dans `nav()` par un `gridColumns()` calculé
   depuis `window.innerWidth` et les breakpoints CSS de la grille (proposer :
   ≥1400px→6, ≥1200→5, ≥992→4, ≥768→3, ≥576→2, sinon 1 ; aligner les classes `col-*`
   du template en conséquence) ; recalculer au resize (listener existant possible via
   `currentWindowSize`).
2. **Browse** : état `browseFocus = { row: number, col: number }`.
   - Flèches gauche/droite : `col ±1` borné `[0, row.channels.length - 1]` ;
   - haut/bas : `row ±1` en conservant `col` borné à la longueur de la rangée cible ;
   - après chaque déplacement : `document.getElementById("tile-" + flatIndex).focus()`
     (mêmes IDs que 4.3) ;
   - haut depuis la première rangée → zone ViewMode (`changeFocusArea(false)` existant) ;
   - Entrée sur une carte → comportement `click()` existant (lecture) ;
   - En mode browse, la zone Filters est masquée → `changeFocusArea()` doit sauter
     Filters (logique existante `filtersVisible()` à adapter).
3. Conserver tous les autres raccourcis (Ctrl+F etc.) et `selectFirstChannel()`
   (cible `#first`, qui existe aussi en browse via 4.3).

## Garde-fous

- Aucune nouvelle commande Tauri ; réutiliser `search`.
- Ne pas modifier `channel-tile` ni le header (phases 2/3) ; si un ajustement mineur des
  cartes est nécessaire pour les rangées, le limite à des classes posées par le parent.
- IDs de focus et raccourcis intouchés ; pas de CDN ; anglais pour les libellés.

## Critères d'acceptation

- `ng build` réussit.
- Arrivée sur Accueil : hero décoratif + rangées « Continue Watching » et « My Favorites »
  (rangées vides masquées), scroll horizontal souris (molette + flèches).
- Saisie d'une recherche → hero/rangées remplacés par la grille de résultats ;
  vidage de la recherche → retour au browse.
- Clavier : haut/bas entre rangées, gauche/droite entre cartes, Entrée lit, Échap/Ctrl+F
  et autres raccourcis inchangés ; la navigation grille reste correcte aux différentes
  largeurs de fenêtre (colonnes calculées).
- Pas de régression des onglets Categories/History/Favorites/Hidden (grilles).