# Architecture — LM TV

> Dernière mise à jour : 2026-12-07 (branche `feature/movie-details-phase-1`).
> Fork de Open TV / Fred TV (GPL-3.0). Les chemins de données utilisent encore
> l'identifiant historique `dev.fredol.open-tv` — **ne pas le changer** sans migration,
> sinon les utilisateurs perdent base, réglages et historique.

## 1. Stack

| Couche | Technologie |
|---|---|
| Shell desktop | Tauri 2 (Rust, édition 2024, Rust ≥ 1.91) |
| Frontend | Angular 17 (NgModule, pas de standalone), Bootstrap 5 local, ng-bootstrap, Angular Material (menus), ngx-toastr, ng-keyboard-shortcuts |
| Lecture vidéo | **mpv externe** (processus séparé), yt-dlp pour YouTube/trailers, ffmpeg pour restream/enregistrement |
| Persistance | SQLite (`rusqlite` + pool `r2d2`, migrations `rusqlite_migration`) |
| HTTP | `reqwest` côté Rust uniquement (le frontend n'appelle aucune API externe) |

Le frontend ne fait **que** de l'UI : toute logique métier, I/O et réseau passe par des
commandes Tauri (`invoke("nom_commande", {...})`).

## 2. Backend Rust (`src-tauri/src/`)

| Module | Responsabilité |
|---|---|
| `lib.rs` | Point d'entrée Tauri : plugins, `generate_handler!` (liste de **toutes** les commandes), wrappers `#[tauri::command]` qui délèguent aux modules et mappent les erreurs (`map_err_frontend`) |
| `sql.rs` | Schéma, migrations, toutes les requêtes. ~2000 lignes : search, favoris, historique, groupes, sources, EPG, métadonnées, progression |
| `m3u.rs` | Import M3U/M3U8 (fichier ou lien). Classification film = URL `.mp4`/`.mkv` |
| `xtream.rs` | Import Xtream (live, VOD, séries), `get_episodes` / `get_series_episodes`, `build_xtream_url` |
| `recommend.rs` | Suggestions de films (carrousel de l'accueil, rangée « Recommended for You ») : profil langue/catégorie/genres, score, tirage pondéré. Voir [`recommendations.md`](recommendations.md) |
| `metadata.rs` | Fiche film : nettoyage du nom, résolution Xtream `get_vod_info` → TMDB, cache 30 j. Voir [`movie-details/`](movie-details/README.md) |
| `mpv.rs` | Lancement de mpv (`play`, `play_trailer`, `cancel_play`), arguments, sondage IPC de la progression |
| `restream.rs` | Restream ffmpeg + serveur HTTP local, `watch_self`, partage |
| `epg.rs` | Notifications de programmes (pas de guide XMLTV) |
| `settings.rs` | Réglages clé/valeur : constantes + `get_settings` / `update_settings`. `apply_media_type_settings` retire des filtres les types désactivés (`enableLivestreams`, `enableMovies`) ; appelé par les commandes `search` et `bulk_update` |
| `share.rs` | Export/import de canaux/groupes/sources personnalisés |
| `utils.rs` | Helpers (user agent, chemins, téléchargements, sauvegarde des favoris) |
| `types.rs` | Toutes les structs sérialisées (`Channel`, `Settings`, `MovieMetadata`, `WatchProgress`…) |
| `media_type.rs`, `source_type.rs`, `sort_type.rs`, `view_type.rs`, `bulk_action_type.rs` | Constantes `u8` (miroirs dans `src/app/models/`) |
| `stalker.rs` | Vide (placeholder hérité) |

### 2.1 Valeurs de `media_type`

`LIVESTREAM = 0`, `MOVIE = 1`, `SERIE = 2`, `GROUP = 3`, `SEASON = 4`.
Un **épisode Xtream** est un `MOVIE` avec `episode_num`/`series_id` renseignés ;
un « vrai film » = `MOVIE` sans `episode_num` (cf. `mpv::is_true_movie`,
`ChannelTileComponent`).

### 2.2 Commandes Tauri

Toutes déclarées dans `lib.rs` (`generate_handler!`). Groupes principaux :

- **Sources** : `get_m3u8`, `get_m3u8_from_link`, `get_xtream`, `refresh_source`, `refresh_all`, `get_sources`, `delete_source`, `toggle_source`, `update_source`, `source_name_exists`, `get_enabled_sources`, `get_all_expiries`.
- **Navigation / recherche** : `search`, `get_channel_by_id`, `group_auto_complete`, `group_exists`, `group_not_empty`, `channel_exists`.
- **Actions sur canaux** : `favorite_channel`, `unfavorite_channel`, `hide_channel`, `hide_group`, `bulk_update`, `add_last_watched`, `remove_from_history`, `clear_history`, `backup_favs`, `restore_favs`.
- **Lecture** : `play` (`channel, record, recordPath, startFromSec?`), `cancel_play`, `play_trailer`, `download`, `abort_download`.
- **Filtres de l'accueil** : `get_categories` (`filters`) → `Category[]` ; `search` accepte `filters.language`.
- **Fiche film / série** : `get_movie_metadata` (`channelId, refresh?, language?` ; accepte `MOVIE` et `SERIE`, champ `kind`), `get_series_episodes` (`channelId` → `SeriesEpisodes` : saisons et épisodes sans pagination, progression par épisode, épisode à reprendre), `get_watch_progress` (`channelId`), `get_movie_variants` (`channelId`).
- **Suggestions** : `get_recommendations` (`sourceIds, limit, language?`).
- **Personnalisé / partage** : `add_custom_channel`, `edit_custom_channel`, `delete_custom_channel`, `get_custom_channel_extra_data`, `add_custom_group`, `edit_custom_group`, `delete_custom_group`, `add_custom_source`, `share_custom_*`, `import`.
- **EPG** : `get_epg`, `add_epg`, `remove_epg`, `get_epg_ids`, `on_start_check_epg`.
- **Restream** : `start_restream`, `stop_restream`, `watch_self`, `get_network_info`, `share_restream`.
- **Divers** : `get_settings`, `update_settings`, `delete_database`, `is_container`.

Ajouter une commande = fonction dans le module métier + wrapper dans `lib.rs` +
entrée dans `generate_handler!` + appel `invoke` côté frontend (args en camelCase).

## 3. Base SQLite

Fichier : `<data_dir>/db.sqlite` où `data_dir` = `ProjectDirs("dev","fredol","open-tv")`
(Linux : `~/.local/share/open-tv/`). Les sockets IPC mpv y sont aussi créés.

| Table | Clé | Notes |
|---|---|---|
| `sources` | `id` | type M3U / M3U link / Xtream / custom ; `use_tvg_id`, `last_updated` |
| `channels` | `id INTEGER PRIMARY KEY` (**sans AUTOINCREMENT**) | live, films, séries, épisodes ; `favorite`, `last_watched`, `hidden`, `stream_id`, `series_id`, `season_id`, `episode_num`, `variant_group` (migration n°13, voir §3.1) |
| `groups` | `id` | catégories par source ; `hidden` |
| `seasons` | `id` | saisons Xtream |
| `channel_http_headers` | `id` | referrer / user-agent / origin par canal |
| `epg` | — | notifications programmées |
| `settings` | `key` | clé/valeur |
| `movie_metadata` | `channel_id` | cache fiche film **et série** (migration n°9) ; `language` (migration n°14, langue TMDB de la fiche) ; `season_count`, `status` (migration n°15, séries) |
| `watch_progress` | `channel_id` | position/durée de lecture d’un film **ou d'un épisode** (migration n°10) ; la migration n°11 nettoie les deux tables |
| `episode_watch_archive` | `(source_id, url)` | historique des épisodes entre un refresh de source et leur réimportation (migration n°17, voir `series-details/README.md`) |

**Points d'attention**

- Les migrations sont **append-only** dans `sql::apply_migrations()` : ne jamais modifier
  une migration existante, toujours en ajouter une à la fin.
- `PRAGMA foreign_keys` n'est **pas** activé : les `FOREIGN KEY … ON DELETE CASCADE`
  déclarés ne s'appliquent pas.
- **Rafraîchir une source supprime puis réinsère tous ses canaux** (`sql::wipe` puis
  ré-import). Les ids changent ; seuls `favorite`, `last_watched`, `hidden` sont restaurés
  **par nom** (`get_preserve` / `restore_preserve`). `movie_metadata` et `watch_progress`
  sont rattachés par `stream_id` ou par nom, et les séries par `url` (= `series_id`)
  (`wipe` → `restore_movie_data`). Toute nouvelle
  table liée à un canal par `channel_id` doit suivre ce mécanisme et être supprimée dans
  `delete_source` / `delete_custom_channel` (voir `MOVIE_DATA_TABLES`).

### 3.1 Versions d'un même film (`variant_group`)

Les fournisseurs proposent le même film en plusieurs langues/qualités (« EN| Jumanji »,
« FR| Jumanji », « Jumanji 4K [MULTI-SUB] »), toutes avec **la même URL d'affiche**.
`sql::compute_variant_groups(tx, source_id)` les regroupe :
- par URL d'image et par type, au sein d'une source : vrais films entre eux, séries
  Xtream entre elles (« EN| Jumanji » / « IT| Jumanji ») ;
- noms d'épisodes (`S01 E05`) exclus : les séries M3U ne sont pas gérées ;
- groupe de plus de `MAX_VARIANTS_PER_GROUP` (12) = image générique (documentaires,
  sport…), ignoré ;
- `variant_group` = id du premier canal du groupe (représentant par défaut).

Calcul fait à chaque import/refresh (`m3u.rs`, `xtream.rs`). Au démarrage, il est fait une
fois pour les bases existantes (`backfill_variant_groups`, clé de réglage
`variantGroupsVersion` : l'incrémenter force un recalcul ; version 2 = séries incluses). Ordre de grandeur sur la base de
test : 50 898 entrées → 16 156 films, environ 40 % de cartes en moins.

**Règles « le film, pas la version »**
- `search` renvoie **une carte par film** :
  - vue complète sans recherche : filtre `variant_group = id` ;
  - ailleurs (recherche, catégorie, favoris, historique) : `NOT EXISTS` sur une version
    « avant » qui remplit les mêmes conditions. La version qui correspond à la recherche
    est donc celle affichée.
- `fill_variant_counts` renseigne `variant_count` et `variant_label` (« FR », « EN · 4K »,
  « MULTI-SUB », « Original » : `metadata::variant_label`).
- Favori, masquage, retrait de l'historique : appliqués **à toutes les versions**
  (`favorite_channel`, `hide_channel`, `remove_last_watched`).
- Métadonnées et progression : lues sur la version la plus récente du groupe
  (`get_movie_metadata`, `get_watch_progress`).
- Performance : ne pas remplacer le `NOT EXISTS` par `ROW_NUMBER()`, qui demande environ
  1 s sur une recherche large au lieu de moins de 1 ms.

### 3.2 Catégories : filtres Langue et Catégorie

Les filtres sont **dans la topbar**, entre la marque et les icônes : puces de type, Langue,
Catégorie, puis la recherche (toujours ouverte). Ils sont masqués via `[hidden]`, et non
`*ngIf`, dans la vue Hidden : `#search` est abonné une seule fois au démarrage. Dans une
série, seule la recherche reste. Une croix (`.search-clear`, `resetSearch()`) apparaît
dans le champ dès qu'il contient du texte : elle vide la recherche et recharge la vue,
comme Échap.

L'onglet **Categories** a disparu. Deux menus de la barre de filtres le remplacent
(`home/category-filter/`) :
- **Language** : préfixe des catégories du fournisseur. `metadata::parse_category_name`
  le sépare du nom (`[FR] RECEMENT AJOUTER` → `FR` + « Recement Ajouter », `EU | SPAIN
  SPORTS` → `EU` + « Spain Sports », `[MULTI-LANG] …` → `MULTI`). Le nom est remis en
  casse normale s'il est tout en majuscules, en gardant les sigles (`CATEGORY_ACRONYMS`) ;
- **Category** : une saisie filtre la liste (casse et accents ignorés), Entrée choisit la
  première. Ctrl+S ouvre le menu. Badge de langue et nombre de cartes.

Backend :
- `get_categories` renvoie les catégories non masquées ayant au moins une carte pour les
  types de média courants (environ 0,1 s sur 170 000 canaux).
- `filters.language` devient `group_id IN (…)` (ids calculés en Rust, inlinés), appliqué
  aussi au dédoublonnage des versions (la version de la langue choisie est affichée) et à
  `bulk_update` (« Hide all » ne touche que cette langue). Ignoré si une catégorie est
  choisie.
- Les tuiles de catégorie (vue Hidden) affichent le nom nettoyé (`row_to_group`).

Frontend :
- la catégorie choisie (`selectedCategory`) suit l'utilisateur d'un onglet à l'autre ;
- un filtre actif masque le carrousel et les rangées (la grille reste) ;
- **carrousel** (`hero-banner/`) et **Recommended for You** : films suggérés par
  `get_recommendations`, voir [`recommendations.md`](recommendations.md) ;
- **Continue Watching** : `get_continue_watching` (`sql::continue_watching`), films avec
  une progression entre `MIN_CONTINUE_SEC` (60 s) et `FINISHED_RATIO` (95 %), du plus
  récent au plus ancien, une carte par film. `Channel.watch_ratio` alimente la barre
  d'avancement de la carte ;
- **History** ne garde que les vrais films **terminés** (`history_finished_condition`,
  appliquée aussi au dédoublonnage des versions). Live et épisodes n'ont pas de
  progression et y restent. Un film commencé moins d'une minute n'apparaît nulle part ;
- les onglets **History** et **Favorites** ont disparu : ce sont les rangées « History » et
  « Favorites » de l'Accueil (36 éléments chacune ; « Remove » / « Unfavorite » au clic
  droit ; Ctrl+D et Ctrl+R y amènent via `jumpToRow`, en vidant recherche et filtres). Les cartes des rangées ont des IDs
  `tile-N` décalés de `ROW_TILE_OFFSET`. Au clavier, Bas depuis la dernière rangée entre
  dans la grille (`browseInGrid`) et Haut depuis sa première ligne y revient.
  Le réglage « Default view » est retiré : une ancienne valeur (History, Favorites,
  Categories) est lue comme Accueil ;
- `default_view = Categories` (ancien réglage) est lu comme Accueil.

## 4. Frontend Angular (`src/app/`)

| Route | Composant | Rôle |
|---|---|---|
| `/` | `home/` | Accueil : header sticky, plus d'onglets (la marque « LM TV » ramène à l'accueil, l'icône œil barré à côté de l'engrenage bascule la vue **Hidden**, seul élément de la zone clavier ViewMode), recherche, filtres, tri, navigation clavier par zones (`FocusArea`). Sans recherche ni filtre : carrousel de films suggérés (cliquable, Gauche/Droite au clavier) + rangées horizontales **Continue Watching**, **Recommended for You**, **Favorites** et **History**, puis la grille du catalogue (« All ») |
| `/setup` | `setup/` | Ajout de source |
| `/settings` | `settings/` | Réglages + tuiles par source |
| `/movie/:id` | `movie-details/` | Fiche film |
| `/series/:id` | `movie-details/` (mode série, `isSeries`) | Fiche série : synopsis, créateurs, puces de saison et liste des épisodes (lecture directe) |

- `channel-tile/` : deux formats, choisis par le conteneur (`[poster]`) pour garder une grille
  homogène. **Affiche 2:3** (grille ou rangée ne contenant que des films/séries,
  `isPosterType`) avec titre et année sous l'image. **Paysage 16:9** sinon, avec le titre en
  surimpression. Les tailles suivent la fenêtre (`clamp(…vw…)`) : `gridColumns()` lit les
  colonnes réellement rendues (`grid-template-columns`), sans constante à synchroniser. Clic : film → `/movie/:id` ; série → `/series/:id` ; catégorie → nœud de
  l'accueil (`SetNode`, seul type de nœud) ; live/épisode → `play` direct. Film en plusieurs versions : pastille
  « FR 5 ▾ » en haut à gauche. Le menu (`get_movie_variants`) change la version que
  représente la carte. Le choix n'est pas mémorisé. Clic droit : menu contextuel (record, favoris,
  hide, EPG, restream…).
