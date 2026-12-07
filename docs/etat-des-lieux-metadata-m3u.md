# État des lieux — métadonnées et sources M3U (Fred TV)

> Document factuel : décrit l'état actuel du code (HEAD `1bfa78a`, date : 2026-12-06).
> Aucune proposition, option ou recommandation — les améliorations seront proposées et
> mises en place par d'autres agents.
>
> **Document historique** : il décrit le code *avant* la fonctionnalité métadonnées. Pour
> l'état actuel, voir [`architecture.md`](architecture.md) et
> [`movie-details/README.md`](movie-details/README.md).

## 1. Données persistées

### 1.1 Tables

Créées dans `src-tauri/src/sql.rs`, `create_structure()` (l. 47) :

| Table | Colonnes |
|---|---|
| `sources` | `id, name, source_type, url, username, password, enabled` (+ migration : `use_tvg_id`) |
| `channels` | voir §1.2 |
| `groups` | `id, name, image, source_id` |
| `settings` | `key, value` (clé/valeur) |
| `channel_http_headers` | `id, channel_id, referrer, user_agent, http_origin, ignore_ssl` (migration) |
| `epg` | voir §1.4 (migration) |
| `seasons` | voir §1.3 (migration) |

Le schéma est évolutif via `rusqlite_migration` : **8 migrations** existent
(`apply_migrations()`, `sql.rs` l. 130-231), la dernière ajoutant `hidden`.

### 1.2 Table `channels`

Création (`sql.rs` l. 61) :

```
id, name, image, url, media_type, source_id, favorite, series_id, group_id
```

Colonnes ajoutées par les migrations : `stream_id`, `last_watched`, `tv_archive`,
`season_id`, `episode_num`, `hidden`.

**Aucune colonne de métadonnée éditoriale** : pas de synopsis, pas de note, pas
d'année, pas d'identifiant externe (TMDB/IMDb…).

Le modèle frontend `src/app/models/channel.ts` reflète le même état :
`id, name, group_id, image, url, media_type, source_id, favorite, stream_id,
tv_archive, hidden` — rien d'autre.

### 1.3 Tables `seasons` et `epg`

- `seasons` (migration `sql.rs` l. 200) : utilisée par les séries **Xtream**
  (`season_number`, images, etc.) ; pas de colonne `plot`.
- `epg` (migration `sql.rs` l. 155) : alimentée par `add_epg` (`sql.rs` l. 1633,
  `epg.rs` l. 61) ; sert uniquement aux notifications de programme (§1.4).

## 2. Ce que chaque type de source fournit aujourd'hui

### 2.1 Sources M3U/M3U8 (`src-tauri/src/m3u.rs`)

Le parseur extrait les attributs standards `#EXTINF` (regex `m3u.rs` l. 22-33) :

| Attribut | Usage dans l'app |
|---|---|
| `tvg-name` / `tvg-id` | nom du canal (au choix selon le réglage `use_tvg_id` de la source) |
| `tvg-logo` | colonne `image` |
| `group-title` | groupe du canal |
| `http-origin`, `http-referrer`, `http-user-agent` | en-têtes HTTP par canal |

Le format M3U standard **ne transporte ni synopsis, ni note, ni année**.

### 2.2 Sources Xtream (`src-tauri/src/xtream.rs`)

Champs réellement déclarés dans les structs de désérialisation :

- `XtreamStream` (l. 43) : `stream_id, name, category_id, stream_icon, series_id,
  cover, container_extension, tv_archive`.
- `XtreamSeason` (l. 64) : `season_number, overview, cover, cover_tmdb` —
  `overview` n'est utilisé que comme repli d'image (`xtream.rs` l. 474).
- `XtreamEpisodeInfo` (l. 88) : `movie_image` uniquement.

Les API Xtream (`get_vod_streams`, `get_live_streams`, `get_vod_info`) renvoient
cependant, selon les panels, des champs `plot`, `rating`, `rating_5based`,
`releaseDate`/`release_date` : **l'application ne les déclare pas et ne les lit
pas**. Ces données seraient donc disponibles sans scraper, mais sont actuellement
ignorées.

## 3. Classification des entrées

### 3.1 M3U

`get_media_type()` (`m3u.rs` l. 293) :

- URL se terminant par `.mp4` ou `.mkv` → `media_type::MOVIE` ;
- sinon → `media_type::LIVESTREAM`.

Les films VOD M3U sont donc déjà identifiables en base (`media_type = 1`), mais
restent « nues » dans l'interface : ni note, ni année, ni synopsis nulle part.

Les **séries M3U** sont stockées comme des entrées indépendantes (une entrée par
épisode, `media_type::MOVIE`), **sans structure** `series_id`/`season_id`/
`episode_num` — contrairement aux séries Xtream qui bénéficient des tables
`seasons` et de la commande `get_episodes`.

Les chaînes live M3U n'ont pas d'équivalent « fiche film ».

### 3.2 Valeurs de `media_type`

`livestream = 0`, `movie = 1`, `serie = 2`, `group = 3`, `season = 4`
(constantes `media_type`, utilisées partout dans `sql.rs` et le frontend).

## 4. Fonctionnalités existantes connexes

### 4.1 EPG

Uniquement une **notification ponctuelle** (`EPGNotify` : titre + chaîne +
horaire, table `epg`, `epg.rs`). Pas de guide XMLTV, pas de programme par chaîne,
pas de fiche éditoriale.

