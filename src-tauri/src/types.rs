use std::{
    collections::HashMap,
    sync::{Arc, atomic::AtomicBool},
    thread::JoinHandle,
};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Channel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    pub url: Option<String>,
    pub group: Option<String>,
    pub image: Option<String>,
    pub media_type: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<i64>,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tv_archive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_num: Option<i64>,
    pub hidden: Option<bool>,
    /// Versions d'un même film (même affiche, autres langues/qualités) : id du
    /// premier canal du groupe. `None` = film sans autre version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_group: Option<i64>,
    /// Nombre de versions visibles du groupe (rempli par `search` uniquement).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_count: Option<i64>,
    /// Libellé de la version (« FR », « EN · 4K », « MULTI-SUB »), rempli pour
    /// les canaux groupés par `search` et `get_movie_variants`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_label: Option<String>,
    /// Nom nettoyé pour l'affichage (films uniquement), calculé à la lecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Avancement 0..1 (rangée Continue Watching uniquement).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_ratio: Option<f64>,
    /// Séries de Continue Watching : épisode à reprendre (« S1 · E3 »).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_label: Option<String>,
    /// Dans la liste « Watch Later » (retiré automatiquement une fois commencé).
    #[serde(default)]
    pub watch_later: bool,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct Season {
    pub id: Option<i64>,
    pub name: String,
    pub season_number: i64,
    pub image: Option<String>,
    pub series_id: u64,
    pub source_id: i64,
}

/// Progression d'un épisode (fiche série) : position/durée suivies par mpv,
/// `last_watched` posé au lancement.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct EpisodeProgress {
    pub channel_id: i64,
    pub position_sec: Option<f64>,
    pub duration_sec: Option<f64>,
    pub updated_at: Option<i64>,
    pub last_watched: Option<i64>,
}

/// Épisode à proposer pour une série (voir `series::next_episode`).
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct SeriesNext {
    /// Épisode à lancer (`None` : série sans épisode).
    pub channel_id: Option<i64>,
    /// Position de reprise si l'épisode est en cours.
    pub position_sec: Option<f64>,
    /// Avancement 0..1 de l'épisode en cours.
    pub ratio: Option<f64>,
    /// Série réellement commencée (Continue Watching).
    pub started: bool,
    /// Dernier épisode terminé : la série passe dans History.
    pub finished: bool,
    pub last_activity: Option<i64>,
}

/// Réponse de `get_series_episodes` : saisons, progression et épisode à lancer.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct SeriesEpisodes {
    pub seasons: Vec<SeriesSeason>,
    pub progress: Vec<EpisodeProgress>,
    pub next: SeriesNext,
}

