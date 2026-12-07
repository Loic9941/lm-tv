# Fiche film (`/movie/:id`)

> Dernière mise à jour : 2026-12-07 — branche `feature/movie-details-phase-1`.
> Problèmes connus et pistes d'amélioration : [`../backlog.md`](../backlog.md).

Cliquer sur un **vrai film** (`media_type = MOVIE`, sans `series_id` ni `episode_num`)
ouvre une fiche (affiche, backdrop, synopsis, note, genres, casting) au lieu de lancer
la lecture. Live, séries et épisodes gardent leur comportement d'avant.

## 1. Phases et état

| Phase | Contenu | Commits / état |
|---|---|---|
| 1 — Backend métadonnées | `clean_movie_name`, résolution Xtream → TMDB, table `movie_metadata` (cache 30 j), commandes `get_movie_metadata`, `get_channel_by_id`, réglage `tmdbApiKey` | `a42c0a2`, puis `85386b1` (décodage TMDB), `4f67fda` (scoring des résultats TMDB) |
| 2 — Page de détail | Route `/movie/:id`, `MovieDetailsComponent`, redirection depuis la tuile, champ clé TMDB dans les réglages | `f0ba58d`, `85386b1` (bouton retour) |
| 3 — Retour au contexte de recherche | Rentrer à l'accueil avec la recherche, les filtres et le tri d'avant | Commité le 2026-12-07 (avec les phases 4–5). Le code ne porte pas le libellé « phase 3 », donc la correspondance reste à confirmer |
| 4 — Progression de lecture | Table `watch_progress`, socket IPC mpv sondé toutes les 5 s, commande `get_watch_progress`, boutons Resume / Restart, barre de progression | Commité le 2026-12-07 |
| 5 — Bande-annonce | Commande `play_trailer` (mpv + yt-dlp), bouton « Play trailer » | Commité le 2026-12-07 |

## 2. Flux de données

```
ChannelTile.click()  ── vrai film ──► openDetails()
   │                                    ├─ memory.MovieContext = copie(memory.currentFilters)
   │                                    └─ router.navigate(/movie/:id)
   ▼
MovieDetailsComponent.load(id)
   ├─ invoke get_channel_by_id
   ├─ invoke get_watch_progress     (non bloquant)
   └─ invoke get_movie_metadata(channelId, refresh, navigator.language)
          │
          ▼  metadata::get_movie_metadata (Rust)
          1. cache movie_metadata si fetched_at < 30 j et même langue  (sauf refresh=true)
          2. source Xtream → get_vod_info&vod_id=<stream_id>
             (repli vod_link=<url> si `info` vide ; exige un `plot`/`overview`)
             si clé TMDB + `tmdb_id` fourni → movie/{id} dans la langue choisie,
             complété par la fiche Xtream (bande-annonce, fond…)
          3. clé TMDB configurée → search/movie (scoring) → movie/{id}?append=credits,videos
          4. sinon résultat minimal source="none" (jamais d'erreur bloquante)
```

Retour (Échap, BrowserBack, bouton ←) : `router.navigate(["/"])` ; `HomeComponent`
consomme `memory.MovieContext` dans son init, restaure `filters`, les cases à cocher des
médias et le texte de recherche, puis le vide.

## 3. Backend — `src-tauri/src/metadata.rs`

### 3.1 Nettoyage du nom (`clean_movie_name`)

0. Retire le préfixe de catégorie du fournisseur. `AR| `, `4K-AR| ` : codes en majuscules
   suivis de `|`. `FR - `, `EN: ` : seulement si le code est dans `CATEGORY_PREFIX_CODES`.
1. Extrait l'année : `(1999)` / `[1999]`, sinon un `19xx|20xx` final isolé.
2. Supprime les groupes entre crochets/parenthèses/accolades (`[MULTI-SUB]`…).
3. Supprime les tags langue (`FRENCH`, `VOSTFR`, `MULTI`, `FR`, `EN`, `AR`…) et qualité
   (`1080P`, `4K`, `X265`, `WEB-DL`, `HDR`…), **uniquement s'ils sont des tokens isolés**.
   Les tags alphabétiques de 3 lettres ou moins ne sont retirés qu'en **MAJUSCULES**, pour
   préserver « Le Dîner **de** cons ». Un tag qui constituerait tout le titre est gardé
   (« IT (2017) »).
4. Normalise espaces et `|`, retire séparateurs et crochets orphelins ; si rien ne reste,
   garde le nom brut.

