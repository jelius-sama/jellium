/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

use storage::{LogLevel, LogRetention};

/// Maximum size of a single log shard before rotating to the next shard number (2 MiB).
const SHARD_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// How often the background cleanup thread wakes to check whether retention cleanup is due.
const CLEANUP_POLL_INTERVAL: Duration = Duration::from_secs(300);
/// Database `meta` keys persisting cleanup state across app restarts.
const META_LAST_CLEANUP: &str = "log_last_cleanup";
const META_LAST_RETENTION: &str = "log_last_retention";
/// Prefix/suffix for sequentially ordered log shards (`jellium-000001.log`).
const SHARD_PREFIX: &str = "jellium-";
const SHARD_SUFFIX: &str = ".log";
/// Fixed width of formatted UTC timestamp: `YYYY-MM-DDTHH:MM:SS.mmmZ`.
const TIMESTAMP_LEN: usize = 24;

static WRITER: OnceLock<Arc<Mutex<ShardWriter>>> = OnceLock::new();
static CLEANUP_SIGNAL: OnceLock<Arc<(Mutex<bool>, Condvar)>> = OnceLock::new();

/// Summary of one log retention cleanup pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanupReport {
    pub shards_deleted: usize,
    pub boundary_trimmed: bool,
    pub bytes_removed: u64,
}

struct ShardWriter {
    dir: PathBuf,
    current_seq: u64,
    current_size: u64,
    file: Option<File>,
}

impl ShardWriter {
    fn open(dir: PathBuf) -> Self {
        let shards = list_shards(&dir);
        let (seq, size, file) = match shards.last() {
            Some((last_seq, path)) => {
                let len = fs::metadata(path).map(|m| return m.len()).unwrap_or(0);
                if len >= SHARD_MAX_BYTES {
                    let next = last_seq + 1;
                    (next, 0, open_shard_append(&dir, next))
                } else {
                    (
                        *last_seq,
                        len,
                        OpenOptions::new().create(true).append(true).open(path).ok(),
                    )
                }
            }
            None => (1, 0, open_shard_append(&dir, 1)),
        };
        return Self {
            dir,
            current_seq: seq,
            current_size: size,
            file,
        };
    }

    fn write_line(&mut self, line: &[u8]) {
        if self.current_size > 0 && self.current_size + line.len() as u64 > SHARD_MAX_BYTES {
            self.rotate();
        }
        if self.file.is_none() {
            self.file = open_shard_append(&self.dir, self.current_seq);
            self.current_size = fs::metadata(shard_path(&self.dir, self.current_seq))
                .map(|m| return m.len())
                .unwrap_or(0);
        }
        if let Some(file) = &mut self.file
            && let Ok(()) = file.write_all(line)
        {
            self.current_size += line.len() as u64;
        }
    }

    fn rotate(&mut self) {
        self.file = None;
        self.current_seq += 1;
        self.current_size = 0;
        self.file = open_shard_append(&self.dir, self.current_seq);
    }

    fn flush(&mut self) {
        if let Some(file) = &mut self.file {
            let _ = file.flush();
        }
    }

    fn reopen_after_cleanup(&mut self) {
        self.file = None;
        let path = shard_path(&self.dir, self.current_seq);
        if path.exists() {
            self.current_size = fs::metadata(&path).map(|m| return m.len()).unwrap_or(0);
            self.file = OpenOptions::new().create(true).append(true).open(&path).ok();
        } else {
            self.current_size = 0;
            self.file = open_shard_append(&self.dir, self.current_seq);
        }
    }
}

struct JelliumLogger {
    writer: Arc<Mutex<ShardWriter>>,
}

impl Log for JelliumLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        return metadata.level() <= log::max_level();
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now_ms = current_epoch_ms();
        let ts = format_timestamp_ms(now_ms);
        let level = match record.level() {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
        };
        let line = format!("{ts} [{level}] {}: {}\n", record.target(), record.args());
        if let Ok(mut writer) = self.writer.lock() {
            writer.write_line(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut writer) = self.writer.lock() {
            writer.flush();
        }
    }
}

