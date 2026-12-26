/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use serde::Deserialize;

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, Session};

const ADMIN_TIMEOUT: Duration = Duration::from_secs(15);

/// Server overview returned by `GET /System/Info` (administrator only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub server_name: String,
    pub version: String,
    pub operating_system: Option<String>,
    pub has_update_available: bool,
    pub has_pending_restart: bool,
}

/// Library item totals returned by `GET /Items/Counts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemCounts {
    pub movie_count: u64,
    pub series_count: u64,
    pub episode_count: u64,
    pub music_video_count: u64,
    pub album_count: u64,
    pub song_count: u64,
}

impl ItemCounts {
    pub fn total(&self) -> u64 {
        return self.movie_count
            + self.series_count
            + self.episode_count
            + self.music_video_count
            + self.album_count
            + self.song_count;
    }
}

/// Active Jellyfin client session returned by `GET /Sessions`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSession {
    pub id: String,
    pub user_id: Option<String>,
    pub user_name: String,
    pub client: String,
    pub device_name: String,
    pub now_playing_title: Option<String>,
    pub now_playing_subtitle: Option<String>,
    pub play_method: Option<String>,
    pub is_transcoding: bool,
    pub is_paused: bool,
    pub progress_pct: Option<f32>,
    pub supports_messages: bool,
}

/// Scheduled server task returned by `GET /ScheduledTasks`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduledTask {
    pub id: String,
    pub name: String,
    pub description: String,
    pub state: TaskState,
    pub progress_pct: Option<f32>,
    pub last_status: Option<String>,
    pub last_end_time: Option<String>,
    pub last_duration_secs: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Idle,
    Running,
    Cancelling,
}

/// Severity level for Jellyfin activity log entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivitySeverity {
    Info,
    Warn,
    Error,
}

/// One row from `GET /System/ActivityLog/Entries`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEntry {
    pub id: i64,
    pub name: String,
    pub overview: Option<String>,
    pub short_overview: Option<String>,
    pub type_name: String,
    pub severity: ActivitySeverity,
    pub date: String,
}

/// Virtual library summary returned by `GET /Library/VirtualFolders`.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualLibrary {
    pub item_id: String,
    pub name: String,
    pub collection_type: Option<String>,
    pub refresh_progress: Option<f32>,
    pub refresh_status: Option<String>,
}

