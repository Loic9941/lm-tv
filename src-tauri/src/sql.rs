use std::vec;
use std::{collections::HashMap, sync::LazyLock};

use crate::log::log;
use crate::sort_type;
use crate::types::{
    ChannelPreserve, CustomChannel, CustomChannelExtraData, EPGNotify, ExportedGroup, Group,
    IdName, Season, StoredMovieMetadata, WatchProgress,
};
use crate::{
    media_type, source_type,
    types::{Channel, ChannelHttpHeaders, Filters, Source},
    view_type,
};
use anyhow::{Context, Result, anyhow};
use directories::ProjectDirs;
use r2d2::{Pool, PooledConnection};
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{OptionalExtension, Row, Transaction, params, params_from_iter};
use rusqlite_migration::{M, Migrations};

const PAGE_SIZE: u8 = 36;
pub const DB_NAME: &str = "db.sqlite";
static CONN: LazyLock<Pool<SqliteConnectionManager>> = LazyLock::new(|| create_connection_pool());

pub fn get_conn() -> Result<PooledConnection<SqliteConnectionManager>> {
    CONN.try_get().context("No sqlite conns available")
}

fn create_connection_pool() -> Pool<SqliteConnectionManager> {
    let manager = SqliteConnectionManager::file(get_and_create_sqlite_db_path());
    r2d2::Pool::builder().max_size(20).build(manager).unwrap()
}

fn get_and_create_sqlite_db_path() -> String {
    let mut path = ProjectDirs::from("dev", "fredol", "open-tv")
        .unwrap()
        .data_dir()
        .to_owned();
    if !path.exists() {
        std::fs::create_dir_all(&path).unwrap();
    }
    path.push(DB_NAME);
    return path.to_string_lossy().to_string();
}

fn create_structure() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        r#"
CREATE TABLE "sources" (
  "id"          INTEGER PRIMARY KEY,
  "name"        varchar(100),
  "source_type" integer,
  "url"         varchar(500),
  "username"    varchar(100),
  "password"    varchar(100),
  "enabled"     integer DEFAULT 1
);

CREATE TABLE "channels" (
  "id" INTEGER PRIMARY KEY,
  "name" varchar(100),
  "image" varchar(500),
  "url" varchar(500),
  "media_type" integer,
  "source_id" integer,
  "favorite" integer,
  "series_id" integer,
  "group_id" integer,
  FOREIGN KEY (source_id) REFERENCES sources(id)
  FOREIGN KEY (group_id) REFERENCES groups(id)
);

CREATE TABLE "settings" (
  "key" VARCHAR(50) PRIMARY KEY,
  "value" VARCHAR(100)
);

CREATE TABLE "groups" (
  "id" INTEGER PRIMARY KEY,
  "name" varchar(100),
  "image" varchar(500),
  "source_id" integer,
  FOREIGN KEY (source_id) REFERENCES sources(id)
);

CREATE INDEX index_channel_name ON channels(name);
CREATE UNIQUE INDEX channels_unique ON channels(name, url);

CREATE UNIQUE INDEX index_source_name ON sources(name);
CREATE INDEX index_source_enabled ON sources(enabled);

CREATE UNIQUE INDEX index_group_unique ON groups(name, source_id);
CREATE INDEX index_group_name ON groups(name);

CREATE INDEX index_channel_source_id ON channels(source_id);
CREATE INDEX index_channel_favorite ON channels(favorite);
CREATE INDEX index_channel_series_id ON channels(series_id);
CREATE INDEX index_channel_group_id ON channels(group_id);
CREATE INDEX index_channel_media_type ON channels(media_type);

CREATE INDEX index_group_source_id ON groups(source_id);
"#,
    )?;
    Ok(())
}

fn structure_exists() -> Result<bool> {
    let sql = get_conn()?;
    let table_exists: bool = sql
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'channels' LIMIT 1",
            [],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some();
    Ok(table_exists)
}

pub fn create_or_initialize_db() -> Result<()> {
    if !structure_exists()? {
        create_structure()?;
    }
    apply_migrations()?;
    backfill_variant_groups()?;
    Ok(())
}

/// Version de l'algorithme de regroupement. L'incrémenter recalcule les
/// groupes de toutes les sources au prochain démarrage.
const VARIANT_GROUPS_VERSION: &str = "2"; // 2 : séries Xtream incluses
const VARIANT_GROUPS_VERSION_KEY: &str = "variantGroupsVersion";

/// Les sources importées avant cette fonctionnalité n'ont pas de groupes : on
/// les calcule une fois au démarrage (ensuite, à chaque import/refresh).
fn backfill_variant_groups() -> Result<()> {
    let current: Option<String> = get_conn()?
        .query_row(
            "SELECT value FROM settings WHERE key = ?",
            params![VARIANT_GROUPS_VERSION_KEY],
            |r| r.get(0),
        )
        .optional()?;
    if current.as_deref() == Some(VARIANT_GROUPS_VERSION) {
        return Ok(());
    }
    do_tx(|tx| {
        let source_ids: Vec<i64> = tx
            .prepare("SELECT id FROM sources")?
            .query_map([], |r| r.get(0))?
            .filter_map(Result::ok)
            .collect();
        for source_id in source_ids {
            compute_variant_groups(tx, source_id)?;
        }
        tx.execute(
            r#"
            INSERT INTO settings (key, value) VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = ?2
            "#,
            params![VARIANT_GROUPS_VERSION_KEY, VARIANT_GROUPS_VERSION],
        )?;
        Ok(())
    })
}

fn apply_migrations() -> Result<()> {
    let mut sql = get_conn()?;
    let migrations = Migrations::new(vec![
        M::up(
            r#"
                DROP INDEX IF EXISTS channels_unique;
                CREATE UNIQUE INDEX channels_unique ON channels(name, url, source_id);
                CREATE TABLE IF NOT EXISTS "channel_http_headers" (
                    "id" INTEGER PRIMARY KEY,
                    "channel_id" integer,
                    "referrer" varchar(500),
                    "user_agent" varchar(500),
                    "http_origin" varchar(500),
                    "ignore_ssl" integer DEFAULT 0,
                    FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
                );
                CREATE UNIQUE INDEX IF NOT EXISTS index_channel_http_headers_channel_id ON channel_http_headers(channel_id);
                ALTER TABLE sources ADD COLUMN use_tvg_id integer;
                UPDATE sources SET use_tvg_id = 1 WHERE source_type in (0,1);
            "#,
        ),
        M::up(
            r#"
                ALTER TABLE channels ADD COLUMN stream_id integer;
                CREATE INDEX IF NOT EXISTS index_channels_stream_id on channels(stream_id);
                CREATE TABLE IF NOT EXISTS "epg" (
                  "id" INTEGER PRIMARY KEY,
                  "epg_id" varchar(25),
                  "channel_name" varchar(100),
                  "title" varchar(100),
                  "start_timestamp" INTEGER
                );
                CREATE UNIQUE INDEX IF NOT EXISTS index_epg_epg_id on epg(epg_id);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN last_watched integer;
              CREATE INDEX index_channels_last_watched on channels(last_watched);

              DROP INDEX IF EXISTS channels_unique;
              DELETE FROM channels
              WHERE ROWID NOT IN (
                  SELECT MIN(ROWID)
                  FROM channels
                  GROUP BY name, source_id
              );
              CREATE UNIQUE INDEX channels_unique ON channels(name, source_id);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN tv_archive integer;
              CREATE INDEX index_channels_tv_archive on channels(tv_archive);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE groups
              ADD COLUMN media_type INTEGER;
              CREATE INDEX index_groups_media_type ON groups(media_type);

              ALTER TABLE channels
              ADD COLUMN season_id INTEGER;
              CREATE INDEX index_channels_season_id ON channels(season_id);

              ALTER TABLE channels
              ADD COLUMN episode_num INTEGER;
              CREATE INDEX index_channels_episode_num on channels(episode_num);

              CREATE TABLE IF NOT EXISTS "seasons" (
                "id" INTEGER PRIMARY KEY,
                "name" VARCHAR(50),
                "season_number" INTEGER,
                "series_id" INTEGER,
                "source_id" INTEGER,
                "image" varchar(200),
                FOREIGN KEY (source_id) REFERENCES sources(id) ON DELETE CASCADE
              );
              CREATE INDEX index_seasons_name ON seasons(name);
              CREATE UNIQUE INDEX unique_seasons ON seasons(season_number, series_id, source_id);
            "#,
        ),
        M::up(
            r#"
              DROP INDEX IF EXISTS channels_unique;
              CREATE UNIQUE INDEX channels_unique ON channels(name, source_id, url, series_id, season_id);
        "#,
        ),
        M::up(
            r#"
              ALTER TABLE sources ADD COLUMN user_agent varchar(500);
              ALTER TABLE sources ADD COLUMN max_streams integer;
              ALTER TABLE sources ADD COLUMN stream_user_agent varchar(500);
              ALTER TABLE channels ADD COLUMN hidden integer DEFAULT 0;
              ALTER TABLE groups ADD COLUMN hidden integer DEFAULT 0;
              CREATE INDEX index_channels_hidden ON channels(hidden);
              CREATE INDEX index_groups_hidden ON groups(hidden);
              ANALYZE;
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE sources ADD COLUMN last_updated integer;
              ANALYZE;
            "#,
        ),
        M::up(
            r#"
              CREATE TABLE IF NOT EXISTS "movie_metadata" (
                "channel_id"     INTEGER PRIMARY KEY,
                "source"         varchar(10),
                "tmdb_id"        INTEGER,
                "title"          varchar(300),
                "original_title" varchar(300),
                "year"           INTEGER,
                "overview"       TEXT,
                "rating"         REAL,
                "genres"         varchar(300),
                "runtime"        INTEGER,
                "cast_json"      TEXT,
                "director"       varchar(300),
                "poster_url"     varchar(500),
                "backdrop_url"   varchar(500),
                "trailer_key"    varchar(50),
                "trailer_site"   varchar(20),
                "fetched_at"     INTEGER,
                FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
              );
              CREATE INDEX IF NOT EXISTS index_movie_metadata_source ON movie_metadata(source);
              ANALYZE;
            "#,
        ),
        M::up(
            r#"
              CREATE TABLE IF NOT EXISTS "watch_progress" (
                "channel_id"   INTEGER PRIMARY KEY,
                "position_sec" REAL,
                "duration_sec" REAL,
                "updated_at"   INTEGER,
                FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
              );
              ANALYZE;
            "#,
        ),
        // Les ids de `channels` sont réutilisés après un refresh de source et
        // `PRAGMA foreign_keys` n'est pas actif : les lignes déjà en base peuvent
        // pointer vers un autre film. Le cache de métadonnées est vidé (il se
        // reconstruit à la demande), la progression orpheline est supprimée.
        M::up(
            r#"
              DELETE FROM movie_metadata;
              DELETE FROM watch_progress WHERE channel_id NOT IN (SELECT id FROM channels);
            "#,
        ),
        // Matching TMDB amélioré (préfixes de catégorie, seuil de similarité) :
        // les fiches TMDB déjà en cache peuvent être fausses, on les refait.
        M::up(
            r#"
              DELETE FROM movie_metadata WHERE source = 'tmdb';
            "#,
        ),
        // Versions d'un même film (voir `compute_variant_groups`).
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN variant_group INTEGER;
              CREATE INDEX index_channels_variant_group ON channels(variant_group);
              ANALYZE;
            "#,
        ),
        // Langue des fiches TMDB (réglage « TMDB language ») : une fiche dans une
        // autre langue que celle demandée est refaite.
        M::up(
            r#"
              ALTER TABLE movie_metadata ADD COLUMN language varchar(10);
            "#,
        ),
        // Fiches de séries (même table, indexée par le canal de la série).
        M::up(
            r#"
              ALTER TABLE movie_metadata ADD COLUMN season_count INTEGER;
              ALTER TABLE movie_metadata ADD COLUMN status varchar(50);
            "#,
        ),
    ]);
    migrations.to_latest(&mut sql)?;
    Ok(())
}

