/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

use state::NowPlaying;

/// Environment variables Discord reads, in order, to locate its IPC socket directory.
const ROOT_VARIABLES: [&str; 4] = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];
const FALLBACK_ROOT: &str = "/tmp";
/// Native, Flatpak, Vesktop, and Snap subdirectories where Discord creates `discord-ipc-<n>`.
const SOCKET_DIRS: [&str; 9] = [
    "",
    "app/com.discordapp.Discord",
    "app/com.discordapp.DiscordCanary",
    "app/dev.vencord.Vesktop",
    ".flatpak/com.discordapp.Discord/xdg-run",
    ".flatpak/com.discordapp.DiscordCanary/xdg-run",
    ".flatpak/dev.vencord.Vesktop/xdg-run",
    "snap.discord",
    "snap.discord-canary",
];
const SOCKET_SLOTS: u8 = 10;
const MAX_FRAME_BYTES: u32 = 1 << 20;
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(3);
/// Maximum lengths accepted by Discord's Rich Presence `assets` payload.
const MAX_LARGE_IMAGE_BYTES: usize = 256;
const MAX_LARGE_TEXT_CHARS: usize = 128;
/// Default Discord application ID used when `JELLIUM_DISCORD_CLIENT_ID` is unset.
const DEFAULT_CLIENT_ID: &str = "1585956317107851387";

enum WorkerMsg {
    Enabled(bool),
    Update(NowPlaying),
}

/// Handle to the background Discord Rich Presence worker talking directly over Unix sockets.
pub struct DiscordPresence {
    tx: Sender<WorkerMsg>,
}

impl DiscordPresence {
    pub fn spawn(enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let client_id = configured_client_id();
        let _ = std::thread::Builder::new()
            .name("discord-rpc".to_owned())
            .spawn(move || {
                worker_loop(rx, client_id, enabled);
            });
        return Self { tx };
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(WorkerMsg::Enabled(enabled));
    }

    pub fn update(&self, now_playing: NowPlaying) {
        let _ = self.tx.send(WorkerMsg::Update(now_playing));
    }
}

fn configured_client_id() -> String {
    if let Ok(id) = env::var("JELLIUM_DISCORD_CLIENT_ID")
        && !id.trim().is_empty()
    {
        return id.trim().to_owned();
    }
    return option_env!("JELLIUM_DISCORD_CLIENT_ID")
        .filter(|id| return !id.trim().is_empty())
        .map(|id| return id.trim().to_owned())
        .unwrap_or_else(|| return DEFAULT_CLIENT_ID.to_owned());
}

fn worker_loop(rx: mpsc::Receiver<WorkerMsg>, client_id: String, mut enabled: bool) {
    let mut socket: Option<IpcSocket> = None;
    let mut current = NowPlaying::default();
    let mut last_sent: Option<(String, bool, i64, Option<String>)> = None;
    let mut nonce: u64 = 1;

    while let Ok(msg) = rx.recv() {
        match msg {
            WorkerMsg::Enabled(next) => {
                enabled = next;
                if !enabled {
                    if let Some(ipc) = &mut socket {
                        let _ = ipc.clear_activity(nonce);
                        nonce += 1;
                    }
                    socket = None;
                    last_sent = None;
                    continue;
                }
            }
            WorkerMsg::Update(next) => {
                current = next;
            }
        }

        if !enabled {
            continue;
        }
        let id = client_id.as_str();

        if !current.active {
            if let Some(ipc) = &mut socket {
                if let Err(err) = ipc.clear_activity(nonce) {
                    log::debug!("discord: failed to clear activity: {err}");
                    socket = None;
                }
                nonce += 1;
            }
            last_sent = None;
            continue;
        }

        // Avoid hitting Discord's SET_ACTIVITY rate limit from 1-second position ticks:
        // only send when item, play/pause state, or inferred start timestamp changes by > 3s.
        let now_secs = current_epoch_secs();
        let inferred_start = now_secs.saturating_sub(current.position_secs.max(0.0) as i64);
        if should_skip_update(&last_sent, &current, inferred_start) {
            continue;
        }

        if socket.is_none() {
            match IpcSocket::connect(id) {
                Ok(ipc) => {
                    log::info!("discord: connected to IPC socket");
                    socket = Some(ipc);
                }
                Err(err) => {
                    log::debug!("discord: no IPC socket available: {err}");
                    continue;
                }
            }
        }

        if let Some(ipc) = &mut socket {
            if let Err(err) = ipc.set_activity(&current, nonce) {
                log::debug!("discord: failed to update activity: {err}");
                socket = None;
                last_sent = None;
            } else {
                last_sent = Some((
                    current.item_id.clone(),
                    current.playing,
                    inferred_start,
                    current.artwork_url.clone(),
                ));
            }
            nonce += 1;
        }
    }

    if let Some(ipc) = &mut socket {
        let _ = ipc.clear_activity(nonce);
    }
}

