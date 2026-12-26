/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

mod cache;
mod meta;
mod search;
mod sessions;
mod settings;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;

pub use cache::CacheEntry;
use jellyfin::Session;
pub use sessions::StoredSession;
pub use settings::{
    HwDec, ImageQuality, LogLevel, LogRetention, MaxQuality, Settings, SkipMode, SubtitleColor,
    SubtitleEdge, SubtitleMode, ThemeChoice, VimNavigation,
};

/// The name of the database file inside the app's own data directory.
const FILE: &str = "jellium.db";

/// Current schema version tracked via SQLite `PRAGMA user_version`.
const SCHEMA_VERSION: i64 = 5;

/// The tables the database starts with, made whenever it is opened and missing.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS sessions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        server TEXT NOT NULL,
        server_name TEXT,
        server_version TEXT,
        user_id TEXT NOT NULL,
        username TEXT NOT NULL,
        token TEXT NOT NULL,
        device_id TEXT NOT NULL,
        signed_in_at TEXT,
        is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
        label TEXT,
        UNIQUE (server, user_id)
    );
    CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS meta (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS search_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        context TEXT NOT NULL,
        query TEXT NOT NULL,
        searched_at INTEGER NOT NULL,
        UNIQUE (context, query)
    );
    CREATE TABLE IF NOT EXISTS http_cache (
        url TEXT PRIMARY KEY,
        file_name TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        etag TEXT,
        last_modified TEXT,
        content_type TEXT,
        cache_control TEXT,
        expires_at INTEGER,
        date_header TEXT,
        vary TEXT,
        stored_at INTEGER NOT NULL,
        last_accessed INTEGER NOT NULL
    );
";

/// What can go wrong while reaching the app's own data.
#[derive(Debug)]
pub enum StorageError {
    /// The XDG data directory could not be found, so there is nowhere to keep anything.
    NoDataDir,
    /// The data directory could not be made.
    CreateDir(std::io::Error),
    /// Reading or writing the database failed.
    Sqlite(rusqlite::Error),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::NoDataDir => {
                return write!(f, "the data directory could not be found");
            }
            StorageError::CreateDir(err) => {
                return write!(f, "the data directory could not be made: {}", err);
            }
            StorageError::Sqlite(err) => {
                return write!(f, "the app database failed: {}", err);
            }
        }
    }
}

/// Returns the app's XDG data directory, creating it if missing.
pub fn data_dir() -> Result<PathBuf, StorageError> {
    let dir = match dirs::data_dir() {
        Some(dir) => dir.join("jellium"),
        None => return Err(StorageError::NoDataDir),
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Err(StorageError::CreateDir(err));
    }
    return Ok(dir);
}

/// Returns the app's XDG log directory (`$XDG_STATE_HOME/jellium/logs`, falling back to
/// `$XDG_DATA_HOME/jellium/logs` when no state directory is available), creating it if missing.
pub fn log_dir() -> Result<PathBuf, StorageError> {
    let base = match dirs::state_dir().or_else(dirs::data_dir) {
        Some(dir) => dir.join("jellium").join("logs"),
        None => return Err(StorageError::NoDataDir),
    };
    if let Err(err) = std::fs::create_dir_all(&base) {
        return Err(StorageError::CreateDir(err));
    }
    return Ok(base);
}

/// Returns the app's XDG cache directory (`$XDG_CACHE_HOME/jellium`), creating it if missing.
pub fn cache_dir() -> Result<PathBuf, StorageError> {
    let base = match dirs::cache_dir() {
        Some(dir) => dir.join("jellium"),
        None => return Err(StorageError::NoDataDir),
    };
    if let Err(err) = std::fs::create_dir_all(&base) {
        return Err(StorageError::CreateDir(err));
    }
    return Ok(base);
}

/// Returns the directory holding cached HTTP response bodies (`$XDG_CACHE_HOME/jellium/http`).
pub fn http_cache_dir() -> Result<PathBuf, StorageError> {
    let dir = match cache_dir() {
        Ok(dir) => dir.join("http"),
        Err(err) => return Err(err),
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Err(StorageError::CreateDir(err));
    }
    return Ok(dir);
}