pub fn drop_db() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        "DROP TABLE channels; DROP TABLE groups; DROP TABLE sources; DROP TABLE settings;",
    )?;
    Ok(())
}

pub fn create_or_find_source_by_name(tx: &Transaction, source: &Source) -> Result<i64> {
    let id: Option<i64> = tx
        .query_row(
            "SELECT id FROM sources WHERE name = ?1",
            params![source.name],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        return Ok(id);
    }
    tx.execute(
    "INSERT INTO sources (name, source_type, url, username, password, use_tvg_id, user_agent, max_streams, last_updated) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    params![source.name, source.source_type.clone() as u8, source.url, source.username, source.password, source.use_tvg_id, source.user_agent, source.max_streams, chrono::Utc::now().timestamp()],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn insert_season(tx: &Transaction, season: Season) -> Result<i64> {
    tx.execute(
        r#"
        INSERT INTO seasons (name, image, series_id, season_number, source_id)
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT (series_id, season_number, source_id)
        DO UPDATE SET
          image = excluded.image,
          name = excluded.name
        "#,
        params![
            season.name,
            season.image,
            season.series_id,
            season.season_number,
            season.source_id,
        ],
    )?;
    Ok(tx.query_row(
        r#"
        SELECT id
        FROM seasons
        WHERE series_id = ?
        AND season_number = ?
        AND source_id = ?
      "#,
        params![season.series_id, season.season_number, season.source_id],
        |r| r.get(0),
    )?)
}

pub fn insert_channel(tx: &Transaction, channel: Channel) -> Result<()> {
    tx.execute(
        r#"
INSERT INTO channels (name, group_id, image, url, source_id, media_type, series_id, favorite, stream_id, tv_archive, season_id, episode_num)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
ON CONFLICT (name, source_id, url, series_id, season_id)
DO UPDATE SET
    url = excluded.url,
    media_type = excluded.media_type,
    stream_id = excluded.stream_id,
    image = excluded.image,
    series_id = excluded.series_id,
    tv_archive = excluded.tv_archive,
    season_id = excluded.season_id;
"#,
        params![
            channel.name,
            channel.group_id,
            channel.image,
            channel.url,
            channel.source_id,
            channel.media_type as u8,
            channel.series_id,
            channel.favorite,
            channel.stream_id,
            channel.tv_archive,
            channel.season_id,
            channel.episode_num
        ],
    )?;
    Ok(())
}

pub fn insert_channel_headers(tx: &Transaction, headers: ChannelHttpHeaders) -> Result<()> {
    tx.execute(
        r#"
INSERT OR IGNORE INTO channel_http_headers (channel_id, referrer, user_agent, http_origin, ignore_ssl)
VALUES (?, ?, ?, ?, ?);
"#,
        params![
            headers.channel_id,
            headers.referrer,
            headers.user_agent,
            headers.http_origin,
            headers.ignore_ssl
        ],
    )?;
    Ok(())
}

fn get_or_insert_group(
    tx: &Transaction,
    group: &str,
    image: &Option<String>,
    source_id: &i64,
    media_type: u8,
) -> Result<i64> {
    let rows_changed = tx.execute(
        r#"
        INSERT OR IGNORE INTO groups (name, image, source_id, media_type)
        VALUES (?, ?, ?, ?);
        "#,
        params![group, &image, source_id, media_type],
    )?;
    if rows_changed == 0 {
        return Ok(tx.query_row(
            "SELECT id FROM groups WHERE name = ? and source_id = ?",
            params![group, source_id],
            |row| row.get::<_, i64>("id"),
        )?);
    }
    Ok(tx.last_insert_rowid())
}

pub fn set_channel_group_id(
    groups: &mut HashMap<String, i64>,
    channel: &mut Channel,
    tx: &Transaction,
    source_id: &i64,
) -> Result<()> {
    if channel.group.is_none() {
        return Ok(());
    }
    if !groups.contains_key(channel.group.as_ref().unwrap()) {
        let id = get_or_insert_group(
            tx,
            channel.group.as_ref().unwrap(),
            &channel.image,
            source_id,
            channel.media_type,
        )?;
        groups.insert(channel.group.clone().unwrap(), id);
        channel.group_id = Some(id);
    } else {
        channel.group_id = groups
            .get(channel.group.as_ref().unwrap())
            .map(|x| x.to_owned());
    }
    Ok(())
}

pub fn get_channel_headers_by_id(id: i64) -> Result<Option<ChannelHttpHeaders>> {
    let sql = get_conn()?;
    let headers = sql
        .query_row(
            "SELECT * FROM channel_http_headers WHERE channel_id = ?",
            params![id],
            row_to_channel_headers,
        )
        .optional()?;
    Ok(headers)
}

fn row_to_channel_headers(row: &Row) -> Result<ChannelHttpHeaders, rusqlite::Error> {
    Ok(ChannelHttpHeaders {
        id: row.get("id")?,
        channel_id: row.get("channel_id")?,
        http_origin: row.get("http_origin")?,
        referrer: row.get("referrer")?,
        user_agent: row.get("user_agent")?,
        ignore_ssl: row.get("ignore_ssl")?,
    })
}

pub fn get_settings() -> Result<HashMap<String, String>> {
    let sql = get_conn()?;
    let map = sql
        .prepare("SELECT key, value FROM Settings")?
        .query_map([], |row| {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            Ok((key, value))
        })?
        .filter_map(Result::ok)
        .collect();
    Ok(map)
}

pub fn update_settings(map: HashMap<String, Option<String>>) -> Result<()> {
    let mut sql: PooledConnection<SqliteConnectionManager> = get_conn()?;
    let tx = sql.transaction()?;
    for (key, value) in map {
        tx.execute(
            r#"
            INSERT INTO Settings (key, value)
            VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = ?2
            "#,
            params![key, value],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn search(filters: Filters) -> Result<Vec<Channel>> {
    if filters.view_type == view_type::CATEGORIES
        && filters.group_id.is_none()
        && filters.series_id.is_none()
    {
        return search_group(filters);
    }
    if filters.view_type == view_type::HIDDEN {
        return search_hidden(filters);
    }
    if filters.series_id.is_some() && filters.season.is_none() {
        return search_series(filters);
    }
    let sql = get_conn()?;
    search_channels(&sql, filters)
}

/// Ids des catégories des sources dont le préfixe vaut `language` (« FR », « EU »…).
fn group_ids_for_language(
    sql: &rusqlite::Connection,
    source_ids: &[i64],
    language: &str,
) -> Result<Vec<i64>> {
    let wanted = language.to_uppercase();
    let ids = sql
        .prepare(&format!(
            "SELECT id, name FROM groups WHERE source_id IN ({})",
            generate_placeholders(source_ids.len())
        ))?
        .query_map(params_from_iter(source_ids.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .filter_map(Result::ok)
        .filter(|(_, name)| {
            crate::metadata::parse_category_name(name.as_deref().unwrap_or_default()).0.as_deref()
                == Some(wanted.as_str())
        })
        .map(|(id, _)| id)
        .collect();
    Ok(ids)
}

/// Condition SQL du filtre de langue sur `column` (ids entiers issus de la base,
/// inlinés sans risque). `None` si le filtre ne s'applique pas : pas de langue,
/// catégorie choisie (plus précise) ou navigation dans une série.
fn language_condition(
    sql: &rusqlite::Connection,
    filters: &Filters,
    column: &str,
) -> Result<Option<String>> {
    let Some(language) = filters.language.as_deref().filter(|l| !l.is_empty()) else {
        return Ok(None);
    };
    if filters.group_id.is_some() || filters.series_id.is_some() {
        return Ok(None);
    }
    let ids = group_ids_for_language(sql, &filters.source_ids, language)?;
    if ids.is_empty() {
        return Ok(Some(" AND 0".to_string()));
    }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    Ok(Some(format!(" AND {column} IN ({list})")))
}

/// Catégories pour le filtre de l'accueil : nom nettoyé, langue, nombre de
/// cartes visibles (types de média courants). Les catégories vides sont omises.
pub fn get_categories(filters: Filters) -> Result<Vec<crate::types::Category>> {
    let sql = get_conn()?;
    let media_types = filters.media_types.clone().context("no media types")?;
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));
    let counts: HashMap<i64, i64> = sql
        .prepare(&format!(
            r#"
            SELECT group_id, COUNT(*) FROM channels
            WHERE source_id IN ({}) AND media_type IN ({})
            AND hidden = 0 AND url IS NOT NULL AND group_id IS NOT NULL
            AND (variant_group IS NULL OR variant_group = id)
            GROUP BY group_id
            "#,
            generate_placeholders(filters.source_ids.len()),
            generate_placeholders(media_types.len())
        ))?
        .query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(Result::ok)
        .collect();
    let categories = sql
        .prepare(&format!(
            "SELECT id, name FROM groups WHERE source_id IN ({}) AND hidden = 0 ORDER BY id",
            generate_placeholders(filters.source_ids.len())
        ))?
        .query_map(params_from_iter(filters.source_ids.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .filter_map(Result::ok)
        .filter_map(|(id, name)| {
            let count = *counts.get(&id)?;
            let name = name.unwrap_or_default();
            let (language, display_name) = crate::metadata::parse_category_name(&name);
            Some(crate::types::Category { id, name, display_name, language, count })
        })
        .collect();
    Ok(categories)
}

/// History : un vrai film n'y figure que terminé (live et épisodes : toujours).
fn history_finished_condition(alias: &str) -> String {
    format!(
        " AND NOT ({alias}.media_type = {} AND {alias}.series_id IS NULL AND {alias}.episode_num IS NULL \
         AND NOT EXISTS (SELECT 1 FROM watch_progress wp WHERE wp.channel_id = {alias}.id \
         AND wp.duration_sec > 0 AND wp.position_sec >= wp.duration_sec * {}))",
        media_type::MOVIE,
        crate::mpv::FINISHED_RATIO
    )
}

/// En dessous, un film est « à peine commencé » : ni Continue Watching ni History.
pub const MIN_CONTINUE_SEC: f64 = 60.0;

/// Rangée Continue Watching : films commencés (≥ 1 min) et non terminés, du plus
/// récemment regardé au plus ancien, une carte par film (versions regroupées).
pub fn continue_watching(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    continue_watching_on(&sql, &filters)
}

fn continue_watching_on(sql: &rusqlite::Connection, filters: &Filters) -> Result<Vec<Channel>> {
    let media_types = filters.media_types.clone().context("no media types")?;
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));
    let rows: Vec<(Channel, f64)> = sql
        .prepare(&format!(
            r#"
            SELECT c.*, wp.position_sec / wp.duration_sec AS ratio
            FROM watch_progress wp JOIN channels c ON c.id = wp.channel_id
            WHERE c.source_id IN ({}) AND c.media_type IN ({})
            AND c.hidden = 0 AND c.url IS NOT NULL
            AND wp.duration_sec > 0 AND wp.position_sec >= {}
            AND wp.position_sec < wp.duration_sec * {}
            ORDER BY wp.updated_at DESC
            LIMIT 100
            "#,
            generate_placeholders(filters.source_ids.len()),
            generate_placeholders(media_types.len()),
            MIN_CONTINUE_SEC,
            crate::mpv::FINISHED_RATIO
        ))?
        .query_map(params_from_iter(params), |r| Ok((row_to_channel(r)?, r.get("ratio")?)))?
        .filter_map(Result::ok)
        .collect();
    let mut seen_groups = std::collections::HashSet::new();
    let mut channels: Vec<Channel> = rows
        .into_iter()
        .filter(|(c, _)| c.variant_group.map_or(true, |g| seen_groups.insert(g)))
        .map(|(mut c, ratio)| {
            c.watch_ratio = Some(ratio);
            c
        })
        .take(PAGE_SIZE as usize)
        .collect();
    fill_variant_counts(sql, &mut channels)?;
    Ok(channels)
}

/// Recherche de canaux (grille, favoris, historique, catégorie, saison).
/// Séparée de `search` pour être testable sur une base en mémoire.
fn search_channels(sql: &rusqlite::Connection, filters: Filters) -> Result<Vec<Channel>> {
    let language_main = language_condition(sql, &filters, "c.group_id")?;
    let language_sibling = language_condition(sql, &filters, "v.group_id")?;
    let offset: u16 = filters.page as u16 * PAGE_SIZE as u16 - PAGE_SIZE as u16;
    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters.media_types.clone().unwrap(),
    };
    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let mut sql_query = format!(
        r#"
        SELECT * FROM CHANNELS c
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 0"#,
        get_keywords_sql(keywords.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len()),
    );
    let mut baked_params = 2;
    if filters.view_type == view_type::FAVORITES && filters.series_id.is_none() {
        sql_query += "\nAND favorite = 1";
    }
    if let Some(ref condition) = language_main {
        sql_query += condition;
    }

    if filters.series_id.is_some() {
        sql_query += &format!("\nAND series_id = ?");
        baked_params += 1;
    } else if filters.group_id.is_some() {
        sql_query += &format!("\nAND group_id = ?");
        baked_params += 1;
    }
    if filters.season.is_some() {
        sql_query += &format!("\nAND season_id = ?");
        baked_params += 1;
    }
    let order = match filters.sort {
        sort_type::ALPHABETICAL_DESC => "DESC",
        _ => "ASC",
    };
    if filters.view_type == view_type::HISTORY {
        sql_query += "\nAND last_watched IS NOT NULL";
        // Vrais films : seulement ceux terminés (les autres sont dans Continue
        // Watching ou à peine commencés). Live et épisodes : pas de progression.
        sql_query += &history_finished_condition("c");
    }
    // Une seule carte par film (versions regroupées par `compute_variant_groups`).
    // - Vue complète sans recherche : le représentant est le premier canal du
    //   groupe (`variant_group = id`).
    // - Recherche, catégorie, favoris, historique : la version qui correspond
    //   n'est pas forcément la première (« Bienvenue » ne trouve que la version
    //   FR). Une ligne est gardée si aucune autre version du groupe ne remplit
    //   les mêmes conditions avant elle : plus petit id, ou plus récemment vue
    //   pour l'historique. `NOT EXISTS` permet à SQLite de s'arrêter à la page
    //   demandée, comme la requête sans regroupement. Un `ROW_NUMBER()` coûtait
    //   environ 1 s sur une recherche large.
    // Les épisodes de séries (series_id) ne sont pas groupés.
    let is_history = filters.view_type == view_type::HISTORY;
    let language_filtered = language_main.is_some();
    let mut dedupe_keywords = false;
    let mut dedupe_group = false;
    if filters.series_id.is_none() {
        let full_listing = query.is_empty()
            && filters.group_id.is_none()
            && !language_filtered
            && filters.view_type != view_type::FAVORITES
            && !is_history;
        if full_listing {
            sql_query += "\nAND (variant_group IS NULL OR variant_group = id)";
        } else {
            // Colonnes non qualifiées de `get_keywords_sql` : résolues sur `v`.
            let mut sibling = format!(
                "v.variant_group = c.variant_group AND v.hidden = 0 AND v.url IS NOT NULL AND ({})",
                get_keywords_sql(keywords.len())
            );
            dedupe_keywords = true;
            if filters.view_type == view_type::FAVORITES {
                sibling += " AND v.favorite = 1";
            }
            if filters.group_id.is_some() {
                sibling += " AND v.group_id = ?";
                dedupe_group = true;
            }
            if let Some(ref condition) = language_sibling {
                sibling += condition;
            }
            if is_history {
                sibling += &history_finished_condition("v");
                sibling += " AND v.last_watched IS NOT NULL AND (v.last_watched > c.last_watched \
                             OR (v.last_watched = c.last_watched AND v.id < c.id))";
            } else {
                sibling += " AND v.id < c.id";
            }
            sql_query += &format!(
                "\nAND (c.variant_group IS NULL OR NOT EXISTS (SELECT 1 FROM channels v WHERE {sibling}))"
            );
        }
    }
    if is_history {
        sql_query += "\nORDER BY last_watched DESC";
    } else if filters.season.is_some() {
        sql_query += &format!("\nORDER BY episode_num {0}, name {0}", order)
    } else if filters.sort != sort_type::PROVIDER {
        sql_query += &format!("\nORDER BY name {}", order);
    } else {
        sql_query += "\nORDER BY id";
    }
    sql_query += "\nLIMIT ?, ?";
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(
        baked_params + media_types.len() + filters.source_ids.len() + keywords.len(),
    );
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));
    if let Some(ref series_id) = filters.series_id {
        params.push(series_id);
    } else if let Some(ref group) = filters.group_id {
        params.push(group);
    }
    if let Some(ref season) = filters.season {
        params.push(season);
    }
    if dedupe_keywords {
        params.extend(to_to_sql(&keywords));
    }
    if dedupe_group {
        if let Some(ref group) = filters.group_id {
            params.push(group);
        }
    }
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let mut channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_channel)?
        .filter_map(Result::ok)
        .collect();
    fill_variant_counts(sql, &mut channels)?;
    Ok(channels)
}

