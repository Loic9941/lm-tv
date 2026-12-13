use std::sync::LazyLock;
use std::time::Duration;

use crate::log;
use crate::media_type;
use crate::settings;
use crate::source_type;
use crate::sql;
use crate::types::{CastMember, Channel, MovieMetadata, Source, StoredMovieMetadata};
use crate::xtream::build_xtream_url;
use anyhow::{Context, Result};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;

const TMDB_BASE_URL: &str = "https://api.themoviedb.org/3";
const TMDB_IMAGE_BASE_URL: &str = "https://image.tmdb.org/t/p";
const CACHE_TTL_SECONDS: i64 = 30 * 24 * 60 * 60; // 30 days
const HTTP_TIMEOUT_SECONDS: u64 = 10;

pub struct CleanedName {
    pub title: String,
    pub year: Option<u16>,
}

/// Remove `tag` when it appears as a standalone token (separated by spaces,
/// `|`, `,`, `-`, `.` or `_`).
///
/// Les tags alphabétiques courts (≤ 3 lettres : `DE`, `EN`, `ES`, `IT`…) ne
/// sont retirés qu'en **majuscules**. Sinon, des mots de titres disparaîtraient
/// (« Le Dîner de cons », « Il était une fois en Amérique »). Les autres tags
/// (`FRENCH`, `1080p`, `x264`…) sont insensibles à la casse.
fn strip_standalone_token(working: &str, tag: &str) -> String {
    let upper_tag = tag.to_uppercase();
    let case_sensitive = tag.chars().count() <= 3 && tag.chars().all(|c| c.is_alphabetic());
    let is_token_char = |c: char| c.is_alphanumeric() || c == '-';
    // Seuls les tokens retirés disparaissent : la ponctuation du titre
    // (« Ocean's Eleven », « Mission: Impossible ») est conservée pour l'affichage.
    let mut result = String::with_capacity(working.len());
    let mut token = String::new();
    let flush = |token: &mut String, result: &mut String| {
        let matches = if case_sensitive {
            *token == upper_tag
        } else {
            token.to_uppercase() == upper_tag
        };
        if !matches {
            result.push_str(token);
        }
        token.clear();
    };
    for c in working.chars() {
        if is_token_char(c) {
            token.push(c);
        } else {
            flush(&mut token, &mut result);
            result.push(c);
        }
    }
    flush(&mut token, &mut result);
    result
}

/// Sigles gardés en majuscules quand un nom de catégorie est remis en casse normale.
const CATEGORY_ACRONYMS: &[&str] = &[
    "USA", "UK", "US", "TV", "HD", "FHD", "UHD", "SD", "4K", "3D", "VIP", "PPV", "VOD", "VOSTFR",
    "ESPN", "HBO", "BBC", "CNN", "NBA", "NFL", "NHL", "MLB", "UFC", "WWE", "MMA", "F1", "MBC",
    "OSN", "DAZN", "BEIN", "AMC", "TNT", "TF1", "RAI", "ITV", "BT", "CBS", "NBC", "ABC", "FOX",
    "MTV", "DSTV", "RTL", "SFR", "TRT", "ATV", "UEFA", "FIFA", "IPTV", "LGBT", "LGBTQ", "DC",
    "XXX", "VF", "VO", "VOST", "EN", "FR", "IT", "ES", "DE", "AR", "TR", "NL", "PT", "IN",
];

/// Découpe un nom de catégorie fournisseur en (langue/région, nom lisible) :
/// - `[FR] RECEMENT AJOUTER` → (`FR`, « Recement Ajouter ») ;
/// - `EU | SPAIN SPORTS` → (`EU`, « Spain Sports ») ;
/// - `[MULTI-LANG] TOP 2026` → (`MULTI`, « Top 2026 »).
/// Le nom n'est remis en casse normale que s'il est entièrement en majuscules.
pub fn parse_category_name(raw: &str) -> (Option<String>, String) {
    static BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*\[([^\]]{1,12})\]\s*[|:-]?\s*(.+)$").unwrap());
    static PIPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*([\p{Lu}0-9/+&-]{1,6}(?: [\p{Lu}0-9]{1,3})?)\s*\|\s*(.+)$").unwrap());
    let trimmed = raw.trim();
    let (tag, rest) = if let Some(caps) = BRACKET.captures(trimmed) {
        (Some(caps[1].trim().to_string()), caps[2].to_string())
    } else if let Some(caps) = PIPE.captures(trimmed) {
        (Some(caps[1].trim().to_string()), caps[2].to_string())
    } else {
        (None, trimmed.to_string())
    };
    let tag = tag.map(|t| {
        let upper = t.to_uppercase();
        if upper.starts_with("MULTI") { "MULTI".to_string() } else { upper }
    });
    let rest = rest.trim();
    let display = if rest.chars().any(char::is_lowercase) {
        rest.to_string()
    } else {
        title_case_category(rest)
    };
    (tag, if display.is_empty() { trimmed.to_string() } else { display })
}

/// « RECEMENT AJOUTER » → « Recement Ajouter », en gardant sigles et tokens
/// numériques (« USA HULU » → « USA Hulu », « (4K&1080P) » inchangé).
fn title_case_category(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let core: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            if core.is_empty()
                || core.chars().any(|c| c.is_ascii_digit())
                || CATEGORY_ACRONYMS.contains(&core.as_str())
            {
                return word.to_string();
            }
            let mut out = String::with_capacity(word.len());
            let mut first = true;
            for c in word.chars() {
                if c.is_alphabetic() {
                    if first {
                        out.extend(c.to_uppercase());
                        first = false;
                    } else {
                        out.extend(c.to_lowercase());
                    }
                } else {
                    // « SCI-FI » → « Sci-Fi », « D'ACTION » → « D'action »
                    if c == '-' || c == '/' || c == '(' || c == '&' {
                        first = true;
                    }
                    out.push(c);
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Codes langue/pays utilisés comme préfixe de catégorie par les fournisseurs
/// (« AR| Titre », « FR - Titre », « EN: Titre »).
const CATEGORY_PREFIX_CODES: &[&str] = &[
    "AR", "FR", "EN", "UK", "US", "DE", "IT", "ES", "PT", "BR", "NL", "BE", "TR", "RU", "PL",
    "IN", "PK", "KR", "JP", "CN", "AF", "AL", "GR", "RO", "SE", "NO", "DK", "FI", "CA", "QC",
    "MA", "DZ", "TN", "EG", "LB", "IR", "IL", "EX", "VOD", "MULTI", "4K", "HD", "FHD", "UHD",
];

/// Retire un préfixe de catégorie en tête de nom :
/// - `XX| Titre` / `4K-AR| Titre` : codes courts en majuscules suivis de `|` ;
/// - `FR - Titre` / `EN: Titre` : uniquement pour un code connu, pour ne pas
///   couper un vrai titre (« Mission - Impossible »).
pub fn strip_category_prefix(working: &str) -> String {
    static PIPE_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:[A-Z0-9+]{1,4}\s*[-_ ]\s*){0,2}[A-Z0-9+]{1,4}\s*\|\s*").unwrap()
    });
    static CODE_PREFIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*([\p{L}0-9+]{2,5})\s*[-:]\s+").unwrap());
    let mut result = PIPE_PREFIX.replace(working, "").to_string();
    if let Some(caps) = CODE_PREFIX.captures(&result) {
        let code = caps[1].to_uppercase();
        if CATEGORY_PREFIX_CODES.contains(&code.as_str()) {
            result = result[caps[0].len()..].to_string();
        }
    }
    if result.trim().is_empty() {
        working.to_string()
    } else {
        result
    }
}

/// Tags de version reconnus dans un nom (affichés dans le sélecteur de version).
const VARIANT_TAGS: &[&str] = &[
    "MULTI-SUB-AUDIO", "MULTI-SUB", "MULTISUB", "MULTI", "VOSTFR", "VOSTF", "VFQ", "VFF", "VF",
    "VO", "SUB", "SUBBED", "DUB", "DUBBED", "4K", "UHD", "FHD", "HDR", "3D",
];

/// Libellé court d'une version : codes du préfixe de catégorie (« AR », « 4K ·
/// AR ») puis tags reconnus dans le nom (« MULTI-SUB », « 4K »…). Sans rien de
/// reconnaissable : « Original ».
pub fn variant_label(name: &str) -> String {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*((?:[A-Z0-9+]{1,4}\s*[-_ ]\s*){0,2}[A-Z0-9+]{1,4})\s*\|").unwrap()
    });
    let mut parts: Vec<String> = Vec::new();
    let mut push = |part: String| {
        if !parts.contains(&part) {
            parts.push(part);
        }
    };
    let rest = match PREFIX.captures(name) {
        Some(caps) => {
            caps[1]
                .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .for_each(|t| push(t.to_uppercase()));
            &name[caps[0].len()..]
        }
        None => name,
    };
    for token in rest.split(|c: char| !(c.is_alphanumeric() || c == '-')) {
        let upper = token.to_uppercase();
        if VARIANT_TAGS.contains(&upper.as_str()) && (token.len() > 3 || token == upper) {
            push(upper);
        }
    }
    if parts.is_empty() {
        "Original".to_string()
    } else {
        parts.join(" · ")
    }
}

