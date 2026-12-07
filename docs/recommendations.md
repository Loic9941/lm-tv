# Suggestions de films (carrousel de l'accueil + « Recommended for You »)

> **Référence vivante.** Backend : `src-tauri/src/recommend.rs`. Frontend :
> `src/app/home/hero-banner/` (carrousel) et `HomeComponent.loadRecommendations()`.

## But

Remplacer le hero décoratif (redesign phase 4 : premier élément de Continue Watching, nom
brut, non cliquable) par un **carrousel de films suggérés** : backdrop TMDB en fond, affiche,
titre nettoyé, année · note · genres · durée, résumé, boutons **Play** et **More info**. Un
clic sur la bannière ouvre la fiche `/movie/:id`. Les mêmes suggestions alimentent la rangée
**Recommended for You**, placée après Continue Watching.

## Algorithme (`recommend.rs`)

Heuristique locale, sans service externe ni nouvelle table.

1. **Catalogue** : les films (`media_type = MOVIE`, ni `series_id` ni `episode_num`), visibles,
   des sources données. Les noms du type `S07 E15` sont écartés : ce sont des épisodes M3U
   classés à tort comme films (backlog M1).
2. **Profil** : jusqu'à 60 films « engagés » (vus `last_watched`, en cours `watch_progress`
   ≥ 60 s, ou favoris), du plus récent au plus ancien, une fois par film (versions
   regroupées par `variant_group`). Un favori pèse 2, les autres 1. Sont comptés :
   - la **langue** : préfixe de la catégorie (`FR| ACTION`), sinon du nom (`FR| Jumanji`),
     via `metadata::parse_category_name` (`MULTI` ignoré) ;
   - la **catégorie** (`group_id`) ;
   - les **genres** de la fiche en cache (`movie_metadata.genres`, donc seulement pour les
     films dont la fiche a déjà été chargée).

   Les fréquences sont normalisées (la plus fréquente vaut 1). Sans langue dans
   l'historique (démarrage à froid), la langue TMDB des réglages, sinon celle du système,
   sert de langue préférée.
3. **Candidats** : les films non engagés, une version par film, de préférence dans la langue
   principale du profil (sinon le représentant `variant_group = id`).
4. **Score** = 3 × langue + 2 × catégorie + 2 × meilleur genre commun
   + 0,5 × note TMDB au-dessus de 5 + 0,3 si un backdrop est déjà en cache.
5. **Tirage** : les 200 meilleurs scores, puis un ordre tiré au sort proportionnellement à
   `(score + 0,2)²` (Efraimidis–Spirakis). Les meilleurs films sortent souvent en tête, sans
   que la liste soit figée d'une visite à l'autre.

Commande Tauri : `get_recommendations(sourceIds, limit, language?)`, qui renvoie des `Channel`
(avec `display_name` et le nombre de versions).

## Frontend

- `loadRecommendations()` est appelé par `loadBrowse()`. Le résultat est gardé pour la visite
  (le composant est recréé à chaque retour sur l'accueil). Il n'est recalculé que si les
  sources ou les types de média changent, pour que les rafraîchissements des rangées
  (favori, masquage…) ne remélangent ni la rangée ni le carrousel.
- `loadHero()` demande en parallèle `get_movie_metadata` pour les 10 premiers suggérés et
  garde 6 films, ceux avec backdrop en premier. Un film apparaît dès que sa fiche est
  connue. Sans backdrop, l'affiche floutée sert de fond.
- Le carrousel avance toutes les 9 s, avec un fondu et un léger zoom. Il se met en pause au
  survol ou au focus. Flèches et points permettent de naviguer à la souris.
- **Clavier / télécommande** : le carrousel est la « rangée -1 » du browse
  (`browseFocus.row = -1`). Il reçoit le focus en premier quand on descend du header, ou
  avec Haut depuis la première rangée. Gauche/Droite changent de film, Entrée ouvre la
  fiche, Bas descend vers les rangées.
- Le bouton **Play** lance directement la version suggérée (`play` + `add_last_watched`).
  Pour choisir une autre version, passer par la fiche.
- Pas de suggestions (et donc pas de carrousel) si les films sont exclus des types de média
  affichés.

## Limites connues

- Les genres ne sont connus que pour les films dont la fiche a été ouverte (ou affichée dans
  le carrousel) : le signal s'enrichit avec l'usage.
- Un film masqué ou mis en favori depuis la rangée y reste jusqu'à la prochaine visite de
  l'accueil.
- Les suggestions se limitent au catalogue local : pas de filtrage collaboratif.
  TMDB `/movie/{id}/recommendations` pourrait affiner (« parce que vous avez vu X »), mais
  ses résultats devraient être rapprochés du catalogue.
- Les séries ne sont pas suggérées (fiche série non commencée, voir `series-details/`).
