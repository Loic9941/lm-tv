import { Channel } from "./channel";

/** Mirror of the Rust `SeriesSeason` struct (src-tauri/src/types.rs),
 *  returned by the `get_series_episodes` Tauri command. */
export class SeriesSeason {
  id!: number;
  season_number!: number;
  name!: string;
  image?: string;
  episodes: Channel[] = [];
}