// ---------------------------------------------------------------------------
// Versions d'un même film (variant groups)
// ---------------------------------------------------------------------------

/// Les fournisseurs proposent souvent le même film en plusieurs langues ou
/// qualités (« EN| Jumanji », « FR| Jumanji », « Jumanji 4K [MULTI-SUB] »).
/// Toutes ces versions utilisent la même affiche (URL TMDB identique) : on les
/// regroupe par URL d'image, au sein d'une source.
///
/// Garde-fous :
/// - une même image partagée par plus de `MAX_VARIANTS_PER_GROUP` entrées est
///   un visuel générique (documentaires, sport, Coran…), pas un film ;
/// - les noms d'épisodes (`S01 E05`) sont exclus : les séries M3U ne sont pas
///   gérées ici.
///
/// `variant_group` = id du premier canal du groupe (le représentant par défaut).
pub const MAX_VARIANTS_PER_GROUP: usize = 12;
static EPISODE_NAME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)\bS\d{1,2}\s?E\d{1,4}\b").unwrap());

/// Condition SQL « le canal ?1 et toutes ses versions ».
const VARIANTS_OF: &str =
    "id = ?1 OR variant_group = (SELECT variant_group FROM channels WHERE id = ?1)";

pub fn compute_variant_groups(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE channels SET variant_group = NULL WHERE source_id = ? AND variant_group IS NOT NULL",
        params![source_id],
    )?;
    // Clé (type, image) : un film et une série ne sont jamais versions l'un de l'autre.
    // Séries Xtream : une ligne SERIE par langue (« EN| Jumanji », « IT| Jumanji »).
    let mut by_image: HashMap<(u8, String), Vec<i64>> = HashMap::new();
    {
        let mut stmt = tx.prepare(
            r#"
            SELECT id, name, image, media_type FROM channels
            WHERE source_id = ?
            AND media_type IN (?, ?)
            AND series_id IS NULL
            AND episode_num IS NULL
            AND url IS NOT NULL
            AND image IS NOT NULL AND image <> ''
            ORDER BY id
            "#,
        )?;
        let rows = stmt.query_map(
            params![source_id, media_type::MOVIE, media_type::SERIE],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, u8>(3)?,
                ))
            },
        )?;
        for row in rows {
            let (id, name, image, kind) = row?;
            if kind == media_type::MOVIE && EPISODE_NAME.is_match(name.as_deref().unwrap_or_default()) {
                continue;
            }
            by_image.entry((kind, image)).or_default().push(id);
        }
    }
    let mut update = tx.prepare("UPDATE channels SET variant_group = ? WHERE id = ?")?;
    for ids in by_image.values() {
        if ids.len() < 2 || ids.len() > MAX_VARIANTS_PER_GROUP {
            continue;
        }
        let group = ids[0];
        for id in ids {
            update.execute(params![group, id])?;
        }
    }
    Ok(())
}

/// Renseigne `variant_count` (versions visibles) pour les canaux groupés.
fn fill_variant_counts(sql: &rusqlite::Connection, channels: &mut [Channel]) -> Result<()> {
    let groups: Vec<i64> = channels.iter().filter_map(|c| c.variant_group).collect();
    if groups.is_empty() {
        return Ok(());
    }
    let counts: HashMap<i64, i64> = sql
        .prepare(&format!(
            "SELECT variant_group, COUNT(*) FROM channels WHERE hidden = 0 AND variant_group IN ({}) GROUP BY variant_group",
            generate_placeholders(groups.len())
        ))?
        .query_map(params_from_iter(groups.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(Result::ok)
        .collect();
    for channel in channels.iter_mut() {
        if let Some(group) = channel.variant_group {
            channel.variant_count = counts.get(&group).copied();
            channel.variant_label = Some(crate::metadata::variant_label(&channel.name));
        }
    }
    Ok(())
}

/// Canaux dans l'ordre des `ids` donnés (suggestions), avec leurs versions.
pub fn get_channels_by_ids(ids: &[i64]) -> Result<Vec<Channel>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = get_conn()?;
    let mut by_id: HashMap<i64, Channel> = sql
        .prepare(&format!(
            "SELECT * FROM channels WHERE id IN ({})",
            generate_placeholders(ids.len())
        ))?
        .query_map(params_from_iter(ids.iter()), row_to_channel)?
        .filter_map(Result::ok)
        .filter_map(|c| Some((c.id?, c)))
        .collect();
    let mut channels: Vec<Channel> = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    fill_variant_counts(&sql, &mut channels)?;
    Ok(channels)
}

/// Le canal et toutes ses versions visibles, dans l'ordre du fournisseur.
pub fn get_variants(channel_id: i64) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let channels = sql
        .prepare(&format!(
            "SELECT * FROM channels WHERE ({VARIANTS_OF}) AND (hidden = 0 OR id = ?1) ORDER BY id"
        ))?
        .query_map(params![channel_id], row_to_channel)?
        .filter_map(Result::ok)
        .map(|mut c: Channel| {
            c.variant_label = Some(crate::metadata::variant_label(&c.name));
            c
        })
        .collect();
    Ok(channels)
}

