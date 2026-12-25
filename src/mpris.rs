/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use futures::future;
use gpui::{App, Task};
use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};

use state::{MediaCommand, NowPlaying, SystemState};

const BUS_NAME: &str = "jellium";
const DISPLAY_NAME: &str = "Jellium";
const DESKTOP_ENTRY: &str = "jellium";

enum Update {
    Snapshot(NowPlaying),
}

/// Manages the D-Bus `org.mpris.MediaPlayer2.jellium` server on GPUI's async executor.
/// Dropping the handle cleanly releases the bus name when MPRIS is disabled in Settings.
pub struct MprisService {
    updates: Option<futures::channel::mpsc::UnboundedSender<Update>>,
    _server: Option<Task<()>>,
    enabled: bool,
    last: NowPlaying,
}

impl MprisService {
    pub fn new(enabled: bool, cx: &mut App) -> Self {
        let mut this = Self {
            updates: None,
            _server: None,
            enabled: false,
            last: NowPlaying::default(),
        };
        if enabled {
            this.start(cx);
        }
        return this;
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut App) {
        if enabled == self.enabled {
            return;
        }
        if enabled {
            self.start(cx);
            let snapshot = self.last.clone();
            self.send(Update::Snapshot(snapshot));
        } else {
            self.updates = None;
            self._server = None;
            self.enabled = false;
            log::info!("mpris: disabled");
        }
    }

    pub fn update(&mut self, now_playing: NowPlaying) {
        self.last = now_playing.clone();
        self.send(Update::Snapshot(now_playing));
    }

    fn send(&self, update: Update) {
        if let Some(tx) = &self.updates {
            let _ = tx.unbounded_send(update);
        }
    }

    fn start(&mut self, cx: &mut App) {
        let (updates_tx, mut updates_rx) = futures::channel::mpsc::unbounded::<Update>();
        let (cmds_tx, cmds_rx) = futures::channel::mpsc::unbounded::<MediaCommand>();
        let server_task = cx.spawn(async move |cx| {
            let player = match build_player(cmds_tx).await {
                Ok(player) => {
                    log::info!("mpris: registered org.mpris.MediaPlayer2.{BUS_NAME}");
                    player
                }
                Err(err) => {
                    log::warn!("mpris: failed to register player: {err}");
                    return;
                }
            };
            let forward_updates = async {
                use futures::StreamExt as _;
                while let Some(Update::Snapshot(np)) = updates_rx.next().await {
                    if let Err(err) = apply_snapshot(&player, &np).await {
                        log::debug!("mpris: failed to publish snapshot: {err}");
                    }
                }
            };
            let forward_commands = async {
                use futures::StreamExt as _;
                let mut cmds_rx = cmds_rx;
                while let Some(cmd) = cmds_rx.next().await {
                    cx.update(|cx| {
                        SystemState::push_command(cmd, cx);
                    });
                }
            };
            future::join3(player.run(), forward_updates, forward_commands).await;
        });
        self.updates = Some(updates_tx);
        self._server = Some(server_task);
        self.enabled = true;
    }
}

async fn build_player(
    commands: futures::channel::mpsc::UnboundedSender<MediaCommand>,
) -> mpris_server::zbus::Result<Player> {
    let player = match Player::builder(BUS_NAME)
        .identity(DISPLAY_NAME)
        .desktop_entry(DESKTOP_ENTRY)
        .can_play(true)
        .can_pause(true)
        .can_go_next(true)
        .can_go_previous(true)
        .can_seek(true)
        .can_control(true)
        .build()
        .await
    {
        Ok(player) => player,
        Err(err) => return Err(err),
    };

    let emit = move |cmd: MediaCommand| {
        let _ = commands.unbounded_send(cmd);
    };
    player.connect_play({
        let emit = emit.clone();
        move |_| emit(MediaCommand::Play)
    });
    player.connect_pause({
        let emit = emit.clone();
        move |_| emit(MediaCommand::Pause)
    });
    player.connect_stop({
        let emit = emit.clone();
        move |_| emit(MediaCommand::Stop)
    });
    player.connect_play_pause({
        let emit = emit.clone();
        move |_| emit(MediaCommand::PlayPause)
    });
    player.connect_next({
        let emit = emit.clone();
        move |_| emit(MediaCommand::Next)
    });
    player.connect_previous({
        let emit = emit.clone();
        move |_| emit(MediaCommand::Previous)
    });
    player.connect_seek({
        let emit = emit.clone();
        move |_, offset| {
            let secs = offset.as_micros() as f64 / 1_000_000.0;
            emit(MediaCommand::SeekBy(secs));
        }
    });
    player.connect_set_position({
        let emit = emit.clone();
        move |player, track, at| {
            let current = player.metadata().trackid();
            if current.as_ref() == Some(track) && !at.is_negative() {
                let secs = at.as_micros() as f64 / 1_000_000.0;
                emit(MediaCommand::SetPosition(secs));
            }
        }
    });
    player.connect_set_volume(move |_, level| {
        emit(MediaCommand::SetVolume(level.clamp(0.0, 1.0)));
    });
    return Ok(player);
}

async fn apply_snapshot(player: &Player, np: &NowPlaying) -> mpris_server::zbus::Result<()> {
    let status = if !np.active {
        PlaybackStatus::Stopped
    } else if np.playing {
        PlaybackStatus::Playing
    } else {
        PlaybackStatus::Paused
    };

    let metadata = if np.active {
        let mut builder = Metadata::builder()
            .trackid(track_id(&np.item_id))
            .title(np.title.clone());
        if let Some(series) = &np.series_name
            && !series.is_empty()
        {
            builder = builder.artist([series.as_str()]);
        }
        if let Some(sub) = &np.subtitle
            && !sub.is_empty()
        {
            builder = builder.album(sub.as_str());
        }
        if np.duration_secs > 0.0 {
            builder = builder.length(secs_to_time(np.duration_secs));
        }
        builder.build()
    } else {
        Metadata::builder().trackid(TrackId::NO_TRACK).build()
    };

    if let Err(err) = player.set_metadata(metadata).await {
        return Err(err);
    }
    player.set_position(secs_to_time(np.position_secs.max(0.0)));
    if let Err(err) = player.set_volume(np.volume.clamp(0.0, 1.0)).await {
        return Err(err);
    }
    return player.set_playback_status(status).await;
}

fn track_id(item_id: &str) -> TrackId {
    let mut hasher = DefaultHasher::new();
    item_id.hash(&mut hasher);
    return TrackId::try_from(format!("/app/jellium/item/i{:016x}", hasher.finish()))
        .unwrap_or(TrackId::NO_TRACK);
}

fn secs_to_time(secs: f64) -> Time {
    let dur = Duration::from_secs_f64(secs.max(0.0));
    return Time::from_micros(dur.as_micros().try_into().unwrap_or(i64::MAX));
}