fn should_skip_update(
    last_sent: &Option<(String, bool, i64, Option<String>)>,
    current: &NowPlaying,
    inferred_start: i64,
) -> bool {
    let Some((prev_id, prev_playing, prev_start, prev_art)) = last_sent else {
        return false;
    };
    if prev_id != &current.item_id
        || *prev_playing != current.playing
        || prev_art != &current.artwork_url
    {
        return false;
    }
    if !current.playing {
        return true;
    }
    return (inferred_start - *prev_start).abs() <= 3;
}

struct IpcSocket {
    stream: UnixStream,
}

impl IpcSocket {
    fn connect(client_id: &str) -> io::Result<Self> {
        let my_uid = current_uid();
        let mut last_err = io::Error::new(io::ErrorKind::NotFound, "no Discord IPC socket found");
        for path in candidate_sockets() {
            if let Some(uid) = my_uid
                && let Ok(meta) = fs::metadata(&path)
                && meta.uid() != uid
            {
                continue;
            }
            match UnixStream::connect(&path) {
                Ok(stream) => {
                    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
                    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));
                    let mut ipc = Self { stream };
                    let handshake = json!({ "v": 1, "client_id": client_id });
                    if let Err(err) = ipc.send_frame(OP_HANDSHAKE, &handshake) {
                        last_err = err;
                        continue;
                    }
                    // Consume the READY response (ignoring ping frames if any).
                    if let Err(err) = ipc.read_reply() {
                        last_err = err;
                        continue;
                    }
                    return Ok(ipc);
                }
                Err(err) => last_err = err,
            }
        }
        return Err(last_err);
    }

    fn set_activity(&mut self, now_playing: &NowPlaying, nonce: u64) -> io::Result<()> {
        let activity = build_activity_json(now_playing, current_epoch_secs());
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": activity,
            },
            "nonce": nonce.to_string(),
        });
        if let Err(err) = self.send_frame(OP_FRAME, &payload) {
            return Err(err);
        }
        return match self.read_reply() {
            Ok(_) => Ok(()),
            Err(err) => Err(err),
        };
    }

    fn clear_activity(&mut self, nonce: u64) -> io::Result<()> {
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": null,
            },
            "nonce": nonce.to_string(),
        });
        if let Err(err) = self.send_frame(OP_FRAME, &payload) {
            return Err(err);
        }
        return match self.read_reply() {
            Ok(_) => Ok(()),
            Err(err) => Err(err),
        };
    }

    fn send_frame(&mut self, op: u32, payload: &serde_json::Value) -> io::Result<()> {
        let body = match serde_json::to_vec(payload) {
            Ok(bytes) => bytes,
            Err(err) => return Err(io::Error::new(io::ErrorKind::InvalidData, err)),
        };
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        return self.stream.write_all(&frame);
    }

    fn read_reply(&mut self) -> io::Result<serde_json::Value> {
        loop {
            let mut header = [0u8; 8];
            if let Err(err) = self.stream.read_exact(&mut header) {
                return Err(err);
            }
            let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
            if len > MAX_FRAME_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("discord IPC frame too large: {len} bytes"),
                ));
            }
            let mut body = vec![0u8; len as usize];
            if let Err(err) = self.stream.read_exact(&mut body) {
                return Err(err);
            }
            if op == OP_PING {
                let mut pong = Vec::with_capacity(8 + body.len());
                pong.extend_from_slice(&OP_PONG.to_le_bytes());
                pong.extend_from_slice(&len.to_le_bytes());
                pong.extend_from_slice(&body);
                if let Err(err) = self.stream.write_all(&pong) {
                    return Err(err);
                }
                continue;
            }
            return match serde_json::from_slice(&body) {
                Ok(val) => Ok(val),
                Err(err) => Err(io::Error::new(io::ErrorKind::InvalidData, err)),
            };
        }
    }
}

fn candidate_sockets() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = ROOT_VARIABLES
        .into_iter()
        .filter_map(env::var_os)
        .filter(|val| return !val.is_empty())
        .map(PathBuf::from)
        .collect();
    if roots.is_empty() {
        roots.push(PathBuf::from(FALLBACK_ROOT));
    }
    let mut out = Vec::new();
    for root in roots {
        for dir in SOCKET_DIRS {
            let base = if dir.is_empty() {
                root.clone()
            } else {
                root.join(dir)
            };
            for slot in 0..SOCKET_SLOTS {
                out.push(base.join(format!("discord-ipc-{slot}")));
            }
        }
    }
    return out;
}