pub fn clean_movie_name(raw: &str) -> CleanedName {
    static BRACKET_YEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\[(]\s*((?:19|20)\d{2})\s*[\]\)]").unwrap());
    static BRACKET_GROUP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\[\(\{][^\]\)\}]*[\]\)\}]").unwrap());
    static PIPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\|\s*").unwrap());
    // Séparateurs orphelins laissés par un tag retiré (« Titre - - », « Titre , »).
    static ORPHAN_SEPARATORS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\s[-_.,]+)(\s[-_.,]+)+(\s|$)").unwrap());
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

    // Caractères invisibles (marques de direction, BOM) laissés par certains fournisseurs.
    let raw_visible: String = raw
        .chars()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{feff}'))
        .collect();
    let mut working = strip_category_prefix(raw_visible.trim());

    // 0. Noms façon release (« The.Matrix.1999.1080p ») : points/underscores → espaces.
    //    Au moins deux séparateurs, pour garder « #No_Filter ».
    if !working.contains(char::is_whitespace) && working.matches(['.', '_']).count() >= 2 {
        working = working.replace(['.', '_'], " ");
    }

    // 1. Extract year from (1999), [1999] or a trailing standalone token.
    let mut year: Option<u16> = None;
    if let Some(caps) = BRACKET_YEAR.captures(&working) {
        year = caps[1].parse::<u16>().ok();
        working = BRACKET_YEAR.replace_all(&working, "").to_string();
    }
    extract_trailing_year(&mut working, &mut year);

    // 2. Strip bracket groups (year already extracted above), sauf s'ils portent
    //    tout le titre (« [REC]² », « [Cargo] »).
    let without_brackets = BRACKET_GROUP.replace_all(&working, "").to_string();
    if without_brackets.chars().any(char::is_alphabetic) || !working.chars().any(char::is_alphabetic) {
        working = without_brackets;
    }

    // 3. Strip language / country / source tags (standalone tokens only).
    let language_tags = [
        "TRUEFRENCH", "FRENCH", "VOSTFR", "VFQ", "VFI", "VOSTF", "ITALIAN", "SPANISH", "DUBBED",
        "SUBBED", "MULTI", "MULTI-SUB", "MULTISUB", "ITA", "FRA", "FR", "VF", "IT", "EN", "ENG",
        "ES", "DE", "AR",
    ];
    // Un tag qui serait tout le titre (« IT », « UP ») est conservé.
    for tag in language_tags {
        let stripped = strip_standalone_token(&working, tag);
        if !is_blank_title(&stripped) {
            working = stripped;
        }
    }

    // 4. Strip quality / codec / source tokens (standalone tokens only).
    let quality_tags = [
        "2160P", "1080P", "720P", "480P", "4K", "X265", "X264", "H265", "H264", "HEVC", "DDP5",
        "WEB-DL", "WEBRIP", "BLURAY", "BRRIP", "HDRIP", "DVDRIP", "REMUX", "AAC", "MP3", "WEB",
        "FHD", "UHD", "HDR", "HD",
    ];
    for tag in quality_tags {
        let stripped = strip_standalone_token(&working, tag);
        if !is_blank_title(&stripped) {
            working = stripped;
        }
    }

    // L'année peut être suivie de tags (« Titre 1999 1080p ») : second essai.
    working = working.trim_end_matches(|c: char| "-_.,| ".contains(c)).to_string();
    extract_trailing_year(&mut working, &mut year);

    // 5. Normalize.
    working = PIPE.replace_all(&working, " ").to_string();
    working = SPACES.replace_all(&working, " ").to_string();
    working = ORPHAN_SEPARATORS.replace_all(&working, "$1$3").to_string();
    working = working.trim().trim_matches(|c| "-_.,|: ".contains(c)).trim().to_string();
    // Crochet orphelin d'un tag mal fermé (« Nuked |MULTI-SUB] »).
    if working.matches('[').count() != working.matches(']').count() {
        working = working.trim_matches(|c| "[] ".contains(c)).to_string();
    }

    // 6. Fallback to the raw name when nothing meaningful is left.
    let title = if is_blank_title(&working) {
        raw.to_string()
    } else {
        working
    };
    CleanedName { title, year }
}

/// Retire une année finale isolée (« Titre 1999 ») si aucune n'est encore connue.
/// « 2012 » seul est un titre, pas une année.
fn extract_trailing_year(working: &mut String, year: &mut Option<u16>) {
    static TRAILING_YEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b((?:19|20)\d{2})\b\s*$").unwrap());
    if year.is_some() {
        return;
    }
    if let Some(caps) = TRAILING_YEAR.captures(working) {
        let start = caps.get(0).unwrap().start();
        if !working[..start].trim().is_empty() {
            *year = caps[1].parse::<u16>().ok();
            working.truncate(start);
        }
    }
}

/// Vrai si le texte ne contient ni lettre ni chiffre.
fn is_blank_title(text: &str) -> bool {
    !text.chars().any(char::is_alphanumeric)
}

/// Titre lisible pour les cartes : nom nettoyé, suivi de l'année si connue.
pub fn display_name(raw: &str) -> String {
    let cleaned = clean_movie_name(raw);
    match cleaned.year {
        Some(year) => format!("{} ({year})", cleaned.title),
        None => cleaned.title,
    }
}

/// Langues proposées dans les réglages (« TMDB language »).
pub const TMDB_LANGUAGES: &[&str] = &[
    "fr", "en", "it", "es", "de", "pt", "ru", "zh", "ja", "ar", "hi", "ko",
];

/// Langue TMDB effective : le réglage s'il est défini (et différent de
/// « auto »), sinon la langue du système transmise par le frontend.
fn resolve_tmdb_language(setting: Option<&str>, system: Option<&str>) -> String {
    match setting.map(str::trim).filter(|s| !s.is_empty() && *s != "auto") {
        Some(lang) => map_tmdb_language(Some(lang)),
        None => map_tmdb_language(system),
    }
}

fn map_tmdb_language(lang: Option<&str>) -> String {
    let primary = lang
        .unwrap_or("en")
        .split(['-', '_'])
        .next()
        .unwrap_or("en")
        .to_lowercase();
    if TMDB_LANGUAGES.contains(&primary.as_str()) {
        primary
    } else {
        "en".to_string()
    }
}

fn http_client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECONDS))
        .user_agent("LM TV")
        .build()?)
}

// ---------------------------------------------------------------------------
// TMDB tier
// ---------------------------------------------------------------------------

/// Film ou série : choisit les routes TMDB (`movie/…` ou `tv/…`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum TmdbKind {
    Movie,
    Tv,
}

impl TmdbKind {
    fn from_media_type(media_type: u8) -> Self {
        if media_type == media_type::SERIE {
            TmdbKind::Tv
        } else {
            TmdbKind::Movie
        }
    }

    fn path(self) -> &'static str {
        match self {
            TmdbKind::Movie => "movie",
            TmdbKind::Tv => "tv",
        }
    }

    /// Paramètre d'année de `search/…`.
    fn year_param(self) -> &'static str {
        match self {
            TmdbKind::Movie => "year",
            TmdbKind::Tv => "first_air_date_year",
        }
    }

    /// Valeur de `MovieMetadata.kind`.
    fn label(self) -> &'static str {
        match self {
            TmdbKind::Movie => "movie",
            TmdbKind::Tv => "series",
        }
    }
}

#[derive(Deserialize, Default)]
struct TmdbSearchResponse {
    // TMDB renvoie des champs inattendus (erreurs paginées, etc.) : tout
    // champ optionnel ici pour ne jamais échouer sur un décodage strict.
    #[serde(default)]
    results: Vec<TmdbSearchResult>,
}

#[derive(Deserialize, Default)]
struct TmdbSearchResult {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
    /// "YYYY-MM-DD" (films ; `first_air_date` pour les séries) — sert au
    /// départage des homonymes.
    #[serde(default, alias = "first_air_date")]
    release_date: Option<String>,
    #[serde(default)]
    popularity: Option<f64>,
    /// "/abc.jpg" : comparé à l'image du canal (souvent l'affiche TMDB elle-même).
    #[serde(default)]
    poster_path: Option<String>,
}

