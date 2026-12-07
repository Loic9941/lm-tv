use std::{collections::HashMap, env::consts::OS};

use anyhow::{Context, Result};
use directories::UserDirs;

use crate::{sql, types::Settings};

pub const MPV_PARAMS: &str = "mpvParams";
pub const USE_STREAM_CACHING: &str = "useStreamingCaching";
pub const RECORDING_PATH: &str = "recordingPath";
pub const DEFAULT_VIEW: &str = "defaultView";
pub const VOLUME: &str = "volume";
pub const REFRESH_ON_START: &str = "refreshOnStart";
pub const RESTREAM_PORT: &str = "restreamPort";
pub const ENABLE_TRAY_ICON: &str = "enableTrayIcon";
pub const ZOOM: &str = "zoom";
pub const DEFAULT_SORT: &str = "defaultSort";
pub const ENABLE_HWDEC: &str = "enableHWDEC";
pub const ALWAYS_ASK_SAVE: &str = "alwaysAskSave";
pub const ENABLE_GPU: &str = "enableGPU";
pub const TMDB_API_KEY: &str = "tmdbApiKey";
pub const TMDB_LANGUAGE: &str = "tmdbLanguage";
pub const ENABLE_LIVESTREAMS: &str = "enableLivestreams";
pub const ENABLE_MOVIES: &str = "enableMovies";

pub fn get_settings() -> Result<Settings> {
    let map = sql::get_settings()?;
    let settings = Settings {
        mpv_params: map.get(MPV_PARAMS).map(|s| s.to_string()),
        recording_path: map.get(RECORDING_PATH).map(|s| s.to_string()),
        use_stream_caching: map.get(USE_STREAM_CACHING).and_then(|s| s.parse().ok()),
        default_view: map.get(DEFAULT_VIEW).and_then(|s| s.parse().ok()),
        volume: map.get(VOLUME).and_then(|s| s.parse().ok()),
        refresh_on_start: map.get(REFRESH_ON_START).and_then(|s| s.parse().ok()),
        restream_port: map.get(RESTREAM_PORT).and_then(|s| s.parse().ok()),
        enable_tray_icon: if OS == "linux" {
            Some(false)
        } else {
            map.get(ENABLE_TRAY_ICON).and_then(|s| s.parse().ok())
        },
        zoom: map.get(ZOOM).and_then(|s| s.parse().ok()),
        default_sort: map.get(DEFAULT_SORT).and_then(|s| s.parse().ok()),
        enable_hwdec: map.get(ENABLE_HWDEC).and_then(|s| s.parse().ok()),
        always_ask_save: map.get(ALWAYS_ASK_SAVE).and_then(|s| s.parse().ok()),
        enable_gpu: map.get(ENABLE_GPU).and_then(|s| s.parse().ok()),
        tmdb_api_key: map.get(TMDB_API_KEY).map(|s| s.to_string()),
        tmdb_language: map.get(TMDB_LANGUAGE).map(|s| s.to_string()),
        enable_livestreams: map.get(ENABLE_LIVESTREAMS).and_then(|s| s.parse().ok()),
        enable_movies: map.get(ENABLE_MOVIES).and_then(|s| s.parse().ok()),
    };
    Ok(settings)
}

