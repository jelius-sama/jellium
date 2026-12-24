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
use crate::detail::MediaTrack;

const PLAYBACK_TIMEOUT: Duration = Duration::from_secs(15);
const REPORT_TIMEOUT: Duration = Duration::from_secs(10);
const TICKS_PER_SECOND: u64 = 10_000_000;

/// Converts Jellyfin 100-nanosecond ticks into a `Duration`.
pub fn ticks_to_duration(ticks: i64) -> Duration {
    if ticks <= 0 {
        return Duration::ZERO;
    }
    let ticks = ticks as u64;
    let secs = ticks / TICKS_PER_SECOND;
    let rem_ticks = ticks % TICKS_PER_SECOND;
    let nanos = (rem_ticks * 100) as u32;
    return Duration::new(secs, nanos);
}

/// Converts a `Duration` into Jellyfin 100-nanosecond ticks.
pub fn duration_to_ticks(duration: Duration) -> i64 {
    let secs = duration.as_secs().saturating_mul(TICKS_PER_SECOND);
    let sub = u64::from(duration.subsec_nanos() / 100);
    return secs.saturating_add(sub).min(i64::MAX as u64) as i64;
}

/// Classification of a media segment returned by `/MediaSegments/{itemId}` or inferred
/// from chapter names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Intro,
    Outro,
    Recap,
    Preview,
    Commercial,
}

impl SegmentKind {
    fn from_wire(raw: &str) -> Option<Self> {
        return match raw.to_ascii_lowercase().as_str() {
            "intro" => Some(Self::Intro),
            "outro" => Some(Self::Outro),
            "recap" => Some(Self::Recap),
            "preview" => Some(Self::Preview),
            "commercial" => Some(Self::Commercial),
            _ => None,
        };
    }

    pub fn is_skip_candidate(self) -> bool {
        return matches!(self, Self::Intro | Self::Outro);
    }
}

/// A timed segment inside a media item (e.g. intro or outro/credits).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSegment {
    pub id: String,
    pub kind: SegmentKind,
    pub start: Duration,
    pub end: Duration,
}

/// A named chapter marker on the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    pub name: String,
    pub start: Duration,
}

/// Trickplay sprite-sheet metadata for seek bar hover previews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrickplayInfo {
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub interval_ms: u64,
    pub thumbnail_count: u32,
}

impl TrickplayInfo {
    /// Returns `(tile_index, col, row)` for the given playback position.
    pub fn tile_coords(&self, position: Duration) -> Option<(u32, u32, u32)> {
        if self.interval_ms == 0 || self.tile_width == 0 || self.tile_height == 0 {
            return None;
        }
        let ms = position.as_millis() as u64;
        let index = (ms / self.interval_ms) as u32;
        if self.thumbnail_count > 0 && index >= self.thumbnail_count {
            return None;
        }
        let per_tile = self.tile_width.saturating_mul(self.tile_height);
        if per_tile == 0 {
            return None;
        }
        let tile = index / per_tile;
        let within = index % per_tile;
        let col = within % self.tile_width;
        let row = within / self.tile_width;
        return Some((tile, col, row));
    }
}