/// Initializes the global sharded file logger under the XDG log directory and spawns the
/// periodic background retention cleanup thread.
pub fn init(level: LogLevel) {
    let dir = match storage::log_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("[log] could not open log directory: {err}");
            return;
        }
    };
    let writer = Arc::new(Mutex::new(ShardWriter::open(dir.clone())));
    let _ = WRITER.set(writer.clone());

    let logger = Box::new(JelliumLogger { writer: writer.clone() });
    if log::set_boxed_logger(logger).is_ok() {
        log::set_max_level(level_filter(level));
    }
    install_panic_hook();
    spawn_cleanup_thread(dir, writer);
    log::info!(
        "jellium {} logger initialized in {}",
        env!("CARGO_PKG_VERSION"),
        storage::log_dir()
            .map(|p| return p.display().to_string())
            .unwrap_or_default()
    );
}

/// Updates the active log verbosity immediately when the user changes it in Settings.
pub fn set_level(level: LogLevel) {
    log::set_max_level(level_filter(level));
    log::info!("log level set to {}", level.as_str());
}

/// Wakes the background cleanup thread so a newly selected retention horizon is evaluated
/// right away instead of waiting for the next poll interval.
pub fn trigger_cleanup_check() {
    let Some(signal) = CLEANUP_SIGNAL.get() else {
        return;
    };
    if let Ok(mut dirty) = signal.0.lock() {
        *dirty = true;
        signal.1.notify_all();
    }
}

fn level_filter(level: LogLevel) -> LevelFilter {
    return match level {
        LogLevel::Error => LevelFilter::Error,
        LogLevel::Warn => LevelFilter::Warn,
        LogLevel::Info => LevelFilter::Info,
        LogLevel::Debug => LevelFilter::Debug,
    };
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let bt = std::backtrace::Backtrace::capture();
        match bt.status() {
            std::backtrace::BacktraceStatus::Captured => {
                log::error!("panic on thread '{name}': {info}\n{bt}");
            }
            _ => {
                log::error!("panic on thread '{name}': {info}");
            }
        }
        log::logger().flush();
        default(info);
    }));
}

fn spawn_cleanup_thread(dir: PathBuf, writer: Arc<Mutex<ShardWriter>>) {
    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let _ = CLEANUP_SIGNAL.set(signal.clone());
    let _ = std::thread::Builder::new()
        .name("log-cleanup".to_owned())
        .spawn(move || {
            loop {
                run_cleanup_if_due(&dir, &writer);
                let Ok(mut dirty) = signal.0.lock() else {
                    return;
                };
                if !*dirty {
                    let waited = signal.1.wait_timeout(dirty, CLEANUP_POLL_INTERVAL);
                    match waited {
                        Ok((guard, _)) => dirty = guard,
                        Err(_) => return,
                    }
                }
                *dirty = false;
            }
        });
}

fn run_cleanup_if_due(dir: &Path, writer: &Arc<Mutex<ShardWriter>>) {
    let settings = storage::load_settings();
    let retention = settings.log_retention;
    let now_secs = current_epoch_secs();
    let last_cleanup = storage::load_meta(META_LAST_CLEANUP)
        .and_then(|s| return s.parse::<u64>().ok());
    let last_retention = storage::load_meta(META_LAST_RETENTION);

    if !should_run_cleanup(now_secs, last_cleanup, last_retention.as_deref(), retention) {
        return;
    }

    let cutoff_ms = (now_secs.saturating_sub(retention.secs()) as i64) * 1_000;
    let report = {
        let Ok(mut guard) = writer.lock() else {
            return;
        };
        guard.flush();
        let report = cleanup_dir(dir, cutoff_ms);
        guard.reopen_after_cleanup();
        report
    };

    let _ = storage::set_meta(META_LAST_CLEANUP, &now_secs.to_string());
    let _ = storage::set_meta(META_LAST_RETENTION, retention.as_str());
    if report.shards_deleted > 0 || report.boundary_trimmed {
        log::info!(
            "log cleanup ({}) deleted {} shard(s), trimmed_boundary={}, freed {} bytes",
            retention.as_str(),
            report.shards_deleted,
            report.boundary_trimmed,
            report.bytes_removed
        );
    }
}

/// Decides whether retention cleanup should run based on persisted DB state and the current
/// retention policy.
pub fn should_run_cleanup(
    now_secs: u64,
    last_cleanup_secs: Option<u64>,
    last_retention: Option<&str>,
    retention: LogRetention,
) -> bool {
    let Some(last_secs) = last_cleanup_secs else {
        return true;
    };
    if last_retention != Some(retention.as_str()) {
        return true;
    }
    return now_secs.saturating_sub(last_secs) >= retention.cleanup_interval_secs();
}

