//! Suggestions de films pour l'accueil (carrousel du hero + rangée
//! « Recommended for You »), voir `docs/recommendations.md`.
//!
//! Heuristique locale, sans service externe : un profil est construit à partir
//! des films vus, en cours ou favoris (langue, catégorie, genres TMDB en cache),
//! puis chaque film non vu du catalogue reçoit un score. Un tirage aléatoire
//! pondéré parmi les meilleurs scores varie les suggestions d'une visite à l'autre.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;
use rusqlite::params_from_iter;

use crate::types::Channel;
use crate::{media_type, metadata, settings, sql};

/// Nombre maximal de films du profil (les plus récents d'abord).
const PROFILE_SIZE: usize = 60;
/// Taille du vivier dans lequel le tirage pondéré est fait.
const POOL_SIZE: usize = 200;

// Poids des signaux dans le score.
const W_LANGUAGE: f64 = 3.0;
const W_GROUP: f64 = 2.0;
const W_GENRE: f64 = 2.0;
const W_RATING: f64 = 0.5;
/// Fiche en cache avec backdrop : le hero peut l'afficher sans appel réseau.
const W_BACKDROP: f64 = 0.3;

/// Un film du catalogue, réduit aux signaux utiles au score.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: i64,
    /// Clé de regroupement des versions (`variant_group`, sinon l'id).
    pub movie_key: i64,
    pub group_id: Option<i64>,
    pub language: Option<String>,
    pub genres: Vec<String>,
    pub rating: Option<f64>,
    pub has_backdrop: bool,
}

/// Film vu / en cours / favori, avec son poids dans le profil.
#[derive(Clone, Debug)]
pub struct Seed {
    pub item: Item,
    pub weight: f64,
}

/// Fréquences normalisées (0..1, la valeur la plus fréquente vaut 1).
#[derive(Debug, Default)]
pub struct Profile {
    languages: HashMap<String, f64>,
    groups: HashMap<i64, f64>,
    genres: HashMap<String, f64>,
    /// Langue préférée (la plus fréquente, ou celle des réglages au démarrage à froid).
    pub main_language: Option<String>,
}

fn normalize<K: std::hash::Hash + Eq>(counts: HashMap<K, f64>) -> HashMap<K, f64> {
    let max = counts.values().cloned().fold(0.0, f64::max);
    if max <= 0.0 {
        return HashMap::new();
    }
    counts.into_iter().map(|(k, v)| (k, v / max)).collect()
}

impl Profile {
    /// `fallback_language` : langue des réglages, utilisée quand l'historique
    /// ne dit rien de la langue (démarrage à froid, noms sans préfixe).
    pub fn build(seeds: &[Seed], fallback_language: Option<&str>) -> Profile {
        let mut languages: HashMap<String, f64> = HashMap::new();
        let mut groups: HashMap<i64, f64> = HashMap::new();
        let mut genres: HashMap<String, f64> = HashMap::new();
        for seed in seeds {
            if let Some(lang) = &seed.item.language {
                *languages.entry(lang.clone()).or_default() += seed.weight;
            }
            if let Some(group) = seed.item.group_id {
                *groups.entry(group).or_default() += seed.weight;
            }
            for genre in &seed.item.genres {
                *genres.entry(genre.clone()).or_default() += seed.weight;
            }
        }
        if languages.is_empty() {
            if let Some(lang) = fallback_language {
                languages.insert(lang.to_uppercase(), 1.0);
            }
        }
        let main_language = languages
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(k, _)| k.clone());
        Profile {
            languages: normalize(languages),
            groups: normalize(groups),
            genres: normalize(genres),
            main_language,
        }
    }

    pub fn score(&self, item: &Item) -> f64 {
        let mut score = 0.0;
        if let Some(lang) = &item.language {
            score += W_LANGUAGE * self.languages.get(lang).copied().unwrap_or(0.0);
        }
        if let Some(group) = item.group_id {
            score += W_GROUP * self.groups.get(&group).copied().unwrap_or(0.0);
        }
        if !item.genres.is_empty() {
            let best = item
                .genres
                .iter()
                .filter_map(|g| self.genres.get(g))
                .cloned()
                .fold(0.0, f64::max);
            score += W_GENRE * best;
        }
        if let Some(rating) = item.rating {
            score += W_RATING * ((rating - 5.0) / 5.0).clamp(0.0, 1.0);
        }
        if item.has_backdrop {
            score += W_BACKDROP;
        }
        score
    }
}

