export enum MediaType {
  livestream = 0,
  movie = 1,
  serie = 2,
  group = 3,
  season = 4,
}

/** Films et séries s'affichent en affiche 2:3 ; le reste (live, catégories, saisons) en 16:9. */
export function isPosterType(channel: { media_type?: number }): boolean {
  return channel.media_type == MediaType.movie || channel.media_type == MediaType.serie;
}
