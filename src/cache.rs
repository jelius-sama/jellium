/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::http_client::http::header::{
    CACHE_CONTROL, CONTENT_TYPE, DATE, ETAG, EXPIRES, HeaderName, HeaderValue, IF_MODIFIED_SINCE,
    IF_NONE_MATCH, LAST_MODIFIED, VARY,
};
use storage::CacheEntry;

/// Parsed directives from a `Cache-Control` response header (RFC 9111 / MDN).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheDirectives {
    pub no_store: bool,
    pub no_cache: bool,
    pub max_age: Option<u64>,
}

/// Parses the subset of `Cache-Control` directives relevant to HTTP freshness and 304
/// conditional revalidation.
pub fn parse_cache_control(raw: Option<&str>) -> CacheDirectives {
    let Some(raw) = raw else {
        return CacheDirectives::default();
    };
    let mut out = CacheDirectives::default();
    for part in raw.split(',') {
        let token = part.trim().to_ascii_lowercase();
        if token == "no-store" {
            out.no_store = true;
        } else if token == "no-cache" {
            out.no_cache = true;
        } else if let Some(val) = token.strip_prefix("max-age=") {
            let trimmed = val.trim().trim_matches('"');
            if let Ok(secs) = trimmed.parse::<u64>() {
                out.max_age = Some(secs);
            }
        }
    }
    return out;
}

/// Computes Unix epoch seconds until which a cached entry is fresh, or `None` when it must
/// be revalidated on every request.
pub fn compute_fresh_until(now_secs: i64, cache_control: Option<&str>) -> Option<i64> {
    let dirs = parse_cache_control(cache_control);
    if dirs.no_store || dirs.no_cache {
        return None;
    }
    return dirs.max_age.map(|secs| return now_secs.saturating_add(secs as i64));
}

/// Returns true when `entry` is still fresh at `now_secs` and needs no server request.
pub fn is_fresh(entry: &CacheEntry, now_secs: i64) -> bool {
    let dirs = parse_cache_control(entry.cache_control.as_deref());
    if dirs.no_store || dirs.no_cache {
        return false;
    }
    return match entry.expires_at {
        Some(exp) => exp > now_secs,
        None => false,
    };
}

/// Returns conditional validation headers to attach per MDN / RFC 9110 §13.1.
pub fn conditional_headers(entry: &CacheEntry) -> Vec<(HeaderName, HeaderValue)> {
    let mut out = Vec::new();
    if let Some(etag) = entry.etag.as_deref()
        && let Ok(val) = HeaderValue::from_str(etag)
    {
        out.push((IF_NONE_MATCH, val));
    }
    if let Some(lm) = entry.last_modified.as_deref()
        && let Ok(val) = HeaderValue::from_str(lm)
    {
        out.push((IF_MODIFIED_SINCE, val));
    }
    return out;
}

/// Reconstructs response headers from a stored cache entry.
pub fn headers_from_entry(entry: &CacheEntry) -> Vec<(HeaderName, HeaderValue)> {
    let mut out = Vec::new();
    for (name, opt) in [
        (ETAG, &entry.etag),
        (LAST_MODIFIED, &entry.last_modified),
        (CONTENT_TYPE, &entry.content_type),
        (CACHE_CONTROL, &entry.cache_control),
        (DATE, &entry.date_header),
        (VARY, &entry.vary),
    ] {
        if let Some(raw) = opt
            && let Ok(val) = HeaderValue::from_str(raw)
        {
            out.push((name, val));
        }
    }
    return out;
}

/// Merges headers from a `304 Not Modified` response into the stored entry per MDN / RFC 9110
/// §15.4.5: updated `Cache-Control`, `Date`, `ETag`, `Last-Modified`, `Expires`, and `Vary`
/// replace stored values while omitted headers are preserved.
pub fn merge_304_entry(
    entry: &CacheEntry,
    headers: &[(HeaderName, HeaderValue)],
    now_secs: i64,
) -> CacheEntry {
    let mut updated = entry.clone();
    if let Some(v) = find_header(headers, &ETAG) {
        updated.etag = Some(v);
    }
    if let Some(v) = find_header(headers, &LAST_MODIFIED) {
        updated.last_modified = Some(v);
    }
    if let Some(v) = find_header(headers, &CACHE_CONTROL) {
        updated.cache_control = Some(v);
    }
    if let Some(v) = find_header(headers, &DATE) {
        updated.date_header = Some(v);
    }
    if let Some(v) = find_header(headers, &VARY) {
        updated.vary = Some(v);
    }
    if find_header(headers, &CACHE_CONTROL).is_some() || find_header(headers, &EXPIRES).is_some() {
        updated.expires_at = compute_fresh_until(now_secs, updated.cache_control.as_deref());
    }
    updated.last_accessed = now_secs;
    return updated;
}

/// Reads the cached response body bytes from disk if present.
pub fn read_body(entry: &CacheEntry) -> Option<Vec<u8>> {
    let dir = match storage::http_cache_dir() {
        Ok(dir) => dir,
        Err(_) => return None,
    };
    return fs::read(dir.join(&entry.file_name)).ok();
}