fn search_series(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset: u16 = filters.page as u16 * PAGE_SIZE as u16 - PAGE_SIZE as u16;
    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let mut sql_query = format!(
        r#"
      SELECT *
      FROM seasons
      WHERE ({})
      AND source_id = ?
      AND series_id = ?
      "#,
        get_keywords_sql(keywords.len()),
    );
    let order = match filters.sort {
        sort_type::ALPHABETICAL_DESC => "DESC",
        _ => "ASC",
    };
    sql_query += &format!("\nORDER BY season_number {}", order);
    sql_query += "\nLIMIT ?, ?";
    let mut params: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(2 + filters.source_ids.len() + keywords.len());
    params.extend(to_to_sql(&keywords));
    params.push(filters.source_ids.first().context("no source ids")?);
    params.push(filters.series_id.as_ref().context("no series id")?);
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), season_row_to_channel)?
        .filter_map(Result::ok)
        .collect();
    Ok(channels)
}

fn season_row_to_channel(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    Ok(Channel {
        id: row.get("id")?,
        image: row.get("image")?,
        favorite: false,
        group: None,
        group_id: None,
        media_type: media_type::SEASON,
        name: row.get("name")?,
        series_id: row.get("series_id")?,
        season_id: None,
        source_id: None,
        stream_id: None,
        tv_archive: None,
        url: None,
        episode_num: None,
        hidden: Some(false),
        variant_group: None,
        variant_count: None,
        variant_label: None,
        display_name: None,
        watch_ratio: None,
    })
}

use crate::bulk_action_type;

fn get_action_params(action: u8) -> Result<(&'static str, u8)> {
    match action {
        bulk_action_type::HIDE => Ok((bulk_action_type::FIELD_HIDDEN, 1)),
        bulk_action_type::UNHIDE => Ok((bulk_action_type::FIELD_HIDDEN, 0)),
        bulk_action_type::FAVORITE => Ok((bulk_action_type::FIELD_FAVORITE, 1)),
        bulk_action_type::UNFAVORITE => Ok((bulk_action_type::FIELD_FAVORITE, 0)),
        _ => Err(anyhow!("Invalid action")),
    }
}

pub fn bulk_update(filters: Filters, action: u8) -> Result<()> {
    if filters.series_id.is_some() && filters.season.is_none() {
        return Ok(());
    }

    let (field, value) = get_action_params(action)?;

    let query = filters.query.as_deref().unwrap_or("");
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };

    if filters.view_type == view_type::CATEGORIES
        && filters.group_id.is_none()
        && filters.series_id.is_none()
    {
        return apply_bulk_categories(&filters, field, value, &keywords);
    }

    if filters.view_type == view_type::HIDDEN {
        return apply_bulk_hidden(&filters, field, value, &keywords);
    }

    apply_bulk_channels(&filters, field, value, &keywords)
}

fn apply_bulk_categories(
    filters: &Filters,
    field: &str,
    value: u8,
    keywords: &[String],
) -> Result<()> {
    if field == bulk_action_type::FIELD_FAVORITE {
        return Ok(());
    }

    let sql = get_conn()?;
    let media_types = filters
        .media_types
        .as_ref()
        .context("media types not found")?;

    let mut sql_query = format!(
        r#"
        UPDATE groups
        SET {} = {}
        WHERE ({})
        AND source_id in ({})
        AND (media_type IS NULL OR media_type in ({}))
        "#,
        field,
        value,
        get_keywords_sql(keywords.len()),
        generate_placeholders(filters.source_ids.len()),
        generate_placeholders(media_types.len())
    );

    sql_query += "\nAND hidden = 0";

    let mut params: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(keywords.len() + filters.source_ids.len() + media_types.len());
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(media_types));

    sql.execute(&sql_query, params_from_iter(params))?;
    Ok(())
}

fn apply_bulk_hidden(filters: &Filters, field: &str, value: u8, keywords: &[String]) -> Result<()> {
    let sql = get_conn()?;
    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters
            .media_types
            .clone()
            .context("media types not found")?,
    };

    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();

    let sql_query_channels = format!(
        r#"
        UPDATE channels
        SET {} = {}
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 1
        "#,
        field,
        value,
        get_keywords_sql(keywords.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len())
    );
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));

    sql.execute(&sql_query_channels, params_from_iter(params))?;

    if field != bulk_action_type::FIELD_FAVORITE {
        let mut params_groups: Vec<&dyn rusqlite::ToSql> = Vec::new();
        let sql_query_groups = format!(
            r#"
            UPDATE groups
            SET {} = {}
            WHERE ({})
            AND source_id IN ({})
            AND (media_type IS NULL OR media_type IN ({}))
            AND hidden = 1
            "#,
            field,
            value,
            get_keywords_sql(keywords.len()),
            generate_placeholders(filters.source_ids.len()),
            generate_placeholders(media_types.len())
        );
        params_groups.extend(to_to_sql(keywords));
        params_groups.extend(to_to_sql(&filters.source_ids));
        params_groups.extend(to_to_sql(&media_types));
        sql.execute(&sql_query_groups, params_from_iter(params_groups))?;
    }
    Ok(())
}

fn apply_bulk_channels(
    filters: &Filters,
    field: &str,
    value: u8,
    keywords: &[String],
) -> Result<()> {
    let sql = get_conn()?;
    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters
            .media_types
            .clone()
            .context("media types not found")?,
    };

    let mut sql_query = format!(
        r#"
        UPDATE channels
        SET {} = {}
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 0"#,
        field,
        value,
        get_keywords_sql(keywords.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len()),
    );

    if filters.view_type == view_type::FAVORITES && filters.series_id.is_none() {
        sql_query += "\nAND favorite = 1";
    }

    if filters.series_id.is_some() {
        sql_query += "\nAND series_id = ?";
    } else if filters.group_id.is_some() {
        sql_query += "\nAND group_id = ?";
    }
    if filters.season.is_some() {
        sql_query += "\nAND season_id = ?";
    }

    if filters.view_type == view_type::HISTORY {
        sql_query += "\nAND last_watched IS NOT NULL";
    }
    // « Hide all » avec une langue choisie ne doit toucher que cette langue.
    if let Some(condition) = language_condition(&sql, filters, "group_id")? {
        sql_query += &condition;
    }

    let mut params: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(media_types.len() + filters.source_ids.len() + keywords.len() + 3);
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));
    if let Some(ref series_id) = filters.series_id {
        params.push(series_id);
    } else if let Some(ref group) = filters.group_id {
        params.push(group);
    }
    if let Some(ref season) = filters.season {
        params.push(season);
    }

    sql.execute(&sql_query, params_from_iter(params))?;
    Ok(())
}

fn search_hidden(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset: u16 = filters.page as u16 * PAGE_SIZE as u16 - PAGE_SIZE as u16;

    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters.media_types.clone().unwrap(),
    };

    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };

    let keywords_sql = get_keywords_sql(keywords.len());
    let media_placeholders = generate_placeholders(media_types.len());
    let source_placeholders = generate_placeholders(filters.source_ids.len());

    let sql_query = format!(
        r#"
        SELECT id, image, name, series_id, source_id, stream_id, tv_archive, url, episode_num, hidden, media_type, NULL as group_id, NULL as season_id, favorite
        FROM channels
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND hidden = 1
        UNION ALL
        SELECT id, image, name, NULL as series_id, source_id, NULL as stream_id, NULL as tv_archive, NULL as url, NULL as episode_num, hidden, 3 as media_type, NULL as group_id, NULL as season_id, 0 as favorite
        FROM groups
        WHERE ({})
        AND source_id IN ({})
        AND (media_type IS NULL OR media_type IN ({}))
        AND hidden = 1
        ORDER BY name ASC
        LIMIT ?, ?
        "#,
        keywords_sql,
        media_placeholders,
        source_placeholders,
        keywords_sql,
        source_placeholders,
        media_placeholders
    );

    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();

    // Channels params
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));

    // Groups params
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));

    params.push(&offset);
    params.push(&PAGE_SIZE);

    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_channel)?
        .filter_map(Result::ok)
        .collect();

    Ok(channels)
}

fn to_to_sql<T: rusqlite::ToSql>(values: &[T]) -> Vec<&dyn rusqlite::ToSql> {
    values.iter().map(|x| x as &dyn rusqlite::ToSql).collect()
}

fn get_keywords_sql(size: usize) -> String {
    std::iter::repeat("name LIKE ?")
        .take(size)
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn generate_placeholders(size: usize) -> String {
    std::iter::repeat("?")
        .take(size)
        .collect::<Vec<_>>()
        .join(",")
}

pub fn series_has_episodes(series_id: u64, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    let series_exists = sql
        .query_row(
            r#"
      SELECT 1
      FROM channels
      WHERE series_id = ? AND source_id = ?
      LIMIT 1
    "#,
            params![series_id, source_id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some();
    Ok(series_exists)
}

fn to_sql_like(query: Option<String>) -> String {
    query.map(|x| format!("%{x}%")).unwrap_or("%".to_string())
}

pub fn search_group(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset: u16 = filters.page as u16 * PAGE_SIZE as u16 - PAGE_SIZE as u16;
    let query = filters.query.unwrap_or("".to_string());
    let media_types = filters.media_types.context("no media types")?;
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(2 + filters.source_ids.len());
    let mut sql_query = format!(
        r#"
        SELECT *
        FROM groups
        WHERE ({})
        AND source_id in ({})
        AND (media_type IS NULL OR media_type in ({}))
    "#,
        get_keywords_sql(keywords.len()),
        generate_placeholders(filters.source_ids.len()),
        generate_placeholders(media_types.len())
    );
    sql_query += "\nAND hidden = 0";
    if filters.sort != sort_type::PROVIDER {
        let order = match filters.sort {
            sort_type::ALPHABETICAL_ASC => "ASC",
            sort_type::ALPHABETICAL_DESC => "DESC",
            _ => "ASC",
        };
        sql_query += &format!("\nORDER BY name {}", order);
    }
    sql_query += "\nLIMIT ?, ?";
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_group)?
        .filter_map(Result::ok)
        .collect();
    Ok(channels)
}

fn row_to_group(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    let channel = Channel {
        id: row.get("id")?,
        name: row.get("name")?,
        group: None,
        image: row.get("image")?,
        media_type: media_type::GROUP,
        url: None,
        series_id: None,
        group_id: None,
        favorite: false,
        source_id: row.get("source_id")?,
        stream_id: None,
        tv_archive: None,
        season_id: None,
        episode_num: None,
        hidden: row.get("hidden")?,
        variant_group: None,
        variant_count: None,
        variant_label: None,
        display_name: None,
        watch_ratio: None,
    };
    let mut channel = channel;
    // Catégories : « [FR] RECEMENT AJOUTER » → « Recement Ajouter ».
    channel.display_name = Some(crate::metadata::parse_category_name(&channel.name).1);
    Ok(channel)
}

fn row_to_channel(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    let channel = Channel {
        id: row.get("id")?,
        name: row.get("name")?,
        group_id: row.get("group_id")?,
        image: row.get("image")?,
        media_type: row.get("media_type")?,
        source_id: row.get("source_id")?,
        url: row.get("url")?,
        favorite: row.get("favorite")?,
        episode_num: row.get("episode_num")?,
        series_id: None,
        group: None,
        stream_id: row.get("stream_id")?,
        tv_archive: row.get("tv_archive")?,
        season_id: row.get("season_id")?,
        hidden: row.get("hidden")?,
        // Tolérant : certaines requêtes ne sélectionnent pas cette colonne.
        variant_group: row.get("variant_group").ok().flatten(),
        variant_count: None,
        variant_label: None,
        display_name: None,
        watch_ratio: None,
    };
    let mut channel = channel;
    // Films et séries : titre lisible pour les cartes (« FR| Jumanji 4K » → « Jumanji »).
    // `name` reste le nom brut (recherche, rattachements, version).
    if channel.media_type == media_type::MOVIE || channel.media_type == media_type::SERIE {
        channel.display_name = Some(crate::metadata::display_name(&channel.name));
    } else if channel.media_type == media_type::LIVESTREAM {
        // Live : seul le préfixe fournisseur part (« FR| TF1 HD » → « TF1 HD »),
        // la qualité fait partie du nom de la chaîne.
        let stripped = crate::metadata::strip_category_prefix(&channel.name);
        if stripped != channel.name {
            channel.display_name = Some(stripped.trim().to_string());
        }
    }
    Ok(channel)
}

pub fn delete_channels_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM channels
        WHERE source_id = ?
    "#,
        params![source_id.to_string()],
    )?;
    Ok(())
}

