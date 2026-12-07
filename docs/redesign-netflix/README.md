# Redesign « style Netflix » — Découpage opérationnel par phases

Ce dossier découpe le change request (voir `../plan-redesign-netflix.md` pour le plan général)
en brefs autonomes, exécutables par des agents différents en parallèle ou en série.

Chaque fichier `phase-N-*.md` contient : objectif, prérequis, tâches détaillées, fichiers
autorisés, garde-fous et critères d'acceptation. **Un agent ne doit pas modifier les fichiers
hors du périmètre de sa phase** (liste « Fichiers autorisés » du brief), afin d'éviter les
conflits.

## Ordre d'exécution

```
Phase 1 (fondations)
   ├── Phase 2 (cartes)        ── parallélisable avec la phase 3
   └── Phase 3 (header)        ── parallélisable avec la phase 2
            └── Phase 4 (mode browse : hero + rangées + navigation)
                  └── Phase 5 (cohérence, responsive, validation)
```

- Phase 1 : aucune dépendance.
- Phases 2 et 3 : dépendent de la phase 1 (utilisent les variables CSS / polices). Entre elles,
  aucun fichier en commun → parallélisables.
- Phase 4 : dépend des phases 2 et 3 (réutilise les cartes, s'appuie sur le header).
- Phase 5 : dépend de toutes les phases précédentes.

## Contexte projet condensé

- App : **Fred TV (open-tv)**, lecteur IPTV de bureau — Angular 17 (architecture NgModule),
  Tauri 2 (Rust), Bootstrap 5 (CSS local `src/assets/css/bootstrap.min.css`),
  Angular Material 17 (seul `MatMenuModule` + thème prebuilt `pink-bluegrey`),
  ng-bootstrap (modals, tooltips), ngx-toastr, ng-keyboard-shortcuts.
- UI sombre, entièrement pilotable au clavier / télécommande TV (flèches, Tab, Échap, Ctrl+…).
- Commandes : `pnpm install` (pnpm est le package manager déclaré), `ng serve` (dev),
  `ng build` (build), `ng test` (Karma/Jasmine).
- Fichiers clés : `src/styles.css`, `src/app/home/home.component.{ts,html,css}`,
  `src/app/channel-tile/channel-tile.component.{ts,html,css}`, `src/app/models/*`,
  `src/app/home/sort-button/*`.

## Décisions actées (validées par le porteur de la demande)

1. **Agencement** : à l'arrivée, affichage horizontal type Netflix (rangées défilantes) ;
   dès qu'une recherche est saisie, bascule en affichage grille.
2. **Hero** : bandeau décoratif non interactif (élément en vedette agrandi sur dégradé). *Remplacé depuis par un carrousel de suggestions cliquable, voir [`../recommendations.md`](../recommendations.md).*
3. **Accent** : on garde le bleu actuel (`#0d6efd` / `#007bff`) comme couleur d'accent.
4. **Rangées d'accueil** : « Continue Watching » (historique), « My Favorites » (favoris),
   slot « Recommended for You » réservé mais **non affiché** pour l'instant.
5. **Onglets** : l'onglet « All » devient « Accueil » (mode browse) ; les autres onglets
   (Categories, History, Favorites, Hidden) restent des grilles enrichies. *Hypothèse à
   valider par le porteur, non bloquant.*
6. **Langue des chaînes d'interface** : l'anglais, comme l'app actuelle.

## Garde-fous transverses (valables pour toutes les phases)

- **UI uniquement** : aucune modification de `src-tauri/**`, aucune commande Rust,
  aucune nouvelle fonctionnalité métier, aucun changement du modèle de données ni des
  signatures des commandes Tauri existantes (`search`, `bulk_update`, …).
- **Préserver les IDs de focus** : `viewMode-0..4`, `filter-0..2`, `tile-{i}`, `first`,
  `search` — ils sont utilisés par la navigation clavier (`FocusAreaPrefix`, `nav()`,
  `selectFirstChannel()`).
- **Préserver tous les raccourcis** existants (Ctrl+F/A/S/D/R/Q/W/E, flèches, Tab, Échap,
  clic droit / menu contextuel, tooltips).
- **Polices auto-hébergées uniquement** (app offline) : jamais de CDN ni de `fonts.googleapis.com`.
- **Chaînes d'interface en anglais**.
- Chaque phase se termine par `ng build` réussi et un test manuel du parcours clavier
  concerné (voir critères d'acceptation du brief).