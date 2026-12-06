# Plan — Redesign de l'interface « style Netflix »

> Change request : retravailler uniquement l'interface (aucune modif Rust/Tauri,
> aucune nouvelle fonctionnalité métier, aucun changement d'API ou de modèle de données).

> **Découpage opérationnel par phase (exécutable par des agents distincts)** :
> voir `docs/redesign-netflix/` (README + phases 1 à 5).

## 1. Contexte

Aujourd'hui l'accueil (`src/app/home/`) est une grille 3 colonnes de tuiles de 4,5em
(logo 50px) sous une barre de recherche, avec boutons de modes de vue et filtres.
Lisible mais austère : les images sont minuscules, la typographie est basique (Roboto),
l'agencement ne donne aucune place aux visuels.

L'app est pilotable à la télécommande (flèches, Tab, Échap, Ctrl+…) via une gestion de
focus par zones (`FocusArea` : ViewMode / Filters / Tiles) et un `nav()` qui suppose
3 colonnes. **Toute la navigation clavier/télécommande existante doit continuer à fonctionner.**

## 2. Décisions actées

1. **Agencement** : à l'arrivée, affichage horizontal type Netflix (rangées défilantes) ;
   dès qu'une recherche est saisie, bascule automatique en affichage grille.
2. **Hero** : bandeau décoratif en tête d'accueil (élément en vedette agrandi sur dégradé),
   non focusable (ne touche pas à la logique de focus).
3. **Accent** : on garde le bleu actuel comme couleur d'accent.
4. **Rangées prévues pour l'accueil** :
   - « En cours / Reprendre » ← interprété comme l'historique (`ViewMode.History`) — *à valider* ;
   - « Mes favoris » ← `ViewMode.Favorites` (l'onglet Favoris existant est conservé) ;
   - « Recommandations » ← slot réservé, **non affiché pour l'instant** (prévu plus tard).
5. **Rangées construites côté front** à partir des commandes `search` existantes
   (mêmes `filters`, `view_type` History/Favorites, taille de page limitée par rangée).
   Aucun changement backend.

## 3. Cible visuelle

- **Palette** via variables CSS dans `src/styles.css` :
  `--bg: #141414`, `--surface: #181818/#202124`, `--text: #fff`, `--text-muted: #b3b3b3`,
  `--accent: bleu existant (#0d6efd/#007bff)`, anneau de focus blanc.
- **Typographie** auto-hébergée (app offline, pas de CDN) :
  police de display (titres, marque, titres de rangées : Montserrat ou Archivo 700/800)
  + Inter pour le corps ; Roboto en fallback. `@font-face` dans `src/assets/fonts/`.
- **Cartes** : ratio 16:9, image protagoniste (`object-fit: contain` sur fond dégradé sombre),
  titre en overlay avec dégradé en bas, source en petit gris, badges favori/archive ;
  zoom ~1.08 + ombre au survol ; anneau de focus blanc au focus clavier (look Netflix TV).
- **Header** : barre sticky transparent → opaque au scroll ; marque à gauche ;
  modes de vue en liens textuels ; à droite recherche icône→champ extensible, tri,
  actions groupées, reload, engrenage ; filtres media types en chips/pills.
- **Reste de l'app** (settings, setup, modals, menus Material, toastr) : restylé par
  overrides CSS globaux (variables + sélecteurs) sans réécriture de templates.

## 4. Architecture fonctionnelle de l'accueil

Deux modes d'affichage dans `HomeComponent` :

| Mode | Déclenché par | Contenu |
|---|---|---|
| **Browse** | vue d'accueil, aucune requête de recherche | Hero décoratif + rangées horizontales |
| **Grid** | recherche non vide, ou autres onglets | Grille enrichie de cartes |

Mapping des onglets proposé (*à valider*) :

- **Accueil** (remplace « All ») : browse (hero + rangées) ;
- **Categories / History / Favorites / Hidden** : grilles enrichies (comportements actuels) ;
- recherche saisie depuis n'importe quel mode → bascule grille ; recherche vidée → retour au mode précédent.

## 5. Navigation clavier / télécommande

- **Browse** : nouveau concept de zone « rangée » :
  haut/bas = changer de rangée ; gauche/droite = se déplacer entre les cartes d'une rangée ;
  Entrée = lire (comportement actuel de la carte) ; Échap/Ctrl+F/etc. conservés.
- **Grid** : logique actuelle (`nav()` ±1/±3) adaptée au nombre réel de colonnes
  (la valeur 3 est codée en dur dans `home.component.ts`).
- **Garde-fous** : préserver les IDs de focus existants (`viewMode-N`, `filter-N`,
  `tile-N`, `first`) et tous les raccourcis (`Ctrl+F/A/S/D/R/Q/W/E`, flèches, Tab, Échap).

## 6. Phases d'implémentation

- **Phase 0 — Préparation** : branche `feature/netflix-ui`.
- **Phase 1 — Identité visuelle** : variables CSS, polices auto-hébergées,
  overrides globaux (boutons, inputs, modals, menus Material, toastr, scrollbars).
  Fichiers : `src/styles.css`, `src/assets/fonts/`, `src/assets/css/`.
- **Phase 2 — Cartes** : restyle de `channel-tile` (template + CSS), réutilisées
  ensuite par les rangées et la grille. Conserver tooltip, menu contextuel,
  `click()`/`keyup.enter`, classes `playing`/`faded`, IDs.
- **Phase 3 — Header** : refonte du haut de `home.component.html/css`
  (barre sticky, onglets, recherche extensible, chips) sans toucher aux bindings.
- **Phase 4 — Mode browse** : composant rangée (scroll horizontal, flèches souris),
  hero décoratif, chargement des données des rangées (`search` History/Favorites),
  bascule browse ↔ grid sur recherche, extension de `nav()`/`FocusArea` pour les rangées.
  Fichiers : `home.component.ts/html/css`, nouveau composant `row` (ou équivalent).
- **Phase 5 — Cohérence & validation** : tokens appliqués aux autres vues,
  responsive (largeurs de fenêtre), `ng build` + specs, parcours clavier/télécommande
  complet, captures avant/après.

## 7. Fichiers touchés (estimation)

- `src/styles.css`, `src/assets/fonts/*` (nouveaux), `src/assets/css/*`
- `src/app/home/home.component.{ts,html,css}`
- `src/app/channel-tile/channel-tile.component.{html,css}`
- nouveau `src/app/home/row/` (composant rangée) + éventuellement `hero/`
- `src/app/home/sort-button/*` (ajustements CSS uniquement)
- overrides CSS pour `settings`, modals, menus Material (dans `styles.css` ou CSS de vue)

## 8. Risques & points de vigilance

1. **`nav()` codé en dur** (±3 pour une ligne, seuils `tmpFocus > 4`, etc.) :
   la zone browse ajoute une vraie complexité ; prévoir des tests manuels TV/clavier.
2. **Requêtes multiples** au chargement de l'accueil (History + Favorites) :
   limiter la taille des rangées (ex. 20–30 cartes) pour rester rapide.
3. **Thème Angular Material `pink-bluegrey`** : couleurs des menus à overrides CSS.
4. **App offline** : polices à bundler, jamais de CDN.
5. **`settings.default_view`** : mapper l'ancienne valeur « All » vers le nouvel onglet Accueil.

## 9. Hors périmètre

- Backend Rust/Tauri, modèle de données, commandes `search`/`bulk_update`, etc.
- Nouvelle fonctionnalité métier (recommandations réelles, playback, EPG…).
- Refonte structurelle des vues settings/setup (seule l'harmonisation visuelle est faite).