pub fn delete_seasons_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM seasons
        WHERE source_id = ?
    "#,
        params![source_id],
    )?;
    Ok(())
}

pub fn delete_groups_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM groups
        WHERE source_id = ?
    "#,
        params!(source_id),
    )?;
    Ok(())
}

pub fn delete_source(id: i64) -> Result<()> {
    let sql = get_conn()?;
    for table in MOVIE_DATA_TABLES {
        sql.execute(
            &format!(
                "DELETE FROM {table} WHERE channel_id IN (SELECT id FROM channels WHERE source_id = ?)"
            ),
            params![id],
        )?;
    }
    sql.execute(
        r#"
        DELETE FROM channels
        WHERE source_id = ?;
    "#,
        params![id],
    )?;
    sql.execute(
        r#"
        DELETE FROM groups
        WHERE source_id = ?;
    "#,
        params![id],
    )?;
    sql.execute(
        r#"
        DELETE FROM seasons
        WHERE source_id = ?;
    "#,
        params![id],
    )?;
    let count = sql.execute(
        r#"
        DELETE FROM sources
        WHERE id = ?;
    "#,
        params![id],
    )?;
    if count != 1 {
        return Err(anyhow!("No sources were deleted"));
    }
    sql.execute("ANALYZE;", params![])?;
    Ok(())
}

pub fn get_channel_count_by_source(id: i64) -> Result<u64> {
    let sql = get_conn()?;
    let count = sql.query_row(
        "SELECT COUNT(*) FROM channels WHERE source_id = ?",
        params![id],
        |row| row.get::<_, u64>(0),
    )?;
    Ok(count)
}

pub fn source_name_exists(name: &str) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
    SELECT 1
    FROM sources
    WHERE name = ?1
    "#,
            [name],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn favorite_channel(channel_id: i64, favorite: bool) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET favorite = ?1
        WHERE id = ?2
        OR variant_group = (SELECT variant_group FROM channels WHERE id = ?2)
    "#,
        params![favorite, channel_id],
    )?;
    Ok(())
}

pub fn hide_channel(channel_id: i64, hidden: bool) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET hidden = ?1
        WHERE id = ?2
        OR variant_group = (SELECT variant_group FROM channels WHERE id = ?2)
    "#,
        params![hidden, channel_id],
    )?;
    Ok(())
}

pub fn hide_group(group_id: i64, hidden: bool) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE groups
        SET hidden = ?1
        WHERE id = ?2
    "#,
        params![hidden, group_id],
    )?;
    Ok(())
}

pub fn remove_last_watched(channel_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET last_watched = NULL
        WHERE id = ?1
        OR variant_group = (SELECT variant_group FROM channels WHERE id = ?1)
    "#,
        params![channel_id],
    )?;
    Ok(())
}

pub fn get_sources() -> Result<Vec<Source>> {
    let sql = get_conn()?;
    let sources: Vec<Source> = sql
        .prepare("SELECT * FROM sources")?
        .query_map([], row_to_source)?
        .filter_map(Result::ok)
        .collect();
    Ok(sources)
}

pub fn get_sources_by_type(source_type: u8) -> Result<Vec<Source>> {
    let sql = get_conn()?;
    let sources: Vec<Source> = sql
        .prepare("SELECT * FROM sources WHERE source_type = ?")?
        .query_map([source_type], row_to_source)?
        .filter_map(Result::ok)
        .collect();
    Ok(sources)
}

pub fn get_enabled_sources() -> Result<Vec<Source>> {
    let sql = get_conn()?;
    let sources: Vec<Source> = sql
        .prepare("SELECT * FROM sources WHERE enabled = 1")?
        .query_map([], row_to_source)?
        .filter_map(Result::ok)
        .collect();
    Ok(sources)
}

fn row_to_source(row: &Row) -> std::result::Result<Source, rusqlite::Error> {
    Ok(Source {
        id: row.get("id")?,
        name: row.get("name")?,
        username: row.get("username")?,
        password: row.get("password")?,
        url: row.get("url")?,
        source_type: row.get("source_type")?,
        url_origin: None,
        enabled: row.get("enabled")?,
        use_tvg_id: row.get("use_tvg_id")?,
        user_agent: row.get("user_agent")?,
        max_streams: row.get("max_streams")?,
        stream_user_agent: row.get("stream_user_agent")?,
        last_updated: row.get("last_updated")?,
    })
}

pub fn get_source_from_id(source_id: i64) -> Result<Source> {
    let sql = get_conn()?;
    Ok(sql.query_row(
        r#"
    SELECT * FROM sources where id = ?"#,
        [source_id],
        row_to_source,
    )?)
}

pub fn set_source_enabled(value: bool, source_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE sources
        SET enabled = ?
        WHERE id = ?
    "#,
        params![value, source_id],
    )?;
    Ok(())
}

pub fn add_custom_channel(tx: &Transaction, channel: CustomChannel) -> Result<()> {
    insert_channel(tx, channel.data)?;
    if let Some(mut headers) = channel.headers {
        if channel_headers_empty(&headers) {
            return Ok(());
        }
        headers.channel_id = Some(tx.last_insert_rowid());
        insert_channel_headers(tx, headers)?;
    }
    Ok(())
}

fn channel_headers_empty(headers: &ChannelHttpHeaders) -> bool {
    return headers.ignore_ssl.is_none()
        && headers.http_origin.is_none()
        && headers.referrer.is_none()
        && headers.user_agent.is_none();
}

pub fn get_custom_source(name: String) -> Source {
    Source {
        id: None,
        name: name.to_string(),
        enabled: true,
        username: None,
        password: None,
        source_type: source_type::CUSTOM,
        url: None,
        url_origin: None,
        use_tvg_id: None,
        user_agent: None,
        max_streams: None,
        stream_user_agent: None,
        last_updated: None,
    }
}

pub fn edit_custom_channel(channel: CustomChannel) -> Result<()> {
    let mut sql = get_conn()?;
    let tx = sql.transaction()?;
    match edit_custom_channel_tx(channel, &tx) {
        Ok(_) => {
            tx.commit()?;
            Ok(())
        }
        Err(e) => {
            tx.rollback().unwrap_or_else(|e| log(format!("{:?}", e)));
            return Err(e);
        }
    }
}

fn edit_custom_channel_tx(channel: CustomChannel, tx: &Transaction) -> Result<()> {
    tx.execute(
        r#"
        UPDATE channels
        SET name = ?, image = ?, url = ?, media_type = ?, group_id = ?
        WHERE id = ?
    "#,
        params![
            channel.data.name,
            channel.data.image,
            channel.data.url,
            channel.data.media_type,
            channel.data.group_id,
            channel.data.id
        ],
    )?;
    if let Some(mut headers) = channel.headers {
        headers.channel_id = channel.data.id;
        tx.execute(
            r#"
            INSERT INTO channel_http_headers (referrer, user_agent, http_origin, ignore_ssl, channel_id)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(channel_id) DO UPDATE SET
                referrer = ?1,
                user_agent = ?2,
                http_origin = ?3,
                ignore_ssl = ?4
        "#,
            params![
                headers.referrer,
                headers.user_agent,
                headers.http_origin,
                headers.ignore_ssl,
                headers.channel_id
            ],
        )?;
    } else {
        tx.execute(
            "DELETE FROM channel_http_headers WHERE channel_id = ?",
            params![channel.data.id],
        )?;
    }
    Ok(())
}

pub fn delete_custom_channel(id: i64) -> Result<()> {
    let sql = get_conn()?;
    for table in MOVIE_DATA_TABLES {
        sql.execute(
            &format!("DELETE FROM {table} WHERE channel_id = ?"),
            params![id],
        )?;
    }
    sql.execute("DELETE FROM channels WHERE id = ?", params![id])?;
    Ok(())
}

