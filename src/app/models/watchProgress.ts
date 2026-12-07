/**
 * Mirror of the Rust `WatchProgress` struct (src-tauri/src/types.rs).
 * Produced by the `get_watch_progress` Tauri command (watch progress phase 4).
 * Field names are snake_case, like the other frontend models.
 */
export class WatchProgress {
  channel_id: number = 0;
  /** Playback position, in seconds. */
  position_sec: number = 0;
  /** Total duration, in seconds. */
  duration_sec: number = 0;
  /** Epoch seconds of the last upsert. */
  updated_at: number = 0;
}
