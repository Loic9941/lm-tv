/**
 * Mirror of the Rust `DecoderError` struct (src-tauri/src/mpv.rs), payload of
 * the `mpv_decoder_error` event: mpv has no decoder for one of the streams.
 */
export interface DecoderError {
  codec: string;
  /** "video": playback was stopped. "audio": playback continues without sound. */
  kind: "video" | "audio" | "other";
  message: string;
}

export const DECODER_ERROR_EVENT = "mpv_decoder_error";