pub fn group_exists(name: &str, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
            SELECT 1
            FROM groups
            WHERE name = ? AND source_id = ?
        "#,
            params![name, source_id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn channel_exists(name: &str, url: &str, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
            SELECT 1
            FROM channels
            WHERE name = ? AND source_id = ? AND url = ?
        "#,
            params![name, source_id, url],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn add_custom_group(tx: &Transaction, group: Group) -> Result<i64> {
    tx.execute(
        r#"
        INSERT INTO groups (name, image, source_id)
        VALUES (?, ?, ?)
    "#,
        params!(group.name, group.image, group.source_id),
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn group_auto_complete(query: Option<String>, source_id: i64) -> Result<Vec<IdName>> {
    let sql = get_conn()?;
    let groups = sql
        .prepare(
            r#"
        SELECT id, name
        FROM groups
        WHERE name LIKE ?
        AND source_id = ?
    "#,
        )?
        .query_map(params![to_sql_like(query), source_id], row_to_id_name)?
        .filter_map(Result::ok)
        .collect();
    Ok(groups)
}

fn row_to_id_name(row: &Row) -> Result<IdName, rusqlite::Error> {
    Ok(IdName {
        id: row.get("id")?,
        name: row.get("name")?,
    })
}

pub fn edit_custom_group(group: Group) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE groups
        SET name = ?, image = ?
        WHERE id = ?
    "#,
        params![group.name, group.image, group.id],
    )?;
    Ok(())
}

fn get_group_by_id(id: i64) -> Result<Option<Group>> {
    let sql = get_conn()?;
    let group: Option<Group> = sql
        .query_row(
            "SELECT * FROM groups WHERE id = ?",
            params![id],
            row_to_custom_group,
        )
        .optional()?;
    Ok(group)
}

fn row_to_custom_group(row: &Row) -> Result<Group, rusqlite::Error> {
    Ok(Group {
        id: row.get("id")?,
        name: row.get("name")?,
        image: row.get("image")?,
        source_id: row.get("source_id")?,
        hidden: row.get("hidden")?,
    })
}

pub fn get_custom_channel_extra_data(
    id: i64,
    group_id: Option<i64>,
) -> Result<CustomChannelExtraData> {
    Ok(CustomChannelExtraData {
        headers: get_channel_headers_by_id(id)?,
        group: match group_id {
            None => None,
            Some(group) => get_group_by_id(group)?,
        },
    })
}

pub fn delete_custom_group(id: i64, new_id: Option<i64>, do_channels_update: bool) -> Result<()> {
    let sql = get_conn()?;
    if do_channels_update {
        sql.execute(
            r#"
        UPDATE channels
        SET group_id = ?
        WHERE group_id = ?
    "#,
            params![new_id, id],
        )?;
    }
    sql.execute(
        r#"
        DELETE FROM groups
        WHERE id = ?
    "#,
        params![id],
    )?;
    Ok(())
}

pub fn group_not_empty(id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
                SELECT 1
                FROM channels
                WHERE group_id = ?
            "#,
            params![id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn get_custom_channels(group_id: Option<i64>, source_id: i64) -> Result<Vec<CustomChannel>> {
    let sql = get_conn()?;
    let mut sql_query = r#"
        SELECT c.name, c.image, c.url, c.media_type, ch.referrer, ch.user_agent, ch.http_origin, ch.ignore_ssl
        FROM channels c
        LEFT JOIN channel_http_headers ch on ch.channel_id = c.id
        WHERE source_id = ?
    "#.to_string();
    let mut params: Vec<i64> = Vec::with_capacity(2);
    params.push(source_id);
    if let Some(id) = group_id {
        sql_query.push_str("\nAND group_id = ?");
        params.push(id);
    } else {
        sql_query.push_str("\nAND group_id IS NULL");
    }
    let result = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_custom_channel)?
        .filter_map(Result::ok)
        .collect();
    Ok(result)
}

fn row_to_custom_channel(row: &Row) -> Result<CustomChannel, rusqlite::Error> {
    Ok(CustomChannel {
        data: Channel {
            name: row.get("name")?,
            image: row.get("image")?,
            url: row.get("url")?,
            media_type: row.get("media_type")?,
            favorite: false,
            group_id: None,
            group: None,
            id: None,
            series_id: None,
            source_id: None,
            stream_id: None,
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: Some(false),
            variant_group: None,
            variant_count: None,
            variant_label: None,
            display_name: None,
            watch_ratio: None,
        },
        headers: Some(ChannelHttpHeaders {
            http_origin: row.get("http_origin")?,
            ignore_ssl: row.get("ignore_ssl")?,
            referrer: row.get("referrer")?,
            user_agent: row.get("user_agent")?,
            channel_id: None,
            id: None,
        }),
    })
}

fn get_groups_by_source_id(id: i64) -> Result<Vec<Group>> {
    let sql = get_conn()?;
    let result = sql
        .prepare(
            r#"
        SELECT *
        FROM groups
        WHERE source_id = ?
    "#,
        )?
        .query_map(params![id], row_to_custom_group)?
        .filter_map(Result::ok)
        .collect();
    Ok(result)
}

pub fn get_custom_groups(source_id: i64) -> Result<Vec<ExportedGroup>> {
    let groups = get_groups_by_source_id(source_id)?;
    let mut export: Vec<ExportedGroup> = Vec::new();
    for group in groups {
        export.push(ExportedGroup {
            group: Group {
                name: group.name,
                image: group.image,
                source_id: None,
                id: None,
                hidden: Some(false),
            },
            channels: get_custom_channels(group.id, source_id)?,
        });
    }
    Ok(export)
}

pub fn do_tx<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&Transaction) -> Result<T>,
{
    let mut sql = get_conn()?;
    let tx = sql.transaction()?;
    let result = f(&tx)?;
    tx.commit()?;
    Ok(result)
}

pub fn update_source(source: Source) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE sources
        SET username = ?, password = ?, url = ?, use_tvg_id = ?, user_agent = ?, max_streams = ?, stream_user_agent = ?
        WHERE id = ?"#,
        params![
            source.username,
            source.password,
            source.url,
            source.use_tvg_id,
            source.user_agent,
            source.max_streams,
            source.stream_user_agent,
            source.id
        ],
    )?;
    Ok(())
}

/// Supprime le contenu d'une source avant sa réimportation.
///
/// Les métadonnées et la progression des films sont d'abord copiées dans des
/// tables temporaires, puis rattachées aux nouveaux ids par `restore_movie_data`.
/// Sans cette étape, elles s'attacheraient à un autre film, car SQLite réutilise
/// les ids libérés.
pub fn wipe(tx: &Transaction, id: i64) -> Result<()> {
    stash_movie_data(tx, id)?;
    delete_movie_data_by_source(tx, id)?;
    delete_seasons_by_source(tx, id)?;
    delete_channels_by_source(tx, id)?;
    delete_groups_by_source(tx, id)?;
    Ok(())
}

pub fn clean_epgs() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        r#"
          DELETE FROM epg
          WHERE start_timestamp < strftime('%s', 'now')
        "#,
    )?;
    Ok(())
}

pub fn add_epg(epg: EPGNotify) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        "INSERT INTO epg (epg_id, channel_name, title, start_timestamp) VALUES (?,?,?,?)",
        params![epg.epg_id, epg.channel_name, epg.title, epg.start_timestamp],
    )?;
    Ok(())
}

pub fn remove_epg(epg_id: String) -> Result<()> {
    let sql = get_conn()?;
    sql.execute("DELETE FROM epg WHERE epg_id = ?", params![epg_id])?;
    Ok(())
}

pub fn get_epgs() -> Result<Vec<EPGNotify>> {
    let sql = get_conn()?;
    let epgs = sql
        .prepare("SELECT * FROM epg")?
        .query_map(params![], row_to_epg)?
        .filter_map(Result::ok)
        .collect();
    Ok(epgs)
}

pub fn get_epg_ids() -> Result<Vec<String>> {
    let sql = get_conn()?;
    let epgs = sql
        .prepare("SELECT epg_id FROM epg")?
        .query_map(params![], |row| row.get::<_, String>(0))?
        .filter_map(Result::ok)
        .collect();
    Ok(epgs)
}

fn row_to_epg(row: &Row) -> Result<EPGNotify, rusqlite::Error> {
    Ok(EPGNotify {
        epg_id: row.get("epg_id")?,
        channel_name: row.get("channel_name")?,
        start_timestamp: row.get("start_timestamp")?,
        title: row.get("title")?,
    })
}

pub fn get_preserve(tx: &Transaction, source_id: i64) -> Result<Vec<ChannelPreserve>> {
    let mut channels: Vec<ChannelPreserve> = tx
        .prepare(
            r#"
              SELECT name, favorite, last_watched, hidden
              FROM channels
              WHERE (favorite = 1 OR last_watched IS NOT NULL OR hidden = 1)
              AND series_id IS NULL
              AND source_id = ?
            "#,
        )?
        .query_map(params![source_id], row_to_channel_preserve)?
        .filter_map(Result::ok)
        .collect();

    let groups: Vec<ChannelPreserve> = tx
        .prepare(
            r#"
              SELECT name, hidden
              FROM groups
              WHERE hidden = 1
              AND source_id = ?
            "#,
        )?
        .query_map(params![source_id], row_to_group_preserve)?
        .filter_map(Result::ok)
        .collect();

    channels.extend(groups);
    Ok(channels)
}

fn row_to_channel_preserve(row: &Row) -> Result<ChannelPreserve, rusqlite::Error> {
    Ok(ChannelPreserve {
        name: row.get("name")?,
        favorite: row.get("favorite")?,
        last_watched: row.get("last_watched")?,
        hidden: row.get("hidden")?,
        is_group: false,
    })
}

fn row_to_group_preserve(row: &Row) -> Result<ChannelPreserve, rusqlite::Error> {
    Ok(ChannelPreserve {
        name: row.get("name")?,
        hidden: row.get("hidden")?,
        favorite: false,
        last_watched: None,
        is_group: true,
    })
}

pub fn restore_preserve(
    tx: &Transaction,
    source_id: i64,
    preserve: Vec<ChannelPreserve>,
) -> Result<()> {
    for item in preserve {
        if item.is_group {
            tx.execute(
                r#"
                  UPDATE groups
                  SET hidden = ?
                  WHERE name = ?
                  AND source_id = ?
                "#,
                params![item.hidden, item.name, source_id],
            )?;
        } else {
            tx.execute(
                r#"
                  UPDATE channels
                  SET favorite = ?, last_watched = ?, hidden = ?
                  WHERE name = ?
                  AND source_id = ?
                "#,
                params![
                    item.favorite,
                    item.last_watched,
                    item.hidden,
                    item.name,
                    source_id
                ],
            )?;
        }
    }
    Ok(())
}

pub fn analyze(tx: &Transaction) -> Result<()> {
    tx.execute("ANALYZE;", params![])?;
    Ok(())
}

pub fn add_last_watched(id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
          UPDATE channels
          SET last_watched = strftime('%s', 'now')
          WHERE id = ?
        "#,
        params![id],
    )?;
    sql.execute(
        r#"
		  UPDATE channels
          SET last_watched = NULL
          WHERE last_watched IS NOT NULL
		  AND id NOT IN (
				SELECT id
				FROM channels
				WHERE last_watched IS NOT NULL
				ORDER BY last_watched DESC
				LIMIT 36
		  )
        "#,
        params![],
    )?;
    Ok(())
}

pub fn clear_history() -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
          UPDATE channels
          SET last_watched = NULL
          WHERE last_watched IS NOT NULL
        "#,
        params![],
    )?;
    Ok(())
}

pub fn find_all_episodes_after(channel: &Channel) -> Result<Vec<String>> {
    let sql = get_conn()?;
    Ok(sql
        .prepare(
            r#"
        SELECT url FROM channels
        WHERE season_id = ?
        AND episode_num > ?
        ORDER BY episode_num
      "#,
        )?
        .query_map(params![channel.season_id, channel.episode_num], |row| {
            row.get::<_, String>(0)
        })?
        .filter_map(Result::ok)
        .collect())
}

pub fn update_source_last_updated(source_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        "UPDATE sources SET last_updated = ? WHERE id = ?",
        params![chrono::Utc::now().timestamp(), source_id],
    )?;
    Ok(())
}

pub fn get_channel_by_id(id: i64) -> Result<Channel> {
    let sql = get_conn()?;
    Ok(sql.query_row(
        r#"
        SELECT * FROM channels WHERE id = ?
    "#,
        params![id],
        row_to_channel,
    )?)
}

