# Backlog technique — problèmes connus

> Issu de la revue de code du 2026-12-07 (branche `feature/movie-details-phase-1`, y compris
> les changements non commités des phases 4 et 5). Chaque entrée : fichier, constat, impact,
> piste de correction. Retirer une entrée une fois corrigée (et citer le commit).
>
> Priorité : **P1** = bug visible ou données incorrectes · **P2** = robustesse ou plateforme ·
> **P3** = dette, lisibilité.

## Bugs

### B5 — P2 · `Restart` (`--start=0`) n'est peut-être pas prioritaire sur la reprise mpv
On passe à la fois `--save-position-on-quit` et `--start=0`. Selon les versions de mpv,
la position du fichier *watch_later* peut l'emporter sur `--start`. **À vérifier
manuellement** avec la version de mpv cible.
**Piste** : ajouter `--no-resume-playback` quand `start_from_sec` est fourni.

### B6 — P2 · Deux sources de vérité pour la reprise
L'UI affiche « Resume » d'après `watch_progress`, mais c'est mpv qui reprend, d'après ses
fichiers *watch_later* indexés par URL. Les deux peuvent diverger : fichiers watch_later
purgés, URL modifiée au refresh, progression écrite avant la sortie de mpv, etc.
**Piste** : faire de `watch_progress` la seule source. Passer `--start=<position_sec>` pour
Resume et `--no-resume-playback` pour les vrais films.

### M1 — P1 · Les épisodes de séries M3U sont traités comme des films
Dans la source M3U de test, environ 90 % des entrées `media_type = MOVIE` sont des épisodes
(`EN| The Flash S07 E15`). `m3u::get_media_type` classe en film toute URL `.mp4`/`.mkv`.
Ces épisodes ouvrent donc la fiche film et sont cherchés comme films sur TMDB, ce qui donne
des correspondances absurdes ou « no metadata ».
**Piste** : détecter `S\d+ ?E\d+` à l'import M3U pour regrouper en séries
(`series_id`/`season_id`/`episode_num`, comme Xtream). À défaut, ne pas ouvrir la fiche pour
ces noms, ou chercher via TMDB `search/tv` en retirant `SxxEyy`.

### V1 — P3 · Versions : limites connues (v1)
- La vue **Hidden** liste chaque version d'un film masqué (pas de regroupement).
- La pastille de version des cartes n'est pas accessible au clavier (`tabindex=-1`, pour ne
  pas casser la navigation des tuiles). Les puces de la fiche, elles, le sont.
- Regroupement par source uniquement : un même film dans deux sources reste en deux cartes.
- Le choix de version n'est ni mémorisé ni suggéré (langue préférée) : évolution prévue.

## Robustesse

