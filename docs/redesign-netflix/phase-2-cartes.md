# Phase 2 — Cartes média (restyle de `channel-tile`)

**Prérequis** : phase 1 (variables CSS `--bg-elevated`, `--accent`, `--focus-ring`,
`--radius-card`, `--shadow-card`, `--font-*`).
**Parallélisable avec** : phase 3.

## Objectif

Transformer les tuiles actuelles (bandeau de 4,5em, logo 50px, fond `#343a40`) en **cartes
16:9 avec l'image en protagoniste**, dans l'esprit Netflix, réutilisables ensuite par la
grille ET par les rangées horizontales (phase 4).

## Contexte

- Template : `src/app/channel-tile/channel-tile.component.html` — div `.channel` avec
  `id="tile-{{id}}"`, `tabindex="0"`, `(click)`, `(keyup.enter)`, `(contextmenu)`,
  `ngbTooltip`, classes `playing`/`faded`/`disabled` ; conteneur image 50px ; titre +
  source ; icônes archive/favori ; `mat-menu #rightMenu` complet (actions).
- CSS : `channel-tile.component.css` (`.channel` height 4.5em, hover `#007bff`,
  `.channel:focus` box-shadow bleue, animation `pulse` pour `playing`).
- Les colonnes de la grille sont imposées par le parent (`col-lg-4 col-md-4` posés sur
  `<app-channel-tile>` dans `home.component.html`) : la carte doit s'adapter à la largeur
  de sa colonne (100%).
- La logique TS (`click()`, menu, tooltip, `getSourceName()`, etc.) ne doit pas changer.

## Fichiers autorisés

- `src/app/channel-tile/channel-tile.component.html`
- `src/app/channel-tile/channel-tile.component.css`

## Tâches

1. **Structure carte** :
   - `.channel` : `position: relative`, `aspect-ratio: 16/9`, `width: 100%`,
     `border-radius: var(--radius-card)`, `overflow: hidden`, fond
     `linear-gradient(180deg, #1c1c1e 0%, #101012 100%)` ;
   - image : `width/height 100%`, `object-fit: contain`, `padding: 12%` interne pour que
     le logo respire, `position: relative, z-index: 1` ;
   - fallback si pas d'image ou erreur de chargement (le `showImage = false` existe déjà) :
     placeholder discret (icône TV ou initiale du nom) centré, sur le même dégradé ;
   - overlay bas : `position: absolute; inset-inline: 0; bottom: 0`, dégradé
     `linear-gradient(transparent, rgba(0,0,0,0.85))`, padding 8-10px ; contient le titre
     (`font-weight: 600`, `font-size: 0.95rem`, une ligne, ellipsis) et la source
     (`font-size: 0.75rem`, `color: var(--text-muted)`) ;
   - badges haut-droite : étoile favori (`#ffc107`) et icône archive existantes, en
     `position: absolute`, `top: 6px; right: 6px`, avec léger drop-shadow.
2. **Interactions** :
   - hover : `transform: scale(1.08)`, `z-index: 2`, `box-shadow: var(--shadow-card)`,
     transition ~200ms ease ;
   - focus clavier/télécommande : conserver `tabindex="0"` et remplacer le focus ring bleu
     par `outline: 3px solid var(--focus-ring); outline-offset: -3px` (look Netflix TV) ;
   - `playing` : garder l'animation `pulse` + ajouter un liseré `var(--accent)` ;
   - `faded` / `disabled` : conserver l'opacité existante.
3. **Typographie** : titre en `var(--font-body)` 600 ; rien d'exotique ici (les titres de
   rangées/marque utiliseront `--font-display` en phase 3/4).

## Garde-fous (impératifs)

- Conserver tels quels : `id="tile-{{ id }}"`, `tabindex="0"`, `(click)`, `(keyup.enter)`,
  `(contextmenu)`, `ngbTooltip`, `mat-menu` et tous ses boutons, les bindings
  `[ngClass]` (`playing`, `faded`), `(error)` de l'image.
- Ne pas toucher au TS ni aux classes posées par le parent.
- La carte doit rester utilisable dans une grille 3 colonnes comme aujourd'hui
  (les colonnes responsives arriveront en phase 4/5).

## Critères d'acceptation

- `ng build` réussit.
- Cartes visuellement « Netflix » : grande image, titre en overlay, badges.
- Survol = zoom + ombre ; focus clavier = anneau blanc ; touche Entrée lance la lecture ;
  clic droit ouvre toujours le menu contextuel complet ; tooltip conservé.
- États `playing` (pulse + liseré accent), `faded`, `disabled` visibles.
- Pas de régression de la navigation clavier existante (`nav()` du home, IDs `tile-N`).