pub fn get_movie_metadata(channel_id: i64) -> Result<Option<StoredMovieMetadata>> {
    let sql = get_conn()?;
    let metadata = sql
        .query_row(
            &format!(
            r#"
            SELECT * FROM movie_metadata
            WHERE channel_id IN (SELECT id FROM channels WHERE {VARIANTS_OF})
            ORDER BY fetched_at DESC
            LIMIT 1
        "#),
            params![channel_id],
            row_to_stored_movie_metadata,
        )
        .optional()?;
    Ok(metadata)
}

pub fn upsert_movie_metadata(metadata: &StoredMovieMetadata) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        INSERT INTO movie_metadata (
            channel_id, source, tmdb_id, title, original_title, year, overview, rating,
            genres, runtime, cast_json, director, poster_url, backdrop_url,
            trailer_key, trailer_site, fetched_at, language, season_count, status
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
        ON CONFLICT(channel_id) DO UPDATE SET
            source = ?2,
            tmdb_id = ?3,
            title = ?4,
            original_title = ?5,
            year = ?6,
            overview = ?7,
            rating = ?8,
            genres = ?9,
            runtime = ?10,
            cast_json = ?11,
            director = ?12,
            poster_url = ?13,
            backdrop_url = ?14,
            trailer_key = ?15,
            trailer_site = ?16,
            fetched_at = ?17,
            language = ?18,
            season_count = ?19,
            status = ?20
        "#,
        params![
            metadata.channel_id,
            metadata.source,
            metadata.tmdb_id,
            metadata.title,
            metadata.original_title,
            metadata.year,
            metadata.overview,
            metadata.rating,
            metadata.genres,
            metadata.runtime,
            metadata.cast_json,
            metadata.director,
            metadata.poster_url,
            metadata.backdrop_url,
            metadata.trailer_key,
            metadata.trailer_site,
            metadata.fetched_at,
            metadata.language,
            metadata.season_count,
            metadata.status,
        ],
    )?;
    Ok(())
}

fn row_to_stored_movie_metadata(
    row: &Row,
) -> std::result::Result<StoredMovieMetadata, rusqlite::Error> {
    Ok(StoredMovieMetadata {
        channel_id: row.get("channel_id")?,
        source: row.get("source")?,
        tmdb_id: row.get("tmdb_id")?,
        title: row.get("title")?,
        original_title: row.get("original_title")?,
        year: row.get("year")?,
        overview: row.get("overview")?,
        rating: row.get("rating")?,
        genres: row.get("genres")?,
        runtime: row.get("runtime")?,
        cast_json: row.get("cast_json")?,
        director: row.get("director")?,
        poster_url: row.get("poster_url")?,
        backdrop_url: row.get("backdrop_url")?,
        trailer_key: row.get("trailer_key")?,
        trailer_site: row.get("trailer_site")?,
        fetched_at: row.get("fetched_at")?,
        language: row.get("language")?,
        season_count: row.get("season_count")?,
        status: row.get("status")?,
    })
}

// ---------------------------------------------------------------------------
// Watch progress (phase 4) : position/duration pendant la lecture d'un film.
// ---------------------------------------------------------------------------

pub fn get_watch_progress(channel_id: i64) -> Result<Option<WatchProgress>> {
    let sql = get_conn()?;
    let progress = sql
        .query_row(
            &format!(
            r#"
            SELECT * FROM watch_progress
            WHERE channel_id IN (SELECT id FROM channels WHERE {VARIANTS_OF})
            ORDER BY updated_at DESC
            LIMIT 1
        "#),
            params![channel_id],
            row_to_watch_progress,
        )
        .optional()?;
    Ok(progress)
}

pub fn upsert_watch_progress(
    channel_id: i64,
    position_sec: f64,
    duration_sec: f64,
    updated_at: i64,
) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        INSERT INTO watch_progress (channel_id, position_sec, duration_sec, updated_at)
        VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(channel_id) DO UPDATE SET
            position_sec = ?2,
            duration_sec = ?3,
            updated_at = ?4
        "#,
        params![channel_id, position_sec, duration_sec, updated_at],
    )?;
    Ok(())
}

fn row_to_watch_progress(row: &Row) -> std::result::Result<WatchProgress, rusqlite::Error> {
    Ok(WatchProgress {
        channel_id: row.get("channel_id")?,
        position_sec: row.get("position_sec")?,
        duration_sec: row.get("duration_sec")?,
        updated_at: row.get("updated_at")?,
    })
}

// ---------------------------------------------------------------------------
// Données de film rattachées à un `channel_id` (movie_metadata, watch_progress)
// ---------------------------------------------------------------------------

/// Tables indexées par `channel_id`. `PRAGMA foreign_keys` n'est pas actif, donc
/// elles doivent être nettoyées à la main chaque fois qu'un canal est supprimé.
const MOVIE_DATA_TABLES: [&str; 2] = ["movie_metadata", "watch_progress"];

fn delete_movie_data_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    for table in MOVIE_DATA_TABLES {
        tx.execute(
            &format!(
                "DELETE FROM {table} WHERE channel_id IN (SELECT id FROM channels WHERE source_id = ?)"
            ),
            params![source_id],
        )?;
    }
    Ok(())
}

/// Copie les lignes de la source dans `temp.preserve_<table>`, avec le nom, le
/// `stream_id`, l'`url` et le type du canal, qui permettent de retrouver le film
/// (ou la série) après réimportation.
/// Ces tables temporaires vivent dans la transaction (rollback = disparition).
fn stash_movie_data(tx: &Transaction, source_id: i64) -> Result<()> {
    for table in MOVIE_DATA_TABLES {
        tx.execute(&format!("DROP TABLE IF EXISTS temp.preserve_{table}"), [])?;
        tx.execute(
            &format!(
                r#"
                CREATE TEMP TABLE preserve_{table} AS
                SELECT c.name AS preserve_name, c.stream_id AS preserve_stream_id,
                       c.url AS preserve_url, c.media_type AS preserve_media_type, d.*
                FROM {table} d
                JOIN channels c ON c.id = d.channel_id
                WHERE c.source_id = ?
                "#
            ),
            params![source_id],
        )?;
    }
    Ok(())
}

/// Rattache les données copiées par `wipe` aux nouveaux canaux de la source.
/// Les films sont retrouvés par `stream_id` (Xtream) ou, à défaut, par nom (M3U) ;
/// les séries Xtream par `url`, qui porte leur `series_id` (stable).
/// À appeler après la réimportation, dans la même transaction.
pub fn restore_movie_data(tx: &Transaction, source_id: i64) -> Result<()> {
    let columns = [
        (
            "movie_metadata",
            "source, tmdb_id, title, original_title, year, overview, rating, genres, runtime, \
             cast_json, director, poster_url, backdrop_url, trailer_key, trailer_site, fetched_at, language, \
             season_count, status",
        ),
        ("watch_progress", "position_sec, duration_sec, updated_at"),
    ];
    for (table, cols) in columns {
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM temp.sqlite_master WHERE name = ?)",
            params![format!("preserve_{table}")],
            |row| row.get(0),
        )?;
        if !exists {
            continue;
        }
        let select_cols = cols
            .split(',')
            .map(|c| format!("p.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        tx.execute(
            &format!(
                r#"
                INSERT OR REPLACE INTO {table} (channel_id, {cols})
                SELECT c.id, {select_cols}
                FROM temp.preserve_{table} p
                JOIN channels c
                  ON c.source_id = ?
                 AND c.media_type = p.preserve_media_type
                 AND c.episode_num IS NULL
                 AND (
                      (c.media_type = {movie} AND (
                           (p.preserve_stream_id IS NOT NULL AND c.stream_id = p.preserve_stream_id)
                        OR (p.preserve_stream_id IS NULL AND c.name = p.preserve_name)))
                   OR (c.media_type = {serie} AND c.url = p.preserve_url)
                 )
                "#,
                movie = media_type::MOVIE,
                serie = media_type::SERIE
            ),
            params![source_id],
        )?;
        tx.execute(&format!("DROP TABLE temp.preserve_{table}"), [])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests_movie_data {
    use super::*;
    use rusqlite::Connection;

    /// Schéma minimal : uniquement les tables touchées par `wipe`.
    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE channels (id INTEGER PRIMARY KEY, name TEXT, source_id INTEGER,
              media_type INTEGER, stream_id INTEGER, episode_num INTEGER, url TEXT);
            CREATE TABLE groups (id INTEGER PRIMARY KEY, source_id INTEGER);
            CREATE TABLE seasons (id INTEGER PRIMARY KEY, source_id INTEGER);
            CREATE TABLE movie_metadata (channel_id INTEGER PRIMARY KEY, source TEXT,
              tmdb_id INTEGER, title TEXT, original_title TEXT, year INTEGER, overview TEXT,
              rating REAL, genres TEXT, runtime INTEGER, cast_json TEXT, director TEXT,
              poster_url TEXT, backdrop_url TEXT, trailer_key TEXT, trailer_site TEXT,
              fetched_at INTEGER, language TEXT, season_count INTEGER, status TEXT);
            CREATE TABLE watch_progress (channel_id INTEGER PRIMARY KEY, position_sec REAL,
              duration_sec REAL, updated_at INTEGER);
            "#,
        )
        .unwrap();
        conn
    }

    fn insert_series(tx: &Transaction, name: &str, series_id: &str) -> i64 {
        tx.execute(
            "INSERT INTO channels (name, source_id, media_type, url) VALUES (?, 1, ?, ?)",
            params![name, media_type::SERIE, series_id],
        )
        .unwrap();
        tx.last_insert_rowid()
    }

    fn insert_movie(tx: &Transaction, name: &str, stream_id: Option<i64>) -> i64 {
        tx.execute(
            "INSERT INTO channels (name, source_id, media_type, stream_id) VALUES (?, 1, ?, ?)",
            params![name, media_type::MOVIE, stream_id],
        )
        .unwrap();
        tx.last_insert_rowid()
    }

    fn title_of(conn: &Connection, channel_id: i64) -> Option<String> {
        conn.query_row(
            "SELECT title FROM movie_metadata WHERE channel_id = ?",
            params![channel_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
    }

    #[test]
    fn refresh_reattaches_movie_data_to_the_right_movie() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let a = insert_movie(&tx, "Movie A", None);
        let b = insert_movie(&tx, "Movie B", Some(99));
        tx.execute("INSERT INTO movie_metadata (channel_id, source, title) VALUES (?, 'tmdb', 'A')", params![a]).unwrap();
        tx.execute("INSERT INTO movie_metadata (channel_id, source, title) VALUES (?, 'xtream', 'B')", params![b]).unwrap();
        tx.execute("INSERT INTO watch_progress VALUES (?, 120.0, 6000.0, 1)", params![b]).unwrap();

        // Refresh : réimport dans l'ordre inverse, B renommé (retrouvé par stream_id).
        wipe(&tx, 1).unwrap();
        let new_b = insert_movie(&tx, "Movie B (renamed)", Some(99));
        let new_a = insert_movie(&tx, "Movie A", None);
        restore_movie_data(&tx, 1).unwrap();
        tx.commit().unwrap();

        // Les ids ont été réutilisés à l'envers : sans restauration, A recevrait la fiche de B.
        assert_eq!(new_b, a);
        assert_eq!(title_of(&conn, new_a).as_deref(), Some("A"));
        assert_eq!(title_of(&conn, new_b).as_deref(), Some("B"));
        let progress_owner: i64 = conn
            .query_row("SELECT channel_id FROM watch_progress", [], |r| r.get(0))
            .unwrap();
        assert_eq!(progress_owner, new_b);
    }

    #[test]
    fn refresh_reattaches_series_metadata_by_series_id() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let movie = insert_movie(&tx, "Show", None);
        let show = insert_series(&tx, "EN| Show", "42");
        tx.execute("INSERT INTO movie_metadata (channel_id, source, title, season_count) VALUES (?, 'xtream', 'S', 3)", params![show]).unwrap();

        // Refresh : la série est renommée et réimportée avant un film homonyme.
        wipe(&tx, 1).unwrap();
        let new_show = insert_series(&tx, "EN| Show (2019)", "42");
        let new_movie = insert_movie(&tx, "EN| Show", None);
        restore_movie_data(&tx, 1).unwrap();
        tx.commit().unwrap();

        assert_eq!(new_show, movie);
        assert_eq!(title_of(&conn, new_show).as_deref(), Some("S"));
        assert_eq!(title_of(&conn, new_movie), None);
        let seasons: i64 = conn
            .query_row("SELECT season_count FROM movie_metadata WHERE channel_id = ?", params![new_show], |r| r.get(0))
            .unwrap();
        assert_eq!(seasons, 3);
    }

    #[test]
    fn data_of_movies_gone_after_refresh_is_dropped() {
        let mut conn = setup();
        let tx = conn.transaction().unwrap();
        let a = insert_movie(&tx, "Movie A", None);
        tx.execute("INSERT INTO movie_metadata (channel_id, source, title) VALUES (?, 'tmdb', 'A')", params![a]).unwrap();
        wipe(&tx, 1).unwrap();
        let other = insert_movie(&tx, "Another movie", None);
        restore_movie_data(&tx, 1).unwrap();
        tx.commit().unwrap();
        assert_eq!(other, a);
        assert_eq!(title_of(&conn, other), None);
    }
}