/// Stores a `200 OK` GET response on disk unless `Cache-Control: no-store` forbids caching,
/// then enforces the configured maximum cache size using LRU eviction.
pub fn store_response(
    url: &str,
    headers: &[(HeaderName, HeaderValue)],
    body: &[u8],
    max_bytes: u64,
) {
    let cc = find_header(headers, &CACHE_CONTROL);
    let dirs = parse_cache_control(cc.as_deref());
    if dirs.no_store || max_bytes == 0 || body.len() as u64 > max_bytes {
        return;
    }
    let dir = match storage::http_cache_dir() {
        Ok(dir) => dir,
        Err(_) => return,
    };
    let file_name = hash_url(url);
    let path = dir.join(&file_name);
    let tmp_path = dir.join(format!("{file_name}.tmp"));
    if fs::write(&tmp_path, body).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return;
    }
    if fs::rename(&tmp_path, &path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return;
    }
    let now = now_secs();
    let entry = CacheEntry {
        url: url.to_owned(),
        file_name,
        size_bytes: body.len() as u64,
        etag: find_header(headers, &ETAG),
        last_modified: find_header(headers, &LAST_MODIFIED),
        content_type: find_header(headers, &CONTENT_TYPE),
        expires_at: compute_fresh_until(now, cc.as_deref()),
        cache_control: cc,
        date_header: find_header(headers, &DATE),
        vary: find_header(headers, &VARY),
        stored_at: now,
        last_accessed: now,
    };
    let _ = storage::put_cache_entry(&entry);
    evict_to_limit(max_bytes);
}

/// Evicts least-recently-used entries until the cache fits within `max_bytes`.
pub fn evict_to_limit(max_bytes: u64) {
    let mut total = storage::cache_total_bytes();
    if total <= max_bytes {
        return;
    }
    let dir = match storage::http_cache_dir() {
        Ok(dir) => dir,
        Err(_) => return,
    };
    for (url, file_name, size) in storage::cache_entries_lru() {
        if total <= max_bytes {
            break;
        }
        let _ = fs::remove_file(dir.join(file_name));
        let _ = storage::remove_cache_entry(&url);
        total = total.saturating_sub(size);
    }
}

pub fn now_secs() -> i64 {
    return match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs() as i64,
        Err(_) => 0,
    };
}

fn find_header(headers: &[(HeaderName, HeaderValue)], target: &HeaderName) -> Option<String> {
    return headers
        .iter()
        .find(|(name, _)| return name == target)
        .and_then(|(_, val)| return val.to_str().ok())
        .map(str::to_owned);
}

fn hash_url(url: &str) -> String {
    let mut h1 = DefaultHasher::new();
    0xA5A5_5A5A_u64.hash(&mut h1);
    url.hash(&mut h1);
    let mut h2 = DefaultHasher::new();
    0x5A5A_A5A5_u64.hash(&mut h2);
    url.hash(&mut h2);
    return format!("{:016x}{:016x}", h1.finish(), h2.finish());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry() -> CacheEntry {
        return CacheEntry {
            url: "https://jf.local/Items/1/Images/Primary".to_owned(),
            file_name: "abc".to_owned(),
            size_bytes: 1024,
            etag: Some("\"v1\"".to_owned()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".to_owned()),
            content_type: Some("image/webp".to_owned()),
            cache_control: Some("max-age=60".to_owned()),
            expires_at: Some(1_060),
            date_header: Some("Wed, 21 Oct 2015 07:30:00 GMT".to_owned()),
            vary: None,
            stored_at: 1_000,
            last_accessed: 1_000,
        };
    }

    #[test]
    fn cache_control_respects_no_store_no_cache_and_max_age() {
        assert_eq!(compute_fresh_until(100, Some("no-store, max-age=300")), None);
        assert_eq!(compute_fresh_until(100, Some("no-cache, max-age=300")), None);
        assert_eq!(compute_fresh_until(100, Some("public, max-age=120")), Some(220));
        assert!(parse_cache_control(Some("private, no-store")).no_store);
    }

    #[test]
    fn conditional_headers_carry_etag_and_last_modified() {
        let entry = sample_entry();
        let headers = conditional_headers(&entry);
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0].0, IF_NONE_MATCH);
        assert_eq!(headers[0].1.to_str().unwrap(), "\"v1\"");
        assert_eq!(headers[1].0, IF_MODIFIED_SINCE);
    }

    #[test]
    fn merge_304_updates_validators_and_preserves_omitted_headers() {
        let entry = sample_entry();
        let headers_304 = vec![
            (ETAG, HeaderValue::from_static("\"v2\"")),
            (CACHE_CONTROL, HeaderValue::from_static("max-age=180")),
            (DATE, HeaderValue::from_static("Thu, 22 Oct 2015 07:30:00 GMT")),
        ];
        let merged = merge_304_entry(&entry, &headers_304, 2_000);
        assert_eq!(merged.etag.as_deref(), Some("\"v2\""));
        assert_eq!(merged.cache_control.as_deref(), Some("max-age=180"));
        assert_eq!(merged.expires_at, Some(2_180));
        assert_eq!(merged.date_header.as_deref(), Some("Thu, 22 Oct 2015 07:30:00 GMT"));
        // Omitted headers stay intact from the stored entry.
        assert_eq!(merged.content_type.as_deref(), Some("image/webp"));
        assert_eq!(merged.last_modified.as_deref(), Some("Wed, 21 Oct 2015 07:28:00 GMT"));
        assert_eq!(merged.last_accessed, 2_000);
    }
}
