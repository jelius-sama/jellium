/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use jellyfin::{EpisodeNotice, Session};
use zbus::zvariant::Value;

/// How often to check Jellyfin for newly added episodes while signed in.
const POLL_INTERVAL: Duration = Duration::from_secs(300);
/// Maximum number of latest episodes fetched per poll and retained in the seen-ID set.
const LATEST_LIMIT: usize = 20;
const MAX_SEEN_IDS: usize = 100;
const META_BASELINE_KEY: &str = "notif_episode_baseline_key";
const META_SEEN_IDS: &str = "notif_seen_episode_ids";

enum WorkerMsg {
    Session(Option<Session>),
    Enabled(bool),
}

/// Polls Jellyfin for newly available series episodes and dispatches native desktop
/// notifications via `org.freedesktop.Notifications` over D-Bus.
pub struct NotificationWatcher {
    tx: Sender<WorkerMsg>,
}

impl NotificationWatcher {
    pub fn spawn(enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("episode-notifier".to_owned())
            .spawn(move || {
                worker_loop(rx, enabled);
            });
        return Self { tx };
    }

    pub fn set_session(&self, session: Option<Session>) {
        let _ = self.tx.send(WorkerMsg::Session(session));
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(WorkerMsg::Enabled(enabled));
    }
}

fn worker_loop(rx: mpsc::Receiver<WorkerMsg>, mut enabled: bool) {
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
        check_latest_episodes(active, enabled);
    }
}

fn check_latest_episodes(session: &Session, enabled: bool) {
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
        if let Err(err) = send_desktop_notification(&summary, &body) {
            log::debug!("notifications: failed to send desktop notification: {err}");
            break;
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

fn send_desktop_notification(summary: &str, body: &str) -> zbus::Result<()> {
    let summary = summary.to_owned();
    let body = body.to_owned();
    return zbus::block_on(async move {
        let conn = match zbus::Connection::session().await {
            Ok(conn) => conn,
            Err(err) => return Err(err),
        };
        let hints: HashMap<&str, Value<'_>> = HashMap::new();
        let actions: Vec<&str> = Vec::new();
        let _reply = match conn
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
                    5_000i32,
                ),
            )
            .await
        {
            Ok(reply) => reply,
            Err(err) => return Err(err),
        };
        return Ok(());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(id: &str, name: &str) -> EpisodeNotice {
        return EpisodeNotice {
            id: id.to_owned(),
            name: name.to_owned(),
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
