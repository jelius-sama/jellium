/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Sender},
};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{self as async_mpsc, UnboundedReceiver, UnboundedSender};
use jellyfin::{EpisodeNotice, Session};
use zbus::zvariant::Value;

/// How often to check Jellyfin for newly added episodes while signed in.
const POLL_INTERVAL: Duration = Duration::from_secs(300);
/// Maximum number of latest episodes fetched per poll and retained in the seen-ID set.
const LATEST_LIMIT: usize = 20;
const MAX_SEEN_IDS: usize = 100;
const META_BASELINE_KEY: &str = "notif_episode_baseline_key";
const META_SEEN_IDS: &str = "notif_seen_episode_ids";
const DEFAULT_ACTION_KEY: &str = "default";

/// Target show and episode to open when the user clicks a new-episode desktop notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeTarget {
    pub series_id: String,
    pub episode_id: String,
    pub season_id: Option<String>,
    pub season_number: Option<u32>,
}

enum WorkerMsg {
    Session(Option<Session>),
    Enabled(bool),
}

type PendingMap = Arc<Mutex<HashMap<u32, EpisodeTarget>>>;

/// Polls Jellyfin for newly available series episodes, dispatches native desktop
/// notifications via `org.freedesktop.Notifications` over D-Bus, and forwards clicks.
pub struct NotificationWatcher {
    tx: Sender<WorkerMsg>,
}

impl NotificationWatcher {
    pub fn spawn(enabled: bool) -> (Self, UnboundedReceiver<EpisodeTarget>) {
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

fn action_listener_loop(pending: PendingMap, click_tx: UnboundedSender<EpisodeTarget>) {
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
    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(WorkerMsg::Session(next)) => {
                session = next;
                // Drain any queued updates before polling immediately.
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        WorkerMsg::Session(s) => session = s,
                        WorkerMsg::Enabled(e) => enabled = e,
                    }
                }
            }
            Ok(WorkerMsg::Enabled(next)) => {
                enabled = next;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }

        let Some(ref active) = session else {
            continue;
        };
        check_latest_episodes(active, enabled, &pending);
    }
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
        match send_desktop_notification(&summary, &body) {
            Ok(notif_id) => {
                if let Some(series_id) = ep.series_id
                    && let Ok(mut map) = pending.lock()
                {
                    map.insert(
                        notif_id,
                        EpisodeTarget {
                            series_id,
                            episode_id: ep.id,
                            season_id: ep.season_id,
                            season_number: ep.season,
                        },
                    );
                }
            }
            Err(err) => {
                log::debug!("notifications: failed to send desktop notification: {err}");
                break;
            }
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
}