/// Score de similarité entre le titre recherché et un résultat TMDB
/// (0..1, 1 = identique). Comparaison en minuscules sans accents, sur le
/// titre original ET le titre localisé (le meilleur des deux).
fn title_similarity(query: &str, result: &TmdbSearchResult) -> f64 {
    let normalize = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == ' ')
            .flat_map(|c| c.to_lowercase())
            .collect()
    };
    let norm_query = normalize(query);
    let best = [
        result.title.as_deref(),
        result.original_title.as_deref(),
        result.name.as_deref(),
        result.original_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(|t| normalized_similarity(&norm_query, &normalize(t)))
    .fold(0.0_f64, f64::max);
    best
}

/// Similarité 0..1 : similarité d'édition sur les chaînes complètes, avec
/// un bonus si *tous* les tokens de la requête sont présents dans le
/// candidat (« jumanji welcome » ⊂ « jumanji welcome to the jungle »).
/// Le bonus ne compense jamais une correspondance exacte ni un candidat
/// beaucoup plus court (« jumanji » ne doit pas perdre contre
/// « jumanji: open world » sur la requête « jumanji »).
fn normalized_similarity(query: &str, candidate: &str) -> f64 {
    if query.is_empty() || candidate.is_empty() {
        return 0.0;
    }
    if query == candidate {
        return 1.0;
    }
    let edit = edit_similarity(query, candidate);
    let query_tokens: Vec<&str> = query.split(' ').filter(|t| !t.is_empty()).collect();
    let candidate_tokens: Vec<&str> = candidate.split(' ').filter(|t| !t.is_empty()).collect();
    let all_tokens_present = query_tokens.iter().all(|t| candidate_tokens.contains(t));
    let coverage_bonus = if all_tokens_present { 0.15 } else { 0.0 };
    (edit + coverage_bonus).min(1.0)
}

/// 1 - distance d'édition normalisée (Levenshtein), en O(n·m).
fn edit_similarity(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        curr[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let distance = prev[b.len()];
    1.0 - distance as f64 / a.len().max(b.len()) as f64
}

/// Détails `movie/{id}` ou `tv/{id}` : les champs propres aux séries sont
/// lus via des alias (`name`, `first_air_date`…) ou des champs dédiés.
#[derive(Deserialize, Default)]
struct TmdbMovieDetails {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default, alias = "name")]
    title: Option<String>,
    #[serde(default, alias = "original_name")]
    original_title: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    runtime: Option<i64>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default, alias = "first_air_date")]
    release_date: Option<String>,
    #[serde(default)]
    genres: Option<Vec<TmdbGenre>>,
    /// Séries : durée(s) d'un épisode en minutes (souvent vide).
    #[serde(default)]
    episode_run_time: Option<Vec<i64>>,
    /// Séries : créateurs, affichés à la place du réalisateur.
    #[serde(default)]
    created_by: Option<Vec<TmdbGenre>>,
    #[serde(default)]
    number_of_seasons: Option<i64>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    credits: Option<TmdbCredits>,
    #[serde(default)]
    videos: Option<TmdbVideos>,
}

#[derive(Deserialize, Default)]
struct TmdbGenre {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, Default)]
struct TmdbCredits {
    #[serde(default)]
    cast: Option<Vec<TmdbCastEntry>>,
    #[serde(default)]
    crew: Option<Vec<TmdbCrewEntry>>,
}

#[derive(Deserialize, Default)]
struct TmdbCastEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    character: Option<String>,
    #[serde(default)]
    profile_path: Option<String>,
}

#[derive(Deserialize, Default)]
struct TmdbCrewEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    job: Option<String>,
}

#[derive(Deserialize, Default)]
struct TmdbVideos {
    #[serde(default)]
    results: Option<Vec<TmdbVideoEntry>>,
}

#[derive(Deserialize, Default)]
struct TmdbVideoEntry {
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    site: Option<String>,
    #[serde(rename = "type", default)]
    video_type: Option<String>,
}

/// Similarité minimale du titre (0..1, avant bonus année/popularité) pour
/// accepter un résultat TMDB. En dessous, mieux vaut « pas de fiche » qu'une
/// mauvaise fiche : « AR Hunger » ne doit pas devenir « Catching Fire ».
const MIN_TITLE_SIMILARITY: f64 = 0.5;

/// Candidat TMDB noté.
struct RankedCandidate {
    id: i64,
    label: String,
    similarity: f64,
    /// L'affiche TMDB du candidat est l'image du canal : correspondance certaine.
    poster_match: bool,
    score: f64,
}

/// Chemin d'affiche TMDB (« /abc.jpg ») si l'image du canal est hébergée par
/// TMDB (`https://image.tmdb.org/t/p/w500/abc.jpg`), cas de la plupart des
/// fournisseurs.
fn tmdb_poster_path(image: Option<&str>) -> Option<String> {
    let rest = image?.split("image.tmdb.org/t/p/").nth(1)?;
    let path = &rest[rest.find('/')?..];
    Some(path.to_string()).filter(|p| p.len() > 1)
}

/// Note et trie (meilleur d'abord) les résultats d'une recherche TMDB.
/// score = similarité du titre ± 0.25 selon l'année + popularité (sans année).
fn rank_candidates(
    query: &str,
    year: Option<u16>,
    poster: Option<&str>,
    results: Vec<TmdbSearchResult>,
) -> Vec<RankedCandidate> {
    let mut ranked: Vec<RankedCandidate> = results
        .into_iter()
        .filter_map(|r| {
            let id = r.id?;
            let similarity = title_similarity(query, &r);
            let year_boost = match (year, r.release_date.as_deref().and_then(|d| d.get(..4))) {
                (Some(y), Some(d)) if d.parse::<u16>().ok() == Some(y) => 0.25,
                (Some(_), Some(_)) => -0.25,
                _ => 0.0,
            };
            // Sans année dans le nom, la popularité TMDB départage légèrement
            // les ex-aequo (le film le plus connu gagne).
            let popularity_boost = if year.is_none() {
                r.popularity.unwrap_or(0.0).min(500.0) / 5000.0
            } else {
                0.0
            };
            let label = format!(
                "{} / {} ({})",
                r.title.as_deref().or(r.name.as_deref()).unwrap_or("?"),
                r.original_title.as_deref().or(r.original_name.as_deref()).unwrap_or("?"),
                r.release_date.as_deref().and_then(|d| d.get(..4)).unwrap_or("????"),
            );
            let poster_match = poster.is_some() && r.poster_path.as_deref() == poster;
            let poster_boost = if poster_match { 1.0 } else { 0.0 };
            Some(RankedCandidate {
                id,
                label,
                similarity,
                poster_match,
                score: similarity + year_boost + popularity_boost + poster_boost,
            })
        })
        .collect();
    ranked.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    ranked
}

/// Meilleur candidat dont le titre est assez proche, avec logs du classement.
fn pick_candidate(
    query: &str,
    year: Option<u16>,
    poster: Option<&str>,
    results: Vec<TmdbSearchResult>,
    attempt: &str,
) -> Option<i64> {
    let ranked = rank_candidates(query, year, poster, results);
    eprintln!(
        "[metadata] TMDB {attempt}: {} result(s) for {query:?} (year {year:?})",
        ranked.len()
    );
    for c in ranked.iter().take(5) {
        eprintln!(
            "[metadata]   {:.3} (title {:.3}{}) #{} {}",
            c.score,
            c.similarity,
            if c.poster_match { ", same poster" } else { "" },
            c.id,
            c.label
        );
    }
    let best = ranked
        .into_iter()
        .find(|c| c.poster_match || c.similarity >= MIN_TITLE_SIMILARITY);
    match &best {
        Some(c) => eprintln!("[metadata]   -> picked #{} {}", c.id, c.label),
        None => eprintln!(
            "[metadata]   -> no candidate reaches title similarity {MIN_TITLE_SIMILARITY}"
        ),
    }
    best.map(|c| c.id)
}