### R2 — P2 · Les identifiants peuvent finir dans les logs (TMDB : corrigé pour la recherche)
`log::log(format!("{e:?}"))` sur une `reqwest::Error` inclut l'URL, donc `api_key=…`. Les
identifiants Xtream (`username`/`password` dans l'URL) ont le même problème, déjà présent
avant cette branche.
**Piste** : `e.without_url()` avant de logger, ou envoyer la clé TMDB en en-tête
(`Authorization: Bearer` avec un token v4).

### R4 — P3 · La bande-annonce ne peut pas être annulée
`play_trailer` n'a pas de token, donc `cancel_play` ne l'arrête pas. Il faut fermer la
fenêtre mpv. (La fiche film gère désormais Play/Stop, voir « Corrigé ».)

## Dette / lisibilité

- **D2 — P3** · Dans `metadata.rs`, le tier TMDB re-sérialise `cast_json` d'un aller-retour
  sans effet (l. ~783), et le `match` `Some(value @ Value::Object(_)) => value, Some(other) => other`
  ne sert à rien.
- **D3 — P3** · Chaînes magiques `"xtream"` / `"tmdb"` / `"none"` pour `source`, dupliquées
  entre Rust et TS. Un enum serde (`#[serde(rename_all = "lowercase")]`) les remplacerait.
- **D4 — P3** · Le seuil « terminé » `0.95` est défini deux fois : `FINISHED_RATIO` en Rust
  (désormais utilisé aussi par `sql.rs`) et une valeur en dur dans `progressRatio` en TS.
- **D6 — P3** · `MemoryService` mélange `currentFilters` (camelCase) et `MovieContext`
  (PascalCase, comme le reste du service). `currentFilters` est une **référence** vers
  l'objet `filters` du Home, qui est muté ensuite. La copie faite dans `openDetails` est donc
  indispensable : à documenter, ou faire une copie défensive côté Home.
- **D7 — P3** · Les commentaires de code citent des numéros de phase (« phase 4 ») : les garder
  synchronisés avec [`movie-details/README.md`](movie-details/README.md).
- **D10 — P3** · Les séries passent par `get_movie_metadata`, `movie_metadata`,
  `StoredMovieMetadata`/`MovieMetadata` et `MovieDetailsComponent` : noms trompeurs.
  Renommer (`get_metadata`, `TitleDetailsComponent`…) quand la phase 3 des séries sera faite.
- **D8 — P3** · `stalker.rs` est vide. Il y a aussi 3 warnings `unused import` dans les tests
  (`m3u.rs`).

## Corrigé

- **D11** (2026-12-13) · L'arbre Saisons → Épisodes de l'accueil, devenu inaccessible
  avec la fiche série, est retiré. Voir [`series-details/README.md`](series-details/README.md).
- **R3** (2026-12-07) · La langue fait désormais partie du cache de métadonnées
  (`movie_metadata.language`, migration n°14), avec un réglage « TMDB language ».
  Voir [`movie-details/README.md`](movie-details/README.md) §3.3.

Corrections du 2026-12-07, sur la branche `feature/movie-details-phase-1`, commitées
ensemble le 2026-12-07 :

- **B1** · Les caches par `channel_id` se rattachaient au mauvais film après un refresh.
  Désormais, `sql::wipe` copie `movie_metadata` et `watch_progress` dans des tables
  temporaires. `sql::restore_movie_data` les rattache ensuite aux nouveaux ids, par
  `stream_id` puis par nom. `delete_source` et `delete_custom_channel` suppriment les lignes
  liées. La migration n°11 vide le cache de métadonnées et supprime la progression
  orpheline. Tests : `sql::tests_movie_data`.
- **B2** · `get_vod_info` envoie maintenant `vod_id`. Le repli `vod_link` est tenté si `info`
  est vide ou n'est pas un objet.
- **B3** · `youtube_trailer` est lu dans `info`, avec repli sur la racine. Les URLs sont
  ramenées à une clé (`youtube_key`). `backdrop_path` peut être un tableau.
- **B4** · L'IPC passe par `connect_ipc`, qui a une variante `#[cfg(unix)]` (UnixStream) et
  une variante `#[cfg(windows)]` (named pipe `\\.\pipe\…`). Ce n'est **pas encore compilé
  sous Windows** : à valider en CI ou sur une machine Windows.
- **F1** · La fiche recharge la progression quand mpv se ferme (`startPlayback`).
- **P1 · La lecture d'un film ne se terminait jamais côté app.** Le sondage IPC ne s'arrêtait
  qu'avec `cancel_play` : quand on fermait mpv, `play()` ne rendait jamais la main. Effets :
  erreurs mpv (ex. connexion refusée par le fournisseur) jamais affichées, tuile bloquée en
  « starting » (le clic suivant appelait `cancel_play` → erreur), un sondeur qui fuit à chaque
  lecture. Désormais, `progress_token` est annulé dès que mpv se termine.
- **R1** · `read_ipc_property` envoie un `request_id`. Une réponse `property unavailable` ou
  un mpv muet (ouverture du flux) donne `None` sans erreur dans le log. Tests :
  `mpv::tests_ipc`.
- **D9** · Le socket IPC est unique par lancement (`lm-tv-mpv-<pid>-<channel>-<n>`).
- **R4 (fiche)** · Pendant la lecture, Play devient Stop (`cancel_play`). On ne peut plus
  lancer deux mpv du même film depuis la fiche.

- **Décodeur manquant = échec silencieux.** mpv fermait sa fenêtre (vidéo HEVC non décodable)
  mais continuait en audio seul. Désormais, `run_mpv` surveille stdout, tue mpv et l'app
  affiche un toast explicite (évènement `mpv_decoder_error`). La duplication de la lecture
  d'erreur entre `play` et `play_trailer` a disparu (ex-D5). Tests : `mpv::tests_decoder`.

- **D1** · Les regex de `clean_movie_name` sont des `LazyLock` (le nettoyage sert aussi à
  l'affichage des cartes).

## Pistes fonctionnelles (non commencées)

- Rangée « Continue Watching » alimentée par `watch_progress` (aujourd'hui, l'historique
  `last_watched` sert de substitut ; cf. redesign phase 4).
- Fiches pour les séries Xtream (`get_series_info`) et TMDB TV : plan dans
  [`series-details/README.md`](series-details/README.md).
- Préchargement des métadonnées en tâche de fond (affiche et note sur les cartes).
- Slot « Recommended for You » réservé par le redesign, non affiché.