/// Everything the player needs to start and render one media item.
#[derive(Clone, Debug)]
pub struct PlaybackInfo {
    pub media_source_id: String,
    pub play_session_id: String,
    pub stream_url: String,
    pub is_direct_play: bool,
    pub auth_header: String,
    pub overview: Option<String>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bitrate: Option<u64>,
    pub dynamic_range: Option<String>,
    pub run_time: Option<Duration>,
    pub position: Option<Duration>,
    pub chapters: Vec<Chapter>,
    pub trickplay: Option<TrickplayInfo>,
    pub audio_tracks: Vec<MediaTrack>,
    pub subtitle_tracks: Vec<MediaTrack>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WirePlaybackInfo {
    media_sources: Vec<WireMediaSource>,
    play_session_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireMediaSource {
    id: Option<String>,
    container: Option<String>,
    bitrate: Option<u64>,
    run_time_ticks: Option<i64>,
    supports_direct_play: Option<bool>,
    transcoding_url: Option<String>,
    media_streams: Vec<WireStream>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireStream {
    index: Option<i32>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    codec: Option<String>,
    language: Option<String>,
    title: Option<String>,
    display_title: Option<String>,
    channels: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    video_range_type: Option<String>,
    is_default: Option<bool>,
    is_forced: Option<bool>,
    is_hearing_impaired: Option<bool>,
    is_external: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireItemMeta {
    overview: Option<String>,
    chapters: Vec<WireChapter>,
    user_data: Option<WireUserData>,
    run_time_ticks: Option<i64>,
    trickplay: Option<std::collections::HashMap<String, std::collections::HashMap<String, WireTrickplay>>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireChapter {
    name: Option<String>,
    start_position_ticks: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireUserData {
    playback_position_ticks: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireTrickplay {
    width: Option<u32>,
    height: Option<u32>,
    tile_width: Option<u32>,
    tile_height: Option<u32>,
    interval: Option<u64>,
    thumbnail_count: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireSegmentPage {
    items: Vec<WireSegment>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireSegment {
    id: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    start_ticks: Option<i64>,
    end_ticks: Option<i64>,
}

/// Fetches playback URL, media metadata, chapters, trickplay metadata, and track info.
pub fn playback_info(
    session: &Session,
    item_id: &str,
    max_bitrate: Option<u64>,
    prefer_direct_play: bool,
) -> Result<PlaybackInfo, JellyfinError> {
    let client = match client::http_client(PLAYBACK_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let auth_header = client::authorization(session);

    let mut body = serde_json::json!({
        "UserId": session.user_id,
        "EnableDirectPlay": prefer_direct_play,
        "EnableDirectStream": true,
        "EnableTranscoding": true,
        "AutoOpenLiveStream": true,
        "AlwaysBurnInSubtitleWhenTranscoding": false,
    });
    if let Some(bitrate) = max_bitrate
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("MaxStreamingBitrate".to_owned(), serde_json::json!(bitrate));
    }

    let response = client
        .post(format!(
            "{}/Items/{}/PlaybackInfo",
            session.server,
            auth::escape(item_id)
        ))
        .header(AUTHORIZATION, &auth_header)
        .json(&body)
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    let wire: WirePlaybackInfo = match response.json() {
        Ok(wire) => wire,
        Err(_) => return Err(JellyfinError::InvalidAnswer("playback info")),
    };
    let source = match wire.media_sources.into_iter().next() {
        Some(source) => source,
        None => return Err(JellyfinError::InvalidAnswer("playback info")),
    };
    let media_source_id = source
        .id
        .clone()
        .unwrap_or_else(|| return item_id.to_owned());
    let play_session_id = wire.play_session_id.unwrap_or_default();

    let (stream_url, is_direct_play) = select_stream_url(
        session,
        item_id,
        &media_source_id,
        &source,
        max_bitrate,
        prefer_direct_play,
    );

    let mut video_codec = None;
    let mut width = None;
    let mut height = None;
    let mut dynamic_range = None;
    let mut audio_codec = None;
    let mut audio_channels = None;
    let mut audio_tracks = Vec::new();
    let mut subtitle_tracks = Vec::new();

    for stream in source.media_streams {
        match stream.kind.as_deref() {
            Some("Video") => {
                if video_codec.is_none() {
                    video_codec = stream.codec.map(|c| return c.to_uppercase());
                    width = stream.width;
                    height = stream.height;
                    dynamic_range = stream
                        .video_range_type
                        .filter(|r| return !r.trim().is_empty() && r != "SDR");
                }
            }
            Some("Audio") => {
                if audio_codec.is_none() {
                    audio_codec = stream.codec.clone().map(|c| return c.to_uppercase());
                    audio_channels = stream.channels;
                }
                let index = stream.index.unwrap_or(0);
                let label = stream
                    .display_title
                    .or(stream.title)
                    .or_else(|| return stream.language.clone())
                    .unwrap_or_else(|| return format!("Track {}", index + 1));
                audio_tracks.push(MediaTrack {
                    index,
                    label,
                    is_default: stream.is_default.unwrap_or(false),
                });
            }
            Some("Subtitle") => {
                let index = stream.index.unwrap_or(0);
                let label = stream
                    .display_title
                    .or(stream.title)
                    .or_else(|| return stream.language.clone())
                    .unwrap_or_else(|| return format!("Subtitle {}", index + 1));
                subtitle_tracks.push(MediaTrack {
                    index,
                    label,
                    is_default: stream.is_default.unwrap_or(false),
                });
                let _ = stream.is_forced;
                let _ = stream.is_hearing_impaired;
                let _ = stream.is_external;
            }
            _ => {}
        }
    }

    // Read chapters, overview, resume position, and trickplay metadata from the item endpoint.
    let meta = fetch_item_meta(&client, session, item_id, &auth_header);
    let (overview, chapters, position, meta_runtime, trickplay) = match meta {
        Some(meta) => {
            let chapters = meta
                .chapters
                .into_iter()
                .filter_map(|c| {
                    let name = match c.name {
                        Some(name) => name.trim().to_owned(),
                        None => return None,
                    };
                    let start = ticks_to_duration(c.start_position_ticks.unwrap_or(0));
                    return Some(Chapter { name, start });
                })
                .collect();
            let pos = meta
                .user_data
                .and_then(|u| return u.playback_position_ticks)
                .filter(|t| return *t > 0)
                .map(ticks_to_duration);
            let rt = meta.run_time_ticks.filter(|t| return *t > 0).map(ticks_to_duration);
            let tp = extract_trickplay(&media_source_id, meta.trickplay);
            (meta.overview.filter(|s| return !s.trim().is_empty()), chapters, pos, rt, tp)
        }
        None => (None, Vec::new(), None, None, None),
    };

    let run_time = source
        .run_time_ticks
        .filter(|t| return *t > 0)
        .map(ticks_to_duration)
        .or(meta_runtime);

    return Ok(PlaybackInfo {
        media_source_id,
        play_session_id,
        stream_url,
        is_direct_play,
        auth_header,
        overview,
        container: source.container,
        video_codec,
        audio_codec,
        audio_channels,
        width,
        height,
        bitrate: source.bitrate,
        dynamic_range,
        run_time,
        position,
        chapters,
        trickplay,
        audio_tracks,
        subtitle_tracks,
    });
}

fn select_stream_url(
    session: &Session,
    item_id: &str,
    media_source_id: &str,
    source: &WireMediaSource,
    max_bitrate: Option<u64>,
    prefer_direct_play: bool,
) -> (String, bool) {
    let want_direct = prefer_direct_play
        && max_bitrate.is_none()
        && source.supports_direct_play.unwrap_or(true);
    if !want_direct
        && let Some(transcode) = &source.transcoding_url
        && !transcode.trim().is_empty()
    {
        let full = match transcode.starts_with("http://") || transcode.starts_with("https://") {
            true => transcode.clone(),
            false => format!("{}{}", session.server, transcode),
        };
        return (full, false);
    }
    let direct = format!(
        "{}/Videos/{}/stream?static=true&MediaSourceId={}",
        session.server,
        auth::escape(item_id),
        auth::escape(media_source_id),
    );
    return (direct, true);
}

fn fetch_item_meta(
    client: &reqwest::blocking::Client,
    session: &Session,
    item_id: &str,
    auth_header: &str,
) -> Option<WireItemMeta> {
    let response = match client
        .get(format!(
            "{}/Users/{}/Items/{}",
            session.server,
            auth::escape(&session.user_id),
            auth::escape(item_id)
        ))
        .header(AUTHORIZATION, auth_header)
        .send()
    {
        Ok(resp) => resp,
        Err(_) => return None,
    };
    if !response.status().is_success() {
        return None;
    }
    return response.json::<WireItemMeta>().ok();
}

fn extract_trickplay(
    media_source_id: &str,
    trickplay: Option<std::collections::HashMap<String, std::collections::HashMap<String, WireTrickplay>>>,
) -> Option<TrickplayInfo> {
    let map = match trickplay {
        Some(map) => map,
        None => return None,
    };
    let by_width = match map.get(media_source_id).or_else(|| return map.values().next()) {
        Some(by_width) => by_width,
        None => return None,
    };
    let best = match by_width.values().max_by_key(|t| return t.width.unwrap_or(0)) {
        Some(best) => best,
        None => return None,
    };
    let (Some(width), Some(height)) = (best.width, best.height) else {
        return None;
    };
    return Some(TrickplayInfo {
        width,
        height,
        tile_width: best.tile_width.unwrap_or(10),
        tile_height: best.tile_height.unwrap_or(10),
        interval_ms: best.interval.unwrap_or(10_000),
        thumbnail_count: best.thumbnail_count.unwrap_or(0),
    });
}

/// Fetches timed segments from Jellyfin's native `/MediaSegments/{itemId}` endpoint,
/// falling back to chapter-name keyword matching when the server returns no segments.
pub fn media_segments(
    session: &Session,
    item_id: &str,
    chapters: &[Chapter],
    run_time: Option<Duration>,
) -> Vec<MediaSegment> {
    if let Some(segments) = fetch_native_segments(session, item_id)
        && !segments.is_empty()
    {
        return segments;
    }
    return segments_from_chapters(chapters, run_time);
}

fn fetch_native_segments(session: &Session, item_id: &str) -> Option<Vec<MediaSegment>> {
    let client = match client::http_client(PLAYBACK_TIMEOUT) {
        Ok(client) => client,
        Err(_) => return None,
    };
    let response = match client
        .get(format!(
            "{}/MediaSegments/{}",
            session.server,
            auth::escape(item_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .send()
    {
        Ok(resp) => resp,
        Err(_) => return None,
    };
    if !response.status().is_success() {
        return None;
    }
    let page = match response.json::<WireSegmentPage>() {
        Ok(page) => page,
        Err(_) => return None,
    };
    return Some(parse_segments(page));
}

fn parse_segments(page: WireSegmentPage) -> Vec<MediaSegment> {
    let mut out = Vec::new();
    for item in page.items {
        let Some(kind) = item.kind.as_deref().and_then(SegmentKind::from_wire) else {
            continue;
        };
        let start = ticks_to_duration(item.start_ticks.unwrap_or(0));
        let end = ticks_to_duration(item.end_ticks.unwrap_or(0));
        if end <= start {
            continue;
        }
        out.push(MediaSegment {
            id: item.id.unwrap_or_default(),
            kind,
            start,
            end,
        });
    }
    out.sort_by_key(|seg| return seg.start);
    return out;
}

/// Keyword-based fallback matching chapter titles for intro/outro/recap/preview segments.
pub fn segments_from_chapters(chapters: &[Chapter], run_time: Option<Duration>) -> Vec<MediaSegment> {
    let mut out = Vec::new();
    for (idx, chapter) in chapters.iter().enumerate() {
        let lower = chapter.name.trim().to_ascii_lowercase();
        let kind = classify_chapter_name(&lower);
        let Some(kind) = kind else {
            continue;
        };
        let end = match chapters.get(idx + 1) {
            Some(next) => next.start,
            None => match run_time {
                Some(total) => total,
                None => continue,
            },
        };
        if end <= chapter.start {
            continue;
        }
        out.push(MediaSegment {
            id: format!("chapter-{idx}"),
            kind,
            start: chapter.start,
            end,
        });
    }
    return out;
}

fn classify_chapter_name(lower: &str) -> Option<SegmentKind> {
    if lower == "op"
        || lower.starts_with("op ")
        || lower.ends_with(" op")
        || lower.contains("opening")
        || lower.contains("intro")
    {
        return Some(SegmentKind::Intro);
    }
    if lower == "ed"
        || lower.starts_with("ed ")
        || lower.ends_with(" ed")
        || lower.contains("ending")
        || lower.contains("outro")
        || lower.contains("credits")
    {
        return Some(SegmentKind::Outro);
    }
    if lower.contains("recap") || lower.contains("previously") {
        return Some(SegmentKind::Recap);
    }
    if lower.contains("preview") {
        return Some(SegmentKind::Preview);
    }
    return None;
}

/// Downloads a single Jellyfin trickplay sprite sheet JPEG tile.
pub fn trickplay_tile(
    session: &Session,
    item_id: &str,
    width: u32,
    tile_index: u32,
) -> Result<Vec<u8>, JellyfinError> {
    let client = match client::http_client(PLAYBACK_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!(
            "{}/Videos/{}/Trickplay/{}/{}.jpg",
            session.server,
            auth::escape(item_id),
            width,
            tile_index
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
    return match response.bytes() {
        Ok(bytes) => Ok(bytes.to_vec()),
        Err(err) => Err(JellyfinError::Unreachable(err)),
    };
}

/// Reports playback start (`POST /Sessions/Playing`).
#[allow(clippy::too_many_arguments)]
pub fn report_playing(
    session: &Session,
    item_id: &str,
    media_source_id: &str,
    play_session_id: &str,
    position: Duration,
    paused: bool,
    muted: bool,
    volume: u32,
) {
    let body = serde_json::json!({
        "ItemId": item_id,
        "MediaSourceId": media_source_id,
        "PlaySessionId": play_session_id,
        "PositionTicks": duration_to_ticks(position),
        "IsPaused": paused,
        "IsMuted": muted,
        "VolumeLevel": volume.min(100),
        "CanSeek": true,
    });
    post_report(session, "/Sessions/Playing", &body);
}

/// Reports periodic playback progress (`POST /Sessions/Playing/Progress`).
#[allow(clippy::too_many_arguments)]
pub fn report_progress(
    session: &Session,
    item_id: &str,
    media_source_id: &str,
    play_session_id: &str,
    position: Duration,
    paused: bool,
    muted: bool,
    volume: u32,
) {
    let body = serde_json::json!({
        "ItemId": item_id,
        "MediaSourceId": media_source_id,
        "PlaySessionId": play_session_id,
        "PositionTicks": duration_to_ticks(position),
        "IsPaused": paused,
        "IsMuted": muted,
        "VolumeLevel": volume.min(100),
        "CanSeek": true,
        "EventName": "TimeUpdate",
    });
    post_report(session, "/Sessions/Playing/Progress", &body);
}

/// Reports playback stopped (`POST /Sessions/Playing/Stopped`).
pub fn report_stopped(
    session: &Session,
    item_id: &str,
    media_source_id: &str,
    play_session_id: &str,
    position: Duration,
) {
    let body = serde_json::json!({
        "ItemId": item_id,
        "MediaSourceId": media_source_id,
        "PlaySessionId": play_session_id,
        "PositionTicks": duration_to_ticks(position),
    });
    post_report(session, "/Sessions/Playing/Stopped", &body);
}

fn post_report(session: &Session, path: &str, body: &serde_json::Value) {
    let Ok(client) = client::http_client(REPORT_TIMEOUT) else {
        return;
    };
    let _ = client
        .post(format!("{}{path}", session.server))
        .header(AUTHORIZATION, client::authorization(session))
        .json(body)
        .send();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_round_trip() {
        let d = Duration::new(125, 500_000_000);
        let ticks = duration_to_ticks(d);
        assert_eq!(ticks, 1_255_000_000);
        assert_eq!(ticks_to_duration(ticks), d);
    }

    #[test]
    fn parses_native_segments_sorted() {
        let raw = r#"{
            "Items": [
                { "Id": "2", "Type": "Outro", "StartTicks": 12000000000, "EndTicks": 12900000000 },
                { "Id": "1", "Type": "Intro", "StartTicks": 900000000, "EndTicks": 1800000000 }
            ]
        }"#;
        let page: WireSegmentPage = serde_json::from_str(raw).expect("valid segments");
        let parsed = parse_segments(page);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].kind, SegmentKind::Intro);
        assert_eq!(parsed[0].start, Duration::from_secs(90));
        assert_eq!(parsed[1].kind, SegmentKind::Outro);
        assert_eq!(parsed[1].start, Duration::from_secs(1200));
    }

    #[test]
    fn chapter_fallback_detects_intro_and_credits() {
        let chapters = vec![
            Chapter {
                name: "Part A".to_owned(),
                start: Duration::from_secs(0),
            },
            Chapter {
                name: "OP".to_owned(),
                start: Duration::from_secs(60),
            },
            Chapter {
                name: "Main Story".to_owned(),
                start: Duration::from_secs(150),
            },
            Chapter {
                name: "Ending Credits".to_owned(),
                start: Duration::from_secs(1320),
            },
        ];
        let segs = segments_from_chapters(&chapters, Some(Duration::from_secs(1410)));
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].kind, SegmentKind::Intro);
        assert_eq!(segs[0].start, Duration::from_secs(60));
        assert_eq!(segs[0].end, Duration::from_secs(150));
        assert_eq!(segs[1].kind, SegmentKind::Outro);
        assert_eq!(segs[1].start, Duration::from_secs(1320));
        assert_eq!(segs[1].end, Duration::from_secs(1410));
    }

    #[test]
    fn trickplay_coords_compute_tile_and_cell() {
        let info = TrickplayInfo {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            interval_ms: 10_000,
            thumbnail_count: 250,
        };
        assert_eq!(info.tile_coords(Duration::from_secs(0)), Some((0, 0, 0)));
        assert_eq!(info.tile_coords(Duration::from_secs(1050)), Some((1, 5, 0)));
        assert_eq!(info.tile_coords(Duration::from_secs(3000)), None);
    }
}