/// Générateur pseudo-aléatoire minimal (xorshift64*), suffisant pour varier
/// les suggestions ; injectable pour des tests déterministes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }

    pub fn from_time() -> Rng {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Rng::new(nanos ^ 0x9E37_79B9_7F4A_7C15)
    }

    /// Flottant dans ]0, 1].
    pub fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((v >> 11) as f64 + 1.0) / (1u64 << 53) as f64
    }
}

/// Classe les candidats : score, vivier des `POOL_SIZE` meilleurs, puis ordre
/// tiré au sort proportionnellement au score (Efraimidis–Spirakis : clé
/// `u^(1/w)`). Les meilleurs films sortent souvent en tête, sans être figés.
pub fn rank(profile: &Profile, candidates: &[Item], limit: usize, rng: &mut Rng) -> Vec<i64> {
    let mut scored: Vec<(f64, &Item)> =
        candidates.iter().map(|item| (profile.score(item), item)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    scored.truncate(POOL_SIZE);
    let mut keyed: Vec<(f64, i64)> = scored
        .into_iter()
        .map(|(score, item)| {
            // Carré : creuse l'écart entre bons et moyens candidats.
            let weight = (score + 0.2).powi(2);
            (rng.next_f64().powf(1.0 / weight), item.id)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    keyed.into_iter().take(limit).map(|(_, id)| id).collect()
}

/// Noms d'épisodes rangés à tort en films (M3U, voir backlog M1) : « S07 E15 ».
fn looks_like_episode(name: &str) -> bool {
    static EPISODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\bS\d{1,2}\s?E\d{1,3}\b").unwrap());
    EPISODE.is_match(name)
}

/// Langue d'un film : préfixe de sa catégorie (« FR| ACTION »), sinon de son
/// nom (« FR| Jumanji »).
fn item_language(name: &str, group_name: Option<&str>) -> Option<String> {
    group_name
        .and_then(|g| metadata::parse_category_name(g).0)
        .or_else(|| metadata::parse_category_name(name).0)
        .filter(|l| l != "MULTI")
}

/// Signaux TMDB/Xtream en cache, par film (`movie_key`).
struct CachedMeta {
    genres: Vec<String>,
    rating: Option<f64>,
    has_backdrop: bool,
}

fn load_cached_metadata(conn: &rusqlite::Connection) -> Result<HashMap<i64, CachedMeta>> {
    let rows = conn
        .prepare(
            r#"
            SELECT COALESCE(c.variant_group, c.id), m.genres, m.rating, m.backdrop_url
            FROM movie_metadata m JOIN channels c ON c.id = m.channel_id
            WHERE m.source != 'none'
            "#,
        )?
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<f64>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?
        .filter_map(Result::ok)
        .map(|(key, genres, rating, backdrop)| {
            let genres = genres
                .unwrap_or_default()
                .split(',')
                .map(|g| g.trim().to_lowercase())
                .filter(|g| !g.is_empty())
                .collect();
            let has_backdrop = backdrop.is_some_and(|b| !b.is_empty());
            (key, CachedMeta { genres, rating, has_backdrop })
        })
        .collect();
    Ok(rows)
}

/// Une ligne de film du catalogue, avant regroupement des versions.
struct Row {
    item: Item,
    name: String,
    favorite: bool,
    last_watched: Option<i64>,
    in_progress: Option<i64>,
}

fn load_movies(conn: &rusqlite::Connection, source_ids: &[i64]) -> Result<Vec<Row>> {
    let placeholders = vec!["?"; source_ids.len()].join(",");
    let group_names: HashMap<i64, String> = conn
        .prepare(&format!("SELECT id, name FROM groups WHERE source_id IN ({placeholders})"))?
        .query_map(params_from_iter(source_ids.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .filter_map(Result::ok)
        .filter_map(|(id, name)| Some((id, name?)))
        .collect();
    let rows = conn
        .prepare(&format!(
            r#"
            SELECT c.id, c.name, c.group_id, c.variant_group, c.favorite, c.last_watched,
                   (SELECT wp.updated_at FROM watch_progress wp
                    WHERE wp.channel_id = c.id AND wp.position_sec >= {min_sec}) AS progress
            FROM channels c
            WHERE c.source_id IN ({placeholders}) AND c.media_type = {movie}
            AND c.series_id IS NULL AND c.episode_num IS NULL
            AND c.url IS NOT NULL AND c.hidden = 0
            "#,
            min_sec = sql::MIN_CONTINUE_SEC,
            movie = media_type::MOVIE,
        ))?
        .query_map(params_from_iter(source_ids.iter()), |r| {
            let id: i64 = r.get(0)?;
            let name: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            let group_id: Option<i64> = r.get(2)?;
            let variant_group: Option<i64> = r.get(3)?;
            Ok(Row {
                item: Item {
                    id,
                    movie_key: variant_group.unwrap_or(id),
                    group_id,
                    language: None,
                    ..Default::default()
                },
                name,
                favorite: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
                last_watched: r.get(5)?,
                in_progress: r.get(6)?,
            })
        })?
        .filter_map(Result::ok)
        .filter(|row| !looks_like_episode(&row.name))
        .map(|mut row| {
            let group_name = row.item.group_id.and_then(|g| group_names.get(&g)).map(String::as_str);
            row.item.language = item_language(&row.name, group_name);
            row
        })
        .collect();
    Ok(rows)
}

/// Sépare le catalogue en profil (films vus, en cours, favoris) et candidats
/// (une version par film non vu, de préférence dans la langue principale).
fn split(rows: Vec<Row>, meta: &HashMap<i64, CachedMeta>, fallback_language: Option<&str>) -> (Profile, Vec<Item>) {
    let mut seeds: Vec<(i64, Seed)> = Vec::new();
    let mut engaged: HashSet<i64> = HashSet::new();
    for row in &rows {
        let recent = row.last_watched.max(row.in_progress);
        if recent.is_some() || row.favorite {
            engaged.insert(row.item.movie_key);
            let weight = if row.favorite { 2.0 } else { 1.0 };
            seeds.push((recent.unwrap_or(0), Seed { item: row.item.clone(), weight }));
        }
    }
    // Les plus récents d'abord ; un film en plusieurs versions ne compte qu'une fois.
    seeds.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen = HashSet::new();
    let seeds: Vec<Seed> = seeds
        .into_iter()
        .map(|(_, s)| s)
        .filter(|s| seen.insert(s.item.movie_key))
        .take(PROFILE_SIZE)
        .map(|mut s| {
            if let Some(m) = meta.get(&s.item.movie_key) {
                s.item.genres = m.genres.clone();
            }
            s
        })
        .collect();
    let profile = Profile::build(&seeds, fallback_language);

    let mut by_movie: HashMap<i64, Item> = HashMap::new();
    for row in rows.into_iter().filter(|r| !engaged.contains(&r.item.movie_key)) {
        let key = row.item.movie_key;
        let prefers = |item: &Item| item.language.is_some() && item.language == profile.main_language;
        match by_movie.get(&key) {
            // Version déjà retenue dans la bonne langue, ou représentant du groupe
            // (`variant_group = id`) face à une version qui n'est pas mieux placée.
            Some(current)
                if prefers(current) || (!prefers(&row.item) && current.id == key) => {}
            _ => {
                by_movie.insert(key, row.item);
            }
        }
    }
    let candidates = by_movie
        .into_values()
        .map(|mut item| {
            if let Some(m) = meta.get(&item.movie_key) {
                item.genres = m.genres.clone();
                item.rating = m.rating;
                item.has_backdrop = m.has_backdrop;
            }
            item
        })
        .collect();
    (profile, candidates)
}

/// Films suggérés, du plus pertinent au moins pertinent (avec une part de hasard).
pub fn get_recommendations(source_ids: Vec<i64>, limit: usize, language: Option<String>) -> Result<Vec<Channel>> {
    if source_ids.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let fallback = settings::get_settings()
        .ok()
        .and_then(|s| s.tmdb_language)
        .filter(|l| !l.is_empty())
        .or(language)
        .and_then(|l| l.split(['-', '_']).next().map(str::to_string));
    let conn = sql::get_conn()?;
    let meta = load_cached_metadata(&conn)?;
    let rows = load_movies(&conn, &source_ids)?;
    let (profile, candidates) = split(rows, &meta, fallback.as_deref());
    let ids = rank(&profile, &candidates, limit, &mut Rng::from_time());
    sql::get_channels_by_ids(&ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, lang: &str, group: i64, genres: &[&str]) -> Item {
        Item {
            id,
            movie_key: id,
            group_id: Some(group),
            language: Some(lang.to_string()),
            genres: genres.iter().map(|g| g.to_string()).collect(),
            ..Default::default()
        }
    }

    fn row(item: Item, name: &str, watched: bool) -> Row {
        Row { item, name: name.to_string(), favorite: false, last_watched: watched.then_some(1), in_progress: None }
    }

    #[test]
    fn episodes_are_detected() {
        assert!(looks_like_episode("EN| The Flash S07 E15"));
        assert!(looks_like_episode("Dark s01e02"));
        assert!(!looks_like_episode("Seven (1995)"));
        assert!(!looks_like_episode("Ocean's Eleven"));
    }

    #[test]
    fn language_comes_from_category_then_name() {
        assert_eq!(item_language("Jumanji", Some("FR| ACTION")).as_deref(), Some("FR"));
        assert_eq!(item_language("EN| Jumanji", None).as_deref(), Some("EN"));
        assert_eq!(item_language("Jumanji", Some("[MULTI-LANG] TOP")), None);
        assert_eq!(item_language("Jumanji", None), None);
    }

    #[test]
    fn profile_prefers_watched_language_group_and_genre() {
        let seeds = vec![
            Seed { item: item(1, "FR", 10, &["action"]), weight: 1.0 },
            Seed { item: item(2, "FR", 10, &["action", "comedy"]), weight: 2.0 },
            Seed { item: item(3, "EN", 20, &["drama"]), weight: 1.0 },
        ];
        let profile = Profile::build(&seeds, Some("en"));
        assert_eq!(profile.main_language.as_deref(), Some("FR"));
        let fr_action = profile.score(&item(4, "FR", 10, &["action"]));
        let en_drama = profile.score(&item(5, "EN", 20, &["drama"]));
        let de_other = profile.score(&item(6, "DE", 30, &["horror"]));
        assert!(fr_action > en_drama, "{fr_action} > {en_drama}");
        assert!(en_drama > de_other, "{en_drama} > {de_other}");
    }

    #[test]
    fn cold_start_uses_fallback_language() {
        let profile = Profile::build(&[], Some("fr"));
        assert_eq!(profile.main_language.as_deref(), Some("FR"));
        assert!(profile.score(&item(1, "FR", 1, &[])) > profile.score(&item(2, "EN", 1, &[])));
    }

    #[test]
    fn rank_favours_high_scores_but_varies() {
        let seeds = vec![Seed { item: item(1, "FR", 10, &[]), weight: 1.0 }];
        let profile = Profile::build(&seeds, None);
        let mut candidates: Vec<Item> = (100..110).map(|id| item(id, "EN", 99, &[])).collect();
        candidates.push(item(200, "FR", 10, &[]));
        let mut first_is_best = 0;
        let mut firsts = HashSet::new();
        for seed in 1..=200 {
            let ids = rank(&profile, &candidates, 5, &mut Rng::new(seed));
            assert_eq!(ids.len(), 5);
            firsts.insert(ids[0]);
            if ids[0] == 200 {
                first_is_best += 1;
            }
        }
        assert!(first_is_best > 150, "best candidate first {first_is_best}/200");
        assert!(firsts.len() > 1, "ranking should not be frozen");
    }

    #[test]
    fn split_excludes_watched_movies_and_picks_preferred_version() {
        // Film 1 (vu, FR) ; film 10 en deux versions : EN (représentant) et FR.
        let mut watched = item(1, "FR", 10, &[]);
        watched.movie_key = 1;
        let mut en = item(10, "EN", 20, &[]);
        en.movie_key = 10;
        let mut fr = item(11, "FR", 10, &[]);
        fr.movie_key = 10;
        let rows = vec![
            row(watched, "FR| Seen", true),
            row(en, "EN| Other", false),
            row(fr, "FR| Autre", false),
        ];
        let (profile, candidates) = split(rows, &HashMap::new(), None);
        assert_eq!(profile.main_language.as_deref(), Some("FR"));
        let ids: Vec<i64> = candidates.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![11]);
    }
}