async fn tmdb_search(
    client: &Client,
    api_key: &str,
    kind: TmdbKind,
    query: &str,
    year: Option<u16>,
    poster: Option<&str>,
    language: &str,
) -> Result<Option<i64>> {
    let fetch = |year: Option<u16>, language: String| async move {
        let mut url =
            reqwest::Url::parse(&format!("{TMDB_BASE_URL}/search/{}", kind.path()))?;
        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("language", &language)
            .append_pair("api_key", api_key);
        if let Some(year) = year {
            url.query_pairs_mut()
                .append_pair(kind.year_param(), &year.to_string());
        }
        // `without_url` : l'URL contient la clé API, elle ne doit pas finir dans les logs.
        client
            .get(url)
            .send()
            .await
            .map_err(|e| e.without_url())?
            .json::<TmdbSearchResponse>()
            .await
            .map(|r| r.results)
            .map_err(|e| anyhow::Error::from(e.without_url()))
    };
    // Les titres renvoyés sont localisés dans `language` (« Hunger Games » en
    // fr). Un nom IPTV anglais d'un film étranger (« Parasite » / 기생충) ne
    // correspond alors ni au titre localisé ni au titre original : on retente
    // avec les titres anglais. L'id TMDB ne dépend pas de la langue.
    let mut attempts: Vec<(Option<u16>, String, String)> = Vec::new();
    if year.is_some() {
        attempts.push((year, language.to_string(), format!("search {language} + year")));
    }
    attempts.push((None, language.to_string(), format!("search {language}")));
    if language != "en" {
        attempts.push((None, "en".to_string(), "search en (fallback)".to_string()));
    }
    for (attempt_year, attempt_language, label) in attempts {
        let results = fetch(attempt_year, attempt_language).await?;
        // L'année reste un critère de score même quand la recherche est sans année.
        if let Some(id) = pick_candidate(query, year, poster, results, &label) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

async fn tmdb_details(
    client: &Client,
    api_key: &str,
    kind: TmdbKind,
    id: i64,
    language: &str,
) -> Result<Option<TmdbMovieDetails>> {
    let mut url = reqwest::Url::parse(&format!("{TMDB_BASE_URL}/{}/{id}", kind.path()))?;
    url.query_pairs_mut()
        .append_pair("language", language)
        .append_pair("append_to_response", "credits,videos")
        .append_pair("api_key", api_key);
    // `without_url` : l'URL contient la clé API, elle ne doit pas finir dans les logs.
    let details = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.without_url())?
        .json::<TmdbMovieDetails>()
        .await
        .map_err(|e| e.without_url())?;
    Ok(Some(details))
}

fn tmdb_extract(details: TmdbMovieDetails) -> StoredMovieMetadata {
    let year = details
        .release_date
        .as_deref()
        .and_then(|d| d.get(..4))
        .and_then(|y| y.parse::<i64>().ok());
    let cast: Vec<CastMember> = details
        .credits
        .as_ref()
        .and_then(|c| c.cast.as_ref())
        .map(|cast| {
            cast.iter()
                .take(10)
                .filter_map(|entry| {
                    Some(CastMember {
                        name: entry.name.clone()?,
                        character: entry
                            .character
                            .as_ref()
                            .filter(|s| !s.trim().is_empty())
                            .cloned(),
                        profile_url: entry
                            .profile_path
                            .as_ref()
                            .map(|p| format!("{TMDB_IMAGE_BASE_URL}/w185{p}")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let director = details
        .credits
        .as_ref()
        .and_then(|c| c.crew.as_ref())
        .map(|crew| {
            crew.iter()
                .find(|entry| entry.job.as_deref() == Some("Director"))
                .and_then(|entry| entry.name.clone())
        })
        .flatten()
        // Séries : pas de réalisateur unique, on affiche les créateurs.
        .or_else(|| {
            details
                .created_by
                .as_ref()
                .map(|people| {
                    people
                        .iter()
                        .filter_map(|p| p.name.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty())
        });
    let videos = details.videos.and_then(|v| v.results).unwrap_or_default();
    let trailer = videos
        .iter()
        .find(|v| {
            v.site.as_deref() == Some("YouTube")
                && v.video_type.as_deref() == Some("Trailer")
        })
        .or_else(|| {
            videos
                .iter()
                .find(|v| v.site.as_deref() == Some("YouTube") && v.video_type.as_deref() == Some("Teaser"))
        });
    let genres: Option<String> = details
        .genres
        .map(|g| {
            g.into_iter()
                .filter_map(|x| x.name)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    StoredMovieMetadata {
        channel_id: 0, // filled by caller
        source: "tmdb".to_string(),
        tmdb_id: details.id,
        title: details.title.unwrap_or_default(),
        original_title: details.original_title,
        year,
        overview: details.overview.filter(|s| !s.trim().is_empty()),
        rating: details.vote_average,
        genres,
        runtime: details.runtime.filter(|r| *r > 0).or_else(|| {
            details
                .episode_run_time
                .as_ref()
                .and_then(|times| times.first().copied())
        }),
        cast_json: serde_json::to_string(&cast).ok(),
        director,
        poster_url: details
            .poster_path
            .map(|p| format!("{TMDB_IMAGE_BASE_URL}/w500{p}")),
        backdrop_url: details
            .backdrop_path
            .map(|p| format!("{TMDB_IMAGE_BASE_URL}/w780{p}")),
        trailer_key: trailer.and_then(|t| t.key.clone()),
        trailer_site: trailer.and_then(|t| t.site.clone()),
        fetched_at: Some(chrono::Utc::now().timestamp()),
        language: None, // filled by caller
        season_count: details.number_of_seasons.filter(|n| *n > 0),
        status: details.status.filter(|s| !s.trim().is_empty()),
    }
}

// ---------------------------------------------------------------------------
// Xtream tier
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct XtreamVodInfo {
    info: Option<Value>,
    movie_image: Option<String>,
    backdrop_path: Option<Value>,
    youtube_trailer: Option<String>,
}

fn json_string(value: &Option<Value>) -> Option<String> {
    value
        .as_ref()
        .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
}

/// Première chaîne non vide d'une valeur JSON qui est soit une chaîne, soit un
/// tableau de chaînes (les panels Xtream renvoient `backdrop_path` sous forme de
/// tableau d'URLs).
fn json_first_string(value: &Option<Value>) -> Option<String> {
    match value.as_ref()? {
        Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .find(|s| !s.is_empty()),
        other => json_string(&Some(other.clone())),
    }
}

/// Clé vidéo YouTube à partir d'une clé nue (`dQw4w9WgXcQ`) ou d'une URL
/// (`https://www.youtube.com/watch?v=…`, `https://youtu.be/…`, `…/embed/…`).
/// Le frontend reconstruit l'URL à partir de la clé seule.
fn youtube_key(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if !raw.contains('/') && !raw.contains('?') {
        return Some(raw.to_string());
    }
    let url = reqwest::Url::parse(raw)
        .or_else(|_| reqwest::Url::parse(&format!("https://{raw}")))
        .ok()?;
    if let Some((_, v)) = url.query_pairs().find(|(k, _)| k == "v") {
        return Some(v.to_string()).filter(|v| !v.is_empty());
    }
    url.path_segments()?
        .filter(|s| !s.is_empty())
        .last()
        .map(|s| s.to_string())
}

fn json_f64(value: &Option<Value>) -> Option<f64> {
    value.as_ref().and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
    })
}

fn json_i64(value: &Option<Value>) -> Option<i64> {
    value.as_ref().and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_u64().map(|u| u as i64))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    })
}

fn parse_xstream_duration(value: &Option<Value>) -> Option<i64> {
    let raw = json_string(value)?;
    if let Ok(minutes) = raw.parse::<i64>() {
        // Panels report either plain minutes or seconds; be defensive.
        return Some(if minutes > 1000 { minutes / 60 } else { minutes });
    }
    if let Ok(duration) = chrono::NaiveTime::parse_from_str(&raw, "%H:%M:%S") {
        let minutes = duration.format("%H").to_string().parse::<i64>().ok()? * 60
            + duration.format("%M").to_string().parse::<i64>().ok()?;
        return Some(minutes);
    }
    if let Ok(duration) = chrono::NaiveTime::parse_from_str(&raw, "%H:%M") {
        let minutes = duration.format("%H").to_string().parse::<i64>().ok()? * 60
            + duration.format("%M").to_string().parse::<i64>().ok()?;
        return Some(minutes);
    }
    None
}

fn parse_xstream_year(value: &Option<Value>) -> Option<i64> {
    let raw = json_string(value)?;
    if let Ok(year) = raw.parse::<i64>() {
        return Some(year);
    }
    raw.get(..4)?.parse::<i64>().ok()
}

fn xtream_info_to_metadata(
    info: &Value,
    channel: &Channel,
    movie_image: Option<String>,
    backdrop_path: Option<Value>,
    youtube_trailer: Option<String>,
) -> Option<StoredMovieMetadata> {
    let plot = json_string(&info.get("plot").cloned()).or_else(|| json_string(&info.get("overview").cloned()))?;
    if plot.trim().is_empty() {
        return None;
    }
    let title = json_string(&info.get("name").cloned()).unwrap_or_else(|| channel.name.clone());
    let rating = json_f64(&info.get("rating").cloned()).or_else(|| {
        json_f64(&info.get("rating_5based").cloned()).map(|r| r * 2.0)
    });
    let genres: Vec<String> = json_string(&info.get("genre").cloned())
        .or_else(|| {
            info.get("genre")
                .and_then(|g| g.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
        })
        .map(|g| {
            g.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let cast: Vec<CastMember> = json_string(&info.get("cast").cloned())
        .map(|c| {
            c.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(|name| CastMember {
                    name,
                    character: None,
                    profile_url: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let release_date = info.get("releaseDate").cloned().or_else(|| info.get("release_date").cloned());
    let backdrop_url = json_first_string(&backdrop_path).or_else(|| {
        json_first_string(&info.get("backdrop_path").cloned())
            .map(|p| {
                if p.starts_with("http") {
                    p
                } else {
                    format!("{TMDB_IMAGE_BASE_URL}/w780{p}")
                }
            })
    });
    // API Xtream standard : `youtube_trailer` est dans `info`. Certains panels le
    // mettent à la racine de la réponse : on le garde comme repli.
    let trailer_key = json_string(&info.get("youtube_trailer").cloned())
        .or(youtube_trailer)
        .and_then(|t| youtube_key(&t));
    Some(StoredMovieMetadata {
        channel_id: channel.id?,
        source: "xtream".to_string(),
        // Séries : l'id TMDB est souvent sous la clé `tmdb`.
        tmdb_id: json_i64(&info.get("tmdb_id").cloned())
            .or_else(|| json_i64(&info.get("tmdb").cloned()))
            .filter(|id| *id > 0),
        title,
        original_title: json_string(&info.get("original_name").cloned()),
        year: parse_xstream_year(&release_date),
        overview: Some(plot),
        rating,
        genres: if genres.is_empty() {
            None
        } else {
            Some(genres.join(", "))
        },
        // Séries : `episode_run_time` (durée d'un épisode) au lieu de `duration`.
        runtime: parse_xstream_duration(&info.get("duration").cloned())
            .or_else(|| parse_xstream_duration(&info.get("episode_run_time").cloned()))
            .filter(|r| *r > 0),
        cast_json: serde_json::to_string(&cast).ok(),
        director: json_string(&info.get("director").cloned()),
        poster_url: movie_image
            .filter(|s| !s.trim().is_empty())
            .or_else(|| json_string(&info.get("movie_image").cloned()).or_else(|| json_string(&info.get("cover").cloned()))),
        backdrop_url,
        trailer_site: trailer_key.as_ref().map(|_| "YouTube".to_string()),
        trailer_key,
        fetched_at: Some(chrono::Utc::now().timestamp()),
        language: None,
        season_count: None,
        status: None,
    })
}

async fn fetch_xtream_vod_info(
    source: &Source,
    channel: &Channel,
) -> Result<Option<StoredMovieMetadata>> {
    let stream_id = channel.stream_id.context("no stream id")?;
    let mut base_url = build_xtream_url(&mut source.clone())?;
    base_url
        .query_pairs_mut()
        .append_pair("action", "get_vod_info");
    let user_agent = crate::utils::get_user_agent_from_source(source)?;
    let client = Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECONDS))
        .build()?;
    let fetch = |url: reqwest::Url| {
        let client = client.clone();
        async move {
            client
                .get(url)
                .send()
                .await?
                .json::<XtreamVodInfo>()
                .await
                .context("bad vod info payload")
        }
    };

    // Requête standard : `vod_id` = stream_id.
    let mut url = base_url.clone();
    url.query_pairs_mut()
        .append_pair("vod_id", &stream_id.to_string());
    let mut info = fetch(url).await?;
    // Sans fiche, les panels renvoient `"info": []` (ou rien). Certains attendent
    // l'URL du flux au lieu de l'id : on retente avec `vod_link`.
    if !has_info_object(&info) {
        if let Some(stream_url) = channel.url.as_deref() {
            let mut url = base_url;
            url.query_pairs_mut().append_pair("vod_link", stream_url);
            info = fetch(url).await?;
        }
    }
    let XtreamVodInfo {
        info: info_value,
        movie_image,
        backdrop_path,
        youtube_trailer,
    } = info;
    let Some(info @ Value::Object(_)) = info_value else {
        return Ok(None);
    };
    Ok(xtream_info_to_metadata(
        &info, channel, movie_image, backdrop_path, youtube_trailer,
    ))
}

#[derive(Deserialize, Default)]
struct XtreamSeriesInfo {
    #[serde(default)]
    info: Option<Value>,
    #[serde(default)]
    seasons: Option<Value>,
    #[serde(default)]
    episodes: Option<Value>,
}

/// Nombre de saisons proposées par le fournisseur : les clés de `episodes`
/// (saisons qui ont vraiment des épisodes), sinon la liste `seasons`.
fn xtream_season_count(series: &XtreamSeriesInfo) -> Option<i64> {
    let from_episodes = match series.episodes.as_ref() {
        Some(Value::Object(map)) => map.len(),
        Some(Value::Array(items)) => items.len(),
        _ => 0,
    };
    let count = if from_episodes > 0 {
        from_episodes
    } else {
        series.seasons.as_ref().and_then(|s| s.as_array()).map_or(0, |a| a.len())
    };
    Some(count as i64).filter(|n| *n > 0)
}

/// Fiche d'une série Xtream (`get_series_info`). Appel séparé de
/// `xtream::get_episodes`, qui ne refait pas la requête si les épisodes sont
/// déjà en base.
async fn fetch_xtream_series_info(
    source: &Source,
    channel: &Channel,
) -> Result<Option<StoredMovieMetadata>> {
    let series_id = channel.url.as_deref().context("no series id")?;
    let mut url = build_xtream_url(&mut source.clone())?;
    url.query_pairs_mut()
        .append_pair("action", "get_series_info")
        .append_pair("series_id", series_id);
    let user_agent = crate::utils::get_user_agent_from_source(source)?;
    let client = Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECONDS))
        .build()?;
    let series = client
        .get(url)
        .send()
        .await?
        .json::<XtreamSeriesInfo>()
        .await
        .context("bad series info payload")?;
    Ok(xtream_series_to_metadata(&series, channel))
}

fn xtream_series_to_metadata(
    series: &XtreamSeriesInfo,
    channel: &Channel,
) -> Option<StoredMovieMetadata> {
    let Some(info @ Value::Object(_)) = series.info.as_ref() else {
        return None;
    };
    let mut stored = xtream_info_to_metadata(info, channel, None, None, None)?;
    stored.season_count = xtream_season_count(series);
    Some(stored)
}

/// Vrai si la réponse contient un objet `info` non vide.
fn has_info_object(info: &XtreamVodInfo) -> bool {
    matches!(&info.info, Some(Value::Object(map)) if !map.is_empty())
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

fn stored_to_movie_metadata(stored: &StoredMovieMetadata, channel: &Channel) -> MovieMetadata {
    let kind = TmdbKind::from_media_type(channel.media_type);
    let cast: Vec<CastMember> = stored
        .cast_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Vec<CastMember>>(json).ok())
        .unwrap_or_default();
    MovieMetadata {
        channel_id: stored.channel_id,
        source: stored.source.clone(),
        kind: kind.label().to_string(),
        // Le nom Xtream (et le nom du canal en repli) porte les tags du
        // fournisseur (« FR - Dune 4K (2021) ») : nettoyé à la lecture, ce qui
        // couvre aussi les fiches déjà en cache. Les titres TMDB restent tels quels.
        title: if stored.title.trim().is_empty() {
            clean_movie_name(&channel.name).title
        } else if stored.source == "xtream" {
            clean_movie_name(&stored.title).title
        } else {
            stored.title.clone()
        },
        original_title: stored.original_title.clone(),
        year: stored.year,
        overview: stored.overview.clone(),
        rating: stored.rating,
        genres: stored
            .genres
            .as_deref()
            .map(|g| {
                g.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        runtime: stored.runtime,
        cast,
        director: stored.director.clone(),
        poster_url: stored
            .poster_url
            .clone()
            .or_else(|| channel.image.clone()),
        backdrop_url: stored.backdrop_url.clone(),
        trailer_key: stored.trailer_key.clone(),
        trailer_site: stored.trailer_site.clone(),
        season_count: stored.season_count,
        status: stored.status.clone(),
    }
}

/// Une fiche en cache est réutilisable si elle est dans la langue demandée.
/// Les fiches Xtream brutes (pas de langue) restent valables, sauf si elles
/// portent un id TMDB et qu'une clé est configurée : elles peuvent alors être
/// localisées.
fn cache_matches_language(stored: &StoredMovieMetadata, language: &str, has_api_key: bool) -> bool {
    if stored.language.as_deref() == Some(language) {
        return true;
    }
    stored.source == "xtream"
        && stored.language.is_none()
        && !(has_api_key && stored.tmdb_id.is_some())
}

/// Fiche TMDB localisée, complétée par ce que seul le fournisseur Xtream donne
/// (bande-annonce, fond, affiche manquants).
fn merge_xtream_into_tmdb(
    mut tmdb: StoredMovieMetadata,
    xtream: StoredMovieMetadata,
    language: &str,
) -> StoredMovieMetadata {
    tmdb.channel_id = xtream.channel_id;
    tmdb.language = Some(language.to_string());
    if tmdb.title.trim().is_empty() {
        tmdb.title = clean_movie_name(&xtream.title).title;
    }
    tmdb.overview = tmdb.overview.or(xtream.overview);
    tmdb.poster_url = tmdb.poster_url.or(xtream.poster_url);
    tmdb.backdrop_url = tmdb.backdrop_url.or(xtream.backdrop_url);
    if tmdb.trailer_key.is_none() {
        tmdb.trailer_key = xtream.trailer_key;
        tmdb.trailer_site = xtream.trailer_site;
    }
    tmdb.runtime = tmdb.runtime.or(xtream.runtime);
    tmdb.year = tmdb.year.or(xtream.year);
    // Séries : les saisons réellement proposées par le fournisseur priment.
    tmdb.season_count = xtream.season_count.or(tmdb.season_count);
    tmdb
}

pub async fn get_movie_metadata(
    channel_id: i64,
    refresh: Option<bool>,
    language: Option<String>,
) -> Result<MovieMetadata> {
    let channel = sql::get_channel_by_id(channel_id)?;
    if channel.media_type != media_type::MOVIE && channel.media_type != media_type::SERIE {
        anyhow::bail!("Channel {channel_id} is not a movie or a series");
    }
    let kind = TmdbKind::from_media_type(channel.media_type);
    let channel_id = channel.id.context("no channel id")?;
    let settings = settings::get_settings().ok();
    let tmdb_language = resolve_tmdb_language(
        settings.as_ref().and_then(|s| s.tmdb_language.as_deref()),
        language.as_deref(),
    );
    let api_key = settings
        .and_then(|s| s.tmdb_api_key)
        .filter(|k| !k.trim().is_empty());

    // 1. Cache.
    if !refresh.unwrap_or(false) {
        if let Ok(Some(stored)) = sql::get_movie_metadata(channel_id) {
            let fresh = stored
                .fetched_at
                .map(|ts| chrono::Utc::now().timestamp() - ts < CACHE_TTL_SECONDS)
                .unwrap_or(false);
            if fresh && cache_matches_language(&stored, &tmdb_language, api_key.is_some()) {
                // Le cache peut venir d'une autre version du même film.
                let mut metadata = stored_to_movie_metadata(&stored, &channel);
                metadata.channel_id = channel_id;
                return Ok(metadata);
            }
        }
    }

    let client = http_client()?;

    // 2. Xtream provider tier.
    if let Some(source_id) = channel.source_id {
        if let Ok(source) = sql::get_source_from_id(source_id) {
            if source.source_type == source_type::XTREAM {
                let fetched = match kind {
                    TmdbKind::Movie => fetch_xtream_vod_info(&source, &channel).await,
                    TmdbKind::Tv => fetch_xtream_series_info(&source, &channel).await,
                };
                match fetched {
                    Ok(Some(mut stored)) => {
                        // Le panel donne souvent l'id TMDB : la fiche est alors
                        // reprise de TMDB dans la langue choisie (correspondance
                        // exacte, sans recherche). Sinon, fiche du fournisseur.
                        if let (Some(api_key), Some(id)) = (api_key.as_deref(), stored.tmdb_id) {
                            match tmdb_details(&client, api_key, kind, id, &tmdb_language).await {
                                Ok(Some(details)) => {
                                    stored = merge_xtream_into_tmdb(
                                        tmdb_extract(details),
                                        stored,
                                        &tmdb_language,
                                    );
                                }
                                Ok(None) => {}
                                Err(e) => log::log(format!(
                                    "TMDB details (xtream tmdb_id {id}) failed for channel {channel_id}: {e:?}"
                                )),
                            }
                        }
                        let _ = sql::upsert_movie_metadata(&stored);
                        return Ok(stored_to_movie_metadata(&stored, &channel));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::log(format!("Xtream info failed for channel {channel_id}: {e:?}"));
                    }
                }
            }
        }
    }

    // 3. TMDB tier.
    let cleaned = clean_movie_name(&channel.name);
    eprintln!(
        "[metadata] channel {channel_id}: {:?} -> query {:?}, year {:?}",
        channel.name, cleaned.title, cleaned.year
    );
    if let Some(api_key) = api_key {
        let poster = tmdb_poster_path(channel.image.as_deref());
        match tmdb_search(
            &client,
            &api_key,
            kind,
            &cleaned.title,
            cleaned.year,
            poster.as_deref(),
            &tmdb_language,
        )
        .await
        {
            Ok(Some(id)) => match tmdb_details(&client, &api_key, kind, id, &tmdb_language).await {
                Ok(Some(details)) => {
                    let mut stored = tmdb_extract(details);
                    stored.channel_id = channel_id;
                    stored.language = Some(tmdb_language.clone());
                    stored.cast_json = serde_json::to_string(
                        &stored_to_movie_metadata(&stored, &channel).cast,
                    )
                    .ok();
                    if stored.title.trim().is_empty() {
                        stored.title = cleaned.title.clone();
                    }
                    let _ = sql::upsert_movie_metadata(&stored);
                    return Ok(stored_to_movie_metadata(&stored, &channel));
                }
                Ok(None) => {}
                Err(e) => {
                    log::log(format!("TMDB details failed for channel {channel_id}: {e:?}"));
                }
            },
            Ok(None) => {}
            Err(e) => {
                log::log(format!("TMDB search failed for channel {channel_id}: {e:?}"));
            }
        }
    }

    // 4. No metadata available: minimal, non-failing result.
    Ok(MovieMetadata {
        channel_id,
        source: "none".to_string(),
        kind: kind.label().to_string(),
        title: cleaned.title,
        original_title: None,
        year: cleaned.year.map(|y| y as i64),
        overview: None,
        rating: None,
        genres: Vec::new(),
        runtime: None,
        cast: Vec::new(),
        director: None,
        poster_url: channel.image.clone(),
        backdrop_url: None,
        trailer_key: None,
        trailer_site: None,
        season_count: None,
        status: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_category_prefixes() {
        assert_eq!(clean_movie_name("AR| Hunger").title, "Hunger");
        assert_eq!(clean_movie_name("AR | Hunger").title, "Hunger");
        assert_eq!(clean_movie_name("4K-AR| Dune (2021)").title, "Dune");
        assert_eq!(clean_movie_name("FR - Le Dîner de cons").title, "Le Dîner de cons");
        assert_eq!(clean_movie_name("EN: Heat").title, "Heat");
        assert_eq!(
            clean_movie_name("The Hunger Games: Mockingjay - Part 1  [MULTI-SUB]").title,
            "The Hunger Games: Mockingjay - Part 1"
        );
        // Pas de code connu avant le tiret : c'est un vrai titre.
        assert_eq!(clean_movie_name("Mission - Impossible").title, "Mission - Impossible");
        assert_eq!(
            clean_movie_name("Il était une fois en Amérique").title,
            "Il était une fois en Amérique"
        );
    }

    #[test]
    fn keeps_title_that_is_a_tag() {
        let cleaned = clean_movie_name("IT (2017)");
        assert_eq!(cleaned.title, "IT");
        assert_eq!(cleaned.year, Some(2017));
    }

    fn result(id: i64, title: &str, original: &str, date: &str, popularity: f64) -> TmdbSearchResult {
        TmdbSearchResult {
            id: Some(id),
            title: Some(title.to_string()),
            original_title: Some(original.to_string()),
            release_date: Some(date.to_string()),
            popularity: Some(popularity),
            ..Default::default()
        }
    }

    #[test]
    fn rejects_unrelated_single_result() {
        // Seul résultat TMDB pour « AR Hunger » (avant nettoyage du préfixe).
        let results = vec![result(101299, "Hunger Games : L'Embrasement", "The Hunger Games: Catching Fire", "2013-11-15", 45.0)];
        assert_eq!(pick_candidate("AR Hunger", None, None, results, "test"), None);
    }

    #[test]
    fn hunger_prefers_exact_titles_over_franchise() {
        // Résultats réels de « Hunger » en fr (extrait).
        let results = vec![
            result(1300968, "Hunger Games : Lever de soleil sur la moisson", "The Hunger Games: Sunrise on the Reaping", "2026-11-18", 237.7),
            result(70160, "Hunger Games", "The Hunger Games", "2012-03-12", 33.0),
            result(101299, "Hunger Games : L'Embrasement", "The Hunger Games: Catching Fire", "2013-11-15", 45.0),
            result(10360, "Hunger", "Hunger", "2008-05-15", 2.4),
            result(1071806, "Hunger", "คนหิว เกมกระหาย", "2023-04-04", 3.1),
        ];
        let picked = pick_candidate("Hunger", None, None, results, "test");
        assert!(matches!(picked, Some(10360) | Some(1071806)), "picked {picked:?}");
    }

    #[test]
    fn poster_identifies_the_right_homonym() {
        let mut thai = result(1071806, "Hunger", "คนหิว เกมกระหาย", "2023-04-04", 3.1);
        thai.poster_path = Some("/thai.jpg".to_string());
        let mut uk = result(10360, "Hunger", "Hunger", "2008-05-15", 2.4);
        uk.poster_path = Some("/uk.jpg".to_string());
        let poster = tmdb_poster_path(Some("https://image.tmdb.org/t/p/w500/uk.jpg"));
        assert_eq!(poster.as_deref(), Some("/uk.jpg"));
        assert_eq!(
            pick_candidate("Hunger", None, poster.as_deref(), vec![thai, uk], "test"),
            Some(10360)
        );
    }

    #[test]
    fn poster_match_overrides_title_threshold() {
        // Titre localisé sans rapport (« Il reste encore demain » vs requête anglaise).
        let mut film = result(1, "Il reste encore demain", "C'è ancora domani", "2023-10-26", 20.0);
        film.poster_path = Some("/p.jpg".to_string());
        assert_eq!(
            pick_candidate("There's Still Tomorrow", None, Some("/p.jpg"), vec![film], "test"),
            Some(1)
        );
    }

    #[test]
    fn labels_variants() {
        assert_eq!(variant_label("FR| Jumanji"), "FR");
        assert_eq!(variant_label("4K-AR| Dune"), "4K · AR");
        assert_eq!(variant_label("Jumanji 4K [MULTI-SUB]"), "4K · MULTI-SUB");
        assert_eq!(variant_label("EN| Zootopia 2 [4K]"), "EN · 4K");
        assert_eq!(variant_label("FR| Keys to the Heart [VOSTFR]"), "FR · VOSTFR");
        assert_eq!(variant_label("Arma letale 4"), "Original");
        // « vo »/« sub » en minuscules dans un titre ne sont pas des tags.
        assert_eq!(variant_label("Voyage au bout de l'enfer"), "Original");
    }

    #[test]
    fn strips_language_tag() {
        let cleaned = clean_movie_name("Movie Name FR |");
        assert_eq!(cleaned.title, "Movie Name");
        assert_eq!(cleaned.year, None);
    }

    #[test]
    fn extracts_bracket_year_and_strips_quality() {
        let cleaned = clean_movie_name("[2011] Movie Name (1080p) VOSTFR");
        assert_eq!(cleaned.title, "Movie Name");
        assert_eq!(cleaned.year, Some(2011));
    }

    #[test]
    fn extracts_year_in_parens_with_tags() {
        let cleaned = clean_movie_name("Big Movie (1999) ITA | MULTI");
        assert_eq!(cleaned.title, "Big Movie");
        assert_eq!(cleaned.year, Some(1999));
    }

    #[test]
    fn category_names_are_split_and_cleaned() {
        let p = |s| parse_category_name(s);
        assert_eq!(p("[FR] RECEMENT AJOUTER"), (Some("FR".into()), "Recement Ajouter".into()));
        assert_eq!(p("[MULTI-LANG] TOP 2026"), (Some("MULTI".into()), "Top 2026".into()));
        assert_eq!(p("EU | SPAIN SPORTS"), (Some("EU".into()), "Spain Sports".into()));
        assert_eq!(p("AM | USA HULU"), (Some("AM".into()), "USA Hulu".into()));
        assert_eq!(p("24/7 | ENGLISH"), (Some("24/7".into()), "English".into()));
        assert_eq!(p("[IT] ANIMAZIONE / ANIME"), (Some("IT".into()), "Animazione / Anime".into()));
        assert_eq!(
            p("[MULTI-LANG] MOVIES SINCE 2019 (4K&1080P)"),
            (Some("MULTI".into()), "Movies Since 2019 (4K&1080P)".into())
        );
        assert_eq!(p("EU | GREECE ΑΘΛΗΤΙΚΑ"), (Some("EU".into()), "Greece Αθλητικα".into()));
        assert_eq!(p("Action Movies"), (None, "Action Movies".into()));
        assert_eq!(p("SCI-FI"), (None, "Sci-Fi".into()));
    }

    #[test]
    fn display_name_is_readable() {
        assert_eq!(display_name("FR| Jumanji (1995) [MULTI-SUB]"), "Jumanji (1995)");
        assert_eq!(display_name("EN| Ocean's Eleven 4K"), "Ocean's Eleven");
        assert_eq!(display_name("Mission: Impossible - FRENCH - 1080p"), "Mission: Impossible");
        assert_eq!(display_name("The.Matrix.1999.1080p"), "The Matrix (1999)");
        assert_eq!(display_name("2012"), "2012");
        assert_eq!(display_name("Le Dîner de cons"), "Le Dîner de cons");
        assert_eq!(display_name("Nuked |MULTI-SUB]"), "Nuked");
        assert_eq!(display_name("The Christmas Showdown [MULTI-SUB|"), "The Christmas Showdown");
        assert_eq!(display_name("EN| [REC]²"), "[REC]²");
        assert_eq!(display_name("FR| #No_Filter"), "#No_Filter");
        assert_eq!(display_name("FR| \u{200e}Retour au lycée - 2026 [VOSTFR]"), "Retour au lycée (2026)");
    }

    #[test]
    fn keeps_dash_inside_title() {
        let cleaned = clean_movie_name("Movie - Title | FR");
        assert_eq!(cleaned.title, "Movie - Title");
        assert_eq!(cleaned.year, None);
    }

    #[test]
    fn numeric_title_is_not_mistaken_for_year() {
        let cleaned = clean_movie_name("2012 (2009)");
        assert_eq!(cleaned.title, "2012");
        assert_eq!(cleaned.year, Some(2009));
    }

    #[test]
    fn falls_back_to_raw_when_empty() {
        let cleaned = clean_movie_name("[OnlyBrackets]");
        assert_eq!(cleaned.title, "[OnlyBrackets]");
        assert_eq!(cleaned.year, None);
    }

    #[test]
    fn falls_back_to_raw_when_blank() {
        let cleaned = clean_movie_name("   ");
        assert_eq!(cleaned.title, "   ");
        assert_eq!(cleaned.year, None);
    }

    #[test]
    fn jumanji_prefers_exact_match_over_popular_sequel() {
        // « Jumanji 4k » nettoyé → « Jumanji » : doit matcher le film de
        // 1995, pas « Jumanji: Open World » (plus populaire sur TMDB).
        let results = vec![
            TmdbSearchResult {
                id: Some(299536), // Jumanji: Open World (suite, très populaire)
                title: Some("Jumanji: Open World".to_string()),
                original_title: Some("Jumanji: Open World".to_string()),
                release_date: Some("2025-12-10".to_string()),
                popularity: Some(900.0),
                ..Default::default()
            },
            TmdbSearchResult {
                id: Some(8963), // Jumanji (1995)
                title: Some("Jumanji".to_string()),
                original_title: Some("Jumanji".to_string()),
                release_date: Some("1995-12-15".to_string()),
                popularity: Some(60.0),
                ..Default::default()
            },
        ];
        let query = "Jumanji";
        let scores: Vec<(f64, i64)> = results
            .iter()
            .map(|r| (title_similarity(query, r), r.id.unwrap()))
            .collect();
        assert!(
            scores[1].0 > scores[0].0,
            "1995 Jumanji ({}) should outscore Open World ({})",
            scores[1].0,
            scores[0].0
        );
    }

    #[test]
    fn sequel_query_prefers_sequel() {
        // La recherche TMDB avec year=2019 ne ramène que le good film ;
        // vérifions que le score du bon film domine quand même les homonymes.
        let sequel = TmdbSearchResult {
            id: Some(474350),
            title: Some("Jumanji: The Next Level".to_string()),
            original_title: Some("Jumanji: The Next Level".to_string()),
            release_date: Some("2019-12-09".to_string()),
            popularity: Some(300.0),
            ..Default::default()
        };
        let original = TmdbSearchResult {
            id: Some(8963),
            title: Some("Jumanji".to_string()),
            original_title: Some("Jumanji".to_string()),
            release_date: Some("1995-12-15".to_string()),
            popularity: Some(60.0),
            ..Default::default()
        };
        // « Jumanji: The Next Level 2019 » → title_similarity + year boost
        // doit clairement battre « Jumanji » (1995).
        let sequel_score = title_similarity("Jumanji: The Next Level", &sequel) + 0.25;
        let original_score = title_similarity("Jumanji: The Next Level", &original);
        assert!(
            sequel_score > original_score,
            "sequel ({}) should outscore original ({})",
            sequel_score,
            original_score
        );
    }

    #[test]
    fn maps_languages() {
        assert_eq!(map_tmdb_language(Some("fr-CA")), "fr");
        assert_eq!(map_tmdb_language(Some("en-US")), "en");
        assert_eq!(map_tmdb_language(Some("xx")), "en");
        assert_eq!(map_tmdb_language(None), "en");
        assert_eq!(resolve_tmdb_language(Some("fr"), Some("en-US")), "fr");
        assert_eq!(resolve_tmdb_language(Some("auto"), Some("de-DE")), "de");
        assert_eq!(resolve_tmdb_language(None, Some("es")), "es");
        assert_eq!(resolve_tmdb_language(Some(""), None), "en");
    }

    #[test]
    fn cache_respects_language() {
        let mut stored = xtream_info_to_metadata(
            &serde_json::json!({ "plot": "p", "tmdb_id": "42" }),
            &test_channel(),
            None,
            None,
            None,
        )
        .unwrap();
        // Fiche Xtream avec id TMDB : localisable seulement si une clé existe.
        assert!(cache_matches_language(&stored, "fr", false));
        assert!(!cache_matches_language(&stored, "fr", true));
        stored.tmdb_id = None;
        assert!(cache_matches_language(&stored, "fr", true));
        // Fiche TMDB : uniquement dans sa langue.
        stored.source = "tmdb".to_string();
        stored.language = Some("en".to_string());
        assert!(cache_matches_language(&stored, "en", true));
        assert!(!cache_matches_language(&stored, "fr", true));
        // Ancienne fiche TMDB sans langue : refaite.
        stored.language = None;
        assert!(!cache_matches_language(&stored, "en", true));
    }

    #[test]
    fn parses_xstream_durations() {
        let minutes = Some(Value::String("95".to_string()));
        assert_eq!(parse_xstream_duration(&minutes), Some(95));
        let hhmmss = Some(Value::String("01:35:00".to_string()));
        assert_eq!(parse_xstream_duration(&hhmmss), Some(95));
        let seconds = Some(Value::String("5700".to_string()));
        assert_eq!(parse_xstream_duration(&seconds), Some(95));
        let garbage = Some(Value::String("n/a".to_string()));
        assert_eq!(parse_xstream_duration(&garbage), None);
    }

    #[test]
    fn extracts_youtube_keys() {
        assert_eq!(youtube_key("dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(
            youtube_key("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(youtube_key("https://youtu.be/dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(
            youtube_key("www.youtube.com/embed/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(youtube_key("  "), None);
    }

    #[test]
    fn empty_info_array_is_not_an_info_object() {
        let empty: XtreamVodInfo = serde_json::from_str(r#"{"info": [], "movie_data": []}"#).unwrap();
        assert!(!has_info_object(&empty));
        let full: XtreamVodInfo =
            serde_json::from_str(r#"{"info": {"plot": "x"}, "movie_data": {}}"#).unwrap();
        assert!(has_info_object(&full));
    }

    #[test]
    fn reads_trailer_and_backdrop_inside_info() {
        let channel = test_channel();
        let info = serde_json::json!({
            "name": "Some Movie",
            "plot": "A plot.",
            "youtube_trailer": "https://www.youtube.com/watch?v=abc123",
            "backdrop_path": ["https://img.example/backdrop.jpg"]
        });
        let meta = xtream_info_to_metadata(&info, &channel, None, None, None).unwrap();
        assert_eq!(meta.trailer_key.as_deref(), Some("abc123"));
        assert_eq!(meta.trailer_site.as_deref(), Some("YouTube"));
        assert_eq!(meta.backdrop_url.as_deref(), Some("https://img.example/backdrop.jpg"));
    }

    fn test_channel() -> Channel {
        Channel {
            id: Some(1),
            name: "Some Movie".to_string(),
            url: None,
            group: None,
            image: None,
            media_type: media_type::MOVIE,
            source_id: None,
            series_id: None,
            group_id: None,
            favorite: false,
            stream_id: Some(42),
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: Some(false),
            variant_group: None,
            variant_count: None,
            variant_label: None,
            display_name: None,
            watch_ratio: None,
            progress_label: None,
            watch_later: false,
        }
    }

    #[test]
    fn xtream_metadata_requires_plot() {
        let info = serde_json::json!({"name": "Some Movie"});
        let channel = Channel {
            id: Some(1),
            name: "Some Movie".to_string(),
            url: None,
            group: None,
            image: None,
            media_type: media_type::MOVIE,
            source_id: None,
            series_id: None,
            group_id: None,
            favorite: false,
            stream_id: Some(42),
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: Some(false),
            variant_group: None,
            variant_count: None,
            variant_label: None,
            display_name: None,
            watch_ratio: None,
            progress_label: None,
            watch_later: false,
        };
        assert!(xtream_info_to_metadata(&info, &channel, None, None, None).is_none());
        let info = serde_json::json!({"name": "Some Movie", "plot": "A plot."});
        assert!(xtream_info_to_metadata(&info, &channel, None, None, None).is_some());
    }

    #[test]
    fn parses_xtream_series_info() {
        let channel = Channel {
            media_type: media_type::SERIE,
            url: Some("42".to_string()),
            ..test_channel()
        };
        let series: XtreamSeriesInfo = serde_json::from_str(
            r#"{
                "seasons": [{"season_number": 1}, {"season_number": 2}, {"season_number": 3}],
                "info": {
                    "name": "EN| Dark (2017)",
                    "cover": "https://img.example/dark.jpg",
                    "plot": "A missing child sets four families on a frantic hunt.",
                    "cast": "Louis Hofmann, Oliver Masucci",
                    "genre": "Drama / Mystery",
                    "releaseDate": "2017-12-01",
                    "rating_5based": 4.2,
                    "backdrop_path": ["https://img.example/dark-bg.jpg"],
                    "youtube_trailer": "rrwycJ08PSA",
                    "episode_run_time": "55",
                    "tmdb": "70523"
                },
                "episodes": {"1": [], "2": []}
            }"#,
        )
        .unwrap();
        let stored = xtream_series_to_metadata(&series, &channel).unwrap();
        assert_eq!(stored.tmdb_id, Some(70523));
        assert_eq!(stored.runtime, Some(55));
        assert_eq!(stored.year, Some(2017));
        assert_eq!(stored.poster_url.as_deref(), Some("https://img.example/dark.jpg"));
        assert_eq!(stored.backdrop_url.as_deref(), Some("https://img.example/dark-bg.jpg"));
        // Saisons qui ont des épisodes, pas la liste `seasons` (souvent plus longue).
        assert_eq!(stored.season_count, Some(2));
        let metadata = stored_to_movie_metadata(&stored, &channel);
        assert_eq!(metadata.kind, "series");
        assert_eq!(metadata.title, "Dark");

        // Pas de fiche : `info: []`.
        let empty: XtreamSeriesInfo =
            serde_json::from_str(r#"{"seasons": [], "info": [], "episodes": []}"#).unwrap();
        assert!(xtream_series_to_metadata(&empty, &channel).is_none());
    }

    #[test]
    fn reads_tmdb_tv_fields() {
        let result: TmdbSearchResult = serde_json::from_str(
            r#"{"id": 1396, "name": "Breaking Bad", "original_name": "Breaking Bad", "first_air_date": "2008-01-20"}"#,
        )
        .unwrap();
        assert_eq!(result.release_date.as_deref(), Some("2008-01-20"));
        assert_eq!(pick_candidate("Breaking Bad", Some(2008), None, vec![result], "test"), Some(1396));

        let details: TmdbMovieDetails = serde_json::from_str(
            r#"{
                "id": 1396, "name": "Breaking Bad", "original_name": "Breaking Bad",
                "first_air_date": "2008-01-20", "episode_run_time": [45, 47],
                "created_by": [{"name": "Vince Gilligan"}], "number_of_seasons": 5,
                "status": "Ended", "overview": "A chemistry teacher..."
            }"#,
        )
        .unwrap();
        let stored = tmdb_extract(details);
        assert_eq!(stored.title, "Breaking Bad");
        assert_eq!(stored.year, Some(2008));
        assert_eq!(stored.runtime, Some(45));
        assert_eq!(stored.director.as_deref(), Some("Vince Gilligan"));
        assert_eq!(stored.season_count, Some(5));
        assert_eq!(stored.status.as_deref(), Some("Ended"));
    }

    #[test]
    fn xtream_title_is_cleaned_on_read_but_tmdb_title_is_not() {
        let channel = test_channel();
        let info = serde_json::json!({"name": "FR - Dune 4K (2021)", "plot": "A plot."});
        let mut stored = xtream_info_to_metadata(&info, &channel, None, None, None).unwrap();
        assert_eq!(stored_to_movie_metadata(&stored, &channel).title, "Dune");

        stored.source = "tmdb".to_string();
        stored.title = "IT - Chapter Two".to_string();
        assert_eq!(stored_to_movie_metadata(&stored, &channel).title, "IT - Chapter Two");

        let raw_channel = Channel { name: "EN: Heat (1995)".to_string(), ..test_channel() };
        stored.title = String::new();
        assert_eq!(stored_to_movie_metadata(&stored, &raw_channel).title, "Heat");
    }
}

