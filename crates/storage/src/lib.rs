/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// AGENTS.md requires an explicit `return` wherever a value is handed back, which clippy's
// `needless_return` would otherwise flag on every function. It also forbids the `?`
// operator for error propagation, which `question_mark` would keep asking for.
#![allow(clippy::needless_return, clippy::question_mark)]

/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::fmt;
use std::path::PathBuf;

use rusqlite::Connection;

use jellyfin::Session;

/// The name of the database file inside the app's own data directory.
const FILE: &str = "jellium.db";

/// The tables the database starts with, made whenever it is opened and missing.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS session (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        server TEXT NOT NULL,
        server_name TEXT,
        user_id TEXT NOT NULL,
        username TEXT NOT NULL,
        token TEXT NOT NULL,
        device_id TEXT NOT NULL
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

/// The path the app keeps its data at, under the XDG data directory, with the directory
/// made when it is missing.
fn database_path() -> Result<PathBuf, StorageError> {
    let dir = match dirs::data_dir() {
        Some(dir) => dir.join("jellium"),
        None => return Err(StorageError::NoDataDir),
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Err(StorageError::CreateDir(err));
    }
    return Ok(dir.join(FILE));
}

/// Opens the database at `path`, making its tables when they are not there yet.
fn open_at(path: &PathBuf) -> Result<Connection, StorageError> {
    let connection = match Connection::open(path) {
        Ok(connection) => connection,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    match connection.execute_batch(SCHEMA) {
        Ok(_) => return Ok(connection),
        Err(err) => return Err(StorageError::Sqlite(err)),
    }
}

/// Opens the app's database.
fn open() -> Result<Connection, StorageError> {
    let path = match database_path() {
        Ok(path) => path,
        Err(err) => return Err(err),
    };
    return open_at(&path);
}

/// The sign-in the app kept, if any. A database that cannot be read counts as none, and the
/// login page simply shows up instead.
pub fn load_session() -> Option<Session> {
    let connection = match open() {
        Ok(connection) => connection,
        Err(_) => return None,
    };
    return read_session(&connection);
}

/// Keeps a sign-in for the next time the app comes up, in place of any earlier one. The
/// password is never kept: the token stands in for it.
pub fn store_session(session: &Session) -> Result<(), StorageError> {
    let connection = match open() {
        Ok(connection) => connection,
        Err(err) => return Err(err),
    };
    return write_session(&connection, session);
}

/// Forgets a kept sign-in, which is what signing out does.
pub fn clear_session() -> Result<(), StorageError> {
    let connection = match open() {
        Ok(connection) => connection,
        Err(err) => return Err(err),
    };
    return forget_session(&connection);
}

/// Reads the one kept sign-in, or `None` when there is none or it cannot be read.
fn read_session(connection: &Connection) -> Option<Session> {
    let session = connection.query_row(
        "SELECT server, server_name, user_id, username, token, device_id \
         FROM session WHERE id = 1",
        [],
        |row| {
            let server: String = match row.get(0) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            let server_name: Option<String> = match row.get(1) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            let user_id: String = match row.get(2) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            let username: String = match row.get(3) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            let token: String = match row.get(4) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            let device_id: String = match row.get(5) {
                Ok(value) => value,
                Err(err) => return Err(err),
            };
            return Ok(Session {
                server,
                server_name: server_name.filter(|name| !name.is_empty()),
                user_id,
                username,
                token,
                device_id,
            });
        },
    );
    return session.ok();
}

/// Writes the sign-in in place of any earlier one.
fn write_session(connection: &Connection, session: &Session) -> Result<(), StorageError> {
    match connection.execute(
        "INSERT INTO session (id, server, server_name, user_id, username, token, device_id) \
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT(id) DO UPDATE SET \
           server = excluded.server, \
           server_name = excluded.server_name, \
           user_id = excluded.user_id, \
           username = excluded.username, \
           token = excluded.token, \
           device_id = excluded.device_id",
        rusqlite::params![
            session.server,
            session.server_name,
            session.user_id,
            session.username,
            session.token,
            session.device_id,
        ],
    ) {
        Ok(_) => return Ok(()),
        Err(err) => return Err(StorageError::Sqlite(err)),
    }
}

/// Takes the kept sign-in away.
fn forget_session(connection: &Connection) -> Result<(), StorageError> {
    match connection.execute("DELETE FROM session WHERE id = 1", []) {
        Ok(_) => return Ok(()),
        Err(err) => return Err(StorageError::Sqlite(err)),
    }
}

/// The same store against a database at `path`, for tests that must not touch the app's
/// real data.
#[cfg(test)]
fn store_session_at(path: &PathBuf, session: &Session) -> Result<(), StorageError> {
    let connection = match open_at(path) {
        Ok(connection) => connection,
        Err(err) => return Err(err),
    };
    return write_session(&connection, session);
}

/// The same load against a database at `path`, for tests that must not touch the app's
/// real data.
#[cfg(test)]
fn load_session_at(path: &PathBuf) -> Option<Session> {
    let connection = match open_at(path) {
        Ok(connection) => connection,
        Err(_) => return None,
    };
    return read_session(&connection);
}

/// The same clear against a database at `path`, for tests that must not touch the app's
/// real data.
#[cfg(test)]
fn clear_session_at(path: &PathBuf) -> Result<(), StorageError> {
    let connection = match open_at(path) {
        Ok(connection) => connection,
        Err(err) => return Err(err),
    };
    return forget_session(&connection);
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
            user_id: format!("user-{username}"),
            username: username.to_owned(),
            token: token.to_owned(),
            device_id: "jellium-test".to_owned(),
        };
    }

    #[test]
    fn session_survives_a_round_trip_through_the_database() {
        let path = scratch();
        let kept = session("http://media.local:8096", "kazuma", "t1");

        assert!(store_session_at(&path, &kept).is_ok());
        let loaded = load_session_at(&path).expect("the kept session to come back");
        assert_eq!(loaded.token, "t1");
        assert_eq!(loaded.server, "http://media.local:8096");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_session_reads_as_none() {
        let path = scratch();
        assert!(load_session_at(&path).is_none());
    }

    #[test]
    fn a_kept_session_replaces_an_earlier_one() {
        let path = scratch();
        assert!(store_session_at(&path, &session("http://one.local:8096", "one", "t1")).is_ok());
        assert!(store_session_at(&path, &session("http://two.local:8096", "two", "t2")).is_ok());
        let loaded = load_session_at(&path).expect("the last session to come back");
        assert_eq!(loaded.server, "http://two.local:8096");
        assert_eq!(loaded.username, "two");
    }

    #[test]
    fn clearing_takes_the_session_away() {
        let path = scratch();
        assert!(store_session_at(&path, &session("http://a.local", "a", "t1")).is_ok());
        assert!(clear_session_at(&path).is_ok());
        assert!(load_session_at(&path).is_none());
    }
}
