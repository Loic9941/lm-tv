import { Channel } from "./channel";

/** Mirror of the Rust `SeriesSeason` struct (src-tauri/src/types.rs). */
export class SeriesSeason {
  id!: number;
  season_number!: number;
  name!: string;
  image?: string;
  episodes: Channel[] = [];
}

/** Mirror of the Rust `EpisodeProgress` struct. */
export class EpisodeProgress {
  channel_id!: number;
  position_sec?: number;
  duration_sec?: number;
  updated_at?: number;
  last_watched?: number;
}

/** Mirror of the Rust `SeriesNext` struct : épisode à lancer (`series::next_episode`). */
export class SeriesNext {
  channel_id?: number;
  /** Position de reprise si l'épisode est en cours. */
  position_sec?: number;
  ratio?: number;
  started = false;
  /** Dernier épisode terminé. */
  finished = false;
}

/** Réponse de `get_series_episodes`. */
export class SeriesEpisodes {
  seasons: SeriesSeason[] = [];
  progress: EpisodeProgress[] = [];
  next!: SeriesNext;
}