/// Une saison et ses épisodes, pour la fiche série (`get_series_episodes`).
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct SeriesSeason {
    pub id: i64,
    pub season_number: i64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub episodes: Vec<Channel>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Source {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub source_type: u8,
    pub use_tvg_id: Option<bool>,
    pub enabled: bool,
    pub user_agent: Option<String>,
    pub max_streams: Option<u8>,
    pub stream_user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<i64>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct XtreamStatus {
    pub user_info: XtreamStatusUserInfo,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct XtreamStatusUserInfo {
    pub exp_date: serde_json::Value,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Settings {
    pub recording_path: Option<String>,
    pub mpv_params: Option<String>,
    pub use_stream_caching: Option<bool>,
    pub default_view: Option<u8>,
    pub volume: Option<u8>,
    pub refresh_on_start: Option<bool>,
    pub restream_port: Option<u16>,
    pub enable_tray_icon: Option<bool>,
    pub zoom: Option<u16>,
    pub default_sort: Option<u8>,
    pub enable_hwdec: Option<bool>,
    pub always_ask_save: Option<bool>,
    pub enable_gpu: Option<bool>,
    pub tmdb_api_key: Option<String>,
    /// Langue des fiches TMDB (« en », « fr »…) ; `None` ou « auto » : langue du système.
    pub tmdb_language: Option<String>,
    /// Réglage général : afficher les livestreams (défaut : oui).
    pub enable_livestreams: Option<bool>,
    /// Réglage général : afficher les films/VODs (défaut : oui).
    pub enable_movies: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct StoredMovieMetadata {
    pub channel_id: i64,
    pub source: String,
    pub tmdb_id: Option<i64>,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub overview: Option<String>,
    pub rating: Option<f64>,
    pub genres: Option<String>,
    pub runtime: Option<i64>,
    pub cast_json: Option<String>,
    pub director: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub trailer_key: Option<String>,
    pub trailer_site: Option<String>,
    pub fetched_at: Option<i64>,
    /// Langue TMDB de la fiche (« fr »…) ; `None` pour une fiche Xtream brute.
    pub language: Option<String>,
    /// Séries : nombre de saisons (celles du fournisseur, sinon TMDB).
    pub season_count: Option<i64>,
    /// Séries : statut TMDB (« Ended », « Returning Series »…).
    pub status: Option<String>,
}

/// Progression de lecture d'un film (watch progress phase 4).
/// Upsertée toutes les ~5 s pendant la lecture via le socket IPC de mpv.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct WatchProgress {
    pub channel_id: i64,
    /// Position de lecture en secondes.
    pub position_sec: f64,
    /// Durée totale en secondes.
    pub duration_sec: f64,
    /// Horodatage du dernier upsert (epoch secondes).
    pub updated_at: i64,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct CastMember {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_url: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct MovieMetadata {
    pub channel_id: i64,
    pub source: String,
    /// « movie » | « series ».
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<i64>,
    pub cast: Vec<CastMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub director: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backdrop_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trailer_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trailer_site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Filters {
    pub query: Option<String>,
    pub source_ids: Vec<i64>,
    pub media_types: Option<Vec<u8>>,
    pub view_type: u8,
    pub page: u8,
    pub group_id: Option<i64>,
    pub use_keywords: bool,
    pub sort: u8,
    /// Langue/région des catégories (« FR », « EU »…), voir `metadata::parse_category_name`.
    #[serde(default)]
    pub language: Option<String>,
}

/// Catégorie pour le filtre de l'accueil : nom nettoyé, langue/région et
/// nombre de cartes visibles pour les types de média courants.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub language: Option<String>,
    pub count: i64,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize, Default)]
pub struct ChannelHttpHeaders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<i64>,
    pub referrer: Option<String>,
    pub user_agent: Option<String>,
    pub http_origin: Option<String>,
    pub ignore_ssl: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct CustomChannel {
    pub data: Channel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<ChannelHttpHeaders>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct Group {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<i64>,
    pub hidden: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct IdName {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct CustomChannelExtraData {
    pub headers: Option<ChannelHttpHeaders>,
    pub group: Option<Group>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ExportedGroup {
    pub group: Group,
    pub channels: Vec<CustomChannel>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ExportedSource {
    pub source: Source,
    pub groups: Vec<ExportedGroup>,
    pub channels: Vec<CustomChannel>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct EPG {
    pub epg_id: String,
    pub title: String,
    pub description: String,
    pub start_time: String,
    pub start_timestamp: i64,
    pub end_time: String,
    pub timeshift_url: Option<String>,
    pub has_archive: bool,
    pub now_playing: bool,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct EPGNotify {
    pub epg_id: String,
    pub title: String,
    pub start_timestamp: i64,
    pub channel_name: String,
}

#[derive(Debug, Default)]
pub struct AppState {
    pub notify_stop: Arc<AtomicBool>,
    pub thread_handle: Option<JoinHandle<Result<(), anyhow::Error>>>,
    pub restream_stop_signal: Arc<AtomicBool>,

    pub play_stop: HashMap<i64, IndexMap<String, CancellationToken>>,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct NetworkInfo {
    pub port: u16,
    pub local_ips: Vec<String>,
    pub wan_ip: String,
}

#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
pub struct ChannelPreserve {
    pub name: String,
    pub favorite: bool,
    pub last_watched: Option<usize>,
    pub hidden: Option<bool>,
    #[serde(default)]
    pub is_group: bool,
    /// Horodatage d'ajout à « Watch Later » (None = absent de la liste).
    #[serde(default)]
    pub watch_later: Option<i64>,
}