- `memory.service.ts` : **état global partagé** (singleton) — sources Xtream, modal courante,
  focus, filtres courants (`currentFilters`) et contexte de retour de la fiche film
  (`MovieContext`).
- `error.service.ts` : affichage des erreurs (`handleError`).
- `models/` : miroirs TypeScript des structs Rust + enums (`MediaType`, `ViewMode`, `SortType`…).
- Styles : tokens CSS dans `src/styles.css` (`--bg`, `--surface`, `--accent`, `--focus-ring`,
  `--font-display`…), polices auto-hébergées (app offline, **jamais de CDN**).

### Réglages « Show livestreams » / « Show movies »

Réglages généraux (page Settings, défaut : activés). Un type désactivé est retiré de chaque
recherche **côté backend**, ce qui couvre grille, catégories, rangées du browse, hero et
actions groupées. Les épisodes d'une série ouverte ne sont pas concernés. Côté Home : puce
masquée, raccourci (Ctrl+Q / Ctrl+W) inactif. S'il ne reste qu'un seul type (réglages +
présence ou non de sources Xtream), **la barre de filtres est retirée** (`filterBarVisible`),
les raccourcis sont inactifs et ce type est forcé dans les filtres
(`ensureSingleTypeSelected`). Pour une source M3U, « movies » inclut les
séries, stockées comme films. Favoris et historique sont conservés : ils réapparaissent
quand le type est réactivé.

