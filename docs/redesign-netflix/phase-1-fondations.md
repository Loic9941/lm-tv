# Phase 1 — Fondations visuelles (design tokens, typographie, overrides globaux)

**Prérequis** : aucun. **Parallélisable avec** : rien (les autres phases dépendent de celle-ci).
**Branche** : créer `feature/netflix-ui` si l'on est sur `main`.

## Objectif

Mettre en place l'identité visuelle globale (palette, typographie, composants de base)
sans toucher aux templates des vues. Les phases suivantes consumeront ces tokens.

## Contexte

`src/styles.css` importe actuellement : `bootstrap.min.css`, `ngx-toastr/toastr`,
`@angular/material/prebuilt-themes/pink-bluegrey.css`, `roboto.css` ; définit
`body { background-color: #202124; color: white }`, `.modal-content { border-radius: 22px;
background-color: #292b2c }`. Les polices Roboto sont auto-hébergées dans
`src/assets/fonts/` via `src/assets/css/roboto.css`.

## Fichiers autorisés

- `src/styles.css`
- `src/assets/fonts/` (ajout de fichiers de polices)
- `package.json` / lockfile (uniquement pour ajouter des dépendances de polices)
- `src/assets/css/` (ajout éventuel d'un CSS de polices)

## Tâches

1. **Variables CSS** dans `:root` de `src/styles.css` :
   - `--bg: #141414` (fond principal, type Netflix)
   - `--bg-elevated: #181818` (surfaces, cartes)
   - `--surface: #202124` (surfaces secondaires, inputs)
   - `--text: #ffffff`
   - `--text-muted: #b3b3b3`
   - `--accent: #0d6efd` et `--accent-hover: #0b5ed7` (bleu conservé, décision actée)
   - `--focus-ring: #ffffff`
   - `--radius-card: 6px`, `--radius-pill: 999px`
   - `--shadow-card: 0 8px 24px rgba(0, 0, 0, 0.5)`
   - `--font-body` et `--font-display` (voir tâche 2)
2. **Typographie auto-hébergée** (app offline, aucun CDN) :
   - Ajouter les paquets npm `@fontsource/inter` (400/500/600) et `@fontsource/montserrat`
     (700/800) via pnpm, puis les importer dans `src/styles.css`
     (`@import "@fontsource/inter/400.css"` etc.) — OU télécharger les woff2 équivalents
     dans `src/assets/fonts/` avec `@font-face` locaux, si l'ajout de dépendances est refusé.
   - `body { font-family: var(--font-body) }` avec fallback `"Roboto", sans-serif`.
   - `--font-display: "Montserrat", ...` sera utilisé par les phases suivantes pour la
     marque, les titres de rangées et les titres de cartes.
3. **Overrides Bootstrap globaux** (dans `src/styles.css`, sélecteurs ciblés) :
   - `.btn-primary` : fond `var(--accent)`, hover `var(--accent-hover)`, `border-radius: 4px`,
     `font-weight: 600` ;
   - `.btn-outline-primary` : idem en version contour ;
   - `.form-control` : fond `var(--surface)`, texte `var(--text)`, bordure `#3a3a3a`,
     placeholder `var(--text-muted)` ;
   - `.form-check-input:checked` : fond `var(--accent)` (switches) ;
   - `.btn-group` / boutons actifs : hover `rgba(255,255,255,0.08)`.
4. **Overrides Material / toastr / divers** :
   - `.mat-mdc-menu-panel`, `.mat-mdc-menu-item` : fond `#1f1f1f`, hover
     `rgba(255,255,255,0.08)`, texte `var(--text)` (le thème pink-bluegrey reste importé,
     on le surcharge) ;
   - toasts ngx-toastr : fond sombre `#1f1f1f`, texte clair, bordure gauche `var(--accent)` ;
   - `.modal-content` : `background-color: var(--bg-elevated)` (garder le radius 22px) ;
   - scrollbars : fines, track transparent/sombre, pouce `#3a3a3a`, hover `#4a4a4a`
     (`::-webkit-scrollbar` + `scrollbar-color` Firefox) ;
   - `.scroll-to-top` : fond `var(--surface)`, hover `#2f2f2f` (sera revu en phase 5 si besoin).
5. **`body`** : `background-color: var(--bg)`.

## Garde-fous

- Ne pas modifier les templates des composants dans cette phase (CSS seulement).
- Ne pas retirer l'import du thème Material (les menus en dépendent).
- Aucune modification de `src-tauri/**`.

## Critères d'acceptation

- `ng build` réussit.
- `ng serve` : le fond global passe à `#141414`, la police du corps est Inter, les titres
  peuvent utiliser Montserrat (pas encore appliqués aux vues).
- Boutons, inputs, switches, modals, menus contextuels, toasts et scrollbars visibles avec
  la nouvelle palette, sans régression structurelle.
- Parcours clavier inchangé (aucun template touché).