/// Removes all log lines strictly older than `cutoff_ms` from chronologically ordered shard
/// files under `dir`, using binary search across shards and then binary search by byte
/// offset inside the single boundary shard.
pub fn cleanup_dir(dir: &Path, cutoff_ms: i64) -> CleanupReport {
    let shards = list_shards(dir);
    if shards.is_empty() {
        return CleanupReport::default();
    }

    // Binary search for the first shard whose last timestamp is >= cutoff_ms.
    let mut lo: usize = 0;
    let mut hi: usize = shards.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match shard_last_timestamp(&shards[mid].1) {
            Some(last_ts) if last_ts < cutoff_ms => lo = mid + 1,
            Some(_) => hi = mid,
            None => {
                // Empty or unparseable shard: treat it as older if a later shard exists.
                lo = mid + 1;
            }
        }
    }

    let mut report = CleanupReport::default();
    // Delete every shard chronologically before the boundary shard `lo`.
    for (_, path) in shards.iter().take(lo) {
        let size = fs::metadata(path).map(|m| return m.len()).unwrap_or(0);
        if fs::remove_file(path).is_ok() {
            report.shards_deleted += 1;
            report.bytes_removed += size;
        }
    }

    if lo >= shards.len() {
        return report;
    }

    // Trim the boundary shard via binary search on byte offsets if its first line is older.
    let boundary_path = &shards[lo].1;
    let first_ts = shard_first_timestamp(boundary_path);
    if let Some(ts) = first_ts
        && ts < cutoff_ms
        && let Ok(removed) = trim_shard_before(boundary_path, cutoff_ms)
    {
        report.boundary_trimmed = true;
        report.bytes_removed += removed;
    }
    return report;
}

/// Binary searches inside `path` for the first timestamped line whose timestamp is `>= cutoff_ms`,
/// then rewrites the file keeping only bytes from that offset forward.
fn trim_shard_before(path: &Path, cutoff_ms: i64) -> io::Result<u64> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) => return Err(err),
    };
    let len = match file.metadata() {
        Ok(meta) => meta.len(),
        Err(err) => return Err(err),
    };
    if len == 0 {
        return Ok(0);
    }

    let mut lo: u64 = 0;
    let mut hi: u64 = len;
    let mut keep_offset: u64 = len;

    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match find_timestamped_line_at_or_after(&mut file, mid, len) {
            Some((line_start, next_line_start, ts_ms)) => {
                if ts_ms < cutoff_ms {
                    lo = next_line_start;
                } else {
                    keep_offset = line_start;
                    hi = mid;
                }
            }
            None => {
                hi = mid;
            }
        }
    }

    if keep_offset == 0 {
        return Ok(0);
    }
    if keep_offset >= len {
        // Every timestamped line in this shard is older than cutoff.
        drop(file);
        if let Err(err) = File::create(path) {
            return Err(err);
        }
        return Ok(len);
    }

    if let Err(err) = file.seek(SeekFrom::Start(keep_offset)) {
        return Err(err);
    }
    let tmp_path = path.with_extension("log.tmp");
    let mut tmp = match File::create(&tmp_path) {
        Ok(tmp) => tmp,
        Err(err) => return Err(err),
    };
    if let Err(err) = io::copy(&mut file, &mut tmp) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = tmp.flush() {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    drop(tmp);
    drop(file);
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    return Ok(keep_offset);
}

/// Seeks to `offset` (advancing past the next newline if `offset > 0` so we start at a clean
/// line boundary) and returns `(line_start, next_line_start, timestamp_ms)` for the first line
/// that starts with a valid ISO-8601 UTC timestamp.
fn find_timestamped_line_at_or_after(
    file: &mut File,
    offset: u64,
    file_len: u64,
) -> Option<(u64, u64, i64)> {
    if offset >= file_len {
        return None;
    }
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return None;
    }
    let mut reader = BufReader::new(file);
    let mut pos = offset;
    let mut line = String::new();

    if offset > 0 {
        line.clear();
        let skipped = match reader.read_line(&mut line) {
            Ok(n) => n as u64,
            Err(_) => return None,
        };
        if skipped == 0 {
            return None;
        }
        pos += skipped;
    }

    while pos < file_len {
        line.clear();
        let read = match reader.read_line(&mut line) {
            Ok(n) => n as u64,
            Err(_) => return None,
        };
        if read == 0 {
            break;
        }
        let line_start = pos;
        pos += read;
        if let Some(ts_ms) = parse_line_timestamp(&line) {
            return Some((line_start, pos, ts_ms));
        }
    }
    return None;
}