### Navigation clavier / télécommande

L'app doit rester **entièrement pilotable au clavier** (flèches, Tab, Échap, Ctrl+…).
IDs de focus à préserver : `viewMode-N`, `filter-N`, `tile-N`, `first`, `search`.
Les `filter-N` sont **contigus parmi les puces visibles** (`visibleFilterTypes()` /
`filterId()`) : ne pas les coder en dur.
Sur la fiche film : `playButton` (autofocus), Échap / `BrowserBack` → accueil.

## 5. Lecture (mpv)

`mpv::play` construit les arguments (`get_play_args`) puis lance mpv et attend sa fin :

- films / épisodes : `--save-position-on-quit` (mpv gère lui-même la reprise via ses
  fichiers *watch_later*, indexés par URL) ;
- épisodes : tous les épisodes suivants ajoutés en playlist + `--no-resume-playback` ;
- vrais films : `--input-ipc-server=<socket>` + tâche `poll_watch_progress` (toutes les
  5 s) qui écrit `watch_progress` ;
- `startFromSec` → `--start=<sec>` (bouton « Restart ») ;
- annulation : `CancellationToken` par canal dans `AppState`, déclenché par `cancel_play`.
- exécution commune (`run_mpv`, utilisée par `play` et `play_trailer`) : stdout de mpv lu
  **en continu**. Une ligne `Failed to initialize a decoder for codec '<x>'` émet
  l'évènement Tauri `mpv_decoder_error` (`DecoderError` : `codec`, `kind`
  video|audio|other, `message`). `AppComponent` l'écoute et affiche un toast. Décodeur
  vidéo manquant → mpv est tué (sinon audio seul, sans fenêtre). Décodeur audio manquant →
  avertissement, la lecture continue. Si mpv sort en échec, sa sortie devient l'erreur
  renvoyée au frontend.
- cause fréquente sous Fedora : `ffmpeg-free` n'a pas de décodeur HEVC (H.265). Il faut le
  `ffmpeg` de RPM Fusion.

## 6. Build, tests, outils

```bash
pnpm install                # pnpm 10 (packageManager)
npm run tauri dev           # app en dev (ng serve + tauri)
npm run build               # bundle production (deb/rpm/msi…)
cd src-tauri && cargo check # vérif rapide Rust
cd src-tauri && cargo test  # tests Rust (metadata, sql::tests_movie_data, m3u…)
npm test                    # Karma/Jasmine (ng test)
```

Runtime : `mpv` (et `yt-dlp`, `ffmpeg`) requis sur Linux/macOS ; mpv bundlé dans le `.msi`
Windows. `src/app/testing/tauri-stub.ts` fournit un stub d'`invoke` pour les tests front.