/// The path the app keeps its data at, under the XDG data directory, with the directory
/// made when it is missing.
fn database_path() -> Result<PathBuf, StorageError> {
    let dir = match data_dir() {
        Ok(dir) => dir,
        Err(err) => return Err(err),
    };
    return Ok(dir.join(FILE));
}

/// Runs versioned database migrations tracked by `PRAGMA user_version`.
fn migrate_schema(connection: &mut Connection) -> Result<(), StorageError> {
    let version: i64 = match connection.query_row("PRAGMA user_version", [], |row| {
        return row.get(0);
    }) {
        Ok(version) => version,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if version < 2 {
        // Seed default Playlist library preferences without overwriting any user values.
        for (key, value) in [
            ("default_playlists_sort", "date_added"),
            ("default_playlists_filter", "all"),
            ("default_playlists_order", ""),
        ] {
            if let Err(err) = tx.execute(
                "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
                rusqlite::params![key, value],
            ) {
                return Err(StorageError::Sqlite(err));
            }
        }
    }
    if version < 3
        && let Err(err) = tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS search_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                context TEXT NOT NULL,
                query TEXT NOT NULL,
                searched_at INTEGER NOT NULL,
                UNIQUE (context, query)
            );",
        )
    {
        return Err(StorageError::Sqlite(err));
    }
    if version < 4 {
        if let Err(err) = tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS http_cache (
                url TEXT PRIMARY KEY,
                file_name TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                etag TEXT,
                last_modified TEXT,
                content_type TEXT,
                cache_control TEXT,
                expires_at INTEGER,
                date_header TEXT,
                vary TEXT,
                stored_at INTEGER NOT NULL,
                last_accessed INTEGER NOT NULL
            );",
        ) {
            return Err(StorageError::Sqlite(err));
        }
        if let Err(err) = tx.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES ('cache_max_mb', '512')",
            [],
        ) {
            return Err(StorageError::Sqlite(err));
        }
    }
    if version < 5 {
        let has_label = match tx.prepare("PRAGMA table_info(sessions)") {
            Ok(mut stmt) => match stmt.query_map([], |row| return row.get::<_, String>(1)) {
                Ok(rows) => rows.flatten().any(|col| return col == "label"),
                Err(err) => return Err(StorageError::Sqlite(err)),
            },
            Err(err) => return Err(StorageError::Sqlite(err)),
        };
        if !has_label
            && let Err(err) = tx.execute("ALTER TABLE sessions ADD COLUMN label TEXT", [])
        {
            return Err(StorageError::Sqlite(err));
        }
    }
    if let Err(err) = tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};")) {
        return Err(StorageError::Sqlite(err));
    }
    return match tx.commit() {
        Ok(()) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Opens the database at `path`, making its tables and migrating legacy schema if needed.
fn open_at(path: &PathBuf) -> Result<Connection, StorageError> {
    let mut connection = match Connection::open(path) {
        Ok(connection) => connection,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if let Err(err) = connection.execute_batch(SCHEMA) {
        return Err(StorageError::Sqlite(err));
    }
    if let Err(err) = sessions::migrate_legacy_session(&mut connection) {
        return Err(err);
    }
    if let Err(err) = migrate_schema(&mut connection) {
        return Err(err);
    }
    return Ok(connection);
}

/// Opens the app's database once and reuses the migrated connection across callers.
fn with_db<T>(f: impl FnOnce(&mut Connection) -> Result<T, StorageError>) -> Result<T, StorageError> {
    static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
    let mutex = match DB.get() {
        Some(mutex) => mutex,
        None => {
            let path = match database_path() {
                Ok(path) => path,
                Err(err) => return Err(err),
            };
            let connection = match open_at(&path) {
                Ok(connection) => connection,
                Err(err) => return Err(err),
            };
            let _ = DB.set(Mutex::new(connection));
            match DB.get() {
                Some(mutex) => mutex,
                None => return Err(StorageError::NoDataDir),
            }
        }
    };
    let mut guard = match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    return f(&mut guard);
}

/// The active sign-in the app kept, if any. A database that cannot be read counts as none,
/// and the login page simply shows up instead.
pub fn load_session() -> Option<Session> {
    return load_active_session().map(|stored| return stored.session);
}

/// The active sign-in record including database id and sign-in date, if any.
pub fn load_active_session() -> Option<StoredSession> {
    return with_db(|connection| return Ok(sessions::read_active_session(connection)))
        .ok()
        .flatten();
}

/// All saved sessions, with the active session first.
pub fn load_sessions() -> Vec<StoredSession> {
    return with_db(|connection| return Ok(sessions::read_all_sessions(connection)))
        .unwrap_or_default();
}

/// Keeps a sign-in for the next time the app comes up, updating any existing row for the
/// same `(server, user_id)` and marking it as the sole active session.
pub fn store_session(session: &Session) -> Result<(), StorageError> {
    let date = sessions::today_iso();
    return with_db(|connection| {
        return match sessions::write_session(connection, session, &date) {
            Ok(_) => Ok(()),
            Err(err) => Err(err),
        };
    });
}

/// Switches the active session to the saved row identified by `id`.
pub fn set_active_session(id: i64) -> Result<Option<StoredSession>, StorageError> {
    return with_db(|connection| return sessions::activate_session(connection, id));
}

/// Forgets the currently active sign-in while preserving any other saved sessions.
pub fn clear_session() -> Result<(), StorageError> {
    return with_db(|connection| return sessions::forget_active_session(connection));
}

/// Deletes a specific saved session row by database id.
pub fn delete_session(id: i64) -> Result<(), StorageError> {
    return with_db(|connection| return sessions::remove_session(connection, id));
}

/// Updates the custom label on a saved session row, and optionally replaces its stored
/// credentials/server metadata when the user re-authenticated via the edit dialog.
pub fn update_session(
    id: i64,
    label: Option<&str>,
    updated: Option<&Session>,
) -> Result<Option<StoredSession>, StorageError> {
    let date = sessions::today_iso();
    return with_db(|connection| {
        return sessions::edit_session(connection, id, label, updated, &date);
    });
}

/// Loads persisted user settings, falling back to defaults for any missing values.
pub fn load_settings() -> Settings {
    return with_db(|connection| return Ok(settings::read_settings(connection)))
        .unwrap_or_default();
}

/// Persists a single setting key/value pair into the SQLite database.
pub fn set_setting(key: &str, value: &str) -> Result<(), StorageError> {
    return with_db(|connection| return settings::write_setting(connection, key, value));
}

/// Deletes all stored settings so defaults apply again.
pub fn reset_settings() -> Result<(), StorageError> {
    return with_db(|connection| return settings::clear_settings(connection));
}

/// Reads an internal housekeeping metadata value from the `meta` table.
pub fn load_meta(key: &str) -> Option<String> {
    return with_db(|connection| return Ok(meta::read_meta(connection, key)))
        .ok()
        .flatten();
}

/// Persists an internal housekeeping metadata value into the `meta` table.
pub fn set_meta(key: &str, value: &str) -> Result<(), StorageError> {
    return with_db(|connection| return meta::write_meta(connection, key, value));
}

/// Records a search query under its context key (e.g. `"all"`, `"movies"`, `"shows"`).
pub fn record_search(context: &str, query: &str) -> Result<(), StorageError> {
    return with_db(|connection| return search::record_search(connection, context, query));
}

/// Returns recent search queries for a specific context, newest first.
pub fn search_history(context: &str, limit: usize) -> Vec<String> {
    return with_db(|connection| return Ok(search::read_history(connection, context, limit)))
        .unwrap_or_default();
}

/// Aggregates recent search queries across all contexts, deduplicated newest first.
pub fn all_search_history(limit: usize) -> Vec<String> {
    return with_db(|connection| return Ok(search::read_all_history(connection, limit)))
        .unwrap_or_default();
}

/// Deletes a single search query from one context, or across all contexts when `None`.
pub fn delete_search_entry(context: Option<&str>, query: &str) -> Result<(), StorageError> {
    return with_db(|connection| return search::delete_entry(connection, context, query));
}

/// Clears search history for one context, or across all contexts when `None`.
pub fn clear_search_history(context: Option<&str>) -> Result<(), StorageError> {
    return with_db(|connection| return search::clear_history(connection, context));
}

/// Reads stored HTTP cache metadata for `url`, if present.
pub fn cache_entry(url: &str) -> Option<CacheEntry> {
    return with_db(|connection| return Ok(cache::read_entry(connection, url)))
        .ok()
        .flatten();
}

/// Inserts or updates stored HTTP cache metadata for a response.
pub fn put_cache_entry(entry: &CacheEntry) -> Result<(), StorageError> {
    return with_db(|connection| return cache::write_entry(connection, entry));
}

/// Updates the `last_accessed` timestamp for LRU eviction tracking.
pub fn touch_cache_entry(url: &str, last_accessed: i64) -> Result<(), StorageError> {
    return with_db(|connection| return cache::touch_entry(connection, url, last_accessed));
}

/// Returns total bytes accounted for in the HTTP cache index.
pub fn cache_total_bytes() -> u64 {
    return with_db(|connection| return Ok(cache::total_size(connection))).unwrap_or(0);
}

/// Lists HTTP cache entries least-recently-used first: `(url, file_name, size_bytes)`.
pub fn cache_entries_lru() -> Vec<(String, String, u64)> {
    return with_db(|connection| return Ok(cache::list_lru(connection))).unwrap_or_default();
}

/// Removes one entry from the HTTP cache index.
pub fn remove_cache_entry(url: &str) -> Result<(), StorageError> {
    return with_db(|connection| return cache::remove_entry(connection, url));
}

/// Deletes all rows from the HTTP cache index.
pub fn clear_cache_index() -> Result<(), StorageError> {
    return with_db(|connection| return cache::clear_all(connection));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database file no other test will meet, which goes away when the test ends.
    fn scratch() -> PathBuf {
        let name = format!("jellium-test-{:016x}.db", fastrand::u64(..));
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path);
        return path;
    }

    fn session(server: &str, username: &str, token: &str) -> Session {
        return Session {
            server: server.to_owned(),
            server_name: None,
            server_version: Some("10.11".to_owned()),
            user_id: format!("user-{username}"),
            username: username.to_owned(),
            token: token.to_owned(),
            device_id: format!("jellium-{username}"),
        };
    }

    #[test]
    fn session_survives_a_round_trip_through_the_database() {
        let path = scratch();
        let mut conn = open_at(&path).expect("database opens");
        let kept = session("http://media.local:8096", "kazuma", "t1");

        assert!(sessions::write_session(&mut conn, &kept, "2026-12-24").is_ok());
        let loaded = sessions::read_active_session(&conn).expect("the kept session to come back");
        assert_eq!(loaded.session.token, "t1");
        assert_eq!(loaded.session.server, "http://media.local:8096");
        assert_eq!(loaded.session.server_version.as_deref(), Some("10.11"));
        assert_eq!(loaded.signed_in_at.as_deref(), Some("2026-12-24"));
        assert!(loaded.is_active);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_session_reads_as_none() {
        let path = scratch();
        let conn = open_at(&path).expect("database opens");
        assert!(sessions::read_active_session(&conn).is_none());
        assert!(sessions::read_all_sessions(&conn).is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn multiple_sessions_coexist_switch_and_upsert_in_place() {
        let path = scratch();
        let mut conn = open_at(&path).expect("database opens");
        let s1 = sessions::write_session(
            &mut conn,
            &session("http://one.local:8096", "one", "t1"),
            "2026-11-12",
        )
        .expect("store s1");
        let s2 = sessions::write_session(
            &mut conn,
            &session("http://two.local:8096", "two", "t2"),
            "2026-12-24",
        )
        .expect("store s2");

        let all = sessions::read_all_sessions(&conn);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, s2.id);
        assert!(all[0].is_active);
        assert!(!all[1].is_active);

        // Switch back to s1 and verify persistence across reopen.
        let switched = sessions::activate_session(&mut conn, s1.id)
            .expect("activate")
            .expect("row exists");
        assert_eq!(switched.id, s1.id);
        assert!(switched.is_active);
        drop(conn);

        let mut conn = open_at(&path).expect("reopen");
        let active = sessions::read_active_session(&conn).expect("active session");
        assert_eq!(active.session.username, "one");

        // Re-signing in to s2 updates its token in place instead of duplicating.
        let mut s2_new = session("http://two.local:8096", "two", "t2-new");
        s2_new.device_id = "jellium-two-v2".to_owned();
        let updated =
            sessions::write_session(&mut conn, &s2_new, "2026-12-25").expect("upsert s2");
        assert_eq!(updated.id, s2.id);
        assert_eq!(updated.session.token, "t2-new");
        assert_eq!(updated.session.device_id, "jellium-two-v2");
        assert_eq!(updated.signed_in_at.as_deref(), Some("2026-12-25"));
        assert_eq!(sessions::read_all_sessions(&conn).len(), 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn deleting_sessions_preserves_other_saved_rows() {
        let path = scratch();
        let mut conn = open_at(&path).expect("database opens");
        let s1 = sessions::write_session(
            &mut conn,
            &session("http://a.local", "a", "t1"),
            "2026-12-20",
        )
        .expect("store s1");
        let s2 = sessions::write_session(
            &mut conn,
            &session("http://b.local", "b", "t2"),
            "2026-12-24",
        )
        .expect("store s2");

        // Removing inactive row keeps active row intact.
        assert!(sessions::remove_session(&conn, s1.id).is_ok());
        assert_eq!(
            sessions::read_active_session(&conn)
                .expect("s2 active")
                .id,
            s2.id
        );

        // Clearing active leaves none active.
        assert!(sessions::forget_active_session(&conn).is_ok());
        assert!(sessions::read_active_session(&conn).is_none());
        assert!(sessions::read_all_sessions(&conn).is_empty());

        // Clearing active when another inactive row exists leaves the other row saved.
        let s3 = sessions::write_session(
            &mut conn,
            &session("http://c.local", "c", "t3"),
            "2026-12-24",
        )
        .expect("store s3");
        let _s4 = sessions::write_session(
            &mut conn,
            &session("http://d.local", "d", "t4"),
            "2026-12-24",
        )
        .expect("store s4");
        assert!(sessions::forget_active_session(&conn).is_ok());
        assert!(sessions::read_active_session(&conn).is_none());
        let remaining = sessions::read_all_sessions(&conn);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, s3.id);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migrates_legacy_single_session_table() {
        let path = scratch();
        let raw = Connection::open(&path).expect("open raw db");
        raw.execute_batch(
            "CREATE TABLE session (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                server TEXT NOT NULL,
                server_name TEXT,
                user_id TEXT NOT NULL,
                username TEXT NOT NULL,
                token TEXT NOT NULL,
                device_id TEXT NOT NULL
            );
            INSERT INTO session (id, server, server_name, user_id, username, token, device_id)
            VALUES (1, 'https://legacy.local', 'Legacy', 'u-legacy', 'kazuma', 'tok-legacy', 'dev-1');",
        )
        .expect("seed legacy table");
        drop(raw);

        let conn = open_at(&path).expect("open with migration");
        let legacy_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'session')",
                [],
                |row| return row.get(0),
            )
            .expect("check sqlite_master");
        assert!(!legacy_exists);
        let active = sessions::read_active_session(&conn).expect("migrated active session");
        assert_eq!(active.session.server, "https://legacy.local");
        assert_eq!(active.session.server_name.as_deref(), Some("Legacy"));
        assert_eq!(active.session.user_id, "u-legacy");
        assert_eq!(active.session.token, "tok-legacy");
        assert_eq!(active.session.device_id, "dev-1");
        assert!(active.signed_in_at.is_none());
        assert!(active.is_active);
        drop(conn);

        // Reopening is idempotent.
        let conn = open_at(&path).expect("reopen migrated db");
        assert_eq!(sessions::read_all_sessions(&conn).len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn settings_round_trip_and_reset() {
        let path = scratch();
        let conn = open_at(&path).expect("database opens");
        assert_eq!(settings::read_settings(&conn), Settings::default());

        assert!(settings::write_setting(&conn, "theme", "light").is_ok());
        assert!(settings::write_setting(&conn, "reduce_motion", "true").is_ok());
        assert!(settings::write_setting(&conn, "watched_threshold", "85").is_ok());
        assert!(settings::write_setting(&conn, "hwdec", "vaapi").is_ok());
        assert!(settings::write_setting(&conn, "subtitle_languages", "eng, jpn").is_ok());
        assert!(settings::write_setting(&conn, "log_retention", "3m").is_ok());
        assert!(settings::write_setting(&conn, "default_favorites_filter", "episodes").is_ok());
        assert!(settings::write_setting(&conn, "default_music_videos_sort", "runtime").is_ok());
        assert!(settings::write_setting(&conn, "default_shows_order", "asc").is_ok());
        assert!(settings::write_setting(&conn, "default_playlists_sort", "title").is_ok());
        assert!(settings::write_setting(&conn, "default_playlists_filter", "favorites").is_ok());
        assert!(settings::write_setting(&conn, "default_playlists_order", "asc").is_ok());

        let loaded = settings::read_settings(&conn);
        assert_eq!(loaded.theme, ThemeChoice::Light);
        assert!(loaded.reduce_motion);
        assert_eq!(loaded.watched_threshold, 85);
        assert_eq!(loaded.hwdec, HwDec::Vaapi);
        assert_eq!(loaded.subtitle_languages, "eng, jpn");
        assert_eq!(loaded.log_retention, LogRetention::ThreeMonths);
        assert_eq!(loaded.default_favorites_filter, "episodes");
        assert_eq!(loaded.default_music_videos_sort, "runtime");
        assert_eq!(loaded.default_shows_order, "asc");
        assert_eq!(loaded.default_playlists_sort, "title");
        assert_eq!(loaded.default_playlists_filter, "favorites");
        assert_eq!(loaded.default_playlists_order, "asc");

        assert!(settings::clear_settings(&conn).is_ok());
        assert_eq!(settings::read_settings(&conn), Settings::default());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migrates_v0_settings_to_seed_playlist_defaults_without_overwriting() {
        let path = scratch();
        let raw = Connection::open(&path).expect("open raw db");
        raw.execute_batch(SCHEMA).expect("create schema");
        raw.execute(
            "INSERT INTO settings (key, value) VALUES ('default_playlists_sort', 'title')",
            [],
        )
        .expect("seed existing playlist sort");
        drop(raw);

        let conn = open_at(&path).expect("open with v2 migration");
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| return row.get(0))
            .expect("read user_version");
        assert_eq!(version, SCHEMA_VERSION);
        let loaded = settings::read_settings(&conn);
        assert_eq!(loaded.default_playlists_sort, "title");
        assert_eq!(loaded.default_playlists_filter, "all");
        assert_eq!(loaded.default_playlists_order, "");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn search_history_isolates_contexts_and_aggregates_globally() {
        let path = scratch();
        let conn = open_at(&path).expect("database opens");
        assert!(search::record_search(&conn, "movies", "orbit").is_ok());
        assert!(search::record_search(&conn, "shows", "harbor").is_ok());
        assert!(search::record_search(&conn, "movies", "  ").is_ok());
        assert!(search::record_search(&conn, "all", "orbit").is_ok());

        let movies = search::read_history(&conn, "movies", 10);
        assert_eq!(movies, vec!["orbit".to_owned()]);
        let shows = search::read_history(&conn, "shows", 10);
        assert_eq!(shows, vec!["harbor".to_owned()]);

        let global = search::read_all_history(&conn, 10);
        assert_eq!(global.len(), 2);
        assert!(global.contains(&"orbit".to_owned()));
        assert!(global.contains(&"harbor".to_owned()));

        // Deleting from one context leaves other contexts intact.
        assert!(search::delete_entry(&conn, Some("movies"), "orbit").is_ok());
        assert!(search::read_history(&conn, "movies", 10).is_empty());
        assert_eq!(search::read_history(&conn, "all", 10), vec!["orbit".to_owned()]);

        // Clearing globally removes all remaining rows.
        assert!(search::clear_history(&conn, None).is_ok());
        assert!(search::read_all_history(&conn, 10).is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn http_cache_metadata_round_trips_and_orders_lru() {
        let path = scratch();
        let conn = open_at(&path).expect("database opens");
        let e1 = CacheEntry {
            url: "https://example.com/a.jpg".to_owned(),
            file_name: "aaa".to_owned(),
            size_bytes: 100,
            etag: Some("\"v1\"".to_owned()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".to_owned()),
            content_type: Some("image/jpeg".to_owned()),
            cache_control: Some("max-age=60".to_owned()),
            expires_at: Some(2_000),
            date_header: None,
            vary: None,
            stored_at: 1_000,
            last_accessed: 10,
        };
        let e2 = CacheEntry {
            url: "https://example.com/b.jpg".to_owned(),
            file_name: "bbb".to_owned(),
            size_bytes: 250,
            last_accessed: 5,
            ..e1.clone()
        };
        assert!(cache::write_entry(&conn, &e1).is_ok());
        assert!(cache::write_entry(&conn, &e2).is_ok());
        assert_eq!(cache::total_size(&conn), 350);

        let lru = cache::list_lru(&conn);
        assert_eq!(lru[0].0, "https://example.com/b.jpg");
        assert!(cache::touch_entry(&conn, &e2.url, 20).is_ok());
        assert_eq!(cache::list_lru(&conn)[0].0, "https://example.com/a.jpg");

        let fetched = cache::read_entry(&conn, &e1.url).expect("entry exists");
        assert_eq!(fetched.etag.as_deref(), Some("\"v1\""));
        assert!(cache::remove_entry(&conn, &e1.url).is_ok());
        assert_eq!(cache::total_size(&conn), 250);
        assert!(cache::clear_all(&conn).is_ok());
        assert_eq!(cache::total_size(&conn), 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn meta_round_trip_survives_settings_reset() {
        let path = scratch();
        let conn = open_at(&path).expect("database opens");
        assert!(meta::read_meta(&conn, "log_last_cleanup").is_none());
        assert!(meta::write_meta(&conn, "log_last_cleanup", "1700000000").is_ok());
        assert!(settings::write_setting(&conn, "log_retention", "1d").is_ok());
        assert!(settings::clear_settings(&conn).is_ok());
        assert_eq!(
            meta::read_meta(&conn, "log_last_cleanup").as_deref(),
            Some("1700000000")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migrates_v4_sessions_adding_label_and_updates_in_place() {
        let path = scratch();
        let raw = Connection::open(&path).expect("open raw db");
        raw.execute_batch(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                server TEXT NOT NULL,
                server_name TEXT,
                server_version TEXT,
                user_id TEXT NOT NULL,
                username TEXT NOT NULL,
                token TEXT NOT NULL,
                device_id TEXT NOT NULL,
                signed_in_at TEXT,
                is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
                UNIQUE (server, user_id)
            );
            INSERT INTO sessions (server, user_id, username, token, device_id, signed_in_at, is_active)
            VALUES ('https://tv.local', 'u1', 'kazuma', 'tok-1', 'dev-1', '2026-11-12', 1);
            PRAGMA user_version = 4;",
        )
        .expect("seed v4 sessions");
        drop(raw);

        let mut conn = open_at(&path).expect("open with v5 migration");
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| return row.get(0))
            .expect("read user_version");
        assert_eq!(version, SCHEMA_VERSION);
        let active = sessions::read_active_session(&conn).expect("active session");
        assert!(active.label.is_none());

        let edited = sessions::edit_session(&mut conn, active.id, Some("Home"), None, "2026-12-26")
            .expect("edit label")
            .expect("row exists");
        assert_eq!(edited.label.as_deref(), Some("Home"));
        assert_eq!(edited.session.token, "tok-1");

        // Re-signing in preserves the user's custom label.
        let mut renewed = edited.session.clone();
        renewed.token = "tok-2".to_owned();
        let upserted =
            sessions::write_session(&mut conn, &renewed, "2026-12-26").expect("upsert session");
        assert_eq!(upserted.label.as_deref(), Some("Home"));
        assert_eq!(upserted.session.token, "tok-2");

        // Clearing label resets it to None.
        let cleared = sessions::edit_session(&mut conn, upserted.id, Some("   "), None, "2026-12-26")
            .expect("clear label")
            .expect("row exists");
        assert!(cleared.label.is_none());
        let _ = std::fs::remove_file(&path);
    }
}
