/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Sender},
};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{self as async_mpsc, UnboundedReceiver, UnboundedSender};
use jellyfin::{AddedItem, AddedKind, EpisodeNotice, EventSocket, PollEvent, ServerEvent, Session};
use zbus::zvariant::Value;

/// Fallback polling interval used only when Jellyfin's WebSocket cannot be established.
const POLL_INTERVAL: Duration = Duration::from_secs(300);
/// Default WebSocket keep-alive interval before `ForceKeepAlive` adjusts it.
const DEFAULT_KEEP_ALIVE: Duration = Duration::from_secs(30);
/// Backoff bounds for reconnecting a dropped WebSocket.
const RECONNECT_MIN: Duration = Duration::from_secs(2);
const RECONNECT_MAX: Duration = Duration::from_secs(30);
/// Maximum number of latest episodes fetched on reconcile and retained in the seen-ID set.
const LATEST_LIMIT: usize = 20;
const MAX_SEEN_IDS: usize = 100;
const META_BASELINE_KEY: &str = "notif_episode_baseline_key";
const META_SEEN_IDS: &str = "notif_seen_episode_ids";
const DEFAULT_ACTION_KEY: &str = "default";

/// Action performed in the app when the user clicks a desktop notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationTarget {
    /// Open the show detail page, select the matching season, highlight and scroll to the episode.
    Episode {
        series_id: String,
        episode_id: String,
        season_id: Option<String>,
        season_number: Option<u32>,
    },
    /// Open the movie detail page.
    Movie { movie_id: String },
    /// Open the show detail page.
    Series { series_id: String },
    /// Bring the Jellium window to the front.
    RaiseWindow,
}

enum WorkerMsg {
    Session(Option<Session>),
    Enabled(bool),
}

type PendingMap = Arc<Mutex<HashMap<u32, NotificationTarget>>>;

/// Connects to Jellyfin's `/socket` WebSocket for real-time server events (with startup/reconnect
/// reconciliation and polling fallback), dispatches desktop notifications over D-Bus, and
/// forwards notification clicks back to the UI shell.
pub struct NotificationWatcher {
    tx: Sender<WorkerMsg>,
}

impl NotificationWatcher {
    pub fn spawn(enabled: bool) -> (Self, UnboundedReceiver<NotificationTarget>) {
        let (tx, rx) = mpsc::channel();
        let (click_tx, click_rx) = async_mpsc::unbounded();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let listener_pending = pending.clone();
        let _ = std::thread::Builder::new()
            .name("episode-notif-actions".to_owned())
            .spawn(move || {
                action_listener_loop(listener_pending, click_tx);
            });
        let _ = std::thread::Builder::new()
            .name("episode-notifier".to_owned())
            .spawn(move || {
                worker_loop(rx, enabled, pending);
            });
        return (Self { tx }, click_rx);
    }

    pub fn set_session(&self, session: Option<Session>) {
        let _ = self.tx.send(WorkerMsg::Session(session));
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(WorkerMsg::Enabled(enabled));
    }
}

fn action_listener_loop(pending: PendingMap, click_tx: UnboundedSender<NotificationTarget>) {
    let result: zbus::Result<()> = zbus::block_on(async move {
        let conn = match zbus::Connection::session().await {
            Ok(conn) => conn,
            Err(err) => return Err(err),
        };
        let rule = match zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.Notifications")
            .and_then(|b| return b.path("/org/freedesktop/Notifications"))
            .map(|b| return b.build())
        {
            Ok(rule) => rule,
            Err(err) => return Err(err),
        };
        let mut stream = match zbus::MessageStream::for_match_rule(rule, &conn, None).await {
            Ok(stream) => stream,
            Err(err) => return Err(err),
        };
        while let Some(item) = stream.next().await {
            let msg = match item {
                Ok(msg) => msg,
                Err(_) => continue,
            };
            let header = msg.header();
            let member = match header.member() {
                Some(name) => name.as_str(),
                None => continue,
            };
            match member {
                "ActionInvoked" => {
                    if let Ok((id, action_key)) = msg.body().deserialize::<(u32, String)>()
                        && action_key == DEFAULT_ACTION_KEY
                        && let Some(target) = pending
                            .lock()
                            .ok()
                            .and_then(|mut map| return map.remove(&id))
                        && click_tx.unbounded_send(target).is_err()
                    {
                        return Ok(());
                    }
                }
                "NotificationClosed" => {
                    if let Ok((id, _reason)) = msg.body().deserialize::<(u32, u32)>()
                        && let Ok(mut map) = pending.lock()
                    {
                        map.remove(&id);
                    }
                }
                _ => {}
            }
        }
        return Ok(());
    });
    if let Err(err) = result {
        log::debug!("notifications: action listener stopped: {err}");
    }
}

