import { MediaType } from "./mediaType";

export class Channel {
  id?: number;
  name?: string;
  group_id?: number;
  image?: string;
  url?: string;
  media_type?: MediaType;
  source_id?: number;
  favorite?: boolean;
  stream_id?: number;
  tv_archive?: boolean;
  hidden?: boolean;
  /** Non-null pour les épisodes de séries Xtream (stockés comme movies). */
  series_id?: number;
  season_id?: number;
  episode_num?: number;
}
