/** Mirror of the Rust `CastMember` struct (src-tauri/src/types.rs). */
export class CastMember {
  name?: string;
  character?: string;
  profile_url?: string;
}

/**
 * Mirror of the Rust `MovieMetadata` struct (src-tauri/src/types.rs).
 * Produced by the `get_movie_metadata` Tauri command (movie details phase 1).
 * Field names are snake_case, like the other frontend models.
 */
export class MovieMetadata {
  channel_id?: number;
  /** "xtream" | "tmdb" | "none" */
  source?: string;
  /** "movie" | "series" */
  kind?: string;
  title?: string;
  original_title?: string;
  year?: number;
  overview?: string;
  /** 0..10 */
  rating?: number;
  genres?: string[];
  /** minutes */
  runtime?: number;
  cast?: CastMember[];
  director?: string;
  poster_url?: string;
  backdrop_url?: string;
  trailer_key?: string;
  trailer_site?: string;
  /** Séries : saisons proposées par le fournisseur (sinon TMDB). */
  season_count?: number;
  /** Séries : statut TMDB (« Ended », « Returning Series »…). */
  status?: string;
}