fn worker_loop(rx: mpsc::Receiver<WorkerMsg>, mut enabled: bool, pending: PendingMap) {
    let mut session: Option<Session> = None;
    let mut socket: Option<EventSocket> = None;
    let mut keep_alive_every = DEFAULT_KEEP_ALIVE;
    let mut last_keep_alive = Instant::now();
    let mut backoff = RECONNECT_MIN;
    let mut next_connect_at = Instant::now();
    let mut last_poll_at = Instant::now() - POLL_INTERVAL;

    loop {
        // Drain control messages first so sign-out/switch-account or toggle takes effect right away.
        let mut session_changed = false;
        let disconnected = loop {
            match rx.try_recv() {
                Ok(WorkerMsg::Session(next)) => {
                    if next != session {
                        session = next;
                        session_changed = true;
                    }
                }
                Ok(WorkerMsg::Enabled(next)) => {
                    enabled = next;
                }
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        if disconnected {
            if let Some(mut ws) = socket.take() {
                ws.close();
            }
            return;
        }
        if session_changed {
            if let Some(mut ws) = socket.take() {
                ws.close();
            }
            backoff = RECONNECT_MIN;
            next_connect_at = Instant::now();
            last_poll_at = Instant::now() - POLL_INTERVAL;
            keep_alive_every = DEFAULT_KEEP_ALIVE;
        }

        let Some(ref active) = session else {
            // Sleep until a session arrives instead of spinning.
            match rx.recv() {
                Ok(WorkerMsg::Session(next)) => {
                    session = next;
                    backoff = RECONNECT_MIN;
                    next_connect_at = Instant::now();
                    last_poll_at = Instant::now() - POLL_INTERVAL;
                }
                Ok(WorkerMsg::Enabled(next)) => {
                    enabled = next;
                }
                Err(_) => return,
            }
            continue;
        };

        // Try to establish the real-time Jellyfin WebSocket when disconnected and due.
        if socket.is_none() && Instant::now() >= next_connect_at {
            // Always reconcile latest episodes once on startup/reconnect so items added while
            // closed or offline are caught (and first-run baseline is recorded cleanly).
            check_latest_episodes(active, enabled, &pending);
            last_poll_at = Instant::now();

            match EventSocket::connect(active) {
                Ok(ws) => {
                    log::info!("notifications: connected to Jellyfin WebSocket");
                    socket = Some(ws);
                    backoff = RECONNECT_MIN;
                    last_keep_alive = Instant::now();
                    keep_alive_every = DEFAULT_KEEP_ALIVE;
                }
                Err(err) => {
                    log::debug!("notifications: WebSocket unavailable ({err}), retrying in {backoff:?}");
                    next_connect_at = Instant::now() + backoff;
                    backoff = (backoff * 2).min(RECONNECT_MAX);
                }
            }
        }

        if let Some(ref mut ws) = socket {
            if last_keep_alive.elapsed() >= keep_alive_every {
                if let Err(err) = ws.send_keep_alive() {
                    log::debug!("notifications: WebSocket keep-alive failed: {err}");
                    socket = None;
                    next_connect_at = Instant::now() + backoff;
                    backoff = (backoff * 2).min(RECONNECT_MAX);
                    continue;
                }
                last_keep_alive = Instant::now();
            }

            match ws.read_event() {
                Ok(PollEvent::Event(event)) => {
                    handle_server_event(
                        active,
                        event,
                        enabled,
                        &pending,
                        &mut keep_alive_every,
                        &mut last_keep_alive,
                    );
                }
                Ok(PollEvent::Idle) => {}
                Err(err) => {
                    log::debug!("notifications: WebSocket closed ({err}), reconnecting in {backoff:?}");
                    socket = None;
                    next_connect_at = Instant::now() + backoff;
                    backoff = (backoff * 2).min(RECONNECT_MAX);
                }
            }
        } else {
            // Fallback polling if the WebSocket endpoint is unavailable (e.g. proxy blocks Upgrade).
            if last_poll_at.elapsed() >= POLL_INTERVAL {
                check_latest_episodes(active, enabled, &pending);
                last_poll_at = Instant::now();
            }
            let wait_connect = next_connect_at.saturating_duration_since(Instant::now());
            let wait_poll = POLL_INTERVAL.saturating_sub(last_poll_at.elapsed());
            let wait = wait_connect.min(wait_poll).min(Duration::from_secs(5));
            match rx.recv_timeout(wait) {
                Ok(WorkerMsg::Session(next)) => {
                    if next != session {
                        session = next;
                        backoff = RECONNECT_MIN;
                        next_connect_at = Instant::now();
                        last_poll_at = Instant::now() - POLL_INTERVAL;
                    }
                }
                Ok(WorkerMsg::Enabled(next)) => {
                    enabled = next;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn handle_server_event(
    session: &Session,
    event: ServerEvent,
    enabled: bool,
    pending: &PendingMap,
    keep_alive_every: &mut Duration,
    last_keep_alive: &mut Instant,
) {
    match event {
        ServerEvent::ForceKeepAlive { timeout_secs } => {
            let half = (timeout_secs / 2).clamp(15, 60);
            *keep_alive_every = Duration::from_secs(half);
            *last_keep_alive = Instant::now() - *keep_alive_every;
        }
        ServerEvent::LibraryChanged { items_added, .. } => {
            if !enabled || items_added.is_empty() {
                return;
            }
            handle_library_added(session, &items_added, pending);
        }
        ServerEvent::ServerRestarting => {
            if enabled {
                notify_and_track(
                    "Jellyfin server restarting",
                    "The server is restarting and may be unavailable briefly.",
                    Some(NotificationTarget::RaiseWindow),
                    pending,
                );
            }
        }
        ServerEvent::ServerShuttingDown => {
            if enabled {
                notify_and_track(
                    "Jellyfin server shutting down",
                    "The server is shutting down.",
                    Some(NotificationTarget::RaiseWindow),
                    pending,
                );
            }
        }
        ServerEvent::PluginUninstalled { name } => {
            if enabled {
                notify_and_track(
                    "Plugin uninstalled",
                    &name,
                    Some(NotificationTarget::RaiseWindow),
                    pending,
                );
            }
        }
        // Recognized events that intentionally do not emit desktop notifications.
        ServerEvent::KeepAlive
        | ServerEvent::UserDataChanged { .. }
        | ServerEvent::UserUpdated { .. }
        | ServerEvent::ActivityLogEntry
        | ServerEvent::ScheduledTasksInfo
        | ServerEvent::Sessions
        | ServerEvent::Play
        | ServerEvent::Playstate
        | ServerEvent::GeneralCommand
        | ServerEvent::TimerCreated
        | ServerEvent::TimerCancelled
        | ServerEvent::SyncPlayCommand
        | ServerEvent::SyncPlayGroupUpdate
        | ServerEvent::Other { .. } => {}
    }
}

fn handle_library_added(session: &Session, added_ids: &[String], pending: &PendingMap) {
    let items = match jellyfin::items_by_ids(session, added_ids) {
        Ok(list) => list,
        Err(err) => {
            log::debug!("notifications: failed to fetch LibraryChanged items: {err}");
            return;
        }
    };
    if items.is_empty() {
        return;
    }

    let account_key = format!("{}|{}", session.server, session.user_id);
    let stored_key = storage::load_meta(META_BASELINE_KEY);
    let is_first_run = stored_key.as_deref() != Some(account_key.as_str());
    let mut seen: Vec<String> = if is_first_run {
        Vec::new()
    } else {
        storage::load_meta(META_SEEN_IDS)
            .and_then(|raw| return serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default()
    };

    for item in items {
        if seen.iter().any(|id| return id == &item.id) {
            continue;
        }
        seen.push(item.id.clone());
        if !is_first_run {
            let (summary, body, target) = format_added_notification(item);
            notify_and_track(&summary, &body, target, pending);
        }
    }

    if seen.len() > MAX_SEEN_IDS {
        let drop_count = seen.len() - MAX_SEEN_IDS;
        seen.drain(0..drop_count);
    }
    let _ = storage::set_meta(META_BASELINE_KEY, &account_key);
    if let Ok(json) = serde_json::to_string(&seen) {
        let _ = storage::set_meta(META_SEEN_IDS, &json);
    }
}

fn format_added_notification(item: AddedItem) -> (String, String, Option<NotificationTarget>) {
    return match item.kind {
        AddedKind::Episode => {
            let series_label = item
                .series_name
                .clone()
                .unwrap_or_else(|| return "Show".to_owned());
            let summary = format!("New episode · {series_label}");
            let body = match (item.season, item.episode) {
                (Some(s), Some(e)) => format!("S{s} · E{e} · {}", item.name),
                (None, Some(e)) => format!("E{e} · {}", item.name),
                _ => item.name.clone(),
            };
            let target = item.series_id.map(|series_id| {
                return NotificationTarget::Episode {
                    series_id,
                    episode_id: item.id,
                    season_id: item.season_id,
                    season_number: item.season,
                };
            });
            (summary, body, target)
        }
        AddedKind::Movie => {
            let summary = "New movie".to_owned();
            let body = match item.year {
                Some(year) => format!("{} ({year})", item.name),
                None => item.name.clone(),
            };
            (summary, body, Some(NotificationTarget::Movie { movie_id: item.id }))
        }
        AddedKind::Series => {
            let summary = "New show".to_owned();
            let body = match item.year {
                Some(year) => format!("{} ({year})", item.name),
                None => item.name.clone(),
            };
            (
                summary,
                body,
                Some(NotificationTarget::Series { series_id: item.id }),
            )
        }
    };
}

fn check_latest_episodes(session: &Session, enabled: bool, pending: &PendingMap) {
    let notices = match jellyfin::latest_episodes(session, LATEST_LIMIT) {
        Ok(list) => list,
        Err(err) => {
            log::debug!("notifications: failed to fetch latest episodes: {err}");
            return;
        }
    };
    let account_key = format!("{}|{}", session.server, session.user_id);
    let stored_key = storage::load_meta(META_BASELINE_KEY);
    let is_first_run = stored_key.as_deref() != Some(account_key.as_str());

    let mut seen: Vec<String> = if is_first_run {
        Vec::new()
    } else {
        storage::load_meta(META_SEEN_IDS)
            .and_then(|raw| return serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default()
    };

    let (fresh, next_seen) = diff_new_episodes(&notices, &seen, is_first_run);
    seen = next_seen;
    let _ = storage::set_meta(META_BASELINE_KEY, &account_key);
    if let Ok(json) = serde_json::to_string(&seen) {
        let _ = storage::set_meta(META_SEEN_IDS, &json);
    }

    if !enabled || fresh.is_empty() {
        return;
    }

    for ep in fresh {
        let summary = format!("New episode · {}", ep.series_name);
        let body = format_episode_body(&ep);
        let target = ep.series_id.map(|series_id| {
            return NotificationTarget::Episode {
                series_id,
                episode_id: ep.id,
                season_id: ep.season_id,
                season_number: ep.season,
            };
        });
        notify_and_track(&summary, &body, target, pending);
    }
}

fn notify_and_track(
    summary: &str,
    body: &str,
    target: Option<NotificationTarget>,
    pending: &PendingMap,
) {
    match send_desktop_notification(summary, body) {
        Ok(notif_id) => {
            if let Some(target) = target
                && let Ok(mut map) = pending.lock()
            {
                map.insert(notif_id, target);
            }
        }
        Err(err) => {
            log::debug!("notifications: failed to send desktop notification: {err}");
        }
    }
}

/// Computes newly available episodes since the last poll. On the first run for a given
/// `(server, user_id)`, all returned episode IDs are recorded as the baseline without
/// emitting notifications so existing library items do not spam the user.
pub fn diff_new_episodes(
    latest: &[EpisodeNotice],
    seen: &[String],
    first_run: bool,
) -> (Vec<EpisodeNotice>, Vec<String>) {
    let mut updated: Vec<String> = seen.to_vec();
    let mut fresh: Vec<EpisodeNotice> = Vec::new();
    for ep in latest {
        if !updated.iter().any(|id| return id == &ep.id) {
            if !first_run {
                fresh.push(ep.clone());
            }
            updated.push(ep.id.clone());
        }
    }
    if updated.len() > MAX_SEEN_IDS {
        let drop_count = updated.len() - MAX_SEEN_IDS;
        updated.drain(0..drop_count);
    }
    return (fresh, updated);
}

fn format_episode_body(ep: &EpisodeNotice) -> String {
    return match (ep.season, ep.episode) {
        (Some(s), Some(e)) => format!("S{s} · E{e} · {}", ep.name),
        (None, Some(e)) => format!("E{e} · {}", ep.name),
        _ => ep.name.clone(),
    };
}

fn send_desktop_notification(summary: &str, body: &str) -> zbus::Result<u32> {
    let summary = summary.to_owned();
    let body = body.to_owned();
    return zbus::block_on(async move {
        let conn = match zbus::Connection::session().await {
            Ok(conn) => conn,
            Err(err) => return Err(err),
        };
        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("desktop-entry", Value::from("jellium"));
        let actions: Vec<&str> = vec![DEFAULT_ACTION_KEY, "Open"];
        let reply = match conn
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    "Jellium",
                    0u32,
                    "jellium",
                    summary.as_str(),
                    body.as_str(),
                    actions,
                    hints,
                    8_000i32,
                ),
            )
            .await
        {
            Ok(reply) => reply,
            Err(err) => return Err(err),
        };
        return match reply.body().deserialize::<u32>() {
            Ok(id) => Ok(id),
            Err(err) => Err(err),
        };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(id: &str, name: &str) -> EpisodeNotice {
        return EpisodeNotice {
            id: id.to_owned(),
            name: name.to_owned(),
            series_id: Some("series-1".to_owned()),
            season_id: Some("season-1".to_owned()),
            series_name: "Harbor Lights".to_owned(),
            season: Some(1),
            episode: Some(3),
            date_created: None,
        };
    }

    #[test]
    fn first_run_records_baseline_without_notifying() {
        let latest = vec![notice("e1", "Pilot"), notice("e2", "Tides")];
        let (fresh, seen) = diff_new_episodes(&latest, &[], true);
        assert!(fresh.is_empty());
        assert_eq!(seen, vec!["e1".to_owned(), "e2".to_owned()]);
    }

    #[test]
    fn subsequent_poll_emits_only_unseen_episodes() {
        let baseline = vec!["e1".to_owned(), "e2".to_owned()];
        let latest = vec![notice("e3", "Storm"), notice("e2", "Tides")];
        let (fresh, seen) = diff_new_episodes(&latest, &baseline, false);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].id, "e3");
        assert_eq!(seen, vec!["e1".to_owned(), "e2".to_owned(), "e3".to_owned()]);
    }

    #[test]
    fn format_added_notification_maps_targets() {
        let (s, b, t) = format_added_notification(AddedItem {
            id: "ep1".to_owned(),
            kind: AddedKind::Episode,
            name: "Storm".to_owned(),
            year: None,
            series_id: Some("sr1".to_owned()),
            season_id: Some("sn2".to_owned()),
            series_name: Some("Harbor".to_owned()),
            season: Some(2),
            episode: Some(4),
        });
        assert_eq!(s, "New episode · Harbor");
        assert_eq!(b, "S2 · E4 · Storm");
        assert_eq!(
            t,
            Some(NotificationTarget::Episode {
                series_id: "sr1".to_owned(),
                episode_id: "ep1".to_owned(),
                season_id: Some("sn2".to_owned()),
                season_number: Some(2),
            })
        );

        let (ms, mb, mt) = format_added_notification(AddedItem {
            id: "m1".to_owned(),
            kind: AddedKind::Movie,
            name: "Arrival".to_owned(),
            year: Some(2016),
            series_id: None,
            season_id: None,
            series_name: None,
            season: None,
            episode: None,
        });
        assert_eq!(ms, "New movie");
        assert_eq!(mb, "Arrival (2016)");
        assert_eq!(
            mt,
            Some(NotificationTarget::Movie {
                movie_id: "m1".to_owned()
            })
        );

        let (srs, srb, srt) = format_added_notification(AddedItem {
            id: "sr9".to_owned(),
            kind: AddedKind::Series,
            name: "Andor".to_owned(),
            year: Some(2022),
            series_id: None,
            season_id: None,
            series_name: None,
            season: None,
            episode: None,
        });
        assert_eq!(srs, "New show");
        assert_eq!(srb, "Andor (2022)");
        assert_eq!(
            srt,
            Some(NotificationTarget::Series {
                series_id: "sr9".to_owned()
            })
        );
    }
}