/// Aggregated dashboard payload fetched in one background batch.
#[derive(Clone, Debug)]
pub struct DashboardSnapshot {
    pub server_info: Option<ServerInfo>,
    pub counts: ItemCounts,
    pub sessions: Vec<ActiveSession>,
    pub total_users: usize,
    pub libraries: Vec<VirtualLibrary>,
    pub tasks: Vec<ScheduledTask>,
    pub activity: Vec<ActivityEntry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireServerInfo {
    server_name: Option<String>,
    version: Option<String>,
    operating_system_display_name: Option<String>,
    operating_system: Option<String>,
    has_update_available: bool,
    has_pending_restart: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireItemCounts {
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
    music_video_count: u64,
    album_count: u64,
    song_count: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireSession {
    id: Option<String>,
    user_id: Option<String>,
    user_name: Option<String>,
    client: Option<String>,
    device_name: Option<String>,
    supports_remote_control: bool,
    now_playing_item: Option<WireNowPlayingItem>,
    play_state: Option<WirePlayState>,
    transcoding_info: Option<WireTranscodingInfo>,
    supported_commands: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireNowPlayingItem {
    name: Option<String>,
    series_name: Option<String>,
    parent_index_number: Option<u32>,
    index_number: Option<u32>,
    run_time_ticks: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WirePlayState {
    position_ticks: Option<u64>,
    is_paused: bool,
    play_method: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireTranscodingInfo {
    width: Option<u32>,
    height: Option<u32>,
    is_video_direct: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireScheduledTask {
    id: Option<String>,
    name: Option<String>,
    description: Option<String>,
    state: Option<String>,
    current_progress_percentage: Option<f64>,
    last_execution_result: Option<WireTaskResult>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireTaskResult {
    status: Option<String>,
    start_time_utc: Option<String>,
    end_time_utc: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireActivityPage {
    items: Vec<WireActivityEntry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireActivityEntry {
    id: i64,
    name: Option<String>,
    overview: Option<String>,
    short_overview: Option<String>,
    #[serde(rename = "Type")]
    type_name: Option<String>,
    severity: Option<String>,
    date: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireVirtualFolder {
    name: Option<String>,
    collection_type: Option<String>,
    item_id: Option<String>,
    refresh_progress: Option<f64>,
    refresh_status: Option<String>,
}

fn parse_server_info(wire: WireServerInfo) -> ServerInfo {
    let os = wire
        .operating_system_display_name
        .filter(|s| return !s.trim().is_empty())
        .or_else(|| {
            return wire
                .operating_system
                .filter(|s| return !s.trim().is_empty());
        });
    return ServerInfo {
        server_name: wire.server_name.unwrap_or_else(|| return "Jellyfin".to_owned()),
        version: wire.version.unwrap_or_else(|| return "Unknown".to_owned()),
        operating_system: os,
        has_update_available: wire.has_update_available,
        has_pending_restart: wire.has_pending_restart,
    };
}

fn parse_sessions(items: Vec<WireSession>) -> Vec<ActiveSession> {
    let mut out = Vec::new();
    for wire in items {
        let Some(id) = wire.id.filter(|s| return !s.trim().is_empty()) else {
            continue;
        };
        let play_state = wire.play_state.unwrap_or_default();
        let transcode = wire.transcoding_info;
        let is_transcoding = matches!(play_state.play_method.as_deref(), Some("Transcode"))
            || transcode.as_ref().is_some_and(|t| {
                return t.is_video_direct == Some(false);
            });
        let (title, subtitle, progress_pct) = match wire.now_playing_item {
            Some(item) => {
                let raw_name = item.name.unwrap_or_default();
                let (title, subtitle) = match (
                    item.series_name.filter(|s| return !s.trim().is_empty()),
                    item.parent_index_number,
                    item.index_number,
                ) {
                    (Some(series), Some(season), Some(ep)) => {
                        (format!("{series} S{season} · E{ep}"), Some(raw_name))
                    }
                    (Some(series), _, _) => (series, Some(raw_name)),
                    (None, _, _) => (raw_name, None),
                };
                let pct = match (play_state.position_ticks, item.run_time_ticks) {
                    (Some(pos), Some(total)) if total > 0 => {
                        Some(((pos as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
                    }
                    _ => None,
                };
                (Some(title), subtitle, pct)
            }
            None => (None, None, None),
        };
        let play_method_label = if is_transcoding {
            match transcode.and_then(|t| {
                return match (t.width, t.height) {
                    (Some(_), Some(h)) => Some(format!("Transcoding {h}p")),
                    _ => None,
                };
            }) {
                Some(label) => Some(label),
                None => Some("Transcoding".to_owned()),
            }
        } else {
            play_state.play_method.map(|m| {
                return match m.as_str() {
                    "DirectPlay" => "Direct play".to_owned(),
                    "DirectStream" => "Direct stream".to_owned(),
                    _ => m,
                };
            })
        };
        let supports_messages = wire.supports_remote_control
            || wire
                .supported_commands
                .iter()
                .any(|c| return c.eq_ignore_ascii_case("DisplayMessage"));
        out.push(ActiveSession {
            id,
            user_id: wire.user_id.filter(|s| return !s.trim().is_empty()),
            user_name: wire.user_name.unwrap_or_else(|| return "Unknown".to_owned()),
            client: wire.client.unwrap_or_else(|| return "Jellyfin".to_owned()),
            device_name: wire.device_name.unwrap_or_else(|| return "Device".to_owned()),
            now_playing_title: title,
            now_playing_subtitle: subtitle,
            play_method: play_method_label,
            is_transcoding,
            is_paused: play_state.is_paused,
            progress_pct,
            supports_messages,
        });
    }
    return out;
}

fn parse_tasks(items: Vec<WireScheduledTask>) -> Vec<ScheduledTask> {
    let mut out = Vec::new();
    for wire in items {
        let Some(id) = wire.id.filter(|s| return !s.trim().is_empty()) else {
            continue;
        };
        let state = match wire.state.as_deref() {
            Some("Running") => TaskState::Running,
            Some("Cancelling") => TaskState::Cancelling,
            _ => TaskState::Idle,
        };
        let (last_status, last_end_time, last_duration_secs) = match wire.last_execution_result {
            Some(res) => {
                let duration = match (res.start_time_utc.as_deref(), res.end_time_utc.as_deref())
                {
                    (Some(start), Some(end)) => parse_iso_duration_secs(start, end),
                    _ => None,
                };
                (
                    res.status.filter(|s| return !s.trim().is_empty()),
                    res.end_time_utc.filter(|s| return !s.trim().is_empty()),
                    duration,
                )
            }
            None => (None, None, None),
        };
        out.push(ScheduledTask {
            id,
            name: wire.name.unwrap_or_else(|| return "Task".to_owned()),
            description: wire.description.unwrap_or_default(),
            state,
            progress_pct: wire
                .current_progress_percentage
                .map(|p| return p.clamp(0.0, 100.0) as f32),
            last_status,
            last_end_time,
            last_duration_secs,
        });
    }
    return out;
}

fn parse_activity(page: WireActivityPage) -> Vec<ActivityEntry> {
    let mut out = Vec::new();
    for wire in page.items {
        let sev_raw = wire.severity.unwrap_or_default().to_ascii_lowercase();
        let severity = if sev_raw.contains("err") || sev_raw.contains("crit") || sev_raw.contains("fail") {
            ActivitySeverity::Error
        } else if sev_raw.contains("warn") {
            ActivitySeverity::Warn
        } else {
            ActivitySeverity::Info
        };
        out.push(ActivityEntry {
            id: wire.id,
            name: wire.name.unwrap_or_default(),
            overview: wire.overview.filter(|s| return !s.trim().is_empty()),
            short_overview: wire.short_overview.filter(|s| return !s.trim().is_empty()),
            type_name: wire.type_name.unwrap_or_default(),
            severity,
            date: wire.date.unwrap_or_default(),
        });
    }
    return out;
}

fn parse_virtual_libraries(items: Vec<WireVirtualFolder>) -> Vec<VirtualLibrary> {
    let mut out = Vec::new();
    for wire in items {
        let Some(item_id) = wire.item_id.filter(|s| return !s.trim().is_empty()) else {
            continue;
        };
        let name = wire.name.unwrap_or_else(|| return "Library".to_owned());
        out.push(VirtualLibrary {
            item_id,
            name,
            collection_type: wire.collection_type.filter(|s| return !s.trim().is_empty()),
            refresh_progress: wire
                .refresh_progress
                .map(|p| return p.clamp(0.0, 100.0) as f32),
            refresh_status: wire.refresh_status.filter(|s| return !s.trim().is_empty()),
        });
    }
    return out;
}

fn parse_iso_timestamp_secs(raw: &str) -> Option<i64> {
    let date = raw.get(0..10)?;
    let time = raw.get(11..19)?;
    let mut dparts = date.split('-');
    let year: i64 = match dparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let month: u64 = match dparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let day: u64 = match dparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let mut tparts = time.split(':');
    let hour: i64 = match tparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let min: i64 = match tparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let sec: i64 = match tparts.next().and_then(|s| return s.parse().ok()) {
        Some(v) => v,
        None => return None,
    };
    let y = match month <= 2 {
        true => year - 1,
        false => year,
    };
    let era = match y >= 0 {
        true => y,
        false => y - 399,
    } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = match month > 2 {
        true => month - 3,
        false => month + 9,
    };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    return Some(days * 86_400 + hour * 3_600 + min * 60 + sec);
}

fn parse_iso_duration_secs(start: &str, end: &str) -> Option<u64> {
    let s = match parse_iso_timestamp_secs(start) {
        Some(v) => v,
        None => return None,
    };
    let e = match parse_iso_timestamp_secs(end) {
        Some(v) => v,
        None => return None,
    };
    if e < s {
        return None;
    }
    return Some((e - s) as u64);
}

fn get_json<T: serde::de::DeserializeOwned>(
    session: &Session,
    path_and_query: &str,
    label: &'static str,
) -> Result<T, JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!("{}{path_and_query}", session.server))
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return match response.json::<T>() {
        Ok(value) => Ok(value),
        Err(_) => Err(JellyfinError::InvalidAnswer(label)),
    };
}

fn post_empty(session: &Session, path: &str) -> Result<(), JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!("{}{path}", session.server))
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

/// Fetches server system info (`GET /System/Info`, admin only).
pub fn server_info(session: &Session) -> Result<ServerInfo, JellyfinError> {
    let wire: WireServerInfo = match get_json(session, "/System/Info", "system info") {
        Ok(wire) => wire,
        Err(err) => return Err(err),
    };
    return Ok(parse_server_info(wire));
}

/// Fetches aggregate library item counts (`GET /Items/Counts`).
pub fn item_counts(session: &Session) -> Result<ItemCounts, JellyfinError> {
    let wire: WireItemCounts = match get_json(session, "/Items/Counts", "item counts") {
        Ok(wire) => wire,
        Err(err) => return Err(err),
    };
    return Ok(ItemCounts {
        movie_count: wire.movie_count,
        series_count: wire.series_count,
        episode_count: wire.episode_count,
        music_video_count: wire.music_video_count,
        album_count: wire.album_count,
        song_count: wire.song_count,
    });
}

/// Fetches active client sessions (`GET /Sessions?activeWithinSeconds=300`, admin only).
pub fn active_sessions(session: &Session) -> Result<Vec<ActiveSession>, JellyfinError> {
    let items: Vec<WireSession> = match get_json(
        session,
        "/Sessions?activeWithinSeconds=300",
        "sessions",
    ) {
        Ok(items) => items,
        Err(err) => return Err(err),
    };
    return Ok(parse_sessions(items));
}

/// Fetches total user count (`GET /Users`, admin only).
pub fn user_count(session: &Session) -> Result<usize, JellyfinError> {
    let users: Vec<serde_json::Value> = match get_json(session, "/Users", "users") {
        Ok(users) => users,
        Err(err) => return Err(err),
    };
    return Ok(users.len());
}

/// Fetches scheduled server tasks (`GET /ScheduledTasks`, admin only).
pub fn scheduled_tasks(session: &Session) -> Result<Vec<ScheduledTask>, JellyfinError> {
    let items: Vec<WireScheduledTask> =
        match get_json(session, "/ScheduledTasks", "scheduled tasks") {
            Ok(items) => items,
            Err(err) => return Err(err),
        };
    return Ok(parse_tasks(items));
}

/// Fetches recent activity log entries (`GET /System/ActivityLog/Entries`, admin only).
pub fn activity_log(session: &Session, limit: usize) -> Result<Vec<ActivityEntry>, JellyfinError> {
    let path = format!("/System/ActivityLog/Entries?limit={limit}");
    let page: WireActivityPage = match get_json(session, &path, "activity log") {
        Ok(page) => page,
        Err(err) => return Err(err),
    };
    return Ok(parse_activity(page));
}

/// Fetches virtual library folders with live scan progress (`GET /Library/VirtualFolders`, admin only).
pub fn virtual_libraries(session: &Session) -> Result<Vec<VirtualLibrary>, JellyfinError> {
    let items: Vec<WireVirtualFolder> =
        match get_json(session, "/Library/VirtualFolders", "virtual libraries") {
            Ok(items) => items,
            Err(err) => return Err(err),
        };
    return Ok(parse_virtual_libraries(items));
}

/// Loads all data needed by the admin Dashboard and Libraries & tasks screens.
pub fn dashboard_snapshot(session: &Session) -> DashboardSnapshot {
    return DashboardSnapshot {
        server_info: server_info(session).ok(),
        counts: item_counts(session).unwrap_or_default(),
        sessions: active_sessions(session).unwrap_or_default(),
        total_users: user_count(session).unwrap_or(0),
        libraries: virtual_libraries(session).unwrap_or_default(),
        tasks: scheduled_tasks(session).unwrap_or_default(),
        activity: activity_log(session, 5).unwrap_or_default(),
    };
}

/// Displays an on-screen message on an active session (`POST /Sessions/{id}/Message`).
pub fn send_session_message(
    session: &Session,
    session_id: &str,
    header: &str,
    text: &str,
    timeout_ms: u64,
) -> Result<(), JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!(
            "{}/Sessions/{}/Message",
            session.server,
            auth::escape(session_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({
            "Header": header,
            "Text": text,
            "TimeoutMs": timeout_ms,
        }))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

/// Stops playback on an active session (`POST /Sessions/{id}/Playing/Stop`).
pub fn stop_session_playback(session: &Session, session_id: &str) -> Result<(), JellyfinError> {
    return post_empty(
        session,
        &format!("/Sessions/{}/Playing/Stop", auth::escape(session_id)),
    );
}

/// Starts scanning all server libraries (`POST /Library/Refresh`).
pub fn scan_all_libraries(session: &Session) -> Result<(), JellyfinError> {
    return post_empty(session, "/Library/Refresh");
}

/// Starts a scheduled task immediately (`POST /ScheduledTasks/Running/{taskId}`).
pub fn run_scheduled_task(session: &Session, task_id: &str) -> Result<(), JellyfinError> {
    return post_empty(
        session,
        &format!("/ScheduledTasks/Running/{}", auth::escape(task_id)),
    );
}

/// Requests a server restart (`POST /System/Restart`).
pub fn restart_server(session: &Session) -> Result<(), JellyfinError> {
    return post_empty(session, "/System/Restart");
}

/// Requests a server shutdown (`POST /System/Shutdown`).
pub fn shutdown_server(session: &Session) -> Result<(), JellyfinError> {
    return post_empty(session, "/System/Shutdown");
}

/// Full user record with policy flags used by the admin Users editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminUser {
    pub id: String,
    pub name: String,
    pub is_admin: bool,
    pub is_disabled: bool,
    pub enable_remote_access: bool,
    pub enable_transcoding: bool,
    pub enable_all_folders: bool,
    pub enabled_folders: Vec<String>,
    pub last_activity_date: Option<String>,
    pub has_password: bool,
}

/// Editable subset of a user's Jellyfin policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPolicyUpdate {
    pub is_admin: bool,
    pub is_disabled: bool,
    pub enable_remote_access: bool,
    pub enable_transcoding: bool,
    pub enable_all_folders: bool,
    pub enabled_folders: Vec<String>,
}

/// Server API key entry returned by `GET /Auth/Keys`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiKey {
    pub id: i64,
    pub name: String,
    pub access_token: String,
    pub date_created: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireAdminUser {
    id: Option<String>,
    name: Option<String>,
    has_password: bool,
    last_activity_date: Option<String>,
    policy: Option<WireAdminPolicy>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireAdminPolicy {
    is_administrator: bool,
    is_disabled: bool,
    enable_remote_access: Option<bool>,
    enable_video_playback_transcoding: Option<bool>,
    enable_all_folders: bool,
    enabled_folders: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireApiKeyPage {
    items: Vec<WireApiKey>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireApiKey {
    id: i64,
    app_name: Option<String>,
    access_token: Option<String>,
    date_created: Option<String>,
}

fn parse_admin_user(wire: WireAdminUser) -> Option<AdminUser> {
    let id = wire.id.filter(|s| return !s.trim().is_empty())?;
    let name = wire
        .name
        .filter(|s| return !s.trim().is_empty())
        .unwrap_or_else(|| return "User".to_owned());
    let policy = wire.policy.unwrap_or_default();
    return Some(AdminUser {
        id,
        name,
        is_admin: policy.is_administrator,
        is_disabled: policy.is_disabled,
        enable_remote_access: policy.enable_remote_access.unwrap_or(true),
        enable_transcoding: policy.enable_video_playback_transcoding.unwrap_or(true),
        enable_all_folders: policy.enable_all_folders,
        enabled_folders: policy.enabled_folders,
        last_activity_date: wire
            .last_activity_date
            .filter(|s| return !s.trim().is_empty()),
        has_password: wire.has_password,
    });
}

fn parse_api_keys(page: WireApiKeyPage) -> Vec<ApiKey> {
    let mut out = Vec::new();
    for wire in page.items {
        let Some(token) = wire.access_token.filter(|s| return !s.trim().is_empty()) else {
            continue;
        };
        let name = wire
            .app_name
            .filter(|s| return !s.trim().is_empty())
            .unwrap_or_else(|| return "API key".to_owned());
        out.push(ApiKey {
            id: wire.id,
            name,
            access_token: token,
            date_created: wire.date_created.filter(|s| return !s.trim().is_empty()),
        });
    }
    return out;
}

/// Masks an API key token so only the trailing four characters remain visible.
pub fn mask_api_key(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 4 {
        return format!("••••{token}");
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    return format!("••••{tail}");
}

/// Lists all users on the server (`GET /Users`, admin only).
pub fn admin_users(session: &Session) -> Result<Vec<AdminUser>, JellyfinError> {
    let items: Vec<WireAdminUser> = match get_json(session, "/Users", "users") {
        Ok(items) => items,
        Err(err) => return Err(err),
    };
    let mut out = Vec::new();
    for wire in items {
        if let Some(user) = parse_admin_user(wire) {
            out.push(user);
        }
    }
    return Ok(out);
}

/// Creates a new user account (`POST /Users/New`, admin only).
pub fn create_user(
    session: &Session,
    username: &str,
    password: &str,
) -> Result<AdminUser, JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!("{}/Users/New", session.server))
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({
            "Name": username,
            "Password": password,
        }))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    let wire: WireAdminUser = match response.json() {
        Ok(wire) => wire,
        Err(_) => return Err(JellyfinError::InvalidAnswer("create user")),
    };
    return match parse_admin_user(wire) {
        Some(user) => Ok(user),
        None => Err(JellyfinError::InvalidAnswer("create user")),
    };
}

/// Updates a user's policy by merging edited fields into the server's current policy object
/// so unrelated Jellyfin permissions are preserved (`POST /Users/{id}/Policy`, admin only).
pub fn update_user_policy(
    session: &Session,
    user_id: &str,
    update: &UserPolicyUpdate,
) -> Result<(), JellyfinError> {
    let raw_user: serde_json::Value = match get_json(
        session,
        &format!("/Users/{}", auth::escape(user_id)),
        "user policy",
    ) {
        Ok(val) => val,
        Err(err) => return Err(err),
    };
    let mut policy = raw_user
        .get("Policy")
        .cloned()
        .unwrap_or_else(|| return serde_json::json!({}));
    if let Some(obj) = policy.as_object_mut() {
        obj.insert(
            "IsAdministrator".to_owned(),
            serde_json::Value::Bool(update.is_admin),
        );
        obj.insert(
            "IsDisabled".to_owned(),
            serde_json::Value::Bool(update.is_disabled),
        );
        obj.insert(
            "EnableRemoteAccess".to_owned(),
            serde_json::Value::Bool(update.enable_remote_access),
        );
        obj.insert(
            "EnableVideoPlaybackTranscoding".to_owned(),
            serde_json::Value::Bool(update.enable_transcoding),
        );
        obj.insert(
            "EnableAllFolders".to_owned(),
            serde_json::Value::Bool(update.enable_all_folders),
        );
        obj.insert(
            "EnabledFolders".to_owned(),
            serde_json::json!(update.enabled_folders),
        );
    }
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!(
            "{}/Users/{}/Policy",
            session.server,
            auth::escape(user_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .json(&policy)
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

/// Resets or removes a user's password as an administrator (`POST /Users/{id}/Password`).
pub fn reset_user_password(
    session: &Session,
    user_id: &str,
    new_password: Option<&str>,
) -> Result<(), JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!("{}/Users/{}/Password", session.server, auth::escape(user_id));
    let reset_resp = client
        .post(&url)
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({ "ResetPassword": true }))
        .send();
    let reset_resp = match reset_resp {
        Ok(resp) => resp,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    if !reset_resp.status().is_success() {
        return Err(JellyfinError::Status(reset_resp.status()));
    }
    let Some(pw) = new_password else {
        return Ok(());
    };
    let set_resp = client
        .post(&url)
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({
            "CurrentPw": "",
            "NewPw": pw,
            "ResetPassword": false,
        }))
        .send();
    let set_resp = match set_resp {
        Ok(resp) => resp,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    if !set_resp.status().is_success() {
        return Err(JellyfinError::Status(set_resp.status()));
    }
    return Ok(());
}

/// Signs a specific user out of all registered devices (`DELETE /Devices?id=...`).
pub fn revoke_user_devices(session: &Session, user_id: &str) -> Result<usize, JellyfinError> {
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "PascalCase", default)]
    struct WireDeviceList {
        items: Vec<WireUserDevice>,
    }
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "PascalCase", default)]
    struct WireUserDevice {
        id: Option<String>,
        last_user_id: Option<String>,
    }
    let list: WireDeviceList = match get_json(session, "/Devices", "devices") {
        Ok(list) => list,
        Err(err) => return Err(err),
    };
    let mut removed = 0usize;
    for dev in list.items {
        if dev.last_user_id.as_deref() == Some(user_id)
            && let Some(id) = dev.id.filter(|s| return !s.trim().is_empty())
            && crate::devices::revoke_device(session, &id).is_ok()
        {
            removed += 1;
        }
    }
    return Ok(removed);
}

/// Deletes a user account from the server (`DELETE /Users/{id}`, admin only).
pub fn delete_user(session: &Session, user_id: &str) -> Result<(), JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .delete(format!(
            "{}/Users/{}",
            session.server,
            auth::escape(user_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

/// Lists all server API keys (`GET /Auth/Keys`, admin only).
pub fn api_keys(session: &Session) -> Result<Vec<ApiKey>, JellyfinError> {
    let page: WireApiKeyPage = match get_json(session, "/Auth/Keys", "api keys") {
        Ok(page) => page,
        Err(err) => return Err(err),
    };
    return Ok(parse_api_keys(page));
}

/// Creates a new API key (`POST /Auth/Keys?app=...`) and fetches the newly created key so the
/// caller can show it once.
pub fn create_api_key(session: &Session, app_name: &str) -> Result<Option<ApiKey>, JellyfinError> {
    let path = format!("/Auth/Keys?app={}", auth::escape(app_name));
    if let Err(err) = post_empty(session, &path) {
        return Err(err);
    }
    let keys = match api_keys(session) {
        Ok(keys) => keys,
        Err(err) => return Err(err),
    };
    let created = keys
        .into_iter()
        .filter(|k| return k.name == app_name)
        .max_by_key(|k| return k.id);
    return Ok(created);
}

/// Revokes an API key (`DELETE /Auth/Keys/{token}`, admin only).
pub fn revoke_api_key(session: &Session, token: &str) -> Result<(), JellyfinError> {
    let client = match client::http_client(ADMIN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .delete(format!(
            "{}/Auth/Keys/{}",
            session.server,
            auth::escape(token)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sessions_distinguishing_direct_play_and_transcode() {
        let raw = r#"[
            {
                "Id": "s1",
                "UserName": "mika",
                "Client": "Infuse-Direct",
                "DeviceName": "iPhone",
                "SupportsRemoteControl": true,
                "NowPlayingItem": {
                    "Name": "Episode Title",
                    "SeriesName": "Harbor Lights",
                    "ParentIndexNumber": 2,
                    "IndexNumber": 4,
                    "RunTimeTicks": 1000
                },
                "PlayState": {
                    "PositionTicks": 500,
                    "PlayMethod": "DirectPlay",
                    "IsPaused": false
                }
            },
            {
                "Id": "s2",
                "UserName": "guest",
                "Client": "Jellyfin Web",
                "DeviceName": "Firefox",
                "NowPlayingItem": {
                    "Name": "The Long Orbit",
                    "RunTimeTicks": 2000
                },
                "PlayState": {
                    "PositionTicks": 500,
                    "PlayMethod": "Transcode",
                    "IsPaused": true
                },
                "TranscodingInfo": {
                    "Width": 1280,
                    "Height": 720,
                    "IsVideoDirect": false
                },
                "SupportedCommands": ["DisplayMessage"]
            }
        ]"#;
        let wires: Vec<WireSession> = serde_json::from_str(raw).expect("valid sessions");
        let parsed = parse_sessions(wires);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].now_playing_title.as_deref(), Some("Harbor Lights S2 · E4"));
        assert!(!parsed[0].is_transcoding);
        assert_eq!(parsed[0].play_method.as_deref(), Some("Direct play"));
        assert_eq!(parsed[0].progress_pct, Some(50.0));
        assert!(parsed[0].supports_messages);

        assert!(parsed[1].is_transcoding);
        assert_eq!(parsed[1].play_method.as_deref(), Some("Transcoding 720p"));
        assert_eq!(parsed[1].progress_pct, Some(25.0));
        assert!(parsed[1].is_paused);
        assert!(parsed[1].supports_messages);
    }

    #[test]
    fn parses_tasks_activity_and_virtual_libraries() {
        let task_raw = r#"[{
            "Id": "t1",
            "Name": "Scan media library",
            "Description": "Looks for new and changed files",
            "State": "Running",
            "CurrentProgressPercentage": 42.5,
            "LastExecutionResult": {
                "Status": "Completed",
                "StartTimeUtc": "2026-12-26T10:00:00Z",
                "EndTimeUtc": "2026-12-26T10:04:00Z"
            }
        }]"#;
        let tasks = parse_tasks(serde_json::from_str(task_raw).expect("valid tasks"));
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].state, TaskState::Running);
        assert_eq!(tasks[0].progress_pct, Some(42.5));
        assert_eq!(tasks[0].last_duration_secs, Some(240));

        let activity_raw = r#"{"Items":[
            {"Id":1,"Name":"mika signed in","Severity":"Information","Date":"2026-12-26T12:00:00Z"},
            {"Id":2,"Name":"Failed sign-in","Severity":"Error","Date":"2026-12-26T11:00:00Z"}
        ]}"#;
        let activity =
            parse_activity(serde_json::from_str(activity_raw).expect("valid activity"));
        assert_eq!(activity.len(), 2);
        assert_eq!(activity[0].severity, ActivitySeverity::Info);
        assert_eq!(activity[1].severity, ActivitySeverity::Error);

        let lib_raw = r#"[{
            "Name": "Shows",
            "CollectionType": "tvshows",
            "ItemId": "lib-shows",
            "RefreshProgress": 42.0,
            "RefreshStatus": "Active"
        }]"#;
        let libs =
            parse_virtual_libraries(serde_json::from_str(lib_raw).expect("valid libraries"));
        assert_eq!(libs.len(), 1);
        assert_eq!(libs[0].item_id, "lib-shows");
        assert_eq!(libs[0].refresh_progress, Some(42.0));
    }

    #[test]
    fn parses_server_info_and_item_counts() {
        let info = parse_server_info(
            serde_json::from_str(
                r#"{"ServerName":"Home","Version":"10.11.4","OperatingSystemDisplayName":"Linux","HasUpdateAvailable":false}"#,
            )
            .expect("valid info"),
        );
        assert_eq!(info.version, "10.11.4");
        assert_eq!(info.operating_system.as_deref(), Some("Linux"));
        assert!(!info.has_update_available);

        let counts = ItemCounts {
            movie_count: 10,
            series_count: 5,
            episode_count: 50,
            music_video_count: 3,
            album_count: 0,
            song_count: 0,
        };
        assert_eq!(counts.total(), 68);
    }

    #[test]
    fn parses_admin_users_api_keys_and_masks_tokens() {
        let user_raw = r#"{
            "Id": "u-mika",
            "Name": "mika",
            "HasPassword": true,
            "LastActivityDate": "2026-12-26T10:00:00Z",
            "Policy": {
                "IsAdministrator": false,
                "IsDisabled": false,
                "EnableRemoteAccess": true,
                "EnableVideoPlaybackTranscoding": false,
                "EnableAllFolders": false,
                "EnabledFolders": ["lib-1"]
            }
        }"#;
        let user = parse_admin_user(serde_json::from_str(user_raw).expect("valid user"))
            .expect("parsed user");
        assert_eq!(user.id, "u-mika");
        assert!(!user.is_admin);
        assert!(user.enable_remote_access);
        assert!(!user.enable_transcoding);
        assert_eq!(user.enabled_folders, vec!["lib-1"]);

        let keys_raw = r#"{"Items":[{
            "Id": 7,
            "AppName": "Sonarr",
            "AccessToken": "9f3c1ab04d2e47c8a6b5e0d17f2877c2",
            "DateCreated": "2026-10-03T12:00:00Z"
        }]}"#;
        let keys = parse_api_keys(serde_json::from_str(keys_raw).expect("valid keys"));
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].name, "Sonarr");
        assert_eq!(mask_api_key(&keys[0].access_token), "••••77c2");
        assert_eq!(mask_api_key("ab"), "••••ab");
    }
}