### 4.2 Images

Une seule colonne `image` par canal (logo du fournisseur). Pas d'affiche, pas de
backdrop, pas d'images multiples par canal.

### 4.3 Recherche

`search()` (`sql.rs` l. 454) ne compare que le **`name`** : la clause générée par
`get_keywords_sql()` (`sql.rs` l. 894) est `name LIKE ?` par mot-clé (mode
mots-clés : découpage sur les espaces). Aucun autre champ n'est fouillé.
`search_group()`, `search_hidden()`, `search_series()` suivent la même logique
sur `name`.

### 4.4 Tris

Trois modes uniquement (`sort_type.rs`, miroir frontend `src/app/models/sortType.ts`) :

- `ALPHABETICAL_ASC = 0` / `ALPHABETICAL_DESC = 1` (ordre alphabétique sur `name`) ;
- `PROVIDER = 2` (pas de `ORDER BY`, ordre de la base).

La vue Historique force `ORDER BY last_watched DESC` ; la vue saison force
`ORDER BY episode_num`. Le menu de tri de la page d'accueil et le réglage
`defaultSort` des paramètres itèrent sur `SORT_TYPES` (3 entrées).

### 4.5 Affichage d'une tuile

`src/app/channel-tile/channel-tile.component.html` : image (logo), nom, nom de
la source, icônes archive/favori. L'infobulle (`ngbTooltip`) n'affiche que le nom
du canal. Rien n'est affiché quant à une note, une année ou un synopsis.

### 4.6 Réglages existants

Table `settings` clé/valeur + `settings.rs` (constantes + `get_settings()` /
`update_settings()`). Réglages actuels : `mpvParams`, `useStreamingCaching`,
`recordingPath`, `defaultView`, `volume`, `refreshOnStart`, `restreamPort`,
`enableTrayIcon`, `zoom`, `defaultSort`, `enableHWDEC`, `alwaysAskSave`,
`enableGPU`. Aucun réglage lié à des métadonnées ou à une source externe
d'informations.

## 5. Fondations techniques réutilisables

| Besoin | Existances dans le code |
|---|---|
| HTTP/JSON | `reqwest 0.12` (feature `json`) déjà utilisé par `xtream.rs` et `m3u.rs` |
| Réglages persistés | table `settings` + `settings.rs` (pattern constantes + get/update) |
| Schéma évolutif | `rusqlite_migration` (`sql.rs`), 8 migrations, ajout de colonnes déjà pratiqué |
| Tâches de fond | threads + `tokio` (poll EPG, restream, téléchargements) |
| Interface | tuiles (`channel-tile`), infobulles `ngbTooltip`, notifications `ngx-toastr`, page Paramètres avec tuiles par source (`src/app/settings/source-tile/`) |
| Commandes Tauri | enregistrement dans `generate_handler!` (`lib.rs` l. 59) |

## 6. Points d'ancrage dans le code

Éléments existants qu'une évolution des métadonnées toucherait (liste
factice, sans implication de conception) :

- `src-tauri/src/sql.rs` : `create_structure()` (l. 47), `apply_migrations()`
  (l. 130), `insert_channel()`, `search()` (l. 454), `get_keywords_sql()`
  (l. 894), et les mapping de lignes (`row_to_channel`, `row_to_group`,
  `season_row_to_channel`, `row_to_custom_channel`).
- Les **7 constructeurs de `Channel`** à mettre à jour si la structure change :
  `row_to_channel`, `row_to_group`, `season_row_to_channel`,
  `row_to_custom_channel` (`sql.rs`), `get_channel_from_lines` (`m3u.rs`),
  `watch_self` et `share_restream` (`restream.rs`), `convert_xtream_live_to_channel`
  et `episode_to_channel` (`xtream.rs`).
- `src-tauri/src/types.rs` : structs `Channel` et `Settings`.
- `src-tauri/src/settings.rs` : nouveaux réglages via le pattern existant.
- `src-tauri/src/lib.rs` : commandes Tauri + `generate_handler!` (l. 59).
- `src/app/models/channel.ts`, `src/app/models/settings.ts`,
  `src/app/models/sortType.ts` : miroirs frontend.
- `src/app/settings/` : champs de réglages ; `src/app/channel-tile/` : affichage.
- `src-tauri/tauri.conf.json` : aucune permission système requise pour des appels
  HTTPS (ils passent par `reqwest` côté Rust, comme `xtream.rs`).

## 7. Compilation (constats du dépôt)

- **Rust ≥ 1.91.1**, édition 2024 (`src-tauri/Cargo.toml`).
- **pnpm 10** (`packageManager` de `package.json`), Angular 17, Tauri 2.9.
- Linux : dépendances Tauri `libwebkit2gtk-4.1-dev` etc. ; **`mpv` requis au
  runtime** (déclaré en dépendance deb/rpm de `tauri.conf.json`, non bundlé).
- Commandes : `pnpm install` → `npm run tauri dev` (dev) ; `npm run build`
  (production, bundling deb/rpm/msi) ; `cd src-tauri && cargo check`
  (vérification rapide) ; `npm test` / `cargo test` (tests).
- L'environnement de travail courant n'a pas la toolchain (ni cargo, ni node) :
  compilation à valider sur la machine de développement.