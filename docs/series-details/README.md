# Fiche série (`/series/:id`) — plan

> Rédigé le 2026-12-07. Statut : **phases 1 à 3 faites** (2026-12-13).

## État (2026-12-13)

- **Phase 1** : `metadata::get_movie_metadata` accepte `SERIE` (`TmdbKind`). Xtream
  `get_series_info` (`fetch_xtream_series_info`, id TMDB lu dans `tmdb`/`tmdb_id`,
  `episode_run_time` → `runtime`), puis TMDB `tv/{id}` (direct) ou `search/tv` (scoring
  inchangé). `season_count` = saisons ayant des épisodes chez le fournisseur, sinon
  `number_of_seasons` TMDB. Migration **n°15** (et non 14, déjà prise par `language`).
  `restore_movie_data` rattache les séries par `url`.
- **Phase 2** : route `/series/:id` → `MovieDetailsComponent`, mode déduit du `media_type`
  (`isSeries`) plutôt que de `route.data`. Bouton « Episodes » : `get_episodes` puis
  `memory.PendingNode`, ouvert par `HomeComponent` après son premier chargement (Échap
  dans les saisons revient à la recherche d'avant, pas à la fiche). Les puces de version
  restent (une série par langue) : « Episodes » ouvre la version choisie.
- **Phase 3** : commande `get_series_episodes(channelId)` (`xtream::get_series_episodes`
  → `get_episodes` puis `sql::get_series_episodes`) : toutes les saisons et leurs épisodes
  non masqués, **sans pagination** (`search` est limité à 36 résultats par page, trop peu
  pour une saison d'anime). Saisons sans épisode omises, « Uncategorized » en dernier.
  Section « Episodes » de la fiche : puces de saison (`season-N`), liste (`episode-N`) avec
  vignette (image de l'épisode, sinon de la saison), numéro et titre nettoyé
  (`episodeTitle` : la partie après `S01E02`, sinon « Episode N »). Clic → `play` (les
  épisodes suivants sont ajoutés par `find_all_episodes_after`) ; second clic = Stop.
  Clavier : Gauche/Droite entre saisons, Bas/Haut entre épisodes. Le bouton « Episodes »
  du hero fait défiler jusqu'à la section. `memory.PendingNode` (phase 2) est retiré.
- Corrigé au passage : `xtream_season_to_season` prenait l'`overview` (texte) comme image
  de saison à défaut de couverture.
- **Arbre Saisons → Épisodes de l'accueil retiré** (2026-12-13) : nœuds `Series`/`Season`,
  `Filters.series_id`/`season` (TS et Rust, et leurs branches dans `search`, `bulk_update`,
  `search_hidden`), `search_series`, `media_type` 4 (`SEASON`), commande Tauri
  `get_episodes` (la fonction Rust reste, appelée par `get_series_episodes`),
  `memory.SeriesRefreshed` et `memory.HideChannels`. Le seul nœud de l'accueil est la
  catégorie.
- Non fait : durée par épisode (`info.duration` n'est pas stocké : il faudrait une colonne
  sur `channels`).

## Suivi des épisodes (2026-12-13)

- **Lecture** (`mpv.rs`) : l'IPC de progression est actif pour les épisodes aussi. mpv
  joue l'épisode puis les suivants de la saison ; `poll_watch_progress` lit
  `playlist-pos` pour attribuer position/durée au bon épisode, et date chaque épisode
  atteint (`sql::mark_episode_started` : ligne de progression à 0 si absente +
  `last_watched` de l'épisode **et de la série**). Le frontend n'appelle plus
  `add_last_watched` pour un épisode. Reprise : `--{ --start=X <url> --}` (seul le premier
  fichier reprend ; `--no-resume-playback` reste pour la playlist).
- **Où en est la série** (`series.rs`, `next_episode`) : épisode le plus récemment actif ;
  en cours (≥ 60 s, < 95 %) → le reprendre ; à peine lancé → le relancer ; terminé →
  le suivant, ou série terminée (`finished`) après le dernier. Un épisode vu avant ce
  suivi (`last_watched` sans progression) compte comme terminé.
- **Accueil** : Continue Watching ajoute une carte par série commencée et non terminée
  (`watched_series`), avec `progress_label` « S1 · E3 » sous l'affiche et la barre de
  l'épisode en cours ; tri commun avec les films par date d'activité. History : plus
  d'épisodes ; une série n'y figure qu'une fois terminée (`history_finished_condition`).
  Le plafond de 36 entrées de `add_last_watched` ne compte plus les épisodes.
- **Fiche série** : bouton principal « Resume S1 · E3 » / « Play S1 · E4 » / « Watch
  again S1 · E1 », bouton « Episodes » secondaire. La saison de l'épisode proposé est
  sélectionnée à l'ouverture ; épisodes : barre de progression, ✓ si vus, « Resume » /
  « Up next » sur l'épisode proposé. La liste est rechargée à la fermeture de mpv.
- **Refresh de source** : `wipe` supprime les épisodes (réimportés seulement à
  l'ouverture d'une série). Leur historique est archivé par URL dans
  `episode_watch_archive` (migration n°17, qui date aussi les séries d'après leurs
  épisodes déjà vus), puis `utils::refresh_source` réimporte les séries concernées
  (`xtream::restore_watched_series`) et `insert_episodes` rattache l'archive.
- Limites : URL d'épisode changée (identifiants du compte modifiés) = historique perdu ;
  séries M3U non concernées (`M1`).
> S'appuie sur la fiche film : [`../movie-details/README.md`](../movie-details/README.md).

## 0. Constat

- Cliquer sur une série Xtream (`media_type = SERIE`) appelle `get_episodes`, puis entre
  dans l'arbre Saisons → Épisodes de l'accueil (`SetNode`). Aucun synopsis n'est affiché.
- `get_series_info` (Xtream) renvoie déjà un objet `info` (`plot`, `cast`, `director`,
  `genre`, `releaseDate`, `rating`, `backdrop_path`, `youtube_trailer`,
  `episode_run_time`, parfois `tmdb`). `xtream::XtreamSeries` ne désérialise que
  `seasons` et `episodes` : **la fiche est reçue puis jetée**.
- `metadata::get_movie_metadata` refuse tout ce qui n'est pas `MOVIE` (`bail!`).
- Une série Xtream n'a **pas de `stream_id`** : `url` = `series_id`. `restore_movie_data`
  ne rattache que des `MOVIE` (par `stream_id` ou par nom).

**Périmètre** : séries Xtream uniquement. Les séries M3U sont aujourd'hui des films
(`M1` du backlog) : elles en profiteront quand `M1` sera traité.

## 1. Choix d'interface (recommandé)

Une **page de détail `/series/:id`** symétrique de `/movie/:id` : backdrop, affiche,
synopsis, note, genres, casting, créateurs, nombre de saisons, bande-annonce. Puis, en
phase 3, la liste des épisodes **dans la page** (puces de saison + liste d'épisodes).

Alternative écartée : un bandeau de synopsis au-dessus de la grille des saisons de
l'accueil. C'est moins de travail, mais l'expérience reste différente de celle des films
et la grille des saisons n'apporte rien.

## 2. Phases

### Phase 1 — Backend métadonnées séries

**Tier Xtream** (`metadata.rs`)
- `fetch_xtream_series_info(source, channel)` : `action=get_series_info&series_id=<url>`.
  Appel indépendant de `get_episodes`, qui court-circuite dès que les épisodes sont en base.
- Réutiliser `xtream_info_to_metadata` : mêmes clés que la VOD, sauf
  `episode_run_time` → `runtime` et `cover` → poster. Exiger un `plot` non vide, comme
  pour les films.
- Si `info.tmdb` (ou `tmdb_id`) est présent et qu'une clé TMDB existe, compléter par
  `tv/{id}` sans passer par la recherche. *Bonus* : faire de même pour les films.

**Tier TMDB**
- Généraliser la recherche avec un `enum TmdbKind { Movie, Tv }` :
  - `search/movie` | `search/tv` ; `movie/{id}` | `tv/{id}` (`append_to_response=credits,videos`) ;
  - `TmdbSearchResult` : `#[serde(alias = "name")]` sur `title`,
    `alias = "original_name"`, `alias = "first_air_date"`. Le scoring
    (`rank_candidates`, `pick_candidate`, seuil 0.5, poster identique) reste le même ;
  - paramètre d'année : `year` (movie) ou `first_air_date_year` (tv).
- `TmdbTvDetails` → `StoredMovieMetadata` : `name`, `original_name`, année de
  `first_air_date`, `episode_run_time[0]` → `runtime`, `created_by[].name` → `director`
  (libellé « Created by » côté UI), `number_of_seasons`, `status`.
- Nom nettoyé : `clean_movie_name` convient (préfixes `EN|`, année). À vérifier sur des
  cas comme `The Office (US)` et `Doctor Who (2005)`, et ajouter des tests.

**Stockage** : réutiliser `movie_metadata`, indexée par `channel_id` (les séries sont des
lignes de `channels`). Migration n°14 (append-only) : `season_count INTEGER`,
`status TEXT`. Le cache de 30 jours s'applique tel quel.

**Rafraîchissement de source** : dans `restore_movie_data`, passer de
`c.media_type = MOVIE` à `IN (MOVIE, SERIE)`. Pour les séries, rattacher par `url`
(`series_id`, stable) : il faut conserver `url` dans la table temporaire de `wipe`.
`watch_progress` ne change pas (pas de progression au niveau de la série).

**Commande** : `get_movie_metadata` accepte `SERIE` et choisit le traitement selon
`media_type`. `MovieMetadata` gagne `kind` (`"movie"` | `"series"`), `season_count` et
`status` (miroir TS dans `models/movieMetadata.ts`). Renommer la commande en
`get_metadata` peut attendre : à noter en dette `D10`.

Tests : parsing d'un `get_series_info` réel (`info` objet, `info: []`, `backdrop_path`
en tableau), scoring sur des résultats `search/tv`, `restore_movie_data` pour une série.

### Phase 2 — Page `/series/:id`

- Route `/series/:id`. Recommandé : **réutiliser `MovieDetailsComponent`** avec un mode
  série (`route.data.kind`), plutôt que dupliquer 370 lignes. Différences :
  - pas de Play/Resume/Restart ni de puces de version de lecture ;
  - bouton principal **« Episodes »** (`playButton` → `episodesButton`, autofocus) ;
  - méta : « N seasons · Ended/Returning », « Created by … » au lieu de « Director » ;
  - Trailer, Favori et Refresh sont conservés.
- Tuile (`ChannelTileComponent.click`) : `SERIE` → `openDetails()` vers `/series/:id`.
  Le contexte est sauvegardé (`MovieContext`) comme pour les films.
- Phase 2 seule : « Episodes » revient à l'accueil et ouvre le nœud série
  (`get_episodes` puis `SetNode`, logique actuelle extraite de `click()` dans un service).
  Échap ramène à l'accueil.

### Phase 3 — Épisodes dans la page

- `get_episodes` au chargement, non bloquant. Puis `search` avec
  `filters.series_id = url` pour les saisons, puis avec `season` pour les épisodes.
- Puces de saison (avec le `overview`/`cover` de `XtreamSeason`, à conserver dans
  `seasons`). Liste des épisodes : numéro, titre, vignette (`info.movie_image`), durée.
  Clic → `play` (avec la playlist des épisodes suivants, comme aujourd'hui).
- Navigation clavier : Haut/Bas entre les épisodes, Gauche/Droite entre les saisons.
  IDs de focus à définir (`season-N`, `episode-N`).
- Ensuite, l'arbre Saisons → Épisodes de l'accueil n'est plus atteint depuis une tuile
  de série. Le conserver pour la vue Hidden et les catégories, ou le retirer : à décider
  après la phase 3.

### Hors périmètre (pistes)

- Synopsis par épisode (`info.plot` des épisodes Xtream, `tv/{id}/season/{n}` TMDB).
- Séries M3U (dépend de `M1`).

## 3. Fichiers touchés

| Phase | Fichiers |
|---|---|
| 1 | `metadata.rs`, `sql.rs` (migration n°14, `upsert`/`get`, `wipe`, `restore_movie_data`), `types.rs`, `lib.rs` (aucune nouvelle commande), `models/movieMetadata.ts` |
| 2 | `app-routing.module.ts`, `movie-details/*`, `channel-tile.component.ts`, `memory.service.ts` |
| 3 | `movie-details/*` (ou un sous-composant `episode-list/`), `xtream.rs` (conserver `overview`/`cover` des saisons) |

Docs à mettre à jour à chaque phase : ce fichier, `architecture.md` (route, migration,
champs), `backlog.md` (M1, nouvelle dette D10), l'index `docs/README.md`.

## 4. Vérification

- `cargo test --lib metadata sql`.
- Série Xtream avec un `plot` → `source=xtream`. Série sans `plot` et clé TMDB →
  `source=tmdb` et la bonne série (comparer l'année de `first_air_date`).
- Rafraîchir la source : la fiche de la série doit rester en cache (pas de nouveau fetch
  dans les logs `[metadata]`).
- Clavier : tuile série → fiche → Episodes → épisode → lecture ; Échap revient à chaque
  niveau.
