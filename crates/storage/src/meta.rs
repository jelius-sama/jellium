/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use rusqlite::Connection;

use crate::StorageError;

pub(crate) fn read_meta(connection: &Connection, key: &str) -> Option<String> {
    return connection
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            return row.get::<_, String>(0);
        })
        .ok();
}

pub(crate) fn write_meta(
    connection: &Connection,
    key: &str,
    value: &str,
) -> Result<(), StorageError> {
    return match connection.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}