#[cfg(test)]
mod tests_variants {
    use super::*;
    use crate::types::Filters;
    use rusqlite::Connection;

    /// Base en mémoire : une source, les versions de deux films, un film seul,
    /// des épisodes partageant une affiche, et une image générique trop partagée.
    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE channels (id INTEGER PRIMARY KEY, name TEXT, image TEXT, url TEXT,
              media_type INTEGER, source_id INTEGER, favorite INTEGER DEFAULT 0,
              series_id INTEGER, group_id INTEGER, stream_id INTEGER, last_watched INTEGER,
              tv_archive INTEGER, season_id INTEGER, episode_num INTEGER,
              hidden INTEGER DEFAULT 0, variant_group INTEGER);
            CREATE TABLE groups (id INTEGER PRIMARY KEY, name TEXT, image TEXT,
              source_id INTEGER, media_type INTEGER, hidden INTEGER DEFAULT 0);
            INSERT INTO groups (id, name, source_id) VALUES (10, '[EN] MOVIES', 1), (20, '[FR] FILMS', 1);
            CREATE TABLE watch_progress (channel_id INTEGER PRIMARY KEY, position_sec REAL,
              duration_sec REAL, updated_at INTEGER);
            "#,
        )
        .unwrap();
        let rows: Vec<(&str, &str, Option<i64>)> = vec![
            ("Jumanji 4K [MULTI-SUB]", "/jumanji.jpg", Some(10)), // 1
            ("EN| Jumanji", "/jumanji.jpg", Some(10)),            // 2
            ("FR| Jumanji : Bienvenue", "/jumanji.jpg", Some(20)), // 3
            ("FR| Heat", "/heat.jpg", Some(20)),                  // 4
            ("EN| Show S01 E01", "/show.jpg", None),              // 5
            ("EN| Show S01 E02", "/show.jpg", None),              // 6
        ];
        for (name, image, group_id) in rows {
            conn.execute(
                "INSERT INTO channels (name, image, url, media_type, source_id, group_id) VALUES (?, ?, 'http://x', 1, 1, ?)",
                params![name, image, group_id],
            )
            .unwrap();
        }
        // Séries Xtream : url = series_id ; deux langues, même affiche que nulle autre.
        for (name, image, kind) in [
            ("EN| Jumanji", "/jumanji-tv.jpg", media_type::SERIE),
            ("IT| Jumanji", "/jumanji-tv.jpg", media_type::SERIE),
            ("Poster Twin", "/jumanji-tv.jpg", media_type::MOVIE), // même image, autre type
        ] {
            conn.execute(
                "INSERT INTO channels (name, image, url, media_type, source_id) VALUES (?, ?, '42', ?, 1)",
                params![name, image, kind],
            )
            .unwrap();
        }
        for i in 0..(MAX_VARIANTS_PER_GROUP + 1) {
            conn.execute(
                "INSERT INTO channels (name, image, url, media_type, source_id) VALUES (?, '/generic.jpg', 'http://x', 1, 1)",
                params![format!("Documentary {i}")],
            )
            .unwrap();
        }
        let tx = conn.transaction().unwrap();
        compute_variant_groups(&tx, 1).unwrap();
        tx.commit().unwrap();
        conn
    }

    fn filters(query: &str, view_type: u8, group_id: Option<i64>) -> Filters {
        Filters {
            query: Some(query.to_string()),
            source_ids: vec![1],
            media_types: Some(vec![media_type::MOVIE]),
            view_type,
            page: 1,
            series_id: None,
            group_id,
            use_keywords: false,
            sort: sort_type::PROVIDER,
            season: None,
            language: None,
        }
    }

    fn names(channels: &[Channel]) -> Vec<String> {
        channels.iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn groups_versions_but_not_episodes_or_generic_images() {
        let conn = setup();
        let groups: Vec<(i64, Option<i64>)> = conn
            .prepare("SELECT id, variant_group FROM channels ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(&groups[..6], &[(1, Some(1)), (2, Some(1)), (3, Some(1)), (4, None), (5, None), (6, None)]);
        assert_eq!(&groups[6..9], &[(7, Some(7)), (8, Some(7)), (9, None)], "series group, never with a movie");
        assert!(groups[9..].iter().all(|(_, g)| g.is_none()), "generic image must not group");
    }

    #[test]
    fn language_filter_keeps_that_language_version() {
        let conn = setup();
        let mut f = filters("", view_type::ALL, None);
        f.language = Some("fr".into());
        assert_eq!(names(&search_channels(&conn, f).unwrap()), vec!["FR| Jumanji : Bienvenue", "FR| Heat"]);
        let mut f = filters("jumanji", view_type::ALL, None);
        f.language = Some("EN".into());
        assert_eq!(names(&search_channels(&conn, f).unwrap()), vec!["Jumanji 4K [MULTI-SUB]"]);
        let mut f = filters("", view_type::ALL, None);
        f.language = Some("DE".into());
        assert!(search_channels(&conn, f).unwrap().is_empty());
    }

    #[test]
    fn continue_watching_and_history_split_by_progress() {
        let conn = setup();
        // Jumanji : version 2 terminée, version 1 à peine commencée (plus récente).
        // Heat (4) en cours. Épisode (5) vu : pas de progression, reste en History.
        conn.execute_batch(
            r#"
            UPDATE channels SET last_watched = 100 WHERE id = 2;
            UPDATE channels SET last_watched = 300 WHERE id = 1;
            UPDATE channels SET last_watched = 200 WHERE id = 4;
            UPDATE channels SET last_watched = 50, series_id = 7, episode_num = 1 WHERE id = 5;
            INSERT INTO watch_progress VALUES (2, 6000, 6000, 100), (1, 10, 6000, 300), (4, 900, 6000, 200);
            "#,
        )
        .unwrap();
        let continuing = continue_watching_on(&conn, &filters("", view_type::ALL, None)).unwrap();
        assert_eq!(names(&continuing), vec!["FR| Heat"]);
        assert_eq!(continuing[0].watch_ratio, Some(0.15));
        let history = search_channels(&conn, filters("", view_type::HISTORY, None)).unwrap();
        assert_eq!(names(&history), vec!["EN| Jumanji", "EN| Show S01 E01"]);
    }

    #[test]
    fn series_languages_are_grouped() {
        let conn = setup();
        let mut f = filters("jumanji", view_type::ALL, None);
        f.media_types = Some(vec![media_type::SERIE]);
        let result = search_channels(&conn, f).unwrap();
        assert_eq!(names(&result), vec!["EN| Jumanji"]);
        assert_eq!(result[0].variant_count, Some(2));
        assert_eq!(result[0].variant_label.as_deref(), Some("EN"));
        assert_eq!(result[0].display_name.as_deref(), Some("Jumanji"));
    }

    #[test]
    fn full_listing_shows_one_card_per_film() {
        let conn = setup();
        let result = search_channels(&conn, filters("", view_type::ALL, None)).unwrap();
        let jumanji: Vec<&Channel> = result.iter().filter(|c| c.name.contains("Jumanji")).collect();
        assert_eq!(jumanji.len(), 1);
        assert_eq!(jumanji[0].name, "Jumanji 4K [MULTI-SUB]");
        assert_eq!(jumanji[0].variant_count, Some(3));
        assert_eq!(jumanji[0].variant_label.as_deref(), Some("4K · MULTI-SUB"));
        assert_eq!(jumanji[0].display_name.as_deref(), Some("Jumanji"), "cards get a clean title");
        assert!(result.iter().any(|c| c.name == "EN| Show S01 E02"), "episodes stay separate");
    }

    #[test]
    fn search_surfaces_the_matching_version() {
        let conn = setup();
        let result = search_channels(&conn, filters("Bienvenue", view_type::ALL, None)).unwrap();
        assert_eq!(names(&result), vec!["FR| Jumanji : Bienvenue"]);
        assert_eq!(result[0].variant_count, Some(3), "count covers all versions");
        let result = search_channels(&conn, filters("jumanji", view_type::ALL, None)).unwrap();
        assert_eq!(names(&result), vec!["Jumanji 4K [MULTI-SUB]"]);
    }

    #[test]
    fn category_shows_its_own_version() {
        let conn = setup();
        let result = search_channels(&conn, filters("", view_type::ALL, Some(20))).unwrap();
        assert_eq!(names(&result), vec!["FR| Jumanji : Bienvenue", "FR| Heat"]);
    }

    #[test]
    fn history_shows_most_recent_version_once() {
        let conn = setup();
        conn.execute_batch(
            "UPDATE channels SET last_watched = 100 WHERE id = 2; UPDATE channels SET last_watched = 200 WHERE id = 3;
             CREATE TABLE IF NOT EXISTS watch_progress (channel_id INTEGER PRIMARY KEY, position_sec REAL, duration_sec REAL, updated_at INTEGER);
             INSERT INTO watch_progress VALUES (2, 100, 100, 100), (3, 100, 100, 200);",
        )
        .unwrap();
        let result = search_channels(&conn, filters("", view_type::HISTORY, None)).unwrap();
        assert_eq!(names(&result), vec!["FR| Jumanji : Bienvenue"]);
    }

    #[test]
    fn favorites_show_one_card() {
        let conn = setup();
        conn.execute_batch("UPDATE channels SET favorite = 1 WHERE variant_group = 1;").unwrap();
        let result = search_channels(&conn, filters("", view_type::FAVORITES, None)).unwrap();
        assert_eq!(names(&result), vec!["Jumanji 4K [MULTI-SUB]"]);
    }
}