Le nettoyage **conserve la ponctuation du titre** (« Ocean's Eleven », « Mission:
Impossible ») : seuls les tags retirés disparaissent. Il gère aussi les caractères invisibles
(marques de direction), les noms façon release (`The.Matrix.1999.1080p`) et les titres
entièrement entre crochets (« [REC]² »). Les regex sont compilées une seule fois
(`LazyLock`).

**Affichage** : `display_name(raw)` donne « Titre (année) ». `sql::row_to_channel` le
calcule pour tout canal `MOVIE` ou `SERIE` (champ `Channel.display_name`, non stocké) ; les cartes,
leurs toasts et la fiche sans métadonnées l'affichent. L'infobulle garde le nom brut, et
`name` reste la référence pour la recherche, les rattachements et le libellé de version.
Coût : environ 6 µs par nom en release.

Tests unitaires : `cargo test --lib metadata`.

### 3.2 Choix du résultat TMDB (`tmdb_search_movie`, `rank_candidates`, `pick_candidate`)

Le score d'un candidat se calcule ainsi :
`similarité titre (Levenshtein normalisé, meilleur de title/original_title, +0.15 si tous
les tokens de la requête sont présents) ± 0.25 selon l'année + popularité/5000 (≤ 0.1,
uniquement sans année)`.

Un candidat n'est retenu que si sa **similarité de titre est d'au moins
`MIN_TITLE_SIMILARITY` (0.5)**. Sinon, la fiche reste « no metadata » : mieux vaut pas de
fiche qu'une fausse. Les recherches s'enchaînent jusqu'au premier candidat valide :
1. langue de l'utilisateur, avec l'année (si présente dans le nom) ;
2. langue de l'utilisateur, sans année ;
3. `en`, sans année. Les titres TMDB sont localisés : un nom IPTV anglais d'un film
   étranger ne correspond ni au titre fr ni au titre original.

**Logs** (console, préfixe `[metadata]`) : nom brut → requête nettoyée, puis pour chaque
recherche les 5 meilleurs candidats (score, similarité, id, titre localisé / original, année)
et le choix final. La clé API est retirée des erreurs (`without_url`).

La migration n°12 vide les fiches TMDB en cache, construites avec l'ancien matching.

### 3.3 Langue

Réglage `tmdbLanguage` (Settings → « TMDB language » : Auto, English, Français, Español,
Deutsch, Italiano, Português). `resolve_tmdb_language` prend le réglage, sinon (« auto »
ou absent) `navigator.language` envoyé par le frontend. `map_tmdb_language` garde le code
primaire s'il est dans `TMDB_LANGUAGES` (fr, en, it, es, de, pt, ru, zh, ja, ar, hi, ko),
sinon `en`.

La langue est stockée dans `movie_metadata.language` (migration n°14).
`cache_matches_language` : une fiche dans une autre langue est refaite à l'ouverture
suivante. Les fiches Xtream brutes (`language` NULL) restent valables, sauf si elles ont
un `tmdb_id` et qu'une clé est configurée : elles sont alors localisées via TMDB.
Les anciennes fiches TMDB (sans langue) sont refaites à la demande.

### 3.4 Tables

- `movie_metadata` (PK `channel_id`) : `source` (`xtream`/`tmdb`), `tmdb_id`, titres, année,
  `overview`, `rating` (0..10, `rating_5based × 2` pour Xtream), `genres` (CSV), `runtime`
  (minutes), `cast_json` (JSON `CastMember[]`), `director`, URLs poster/backdrop,
  `trailer_key`/`trailer_site`, `fetched_at`.
- `watch_progress` (PK `channel_id`) : `position_sec`, `duration_sec`, `updated_at`.

Ces deux tables sont indexées par `channel_id`, alors qu'un refresh de source réinsère
les canaux avec de nouveaux ids, parfois réutilisés. `sql::wipe` les copie donc dans des
tables temporaires et `sql::restore_movie_data` les rattache aux nouveaux canaux, par
`stream_id` (Xtream) ou par nom (M3U). Une nouvelle table liée à un film doit être ajoutée à
`MOVIE_DATA_TABLES` et à `restore_movie_data`.

Deux structs pour les métadonnées : `StoredMovieMetadata` (ligne SQL) et `MovieMetadata`
(renvoyée au frontend, genres en tableau, cast désérialisé, poster de repli = image du canal).

## 4. Progression de lecture (phase 4) — `src-tauri/src/mpv.rs`

