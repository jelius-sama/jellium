/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

use crate::StorageError;

const MAX_CONTEXT_ROWS: usize = 50;

pub(crate) fn record_search(
    connection: &Connection,
    context: &str,
    query: &str,
) -> Result<(), StorageError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let now_ms = current_epoch_ms();
    if let Err(err) = connection.execute(
        "INSERT INTO search_history (context, query, searched_at) VALUES (?1, ?2, ?3) \
         ON CONFLICT(context, query) DO UPDATE SET searched_at = excluded.searched_at",
        params![context, trimmed, now_ms],
    ) {
        return Err(StorageError::Sqlite(err));
    }
    // Keep each context bounded so history stays compact over time.
    let _ = connection.execute(
        "DELETE FROM search_history \
         WHERE context = ?1 AND id NOT IN ( \
             SELECT id FROM search_history WHERE context = ?1 ORDER BY searched_at DESC LIMIT ?2 \
         )",
        params![context, MAX_CONTEXT_ROWS as i64],
    );
    return Ok(());
}

pub(crate) fn read_history(connection: &Connection, context: &str, limit: usize) -> Vec<String> {
    let mut statement = match connection.prepare(
        "SELECT query FROM search_history WHERE context = ?1 ORDER BY searched_at DESC LIMIT ?2",
    ) {
        Ok(statement) => statement,
        Err(_) => return Vec::new(),
    };
    let rows = match statement.query_map(params![context, limit as i64], |row| {
        return row.get::<_, String>(0);
    }) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    return rows.flatten().collect();
}

pub(crate) fn read_all_history(connection: &Connection, limit: usize) -> Vec<String> {
    let mut statement = match connection.prepare(
        "SELECT query FROM search_history GROUP BY query ORDER BY MAX(searched_at) DESC LIMIT ?1",
    ) {
        Ok(statement) => statement,
        Err(_) => return Vec::new(),
    };
    let rows = match statement.query_map(params![limit as i64], |row| {
        return row.get::<_, String>(0);
    }) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    return rows.flatten().collect();
}

pub(crate) fn delete_entry(
    connection: &Connection,
    context: Option<&str>,
    query: &str,
) -> Result<(), StorageError> {
    let result = match context {
        Some(ctx) => connection.execute(
            "DELETE FROM search_history WHERE context = ?1 AND query = ?2",
            params![ctx, query],
        ),
        None => connection.execute(
            "DELETE FROM search_history WHERE query = ?1",
            params![query],
        ),
    };
    return match result {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

pub(crate) fn clear_history(
    connection: &Connection,
    context: Option<&str>,
) -> Result<(), StorageError> {
    let result = match context {
        Some(ctx) => connection.execute(
            "DELETE FROM search_history WHERE context = ?1",
            params![ctx],
        ),
        None => connection.execute("DELETE FROM search_history", []),
    };
    return match result {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

fn current_epoch_ms() -> i64 {
    return match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_millis() as i64,
        Err(_) => 0,
    };
}
