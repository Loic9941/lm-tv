# Documentation développeur — LM TV

Point d'entrée de la documentation interne. À lire avant toute évolution.

| Document | Rôle | Statut |
|---|---|---|
| [`architecture.md`](architecture.md) | Vue d'ensemble : stack, modules Rust, commandes Tauri, base SQLite, frontend Angular, build/tests | **Référence vivante** — à tenir à jour |
| [`movie-details/README.md`](movie-details/README.md) | Fonctionnalité « fiche film » : métadonnées (Xtream/TMDB), page `/movie/:id`, reprise de lecture, bande-annonce | **Référence vivante** |
| [`series-details/README.md`](series-details/README.md) | Plan de la « fiche série » (`/series/:id`) : métadonnées Xtream `get_series_info` / TMDB TV, page, épisodes | Phases 1–2 **faites** (fiche + bouton Episodes) ; phase 3 (épisodes dans la page) à faire |
| [`recommendations.md`](recommendations.md) | Suggestions de films : carrousel de l'accueil et rangée « Recommended for You » (`recommend.rs`) | **Référence vivante** |
| [`backlog.md`](backlog.md) | Problèmes connus (bugs, dette, limites) issus des revues de code, priorisés | **Référence vivante** — cocher/retirer au fil des corrections |
| [`etat-des-lieux-metadata-m3u.md`](etat-des-lieux-metadata-m3u.md) | Photographie du code **avant** la fonctionnalité métadonnées (HEAD `1bfa78a`) | Historique — ne plus mettre à jour |
| [`plan-redesign-netflix.md`](plan-redesign-netflix.md) + [`redesign-netflix/`](redesign-netflix/README.md) | Plan et brefs par phase du redesign UI « Netflix » | Historique — réalisé (commits `1f45296` → `9818dfc`) |

## Conventions

- **Langue** : documentation et commentaires de code en français ; chaînes d'interface
  (UI) en anglais ; identifiants de code en anglais.
- **Phases** : une fonctionnalité est découpée en phases numérotées, référencées dans les
  commentaires du code (`// Phase 4 : ...`). Le numéro de phase doit toujours renvoyer à
  un document de `docs/` (sinon, le commentaire doit décrire le *pourquoi* sans numéro).
- **Miroirs Rust ↔ TS** : chaque struct sérialisée vers le frontend (`src-tauri/src/types.rs`)
  a un miroir dans `src/app/models/` avec les **mêmes noms snake_case**. Les arguments des
  commandes Tauri sont en camelCase côté `invoke()` (`channelId`) et snake_case côté Rust.
- **Après une évolution** : mettre à jour `architecture.md` (nouvelle commande, table,
  réglage, route) et retirer de `backlog.md` ce qui a été corrigé.