- Activée uniquement pour les vrais films (`is_true_movie`).
- mpv est lancé avec `--input-ipc-server=<data_dir>/lm-tv-mpv-<pid>-<channel_id>-<n>.sock`
  (Windows : named pipe `\\.\pipe\lm-tv-mpv-<pid>-<id>-<n>`). La connexion passe par `connect_ipc`
  (variantes `#[cfg(unix)]` / `#[cfg(windows)]`).
- `poll_watch_progress` : toutes les 5 s, `get_property time-pos` et `duration`
  (timeout 2 s par requête), puis `upsert_watch_progress`. Au-delà de 95 %, la position
  est figée à la durée (film considéré terminé).
- La tâche a son propre `progress_token`, annulé **dès que mpv se termine** (fermeture,
  erreur ou `cancel_play`). Ensuite, le socket est supprimé. Sans cela, `play()` ne rend
  jamais la main.
- Requêtes avec `request_id`. Si mpv ne répond pas ou renvoie `property unavailable`
  pendant l'ouverture du flux, le tick est sauté sans erreur.
- **La reprise effective est faite par mpv** (`--save-position-on-quit`, fichiers
  *watch_later*), pas par `watch_progress`. `watch_progress` sert à **l'affichage** :
  libellé Resume, « from HH:MM:SS », barre de progression. « Restart » passe
  `startFromSec: 0` (→ `--start=0`).

## 5. Bande-annonce (phase 5)

`play_trailer(url, title)` lance mpv sur `https://www.youtube.com/watch?v=<trailer_key>`
(résolu par yt-dlp), sans historique, sans IPC ni reprise. Le bouton n'apparaît que si
`trailer_site == "YouTube"`. Pour arrêter la lecture, on ferme la fenêtre mpv : `cancel_play`
ne l'interrompt pas.

## 6. Frontend — `src/app/movie-details/`

- `load()` : canal → progression (non bloquant) → métadonnées. Si l'id correspond à un épisode,
  la page affiche une erreur.
- Actions : Play/Resume (`play`), Restart (`playFromStart`), tous deux via `startPlayback`,
  qui recharge la progression quand mpv se ferme. Aussi : Play trailer, Favori (toast
  « updates on reload »), Refresh (`refresh: true`, ignore le cache).
- Repli d'images : `posterUrl` vaut le poster, sinon l'image du canal, sinon une icône SVG.
  `backdropUrl` vaut le backdrop, sinon l'image du canal. En cas d'erreur de chargement,
  `showPoster` / `showBackdrop` passent à `false`.
- `metadataError` est vrai quand `source == "none"` ou en cas d'exception : la page affiche
  alors l'état « no metadata », et la lecture reste possible.
- Modèles : `models/movieMetadata.ts`, `models/watchProgress.ts` (miroirs de `types.rs`).

## 6 bis. Versions (langues/qualités)

Un film proposé en plusieurs versions (même affiche, voir `architecture.md` §3.1) n'a
qu'une carte et qu'une fiche :
- **carte** : pastille « libellé + nombre » ; son menu change la version représentée ;
- **fiche** : puces « Version » sous les genres ; la version choisie est celle de
  Play/Restart. Puces verrouillées pendant la lecture (Stop vise la version lancée) ;
- favori, progression et métadonnées sont **communs au film**. Si la progression vient
  d'une autre version, Resume passe `--start=<position>`, car la reprise de mpv est indexée
  par URL ;
- TMDB : si l'image du canal est une affiche TMDB, le candidat qui a **la même affiche**
  l'emporte (+1 au score, seuil de titre ignoré). Cela départage les homonymes
  (« Hunger » 2008 / 2023) et les titres traduits sans rapport.

Hors périmètre (prévu plus tard) : mémoriser la langue choisie, suggérer une langue
préférée, regrouper entre sources, séries.

## 7. Réglage

`tmdbApiKey` (page Settings). Sans clé, seules les sources Xtream fournissent une fiche.
`tmdbLanguage` : langue des fiches TMDB (voir §3.3), « auto » par défaut.
La clé part en query string (`api_key=`), au format TMDB v3.

## 8. Vérifier une modification

- `cd src-tauri && cargo test --lib` (tests `metadata::tests`, `sql::tests_movie_data`)
- Film Xtream : la fiche doit avoir `source=xtream`. Film M3U avec une clé TMDB : `source=tmdb`.
  Sans clé : état « no metadata », et Play doit fonctionner.
- Lancer la lecture, attendre plus de 5 s puis quitter. En revenant sur la fiche, on doit
  voir « Resume from … » et la barre de progression, sans recharger la page.
- Rafraîchir la source : la fiche et la progression doivent rester sur le même film.
- Échap sur la fiche : retour à l'accueil avec la recherche et les filtres d'avant.
