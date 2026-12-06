# Phase 5 — Cohérence, responsive fin, validation QA

**Prérequis** : phases 1 à 4 terminées.
**Objectif** : harmoniser tout le reste de l'app avec les tokens, fiabiliser le responsive,
et valider l'ensemble (build, specs, parcours manuels, captures).

## Fichiers autorisés

- `src/styles.css` et CSS de toute vue (`settings`, `setup`, `loading`, `download-manager`,
  modals `*/*-modal`, `epg-modal`, `whats-new-modal`, `error-modal`, `import-modal`,
  `restream-modal`, `confirm-*`, `edit-*`, `delete-*`, `source-tile`) — styles uniquement
- `src/app/home/*`, `src/app/channel-tile/*` (ajustements fins de la validation)
- specs `*.spec.ts** en cas de casse due aux changements de template**

## Tâches

1. **Audit visuel vue par vue** (`ng serve` puis parcourir : Accueil, grille, Categories,
   History, Favorites, Hidden, Settings, Setup, toutes les modals, download manager,
   loading) : appliquer les tokens (`--bg`, `--surface`, `--text-muted`, `--accent`,
   rayons) partout où un style en dur subsiste (ex. `#343a40`, `#292b2c`, `#0d6efd` en dur).
2. **Responsive fin** :
   - vérifier la grille à 6 largeurs (télécommande/TV ~1920, desktop 1400/1200, laptop 992,
     petit écran 768, mobile 576) : cartes lisibles, pas de débordement ;
   - rangées browse : cartes ~45vw sur mobile, scroll tactile/molette OK ;
   - topbar : repli propre (marque + recherche + engrenage ; onglets scrollables
     horizontalement ou masqués sous 768px **sans casser les IDs ni le focus**).
3. **Scroll-to-top & loading** : recolorer selon la palette ; spinner du `loading` en
   `--accent`.
4. **Specs** : `ng test` ; réparer les specs cassées par les changements de template
   (requêtes DOM, structures) sans affaiblir leur intention.
5. **Matrice de validation manuelle** (à cocher dans la PR) :
   - recherche (debounce, Escape, Ctrl+F, vidage → retour browse) ;
   - bascule des 5 onglets souris + clavier (Ctrl+A/S/D/R) ;
   - navigation flèches dans browse ET grille, à plusieurs largeurs ;
   - menu contextuel clic droit + Entrée ; tooltips ; bulk actions ; tri ; keywords ;
   - settings aller/retour ; setup si sources vides ;
   - états playing/faded/disabled des cartes.
6. **Captures avant/après** : remplacer ou compléter `screenshots/` (demo1/demo2) par des
   captures du nouveau design (accueil browse + grille), même format que l'existant.
7. **Nettoyage** : supprimer les styles morts introduits par les phases précédentes ;
   vérifier qu'aucun `#343a40`/`#007bff` en dur ne traîne dans les CSS des composants
   (utiliser les variables).

## Garde-fous

- Styles uniquement hors home/channel-tile (pas de changement de template structurel des
  autres vues).
- Toujours `src-tauri/**` hors périmètre.

## Critères d'acceptation

- `ng build` et `ng test` verts.
- Aucune vue ne « décroche » visuellement (fond, typo, accents cohérents).
- Matrice de validation complète et captures produites.
- PR récapitulative possible : le redesign complet tient dans la branche `feature/netflix-ui`.