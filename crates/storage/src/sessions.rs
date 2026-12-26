/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, Row, params};

use jellyfin::Session;

use crate::StorageError;

/// A saved sign-in row from the `sessions` table, carrying its database id, sign-in date,
/// and whether it is the session reopened on startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSession {
    pub id: i64,
    pub session: Session,
    /// UTC date string in `YYYY-MM-DD` format when known (`None` for migrated legacy rows).
    pub signed_in_at: Option<String>,
    pub is_active: bool,
    /// Optional user-chosen display label for this saved account on this machine.
    pub label: Option<String>,
}

impl StoredSession {
    /// Returns true when this row matches the server and user of `session`.
    pub fn matches(&self, session: &Session) -> bool {
        return self.session.server == session.server && self.session.user_id == session.user_id;
    }

    /// Returns the user-chosen label when non-empty, falling back to the account username.
    pub fn display_name(&self) -> &str {
        return self
            .label
            .as_deref()
            .filter(|label| return !label.trim().is_empty())
            .unwrap_or(&self.session.username);
    }
}

/// Migrates the legacy single-row `session` table into the multi-session `sessions` table
/// inside a single transaction, then drops the old table. Idempotent across restarts.
pub(crate) fn migrate_legacy_session(connection: &mut Connection) -> Result<(), StorageError> {
    let has_legacy = match connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'session')",
        [],
        |row| return row.get::<_, bool>(0),
    ) {
        Ok(exists) => exists,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if !has_legacy {
        return Ok(());
    }
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    let has_active = match tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE is_active = 1)",
        [],
        |row| return row.get::<_, bool>(0),
    ) {
        Ok(exists) => exists,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    let active_flag: i64 = match has_active {
        true => 0,
        false => 1,
    };
    if let Err(err) = tx.execute(
        "INSERT OR IGNORE INTO sessions \
         (server, server_name, server_version, user_id, username, token, device_id, signed_in_at, is_active) \
         SELECT server, server_name, NULL, user_id, username, token, device_id, NULL, ?1 \
         FROM session",
        params![active_flag],
    ) {
        return Err(StorageError::Sqlite(err));
    }
    if let Err(err) = tx.execute("DROP TABLE session", []) {
        return Err(StorageError::Sqlite(err));
    }
    return match tx.commit() {
        Ok(()) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Today's UTC calendar date formatted as `YYYY-MM-DD`, using Howard Hinnant's
/// civil-from-days conversion so no extra date crate is needed.
pub(crate) fn today_iso() -> String {
    let secs = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs() as i64,
        Err(_) => return "1970-01-01".to_owned(),
    };
    let z = secs.div_euclid(86_400) + 719_468;
    let era = match z >= 0 {
        true => z,
        false => z - 146_096,
    } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = match mp < 10 {
        true => mp + 3,
        false => mp - 9,
    };
    if m <= 2 {
        y += 1;
    }
    return format!("{y:04}-{m:02}-{d:02}");
}

fn row_to_stored(row: &Row<'_>) -> Result<StoredSession, rusqlite::Error> {
    let id: i64 = match row.get(0) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let server: String = match row.get(1) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let server_name: Option<String> = match row.get(2) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let server_version: Option<String> = match row.get(3) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let user_id: String = match row.get(4) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let username: String = match row.get(5) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let token: String = match row.get(6) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let device_id: String = match row.get(7) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let signed_in_at: Option<String> = match row.get(8) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let active_flag: i64 = match row.get(9) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    let label: Option<String> = match row.get(10) {
        Ok(v) => v,
        Err(err) => return Err(err),
    };
    return Ok(StoredSession {
        id,
        session: Session {
            server,
            server_name: server_name.filter(|name| !name.is_empty()),
            server_version: server_version.filter(|version| !version.is_empty()),
            user_id,
            username,
            token,
            device_id,
        },
        signed_in_at: signed_in_at.filter(|date| !date.is_empty()),
        is_active: active_flag != 0,
        label: label.filter(|label| return !label.trim().is_empty()),
    });
}

/// Reads the currently active session, or `None` when signed out.
pub(crate) fn read_active_session(connection: &Connection) -> Option<StoredSession> {
    let result = connection.query_row(
        "SELECT id, server, server_name, server_version, user_id, username, token, device_id, \
                signed_in_at, is_active, label \
         FROM sessions WHERE is_active = 1 LIMIT 1",
        [],
        row_to_stored,
    );
    return result.ok();
}

/// Reads all saved sessions, placing the active session first and newer rows above older ones.
pub(crate) fn read_all_sessions(connection: &Connection) -> Vec<StoredSession> {
    let mut stmt = match connection.prepare(
        "SELECT id, server, server_name, server_version, user_id, username, token, device_id, \
                signed_in_at, is_active, label \
         FROM sessions ORDER BY is_active DESC, id DESC",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };
    let rows = match stmt.query_map([], row_to_stored) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in rows.flatten() {
        out.push(item);
    }
    return out;
}

/// Inserts or updates a session keyed by `(server, user_id)` and marks it as the sole active
/// session inside a transaction.
pub(crate) fn write_session(
    connection: &mut Connection,
    session: &Session,
    signed_in_at: &str,
) -> Result<StoredSession, StorageError> {
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if let Err(err) = tx.execute("UPDATE sessions SET is_active = 0 WHERE is_active = 1", []) {
        return Err(StorageError::Sqlite(err));
    }
    if let Err(err) = tx.execute(
        "INSERT INTO sessions \
         (server, server_name, server_version, user_id, username, token, device_id, signed_in_at, is_active) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1) \
         ON CONFLICT(server, user_id) DO UPDATE SET \
           server_name = excluded.server_name, \
           server_version = excluded.server_version, \
           username = excluded.username, \
           token = excluded.token, \
           device_id = excluded.device_id, \
           signed_in_at = excluded.signed_in_at, \
           is_active = 1",
        params![
            session.server,
            session.server_name,
            session.server_version,
            session.user_id,
            session.username,
            session.token,
            session.device_id,
            signed_in_at,
        ],
    ) {
        return Err(StorageError::Sqlite(err));
    }
    let stored = match tx.query_row(
        "SELECT id, server, server_name, server_version, user_id, username, token, device_id, \
                signed_in_at, is_active, label \
         FROM sessions WHERE server = ?1 AND user_id = ?2",
        params![session.server, session.user_id],
        row_to_stored,
    ) {
        Ok(stored) => stored,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    return match tx.commit() {
        Ok(()) => Ok(stored),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Marks the saved session `id` as the sole active session. Returns `Ok(None)` if `id` does
/// not exist.
pub(crate) fn activate_session(
    connection: &mut Connection,
    id: i64,
) -> Result<Option<StoredSession>, StorageError> {
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    let exists = match tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)",
        params![id],
        |row| return row.get::<_, bool>(0),
    ) {
        Ok(exists) => exists,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    if !exists {
        return Ok(None);
    }
    if let Err(err) = tx.execute("UPDATE sessions SET is_active = 0 WHERE is_active = 1", []) {
        return Err(StorageError::Sqlite(err));
    }
    if let Err(err) = tx.execute(
        "UPDATE sessions SET is_active = 1 WHERE id = ?1",
        params![id],
    ) {
        return Err(StorageError::Sqlite(err));
    }
    let stored = match tx.query_row(
        "SELECT id, server, server_name, server_version, user_id, username, token, device_id, \
                signed_in_at, is_active, label \
         FROM sessions WHERE id = ?1",
        params![id],
        row_to_stored,
    ) {
        Ok(stored) => stored,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    return match tx.commit() {
        Ok(()) => Ok(Some(stored)),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Deletes only the currently active session row, leaving other saved sessions intact.
pub(crate) fn forget_active_session(connection: &Connection) -> Result<(), StorageError> {
    return match connection.execute("DELETE FROM sessions WHERE is_active = 1", []) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Deletes a specific saved session row by database id.
pub(crate) fn remove_session(connection: &Connection, id: i64) -> Result<(), StorageError> {
    return match connection.execute("DELETE FROM sessions WHERE id = ?1", params![id]) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

/// Updates a saved session's label and optionally replaces its server/account credentials.
pub(crate) fn edit_session(
    connection: &mut Connection,
    id: i64,
    label: Option<&str>,
    updated: Option<&Session>,
    signed_in_at: &str,
) -> Result<Option<StoredSession>, StorageError> {
    let clean_label = label
        .map(str::trim)
        .filter(|value| return !value.is_empty());
    let tx = match connection.transaction() {
        Ok(tx) => tx,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    let rows = match updated {
        Some(session) => tx.execute(
            "UPDATE sessions SET \
                label = ?1, \
                server = ?2, \
                server_name = ?3, \
                server_version = ?4, \
                user_id = ?5, \
                username = ?6, \
                token = ?7, \
                device_id = ?8, \
                signed_in_at = ?9 \
             WHERE id = ?10",
            params![
                clean_label,
                session.server,
                session.server_name,
                session.server_version,
                session.user_id,
                session.username,
                session.token,
                session.device_id,
                signed_in_at,
                id,
            ],
        ),
        None => tx.execute(
            "UPDATE sessions SET label = ?1 WHERE id = ?2",
            params![clean_label, id],
        ),
    };
    match rows {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(err) => return Err(StorageError::Sqlite(err)),
    }
    let stored = match tx.query_row(
        "SELECT id, server, server_name, server_version, user_id, username, token, device_id, \
                signed_in_at, is_active, label \
         FROM sessions WHERE id = ?1",
        params![id],
        row_to_stored,
    ) {
        Ok(stored) => stored,
        Err(err) => return Err(StorageError::Sqlite(err)),
    };
    return match tx.commit() {
        Ok(()) => Ok(Some(stored)),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}
