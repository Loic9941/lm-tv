export class Settings {
  recording_path?: string;
  use_stream_caching?: boolean;
  mpv_params?: string;
  default_view?: number;
  volume?: number;
  refresh_on_start?: boolean;
  restream_port?: number;
  enable_tray_icon?: boolean;
  zoom?: number;
  default_sort?: number;
  enable_hwdec?: boolean;
  always_ask_save?: boolean;
  enable_gpu?: boolean;
  tmdb_api_key?: string;
  /** TMDB metadata language ("en", "fr"…); "auto" or unset = system language. */
  tmdb_language?: string;
  /** General setting: show livestreams (default true). */
  enable_livestreams?: boolean;
  /** General setting: show movies/VODs (default true). */
  enable_movies?: boolean;
}
