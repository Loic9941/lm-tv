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
/// `|`, `,`, `-`, `.` or `_`), case-insensitively.
fn strip_standalone_token(working: &str, tag: &str) -> String {
    let upper_tag = tag.to_uppercase();
    working
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(|token| {
            if token.to_uppercase() == upper_tag {
                ""
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn clean_movie_name(raw: &str) -> CleanedName {
    let mut working = raw.trim().to_string();

    // 1. Extract year from (1999), [1999] or a trailing standalone token.
    let mut year: Option<u16> = None;
    if let Some(caps) = Regex::new(r"[\[(]\s*((?:19|20)\d{2})\s*[\]\)]")
        .unwrap()
        .captures(&working)
    {
        year = caps
            .get(1)
            .and_then(|m| m.as_str().parse::<u16>().ok());
        working = Regex::new(r"[\[(]\s*(?:19|20)\d{2}\s*[\]\)]")
            .unwrap()
            .replace_all(&working, "")
            .to_string();
    }
    if year.is_none() {
        if let Some(caps) = Regex::new(r"(?i)\b((?:19|20)\d{2})\b\s*$")
            .unwrap()
            .captures(&working)
        {
            year = caps
                .get(1)
                .and_then(|m| m.as_str().parse::<u16>().ok());
            working = Regex::new(r"(?i)\b(?:19|20)\d{2}\b\s*$")
                .unwrap()
                .replace_all(&working, "")
                .to_string();
        }
    }

    // 2. Strip bracket groups (year already extracted above).
    working = Regex::new(r"[\[\(\{][^\]\)\}]*[\]\)\}]")
        .unwrap()
        .replace_all(&working, "")
        .to_string();

    // 3. Strip language / country / source tags (standalone tokens only).
    let language_tags = [
        "TRUEFRENCH", "FRENCH", "VOSTFR", "VFQ", "VFI", "VOSTF", "ITALIAN", "SPANISH", "DUBBED",
        "SUBBED", "MULTI", "ITA", "FRA", "FR", "VF", "IT", "EN", "ENG", "ES", "DE",
    ];
    for tag in language_tags {
        working = strip_standalone_token(&working, tag);
    }

    // 4. Strip quality / codec / source tokens (standalone tokens only).
    let quality_tags = [
        "2160P", "1080P", "720P", "480P", "4K", "X265", "X264", "H265", "H264", "HEVC", "DDP5",
        "WEB-DL", "WEBRIP", "BLURAY", "BRRIP", "HDRIP", "DVDRIP", "REMUX", "AAC", "MP3", "WEB",
        "FHD", "UHD", "HDR", "HD",
    ];
    for tag in quality_tags {
        working = strip_standalone_token(&working, tag);
    }

    // 5. Normalize.
    working = Regex::new(r"\s*\|\s*").unwrap().replace_all(&working, " ").to_string();
    working = Regex::new(r"\s+").unwrap().replace_all(&working, " ").to_string();
    working = working.trim().trim_matches(|c| "-_.,| ".contains(c)).trim().to_string();

    // 6. Fallback to the raw name when nothing meaningful is left.
    let title = if working.is_empty() {
        raw.to_string()
    } else {
        working
    };
    CleanedName { title, year }
}

fn map_tmdb_language(lang: Option<&str>) -> String {
    let primary = lang
        .unwrap_or("en")
        .split(['-', '_'])
        .next()
        .unwrap_or("en")
        .to_lowercase();
    match primary.as_str() {
        "fr" | "en" | "it" | "es" | "de" | "pt" | "ru" | "zh" | "ja" | "ar" | "hi" | "ko" => {
            primary
        }
        _ => "en".to_string(),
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
    /// "YYYY-MM-DD" (films) — sert au départage des homonymes.
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    popularity: Option<f64>,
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

#[derive(Deserialize, Default)]
struct TmdbMovieDetails {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    runtime: Option<i64>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    genres: Option<Vec<TmdbGenre>>,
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

async fn tmdb_search_movie(
    client: &Client,
    api_key: &str,
    query: &str,
    year: Option<u16>,
    language: &str,
) -> Result<Option<i64>> {
    let build_url = |year: Option<String>| -> Result<reqwest::Url> {
        let mut url = reqwest::Url::parse(&format!("{TMDB_BASE_URL}/search/movie"))?;
        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("language", language)
            .append_pair("api_key", api_key);
        if let Some(year) = year {
            url.query_pairs_mut().append_pair("year", &year);
        }
        Ok(url)
    };
    let fetch = |url: reqwest::Url| async move {
        client
            .get(url)
            .send()
            .await?
            .json::<TmdbSearchResponse>()
            .await
            .map(|r| r.results)
    };
    // Le premier résultat n'est pas toujours le bon film (TMDB ordonne par
    // popularité : « Jumanji 4k » peut matcher « Jumanji: Open World »).
    // On compare les meilleurs candidats au titre recherché avant de trancher.
    let pick = |results: Vec<TmdbSearchResult>| -> Option<i64> {
        results
            .into_iter()
            .filter(|r| r.id.is_some())
            .map(|r| {
                let similarity = title_similarity(query, &r);
                let year_boost = match (year, r.release_date.as_deref().and_then(|d| d.get(..4))) {
                    (Some(y), Some(d)) if d.parse::<u16>().ok() == Some(y) => 0.25,
                    (Some(_), Some(_)) => -0.25,
                    _ => 0.0,
                };
                // Sans année dans le nom, la popularité TMDB départage
                // légèrement les ex-aequo (le film le plus connu gagne).
                let popularity_boost = if year.is_none() {
                    r.popularity.unwrap_or(0.0).min(500.0) / 5000.0
                } else {
                    0.0
                };
                (similarity + year_boost + popularity_boost, r.id.unwrap())
            })
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, id)| id)
    };
    let year_str = year.map(|y| y.to_string());
    if let Some(id) = pick(fetch(build_url(year_str.clone())?).await?) {
        return Ok(Some(id));
    }
    if year_str.is_some() {
        if let Some(id) = pick(fetch(build_url(None)?).await?) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

async fn tmdb_movie_details(
    client: &Client,
    api_key: &str,
    id: i64,
    language: &str,
) -> Result<Option<TmdbMovieDetails>> {
    let mut url = reqwest::Url::parse(&format!("{TMDB_BASE_URL}/movie/{id}"))?;
    url.query_pairs_mut()
        .append_pair("language", language)
        .append_pair("append_to_response", "credits,videos")
        .append_pair("api_key", api_key);
    let details = client
        .get(url)
        .send()
        .await?
        .json::<TmdbMovieDetails>()
        .await?;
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
        .flatten();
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
        runtime: details.runtime,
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
    let backdrop_url = json_string(&backdrop_path).or_else(|| {
        json_string(&info.get("backdrop_path").cloned())
            .map(|p| {
                if p.starts_with("http") {
                    p
                } else {
                    format!("{TMDB_IMAGE_BASE_URL}/w780{p}")
                }
            })
    });
    Some(StoredMovieMetadata {
        channel_id: channel.id?,
        source: "xtream".to_string(),
        tmdb_id: json_i64(&info.get("tmdb_id").cloned()),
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
        runtime: parse_xstream_duration(&info.get("duration").cloned()),
        cast_json: serde_json::to_string(&cast).ok(),
        director: json_string(&info.get("director").cloned()),
        poster_url: movie_image
            .filter(|s| !s.trim().is_empty())
            .or_else(|| json_string(&info.get("movie_image").cloned()).or_else(|| json_string(&info.get("cover").cloned()))),
        backdrop_url,
        trailer_key: youtube_trailer.clone().filter(|s| !s.trim().is_empty()),
        trailer_site: youtube_trailer
            .filter(|s| !s.trim().is_empty())
            .map(|_| "YouTube".to_string()),
        fetched_at: Some(chrono::Utc::now().timestamp()),
    })
}

async fn fetch_xtream_vod_info(
    source: &Source,
    channel: &Channel,
) -> Result<Option<StoredMovieMetadata>> {
    let _stream_id = channel.stream_id.context("no stream id")?;
    let mut url = build_xtream_url(&mut source.clone())?;
    let user_agent = crate::utils::get_user_agent_from_source(source)?;
    let client = Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECONDS))
        .build()?;
    url.query_pairs_mut()
        .append_pair("action", "get_vod_info");
    let fetch = |url: reqwest::Url, client: Client| async move {
        client
            .get(url)
            .send()
            .await?
            .json::<XtreamVodInfo>()
            .await
            .context("bad vod info payload")
    };
    let mut info = fetch(url.clone(), client.clone()).await?;
    if info.info.is_none() {
        // Some panels expect the stream URL instead of the stream id.
        if let Some(stream_url) = channel.url.as_deref() {
            url.query_pairs_mut().append_pair("vod_link", stream_url);
            info = fetch(url, client).await?;
        }
    }
    let XtreamVodInfo {
        info: info_value,
        movie_image,
        backdrop_path,
        youtube_trailer,
    } = info;
    let info = match info_value {
        Some(value @ Value::Object(_)) => value,
        Some(other) => other,
        None => return Ok(None),
    };
    Ok(xtream_info_to_metadata(
        &info, channel, movie_image, backdrop_path, youtube_trailer,
    ))
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

fn stored_to_movie_metadata(stored: &StoredMovieMetadata, channel: &Channel) -> MovieMetadata {
    let cast: Vec<CastMember> = stored
        .cast_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Vec<CastMember>>(json).ok())
        .unwrap_or_default();
    MovieMetadata {
        channel_id: stored.channel_id,
        source: stored.source.clone(),
        title: if stored.title.trim().is_empty() {
            channel.name.clone()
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
    }
}

pub async fn get_movie_metadata(
    channel_id: i64,
    refresh: Option<bool>,
    language: Option<String>,
) -> Result<MovieMetadata> {
    let channel = sql::get_channel_by_id(channel_id)?;
    if channel.media_type != media_type::MOVIE {
        anyhow::bail!("Channel {channel_id} is not a movie");
    }
    let channel_id = channel.id.context("no channel id")?;
    let tmdb_language = map_tmdb_language(language.as_deref());

    // 1. Cache.
    if !refresh.unwrap_or(false) {
        if let Ok(Some(stored)) = sql::get_movie_metadata(channel_id) {
            let fresh = stored
                .fetched_at
                .map(|ts| chrono::Utc::now().timestamp() - ts < CACHE_TTL_SECONDS)
                .unwrap_or(false);
            if fresh {
                return Ok(stored_to_movie_metadata(&stored, &channel));
            }
        }
    }

    let client = http_client()?;

    // 2. Xtream provider tier.
    if let Some(source_id) = channel.source_id {
        if let Ok(source) = sql::get_source_from_id(source_id) {
            if source.source_type == source_type::XTREAM {
                match fetch_xtream_vod_info(&source, &channel).await {
                    Ok(Some(stored)) => {
                        let _ = sql::upsert_movie_metadata(&stored);
                        return Ok(stored_to_movie_metadata(&stored, &channel));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::log(format!("Xtream VOD info failed for channel {channel_id}: {e:?}"));
                    }
                }
            }
        }
    }

    // 3. TMDB tier.
    let cleaned = clean_movie_name(&channel.name);
    let api_key = settings::get_settings()
        .ok()
        .and_then(|s| s.tmdb_api_key)
        .filter(|k| !k.trim().is_empty());
    if let Some(api_key) = api_key {
        match tmdb_search_movie(
            &client,
            &api_key,
            &cleaned.title,
            cleaned.year,
            &tmdb_language,
        )
        .await
        {
            Ok(Some(id)) => match tmdb_movie_details(&client, &api_key, id, &tmdb_language).await {
                Ok(Some(details)) => {
                    let mut stored = tmdb_extract(details);
                    stored.channel_id = channel_id;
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        assert!(xtream_info_to_metadata(&info, &channel, None, None, None).is_none());
        let info = serde_json::json!({"name": "Some Movie", "plot": "A plot."});
        assert!(xtream_info_to_metadata(&info, &channel, None, None, None).is_some());
    }
}