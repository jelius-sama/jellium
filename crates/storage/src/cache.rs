/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use rusqlite::{Connection, params};

use crate::StorageError;

/// Stored metadata for one cached HTTP response body kept on disk under `http_cache_dir()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    pub url: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    pub cache_control: Option<String>,
    pub expires_at: Option<i64>,
    pub date_header: Option<String>,
    pub vary: Option<String>,
    pub stored_at: i64,
    pub last_accessed: i64,
}

fn col<T: rusqlite::types::FromSql>(
    row: &rusqlite::Row<'_>,
    idx: usize,
) -> Result<T, rusqlite::Error> {
    return row.get(idx);
}

pub(crate) fn read_entry(connection: &Connection, url: &str) -> Option<CacheEntry> {
    return connection
        .query_row(
            "SELECT url, file_name, size_bytes, etag, last_modified, content_type, \
             cache_control, expires_at, date_header, vary, stored_at, last_accessed \
             FROM http_cache WHERE url = ?1",
            [url],
            |row| {
                let url: String = match col(row, 0) { Ok(v) => v, Err(e) => return Err(e) };
                let file_name: String = match col(row, 1) { Ok(v) => v, Err(e) => return Err(e) };
                let size_i64: i64 = match col(row, 2) { Ok(v) => v, Err(e) => return Err(e) };
                let etag: Option<String> = match col(row, 3) { Ok(v) => v, Err(e) => return Err(e) };
                let last_modified: Option<String> = match col(row, 4) { Ok(v) => v, Err(e) => return Err(e) };
                let content_type: Option<String> = match col(row, 5) { Ok(v) => v, Err(e) => return Err(e) };
                let cache_control: Option<String> = match col(row, 6) { Ok(v) => v, Err(e) => return Err(e) };
                let expires_at: Option<i64> = match col(row, 7) { Ok(v) => v, Err(e) => return Err(e) };
                let date_header: Option<String> = match col(row, 8) { Ok(v) => v, Err(e) => return Err(e) };
                let vary: Option<String> = match col(row, 9) { Ok(v) => v, Err(e) => return Err(e) };
                let stored_at: i64 = match col(row, 10) { Ok(v) => v, Err(e) => return Err(e) };
                let last_accessed: i64 = match col(row, 11) { Ok(v) => v, Err(e) => return Err(e) };
                return Ok(CacheEntry {
                    url,
                    file_name,
                    size_bytes: size_i64.max(0) as u64,
                    etag,
                    last_modified,
                    content_type,
                    cache_control,
                    expires_at,
                    date_header,
                    vary,
                    stored_at,
                    last_accessed,
                });
            },
        )
        .ok();
}

pub(crate) fn write_entry(connection: &Connection, entry: &CacheEntry) -> Result<(), StorageError> {
    return match connection.execute(
        "INSERT INTO http_cache ( \
             url, file_name, size_bytes, etag, last_modified, content_type, \
             cache_control, expires_at, date_header, vary, stored_at, last_accessed \
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
         ON CONFLICT(url) DO UPDATE SET \
             file_name = excluded.file_name, \
             size_bytes = excluded.size_bytes, \
             etag = excluded.etag, \
             last_modified = excluded.last_modified, \
             content_type = excluded.content_type, \
             cache_control = excluded.cache_control, \
             expires_at = excluded.expires_at, \
             date_header = excluded.date_header, \
             vary = excluded.vary, \
             stored_at = excluded.stored_at, \
             last_accessed = excluded.last_accessed",
        params![
            entry.url,
            entry.file_name,
            entry.size_bytes as i64,
            entry.etag,
            entry.last_modified,
            entry.content_type,
            entry.cache_control,
            entry.expires_at,
            entry.date_header,
            entry.vary,
            entry.stored_at,
            entry.last_accessed,
        ],
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

pub(crate) fn touch_entry(
    connection: &Connection,
    url: &str,
    last_accessed: i64,
) -> Result<(), StorageError> {
    return match connection.execute(
        "UPDATE http_cache SET last_accessed = ?2 WHERE url = ?1",
        params![url, last_accessed],
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

pub(crate) fn total_size(connection: &Connection) -> u64 {
    return connection
        .query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM http_cache",
            [],
            |row| return row.get::<_, i64>(0),
        )
        .map(|bytes| return bytes.max(0) as u64)
        .unwrap_or(0);
}

/// Returns `(url, file_name, size_bytes)` ordered least-recently-used first.
pub(crate) fn list_lru(connection: &Connection) -> Vec<(String, String, u64)> {
    let mut statement = match connection.prepare(
        "SELECT url, file_name, size_bytes FROM http_cache ORDER BY last_accessed ASC",
    ) {
        Ok(statement) => statement,
        Err(_) => return Vec::new(),
    };
    let rows = match statement.query_map([], |row| {
        let url: String = match col(row, 0) { Ok(v) => v, Err(e) => return Err(e) };
        let file_name: String = match col(row, 1) { Ok(v) => v, Err(e) => return Err(e) };
        let size_i64: i64 = match col(row, 2) { Ok(v) => v, Err(e) => return Err(e) };
        return Ok((url, file_name, size_i64.max(0) as u64));
    }) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    return rows.flatten().collect();
}

pub(crate) fn remove_entry(connection: &Connection, url: &str) -> Result<(), StorageError> {
    return match connection.execute("DELETE FROM http_cache WHERE url = ?1", [url]) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

pub(crate) fn clear_all(connection: &Connection) -> Result<(), StorageError> {
    return match connection.execute("DELETE FROM http_cache", []) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}