pub fn update_settings(settings: Settings) -> Result<()> {
    let mut map: HashMap<String, Option<String>> = HashMap::with_capacity(13);

    map.insert(MPV_PARAMS.to_string(), settings.mpv_params);

    if let Some(recording_path) = settings.recording_path {
        map.insert(RECORDING_PATH.to_string(), Some(recording_path));
    }
    if let Some(use_stream_caching) = settings.use_stream_caching {
        map.insert(
            USE_STREAM_CACHING.to_string(),
            Some(use_stream_caching.to_string()),
        );
    }
    if let Some(default_view) = settings.default_view {
        map.insert(DEFAULT_VIEW.to_string(), Some(default_view.to_string()));
    }
    if let Some(volume) = settings.volume {
        map.insert(VOLUME.to_string(), Some(volume.to_string()));
    }
    if let Some(refresh_on_start) = settings.refresh_on_start {
        map.insert(
            REFRESH_ON_START.to_string(),
            Some(refresh_on_start.to_string()),
        );
    }
    if let Some(port) = settings.restream_port {
        map.insert(RESTREAM_PORT.to_string(), Some(port.to_string()));
    }
    if let Some(enable_tray) = settings.enable_tray_icon {
        map.insert(ENABLE_TRAY_ICON.to_string(), Some(enable_tray.to_string()));
    }
    if let Some(zoom) = settings.zoom {
        map.insert(ZOOM.to_string(), Some(zoom.to_string()));
    }
    if let Some(sort) = settings.default_sort {
        map.insert(DEFAULT_SORT.to_string(), Some(sort.to_string()));
    }
    if let Some(hwdec) = settings.enable_hwdec {
        map.insert(ENABLE_HWDEC.to_string(), Some(hwdec.to_string()));
    }
    if let Some(save) = settings.always_ask_save {
        map.insert(ALWAYS_ASK_SAVE.to_string(), Some(save.to_string()));
    }
    if let Some(gpu) = settings.enable_gpu {
        map.insert(ENABLE_GPU.to_string(), Some(gpu.to_string()));
    }
    if let Some(tmdb_api_key) = settings.tmdb_api_key {
        map.insert(TMDB_API_KEY.to_string(), Some(tmdb_api_key));
    }
    if let Some(tmdb_language) = settings.tmdb_language {
        map.insert(TMDB_LANGUAGE.to_string(), Some(tmdb_language));
    }
    if let Some(enabled) = settings.enable_livestreams {
        map.insert(ENABLE_LIVESTREAMS.to_string(), Some(enabled.to_string()));
    }
    if let Some(enabled) = settings.enable_movies {
        map.insert(ENABLE_MOVIES.to_string(), Some(enabled.to_string()));
    }
    sql::update_settings(map)?;
    Ok(())
}

/// Types de média désactivés par les réglages généraux « Show livestreams » /
/// « Show movies ».
pub fn disabled_media_types(settings: &Settings) -> Vec<u8> {
    let mut disabled = Vec::new();
    if settings.enable_livestreams == Some(false) {
        disabled.push(crate::media_type::LIVESTREAM);
    }
    if settings.enable_movies == Some(false) {
        disabled.push(crate::media_type::MOVIE);
    }
    disabled
}

/// Retire des filtres les types de média désactivés. Appliqué côté backend à
/// chaque `search` / `bulk_update` : grille, catégories, rangées du browse et
/// actions groupées respectent le réglage, quel que soit l'état du frontend.
/// Les épisodes d'une série (`series_id`) ne sont pas concernés : `sql::search`
/// force leur type.
pub fn apply_media_type_settings(filters: &mut crate::types::Filters) -> Result<()> {
    let disabled = disabled_media_types(&get_settings()?);
    if let Some(media_types) = filters.media_types.as_mut() {
        media_types.retain(|t| !disabled.contains(t));
    }
    Ok(())
}

pub fn get_default_record_path() -> Result<String> {
    let user_dirs = UserDirs::new().context("Failed to get user dirs")?;
    let mut path = user_dirs
        .video_dir()
        .context("No videos dir in ~, please set a recording path in Settings")?
        .to_owned();
    path.push("open-tv");
    std::fs::create_dir_all(&path)?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_type;

    fn settings(live: Option<bool>, movies: Option<bool>) -> Settings {
        Settings {
            recording_path: None,
            mpv_params: None,
            use_stream_caching: None,
            default_view: None,
            volume: None,
            refresh_on_start: None,
            restream_port: None,
            enable_tray_icon: None,
            zoom: None,
            default_sort: None,
            enable_hwdec: None,
            always_ask_save: None,
            enable_gpu: None,
            tmdb_api_key: None,
            tmdb_language: None,
            enable_livestreams: live,
            enable_movies: movies,
        }
    }

    #[test]
    fn media_types_enabled_by_default() {
        assert!(disabled_media_types(&settings(None, None)).is_empty());
        assert!(disabled_media_types(&settings(Some(true), Some(true))).is_empty());
    }

    #[test]
    fn disabled_media_types_follow_settings() {
        assert_eq!(
            disabled_media_types(&settings(Some(false), None)),
            vec![media_type::LIVESTREAM]
        );
        assert_eq!(
            disabled_media_types(&settings(Some(false), Some(false))),
            vec![media_type::LIVESTREAM, media_type::MOVIE]
        );
    }
}