fn current_uid() -> Option<u32> {
    let status = match fs::read_to_string("/proc/self/status") {
        Ok(text) => text,
        Err(_) => return None,
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            let first = match rest.split_whitespace().next() {
                Some(tok) => tok,
                None => return None,
            };
            return first.parse::<u32>().ok();
        }
    }
    return None;
}

fn current_epoch_secs() -> i64 {
    return match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs() as i64,
        Err(_) => 0,
    };
}

fn build_activity_json(now_playing: &NowPlaying, now_secs: i64) -> serde_json::Value {
    let details = match &now_playing.series_name {
        Some(series) if !series.is_empty() => series.clone(),
        _ => now_playing.title.clone(),
    };
    let state = match (&now_playing.series_name, &now_playing.subtitle) {
        (Some(series), Some(sub)) if !series.is_empty() => Some(sub.clone()),
        (Some(series), None) if !series.is_empty() => Some(now_playing.title.clone()),
        (None, Some(sub)) if !sub.is_empty() => Some(sub.clone()),
        _ if now_playing.playing => None,
        _ => Some("Paused".to_owned()),
    };

    let mut obj = serde_json::Map::new();
    obj.insert("type".to_owned(), json!(3)); // Watching
    obj.insert("details".to_owned(), json!(details));
    if let Some(state) = state {
        obj.insert("state".to_owned(), json!(state));
    }
    if let Some(url) = valid_discord_image_url(now_playing.artwork_url.as_deref()) {
        let large_text = truncate_chars(&details, MAX_LARGE_TEXT_CHARS);
        obj.insert(
            "assets".to_owned(),
            json!({
                "large_image": url,
                "large_text": large_text,
            }),
        );
    }
    if now_playing.playing && now_playing.duration_secs > 0.0 {
        let pos = now_playing.position_secs.max(0.0) as i64;
        let dur = now_playing.duration_secs.max(0.0) as i64;
        let start = now_secs.saturating_sub(pos);
        let end = start.saturating_add(dur);
        obj.insert("timestamps".to_owned(), json!({ "start": start, "end": end }));
    }
    return serde_json::Value::Object(obj);
}

fn valid_discord_image_url(raw: Option<&str>) -> Option<&str> {
    let trimmed = match raw {
        Some(url) => url.trim(),
        None => return None,
    };
    if trimmed.is_empty() || trimmed.len() > MAX_LARGE_IMAGE_BYTES {
        return None;
    }
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return None;
    }
    return Some(trimmed);
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    return text.chars().take(max_chars).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_json_formats_series_and_timestamps() {
        let np = NowPlaying {
            active: true,
            item_id: "ep1".to_owned(),
            title: "The Tide Table".to_owned(),
            subtitle: Some("S2 · E4 · The Tide Table".to_owned()),
            series_name: Some("Harbor Lights".to_owned()),
            playing: true,
            position_secs: 120.0,
            duration_secs: 2_400.0,
            volume: 0.8,
            artwork_url: Some(
                "https://tv.jelius.dev/Items/ep1/Images/Primary?tag=abc&maxWidth=512&maxHeight=512"
                    .to_owned(),
            ),
        };
        let val = build_activity_json(&np, 1_000);
        assert_eq!(val["type"], 3);
        assert_eq!(val["details"], "Harbor Lights");
        assert_eq!(val["state"], "S2 · E4 · The Tide Table");
        assert_eq!(val["timestamps"]["start"], 880);
        assert_eq!(val["timestamps"]["end"], 3_280);
        assert_eq!(
            val["assets"]["large_image"],
            "https://tv.jelius.dev/Items/ep1/Images/Primary?tag=abc&maxWidth=512&maxHeight=512"
        );
        assert_eq!(val["assets"]["large_text"], "Harbor Lights");
    }

    #[test]
    fn activity_json_omits_assets_when_artwork_is_missing_or_invalid() {
        let base = NowPlaying {
            active: true,
            item_id: "m1".to_owned(),
            title: "Movie".to_owned(),
            subtitle: None,
            series_name: None,
            playing: true,
            position_secs: 0.0,
            duration_secs: 600.0,
            volume: 1.0,
            artwork_url: None,
        };
        assert!(build_activity_json(&base, 1_000).get("assets").is_none());

        let non_http = NowPlaying {
            artwork_url: Some("file:///tmp/poster.jpg".to_owned()),
            ..base.clone()
        };
        assert!(build_activity_json(&non_http, 1_000).get("assets").is_none());

        let too_long = NowPlaying {
            artwork_url: Some(format!("https://example.com/{}", "a".repeat(260))),
            ..base
        };
        assert!(build_activity_json(&too_long, 1_000).get("assets").is_none());
    }
}