fn shard_first_timestamp(path: &Path) -> Option<i64> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return None,
    };
    let reader = BufReader::new(file);
    for line in reader.lines().map_while(Result::ok) {
        if let Some(ts) = parse_line_timestamp(&line) {
            return Some(ts);
        }
    }
    return None;
}

fn shard_last_timestamp(path: &Path) -> Option<i64> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return None,
    };
    let len = match file.metadata() {
        Ok(meta) => meta.len(),
        Err(_) => return None,
    };
    if len == 0 {
        return None;
    }
    // Read backward in 16 KiB windows so multiline backtraces at EOF don't hide the last timestamp.
    const WINDOW: u64 = 16 * 1024;
    let mut end = len;
    while end > 0 {
        let start = end.saturating_sub(WINDOW);
        let to_read = (end - start) as usize;
        if file.seek(SeekFrom::Start(start)).is_err() {
            return None;
        }
        let mut buf = vec![0u8; to_read];
        if file.read_exact(&mut buf).is_err() {
            return None;
        }
        let text = String::from_utf8_lossy(&buf);
        for line in text.lines().rev() {
            if let Some(ts) = parse_line_timestamp(line) {
                return Some(ts);
            }
        }
        if start == 0 {
            break;
        }
        end = start.saturating_add(64);
    }
    return None;
}

fn list_shards(dir: &Path) -> Vec<(u64, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut shards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if let Some(seq) = parse_shard_seq(name_str) {
            shards.push((seq, entry.path()));
        }
    }
    shards.sort_by_key(|(seq, _)| return *seq);
    return shards;
}

fn parse_shard_seq(name: &str) -> Option<u64> {
    let rest = match name.strip_prefix(SHARD_PREFIX) {
        Some(rest) => rest,
        None => return None,
    };
    let middle = match rest.strip_suffix(SHARD_SUFFIX) {
        Some(middle) => middle,
        None => return None,
    };
    if middle.is_empty() || !middle.bytes().all(|b| return b.is_ascii_digit()) {
        return None;
    }
    return middle.parse::<u64>().ok();
}

fn shard_path(dir: &Path, seq: u64) -> PathBuf {
    return dir.join(format!("{SHARD_PREFIX}{seq:06}{SHARD_SUFFIX}"));
}

fn open_shard_append(dir: &Path, seq: u64) -> Option<File> {
    let _ = fs::create_dir_all(dir);
    return OpenOptions::new()
        .create(true)
        .append(true)
        .open(shard_path(dir, seq))
        .ok();
}

fn current_epoch_secs() -> u64 {
    return match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs(),
        Err(_) => 0,
    };
}

fn current_epoch_ms() -> i64 {
    return match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_millis() as i64,
        Err(_) => 0,
    };
}

/// Formats Unix epoch milliseconds as fixed-width ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SS.mmmZ`)
/// using Howard Hinnant's civil-from-days algorithm.
pub fn format_timestamp_ms(epoch_ms: i64) -> String {
    let secs = epoch_ms.div_euclid(1_000);
    let ms = epoch_ms.rem_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let hour = sod / 3_600;
    let min = (sod % 3_600) / 60;
    let sec = sod % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    return format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{ms:03}Z");
}

/// Parses a leading fixed-width ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SS.mmmZ`)
/// into Unix epoch milliseconds.
pub fn parse_line_timestamp(line: &str) -> Option<i64> {
    if line.len() < TIMESTAMP_LEN {
        return None;
    }
    let bytes = line.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'.'
        || bytes[23] != b'Z'
    {
        return None;
    }
    let year: i64 = match line[0..4].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let month: u64 = match line[5..7].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let day: u64 = match line[8..10].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let hour: i64 = match line[11..13].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let min: i64 = match line[14..16].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let sec: i64 = match line[17..19].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let ms: i64 = match line[20..23].parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour >= 24
        || min >= 60
        || sec >= 60
        || ms >= 1_000
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    return Some((days * 86_400 + hour * 3_600 + min * 60 + sec) * 1_000 + ms);
}

fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146_097 + doe as i64 - 719_468;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir() -> PathBuf {
        let name = format!("jellium-log-test-{:016x}", fastrand::u64(..));
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp log dir");
        return path;
    }

    fn write_shard(dir: &Path, seq: u64, content: &str) {
        fs::write(shard_path(dir, seq), content).expect("write shard");
    }

    #[test]
    fn timestamp_format_and_parse_round_trip() {
        let samples = [
            0i64,
            1_700_000_000_123,
            1_766_653_461_999,
            1_772_013_600_000,
        ];
        for ms in samples {
            let formatted = format_timestamp_ms(ms);
            assert_eq!(formatted.len(), TIMESTAMP_LEN);
            assert_eq!(parse_line_timestamp(&formatted), Some(ms));
        }
        assert!(parse_line_timestamp("not a timestamp line").is_none());
    }

    #[test]
    fn cleanup_binary_searches_shards_and_boundary_lines() {
        let dir = scratch_dir();
        let base: i64 = 1_765_368_000_000; // 2025-12-10T12:00:00.000Z
        let step: i64 = 86_400_000; // 1 day

        // Shard 1: days 0..4
        let mut s1 = String::new();
        for d in 0..5 {
            s1.push_str(&format!(
                "{} [INFO] test: shard1 day {d}\n",
                format_timestamp_ms(base + d * step)
            ));
        }
        write_shard(&dir, 1, &s1);

        // Shard 2: days 5..9 (with a multiline continuation line on day 6)
        let mut s2 = String::new();
        for d in 5..10 {
            s2.push_str(&format!(
                "{} [INFO] test: shard2 day {d}\n",
                format_timestamp_ms(base + d * step)
            ));
            if d == 6 {
                s2.push_str("  continuation line without timestamp\n");
            }
        }
        write_shard(&dir, 2, &s2);

        // Shard 3: days 10..14
        let mut s3 = String::new();
        for d in 10..15 {
            s3.push_str(&format!(
                "{} [INFO] test: shard3 day {d}\n",
                format_timestamp_ms(base + d * step)
            ));
        }
        write_shard(&dir, 3, &s3);

        // Cutoff at day 7: shard 1 removed, shard 2 trimmed to start at day 7, shard 3 intact.
        let report = cleanup_dir(&dir, base + 7 * step);
        assert_eq!(report.shards_deleted, 1);
        assert!(report.boundary_trimmed);
        assert!(!shard_path(&dir, 1).exists());
        assert!(shard_path(&dir, 2).exists());
        assert!(shard_path(&dir, 3).exists());

        let s2_after = fs::read_to_string(shard_path(&dir, 2)).expect("read shard 2");
        let lines: Vec<&str> = s2_after.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("day 7"));
        assert!(lines[2].contains("day 9"));

        // Cutoff before all remaining logs: no-op.
        let noop = cleanup_dir(&dir, base);
        assert_eq!(noop.shards_deleted, 0);
        assert!(!noop.boundary_trimmed);

        // Cutoff after all logs: deletes both expired shards cleanly.
        let all_gone = cleanup_dir(&dir, base + 30 * step);
        assert_eq!(all_gone.shards_deleted, 2);
        assert!(!all_gone.boundary_trimmed);
        assert!(!shard_path(&dir, 2).exists());
        assert!(!shard_path(&dir, 3).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_schedule_respects_persisted_state_and_policy_change() {
        assert!(should_run_cleanup(10_000, None, None, LogRetention::OneWeek));
        assert!(!should_run_cleanup(
            10_000,
            Some(9_000),
            Some("1w"),
            LogRetention::OneWeek
        ));
        assert!(should_run_cleanup(
            10_000 + 86_400,
            Some(10_000),
            Some("1w"),
            LogRetention::OneWeek
        ));
        // Changing retention policy triggers immediate cleanup evaluation.
        assert!(should_run_cleanup(
            10_000,
            Some(9_999),
            Some("1y"),
            LogRetention::TwelveHours
        ));
    }
}
