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
  /** Versions d'un même film : id du premier canal du groupe (backend). */
  variant_group?: number;
  /** Nombre de versions visibles du film (renseigné par `search`). */
  variant_count?: number;
  /** Libellé de la version : « FR », « EN · 4K », « MULTI-SUB », « Original ». */
  variant_label?: string;
  /** Nom nettoyé (films), calculé par le backend. */
  display_name?: string;
  /** Avancement 0..1 (rangée Continue Watching uniquement). */
  watch_ratio?: number;
  /** Séries de Continue Watching : épisode à reprendre (« S1 · E3 »). */
  progress_label?: string;
  /** Dans la liste « Watch Later » (retiré automatiquement une fois commencé). */
  watch_later?: boolean;
}
