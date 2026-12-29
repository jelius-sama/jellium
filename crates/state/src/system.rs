/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::VecDeque;

use gpui::{App, AppContext as _, Entity, EventEmitter, Global};

/// Snapshot of the item currently loaded in the video player, shared with desktop
/// integrations (MPRIS and Discord rich presence).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub active: bool,
    pub item_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub series_name: Option<String>,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    /// Normalized volume in `0.0..=1.0`.
    pub volume: f64,
    /// Optional public image URL for the playing item's thumbnail/poster.
    pub artwork_url: Option<String>,
}

/// Playback actions initiated externally (for example by MPRIS media keys).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekBy(f64),
    SetPosition(f64),
    SetVolume(f64),
}

/// Events emitted by [`SystemState`] so the binary shell can react immediately.
#[derive(Clone, Debug)]
pub enum SystemEvent {
    /// A System & Privacy preference changed in Settings and persisted to storage.
    SettingsChanged,
    /// The video player updated the active playback snapshot (or stopped/exited).
    NowPlaying(NowPlaying),
}

/// App-level state entity bridging screens (`SettingsView`, `PlayerView`) and OS
/// integrations (logging, MPRIS, Discord rich presence, notifications).
pub struct SystemState {
    now_playing: NowPlaying,
    commands: VecDeque<MediaCommand>,
}

impl EventEmitter<SystemEvent> for SystemState {}

struct Installed(Entity<SystemState>);

impl Global for Installed {}

impl SystemState {
    pub fn install(cx: &mut App) {
        let entity = cx.new(|_| {
            return Self {
                now_playing: NowPlaying::default(),
                commands: VecDeque::new(),
            };
        });
        cx.set_global(Installed(entity));
    }

    pub fn entity(cx: &App) -> Option<Entity<Self>> {
        return cx.try_global::<Installed>().map(|g| return g.0.clone());
    }

    pub fn now_playing(&self) -> &NowPlaying {
        return &self.now_playing;
    }

    pub fn notify_settings_changed(cx: &mut App) {
        if let Some(entity) = Self::entity(cx) {
            entity.update(cx, |_this, cx| {
                cx.emit(SystemEvent::SettingsChanged);
            });
        }
    }

    pub fn publish_now_playing(state: NowPlaying, cx: &mut App) {
        if let Some(entity) = Self::entity(cx) {
            entity.update(cx, |this, cx| {
                if this.now_playing != state {
                    this.now_playing = state.clone();
                    cx.emit(SystemEvent::NowPlaying(state));
                }
            });
        }
    }

    pub fn clear_now_playing(cx: &mut App) {
        Self::publish_now_playing(NowPlaying::default(), cx);
    }

    pub fn push_command(command: MediaCommand, cx: &mut App) {
        if let Some(entity) = Self::entity(cx) {
            entity.update(cx, |this, _cx| {
                this.commands.push_back(command);
            });
        }
    }

    pub fn drain_commands(cx: &mut App) -> Vec<MediaCommand> {
        let Some(entity) = Self::entity(cx) else {
            return Vec::new();
        };
        return entity.update(cx, |this, _cx| {
            return this.commands.drain(..).collect();
        });
    }
}
