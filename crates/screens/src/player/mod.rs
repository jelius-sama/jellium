/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

pub mod queue;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Render, RenderImage,
    ScrollHandle, SharedString, Task, Window, div, img, prelude::*, px, rgb, svg,
};
use image::{Frame, RgbaImage, imageops};

use i18n::t;
use jellyfin::{
    Chapter, Item, Kind as ItemKind, MediaSegment, PlaybackInfo, SegmentKind, Session,
    TrickplayInfo,
};
use mpv::{ChapterInfo, MpvPlayer, SubtitleOptions, TrackInfo, TrackKind};
use state::{MediaCommand, NowPlaying, SystemState};
use state::toast::{Kind as ToastKind, Toasts};
use storage::{HwDec, MaxQuality, Settings, SkipMode, SubtitleColor, SubtitleEdge, SubtitleMode};
use ui::{
    ActiveTheme as _, Artwork, Button, Label, Scrollbar, Scroller, Springs, Sprung, Switch, TabBar,
    Text,
};
use views::playback::PlayRequest;

use crate::player::queue::{
    PlaybackQueue, fetch_all_series_episodes, fetch_favorites_page, fetch_library_page,
    fetch_shows_page, start_position,
};

const HIDE_AFTER: Duration = Duration::from_secs(3);
const REPORT_INTERVAL: Duration = Duration::from_secs(3);
const TICK_INTERVAL: Duration = Duration::from_millis(16);
const STATS_INTERVAL: Duration = Duration::from_secs(1);
const SEEK_DRAG_INTERVAL: Duration = Duration::from_millis(50);
const UP_NEXT_MIN_DURATION: f64 = 180.0;
const UP_NEXT_COUNTDOWN_SECS: f64 = 10.0;
const MAX_OVERVIEW_CHARS: usize = 220;
const MAX_OVERVIEW_LINES: usize = 3;
const OSD_LIFETIME: Duration = Duration::from_millis(1600);
const UNDO_LIFETIME: Duration = Duration::from_secs(5);
const QUEUE_WIDTH: f32 = 340.0;
const POPOVER_WIDTH: f32 = 310.0;
const DOCK_PAD: f32 = 20.0;
const SEEK_HEIGHT: f32 = 6.0;
const VOL_WIDTH: f32 = 90.0;
const PLAYER_BLUR: Pixels = px(20.0);
const PLAYER_SATURATE: f32 = 1.4;

/// What the player tells `RootView`.
pub enum PlayerEvent {
    /// Exit the player, removing it from history so Forward cannot reopen it.
    Exit,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Popover {
    None,
    Tracks(TrackTab),
    Playback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrackTab {
    Audio,
    Subtitles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AspectPreset {
    Auto,
    Ratio16x9,
    Ratio4x3,
    Ratio21x9,
    Fill,
}

impl AspectPreset {
    const ALL: [Self; 5] = [
        Self::Auto,
        Self::Ratio16x9,
        Self::Ratio4x3,
        Self::Ratio21x9,
        Self::Fill,
    ];

    fn next(self) -> Self {
        let idx = Self::ALL
            .iter()
            .position(|p| return *p == self)
            .unwrap_or(0);
        return Self::ALL[(idx + 1) % Self::ALL.len()];
    }

    fn mpv_value(self) -> &'static str {
        return match self {
            Self::Auto => "-1",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Fill => "0",
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::Auto => t!("player-aspect-auto"),
            Self::Ratio16x9 => SharedString::new_static("16:9"),
            Self::Ratio4x3 => SharedString::new_static("4:3"),
            Self::Ratio21x9 => SharedString::new_static("21:9"),
            Self::Fill => t!("player-aspect-fill"),
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QualityOverride {
    Auto,
    P1080,
    P720,
    P480,
}

impl QualityOverride {
    const ALL: [Self; 4] = [Self::Auto, Self::P1080, Self::P720, Self::P480];

    fn max_bitrate(self) -> Option<u64> {
        return match self {
            Self::Auto => None,
            Self::P1080 => Some(8_000_000),
            Self::P720 => Some(4_000_000),
            Self::P480 => Some(1_500_000),
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::Auto => t!("player-quality-auto"),
            Self::P1080 => SharedString::new_static("1080p"),
            Self::P720 => SharedString::new_static("720p"),
            Self::P480 => SharedString::new_static("480p"),
        };
    }

    fn detail(self) -> Option<&'static str> {
        return match self {
            Self::Auto => None,
            Self::P1080 => Some("8 Mbps"),
            Self::P720 => Some("4 Mbps"),
            Self::P480 => Some("1.5 Mbps"),
        };
    }
}

#[derive(Clone, Debug)]
struct SeekOsd {
    label: String,
    forward: bool,
    expires: Instant,
}

fn format_seek_osd(delta: f64) -> (String, bool) {
    let forward = delta >= 0.0;
    let sign = match forward {
        true => "+",
        false => "−",
    };
    let secs = delta.abs().round() as u32;
    return (format!("{sign}{secs} s"), forward);
}

#[derive(Clone, Debug)]
struct UndoSkip {
    kind: SegmentKind,
    restore_pos: f64,
    expires: Instant,
}

#[derive(Clone, Debug)]
struct VolumeOsd {
    expires: Instant,
}

/// Full-window video player screen backed by `libmpv` software rendering into GPUI.
/// Owns its own lazy `PlaybackQueue`, playback state, overlays, and reporting timer.
pub struct PlayerView {
    session: Session,
    settings: Settings,
    queue: PlaybackQueue,
    mpv: Option<MpvPlayer>,
    mpv_error: Option<String>,
    frame: Option<Arc<RenderImage>>,
    video_size: (u32, u32),
    /// Current item metadata from Jellyfin `/Items/{id}/PlaybackInfo`.
    info: Option<PlaybackInfo>,
    /// The item ID that `info` and `mpv` are actually loaded with (separate from
    /// `queue.current()`, which advances before the previous item finishes stopping).
    active_item_id: Option<String>,
    segments: Vec<MediaSegment>,
    loading_item: bool,
    position: f64,
    duration: f64,
    cache_time: f64,
    paused: bool,
    volume: f64,
    muted: bool,
    speed: f64,
    hwdec: HwDec,
    aspect: AspectPreset,
    quality: QualityOverride,
    auto_play_next: bool,
    sub_delay: f64,
    sub_scale: f64,
    show_stats: bool,
    fullscreen: bool,
    controls_visible: bool,
    last_input: Instant,
    popover: Popover,
    queue_open: bool,
    queue_scrollbar: gpui::Entity<Scrollbar>,
    /// Tracks already-skipped segment IDs so Auto skip never loops on the same segment.
    skipped_segments: Vec<String>,
    /// Ensures direct-play `mpv` chapter fallback runs once per loaded item.
    checked_mpv_chapters: bool,
    auto_skip_undo: Option<UndoSkip>,
    /// Remaining seconds while the Up Next countdown card is active (freezes while paused).
    up_next_remaining: Option<f64>,
    up_next_cancelled: bool,
    last_stats: Instant,
    last_drag_seek: Instant,
    /// Spring animations driving smooth enter/exit transitions across all player chrome.
    controls_anim: Sprung,
    pause_anim: Sprung,
    skip_anim: Sprung,
    up_next_anim: Sprung,
    queue_anim: Sprung,
    popover_anim: Sprung,
    undo_anim: Sprung,
    vol_osd_anim: Sprung,
    seek_osd_anim: Sprung,
    /// Cached payloads so exiting overlays stay populated while gliding away.
    last_skip: (SegmentKind, f32),
    last_up_next: Option<(Item, u64)>,
    last_popover: Popover,
    last_undo: Option<UndoSkip>,
    last_seek_label: String,
    last_seek_forward: bool,
    seek_osd: Option<SeekOsd>,
    volume_osd: Option<VolumeOsd>,
    /// Hover preview state on the seek bar.
    hover_fraction: Option<f32>,
    dragging_seek: bool,
    dragging_volume: bool,
    seek_bounds: Option<Bounds<Pixels>>,
    vol_bounds: Option<Bounds<Pixels>>,
    trickplay_tiles: HashMap<(String, u32), Arc<RgbaImage>>,
    trickplay_fetching: Vec<(String, u32)>,
    trickplay_preview: Option<(u32, u32, Arc<RenderImage>)>,
    /// Reporting bookkeeping.
    reported_start: bool,
    marked_watched: bool,
    last_report: Instant,
    /// Generation counter to discard stale async item loads after switching items.
    load_gen: u64,
    tracks: Vec<TrackInfo>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    _tick_task: Option<Task<()>>,
}

impl Focusable for PlayerView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        self.report_stopped_bg();
        self.mpv = None;
    }
}

impl PlayerView {
    pub fn new(session: Session, request: PlayRequest, cx: &mut Context<Self>) -> Self {
        let settings = storage::load_settings();
        let initial_volume = f64::from(settings.default_volume.clamp(0, 100));
        let initial_muted = false;
        let hwdec_str = hwdec_mpv(settings.hwdec);
        let (mpv, mpv_error) = match MpvPlayer::new(hwdec_str, initial_volume, initial_muted) {
            Ok(mut player) => {
                player.apply_subtitle_style(&subtitle_opts(&settings));
                (Some(player), None)
            }
            Err(err) => (None, Some(err.to_string())),
        };
        let queue = PlaybackQueue::new(&request);
        let me = cx.entity_id();
        let queue_scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let now = Instant::now();
        let mut this = Self {
            session,
            hwdec: settings.hwdec,
            auto_play_next: settings.auto_play_next,
            settings,
            queue,
            mpv,
            mpv_error,
            frame: None,
            video_size: (1280, 720),
            info: None,
            active_item_id: None,
            segments: Vec::new(),
            checked_mpv_chapters: false,
            loading_item: true,
            position: 0.0,
            duration: 0.0,
            cache_time: 0.0,
            paused: false,
            volume: initial_volume,
            muted: initial_muted,
            speed: 1.0,
            aspect: AspectPreset::Auto,
            quality: QualityOverride::Auto,
            sub_delay: 0.0,
            sub_scale: 1.0,
            show_stats: false,
            fullscreen: false,
            controls_visible: true,
            last_input: now,
            popover: Popover::None,
            queue_open: false,
            queue_scrollbar,
            skipped_segments: Vec::new(),
            auto_skip_undo: None,
            up_next_remaining: None,
            up_next_cancelled: false,
            last_stats: now,
            last_drag_seek: now,
            controls_anim: Sprung::at(1.0),
            pause_anim: Sprung::at(0.0),
            skip_anim: Sprung::at(0.0),
            up_next_anim: Sprung::at(0.0),
            queue_anim: Sprung::at(0.0),
            popover_anim: Sprung::at(0.0),
            undo_anim: Sprung::at(0.0),
            vol_osd_anim: Sprung::at(0.0),
            seek_osd_anim: Sprung::at(0.0),
            last_skip: (SegmentKind::Intro, 1.0),
            last_up_next: None,
            last_popover: Popover::None,
            last_undo: None,
            last_seek_label: String::new(),
            last_seek_forward: true,
            seek_osd: None,
            volume_osd: None,
            hover_fraction: None,
            dragging_seek: false,
            dragging_volume: false,
            seek_bounds: None,
            vol_bounds: None,
            trickplay_tiles: HashMap::new(),
            trickplay_fetching: Vec::new(),
            trickplay_preview: None,
            reported_start: false,
            marked_watched: false,
            last_report: now,
            load_gen: 0,
            tracks: Vec::new(),
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            _tick_task: None,
        };

        this.bootstrap_queue_and_play(&request, cx);
        this.start_tick_loop(cx);
        return this;
    }

    fn bootstrap_queue_and_play(&mut self, request: &PlayRequest, cx: &mut Context<Self>) {
        match &request.context {
            views::playback::QueueContext::Series {
                series_id,
                start_from_first,
                ..
            } => {
                let session = self.session.clone();
                let series_id = series_id.clone();
                let preferred = if *start_from_first {
                    None
                } else {
                    Some(request.initial.id.clone())
                };
                let start_first = *start_from_first;
                let from_start = request.from_start;
                self.queue.set_fetching(true);
                cx.spawn(async move |this, cx| {
                    let episodes = cx
                        .background_executor()
                        .spawn(async move {
                            return fetch_all_series_episodes(&session, &series_id);
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.queue.set_fetching(false);
                        let chosen = this.queue.install_series_episodes(
                            episodes,
                            preferred.as_deref(),
                            start_first,
                        );
                        if let Some(item) = chosen {
                            let start = start_position(&item, from_start || start_first);
                            this.start_item(item, start, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            views::playback::QueueContext::ShowsLibrary {
                start_from_first, ..
            } => {
                let session = self.session.clone();
                let show_id = request.initial.id.clone();
                let start_first = *start_from_first;
                let from_start = request.from_start;
                self.queue.set_fetching(true);
                cx.spawn(async move |this, cx| {
                    let episodes = cx
                        .background_executor()
                        .spawn(async move {
                            return fetch_all_series_episodes(&session, &show_id);
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.queue.set_fetching(false);
                        if let Some(item) = this.queue.install_series_episodes(
                            episodes,
                            None,
                            start_first,
                        ) {
                            let start = start_position(&item, from_start || start_first);
                            this.start_item(item, start, cx);
                        }
                        this.maybe_prefetch_ahead(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {
                let item = request.initial.clone();
                let start = start_position(&item, request.from_start);
                self.start_item(item, start, cx);
                self.maybe_prefetch_ahead(cx);
            }
        }
    }

    fn start_item(&mut self, item: Item, start: Duration, cx: &mut Context<Self>) {
        // Stop and report the PREVIOUS active item BEFORE clearing state or advancing mpv.
        self.report_stopped_bg();
        if let Some(mpv) = &mut self.mpv {
            mpv.stop();
        }
        self.load_gen += 1;
        let generation = self.load_gen;
        self.loading_item = true;
        self.info = None;
        self.active_item_id = None;
        self.segments.clear();
        self.skipped_segments.clear();
        self.checked_mpv_chapters = false;
        self.auto_skip_undo = None;
        self.up_next_remaining = None;
        self.up_next_cancelled = false;
        self.last_up_next = None;
        self.last_undo = None;
        self.skip_anim.jump(0.0);
        self.up_next_anim.jump(0.0);
        self.undo_anim.jump(0.0);
        self.reported_start = false;
        self.marked_watched = false;
        self.position = start.as_secs_f64();
        self.duration = item.runtime.map(|d| return d.as_secs_f64()).unwrap_or(0.0);
        self.cache_time = 0.0;
        self.tracks.clear();
        self.trickplay_preview = None;
        self.wake_controls();

        let session = self.session.clone();
        let item_id = item.id.clone();
        let report_item_id = item_id.clone();
        let max_bitrate = self
            .quality
            .max_bitrate()
            .or_else(|| return settings_max_bitrate(self.settings.max_quality));
        let prefer_direct = self.settings.prefer_direct_play && self.quality == QualityOverride::Auto;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let info = match jellyfin::playback_info(
                        &session,
                        &item_id,
                        max_bitrate,
                        prefer_direct,
                    ) {
                        Ok(info) => info,
                        Err(err) => return Err(err.to_string()),
                    };
                    let segments = jellyfin::media_segments(
                        &session,
                        &item_id,
                        &info.chapters,
                        info.run_time,
                    );
                    return Ok((report_item_id, info, segments));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load_gen != generation {
                    return;
                }
                this.loading_item = false;
                match result {
                    Ok((loaded_id, info, segments)) => {
                        let start_secs = start.as_secs_f64();
                        if let Some(mpv) = &mut this.mpv {
                            if let Err(err) =
                                mpv.load_url(&info.stream_url, start_secs, &info.auth_header)
                            {
                                this.mpv_error = Some(err.to_string());
                            } else {
                                this.mpv_error = None;
                            }
                            mpv.set_speed(this.speed);
                            mpv.set_aspect_override(this.aspect.mpv_value());
                            mpv.set_subtitle_delay(this.sub_delay);
                            mpv.set_subtitle_scale(this.sub_scale);
                        }
                        if let Some(rt) = info.run_time {
                            this.duration = rt.as_secs_f64();
                        }
                        this.active_item_id = Some(loaded_id);
                        this.info = Some(info);
                        this.segments = segments;
                        this.maybe_prefetch_ahead(cx);
                    }
                    Err(detail) => {
                        Toasts::with_detail(
                            ToastKind::Failed,
                            t!("player-load-failed"),
                            detail,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reload_quality(&mut self, override_q: QualityOverride, cx: &mut Context<Self>) {
        self.quality = override_q;
        if let Some(item) = self.queue.current().cloned() {
            let pos = Duration::from_secs_f64(self.position.max(0.0));
            self.start_item(item, pos, cx);
        }
        cx.notify();
    }

    fn maybe_prefetch_ahead(&mut self, cx: &mut Context<Self>) {
        if !self.queue.needs_prefetch_ahead() {
            return;
        }
        let session = self.session.clone();
        if let Some((kind, parent_id, filter, sort, order, start_idx)) =
            self.queue.library_fetch_spec()
        {
            self.queue.set_fetching(true);
            cx.spawn(async move |this, cx| {
                let page = cx
                    .background_executor()
                    .spawn(async move {
                        return fetch_library_page(
                            &session,
                            kind,
                            parent_id.as_deref(),
                            filter,
                            sort,
                            order,
                            start_idx,
                        );
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.queue.set_fetching(false);
                    if let Some((items, total)) = page {
                        let exhausted = items.is_empty() || start_idx + items.len() >= total;
                        this.queue.append_items(items, exhausted);
                        cx.notify();
                    }
                });
            })
            .detach();
        } else if let Some(next_show) = self.queue.consume_next_show() {
            self.queue.set_fetching(true);
            cx.spawn(async move |this, cx| {
                let eps = cx
                    .background_executor()
                    .spawn(async move {
                        return fetch_all_series_episodes(&session, &next_show.id);
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.queue.set_fetching(false);
                    this.queue.append_items(eps, false);
                    this.queue.show_context_exhausted_check();
                    cx.notify();
                });
            })
            .detach();
        } else if self.queue.needs_more_shows()
            && let Some((parent_id, filter, sort, order, start_idx)) =
                self.queue.shows_fetch_spec()
        {
            self.queue.set_fetching(true);
            cx.spawn(async move |this, cx| {
                let page = cx
                    .background_executor()
                    .spawn(async move {
                        return fetch_shows_page(
                            &session,
                            parent_id.as_deref(),
                            filter,
                            sort,
                            order,
                            start_idx,
                        );
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.queue.set_fetching(false);
                    if let Some((shows, total)) = page {
                        this.queue.record_shows_page(shows, total);
                        this.maybe_prefetch_ahead(cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        } else if let Some((filter, sort, order, start_idx)) = self.queue.favorites_fetch_spec() {
            self.queue.set_fetching(true);
            cx.spawn(async move |this, cx| {
                let page = cx
                    .background_executor()
                    .spawn(async move {
                        return fetch_favorites_page(&session, filter, sort, order, start_idx);
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.queue.set_fetching(false);
                    if let Some((items, total)) = page {
                        let exhausted = items.is_empty() || start_idx + items.len() >= total;
                        this.queue.append_items(items, exhausted);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn play_next(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.queue.advance() {
            if next.kind == ItemKind::Series {
                self.expand_and_play_series_at_current(cx);
                return;
            }
            let start = start_position(&next, false);
            self.start_item(next, start, cx);
            cx.notify();
            return;
        }
        if self.queue.has_next() {
            self.maybe_prefetch_ahead(cx);
            return;
        }
        // Reached the end of the queue -> exit player cleanly.
        self.emit_exit(cx);
    }

    fn play_prev(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.queue.step_back() {
            if prev.kind == ItemKind::Series {
                self.expand_and_play_series_at_current(cx);
                return;
            }
            let start = start_position(&prev, false);
            self.start_item(prev, start, cx);
            cx.notify();
            return;
        }
        if let Some(prev_show) = self.queue.consume_prev_show() {
            let session = self.session.clone();
            self.queue.set_fetching(true);
            cx.spawn(async move |this, cx| {
                let eps = cx
                    .background_executor()
                    .spawn(async move {
                        return fetch_all_series_episodes(&session, &prev_show.id);
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.queue.set_fetching(false);
                    this.queue.prepend_items(eps);
                    if let Some(prev) = this.queue.step_back() {
                        let start = start_position(&prev, false);
                        this.start_item(prev, start, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn expand_and_play_series_at_current(&mut self, cx: &mut Context<Self>) {
        let Some(series) = self.queue.current().cloned() else {
            return;
        };
        let at = self.queue.current_index();
        let session = self.session.clone();
        self.queue.set_fetching(true);
        cx.spawn(async move |this, cx| {
            let eps = cx
                .background_executor()
                .spawn(async move {
                    return fetch_all_series_episodes(&session, &series.id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.queue.set_fetching(false);
                if this.queue.expand_series_at(at, eps)
                    && let Some(item) = this.queue.current().cloned()
                {
                    let start = start_position(&item, false);
                    this.start_item(item, start, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_tick_loop(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK_INTERVAL).await;
                let ok = this.update(cx, |this, cx| {
                    this.tick(cx);
                });
                if ok.is_err() {
                    break;
                }
            }
        });
        self._tick_task = Some(task);
    }

    fn emit_exit(&mut self, cx: &mut Context<Self>) {
        SystemState::clear_now_playing(cx);
        cx.show_cursor();
        if let Some(old) = self.frame.take() {
            cx.drop_image(old, None);
        }
        cx.emit(PlayerEvent::Exit);
    }

    fn seek_from_x(&mut self, x: Pixels, commit: bool, cx: &mut Context<Self>) {
        let Some(bounds) = self.seek_bounds else {
            return;
        };
        if self.duration <= 0.0 {
            return;
        }
        let w = f32::from(bounds.size.width).max(1.0);
        let rel = (f32::from(x - bounds.origin.x) / w).clamp(0.0, 1.0);
        let target = f64::from(rel) * self.duration;
        self.position = target;
        self.hover_fraction = Some(rel);
        let now = Instant::now();
        if commit || now.duration_since(self.last_drag_seek) >= SEEK_DRAG_INTERVAL {
            self.last_drag_seek = now;
            if let Some(mpv) = &mut self.mpv {
                mpv.seek_absolute(target);
            }
        }
        if commit {
            self.report_progress_bg();
        }
        cx.notify();
    }

    fn volume_from_x(&mut self, x: Pixels, persist: bool, cx: &mut Context<Self>) {
        let Some(bounds) = self.vol_bounds else {
            return;
        };
        let w = f32::from(bounds.size.width).max(1.0);
        let rel = (f32::from(x - bounds.origin.x) / w).clamp(0.0, 1.0);
        let next = (f64::from(rel) * 100.0).clamp(0.0, 100.0);
        self.volume = next;
        if let Some(mpv) = &mut self.mpv {
            mpv.set_volume(next);
            if next > 0.0 && self.muted {
                self.muted = false;
                mpv.set_muted(false);
            }
        }
        if persist && self.settings.remember_volume {
            let vol_int = next.round() as u32;
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::set_setting("default_volume", &vol_int.to_string());
                })
                .detach();
        }
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut dirty = false;

        let item_ready = !self.loading_item && self.info.is_some() && self.active_item_id.is_some();
        let mut eof_now = false;
        let mut need_track_prefs = false;
        let mut need_report_start = false;
        if let Some(mpv) = &mut self.mpv {
            let (snap, eof) = mpv.poll();
            if item_ready {
                eof_now = eof;
            }
            if item_ready && snap.file_loaded {
                if !self.dragging_seek && (snap.position - self.position).abs() > 0.05 {
                    self.position = snap.position;
                    dirty = true;
                }
                if snap.duration > 0.0 && (snap.duration - self.duration).abs() > 0.1 {
                    self.duration = snap.duration;
                    dirty = true;
                }
                if (snap.cache_time - self.cache_time).abs() > 0.2 {
                    self.cache_time = snap.cache_time;
                    dirty = true;
                }
                if snap.paused != self.paused {
                    self.paused = snap.paused;
                    dirty = true;
                }
                if !snap.tracks.is_empty() && snap.tracks != self.tracks {
                    self.tracks = snap.tracks.clone();
                    need_track_prefs = true;
                    dirty = true;
                }
                if !self.checked_mpv_chapters && !snap.chapters.is_empty() {
                    let info_rt = self.info.as_ref().and_then(|i| return i.run_time);
                    let run_time = info_rt.or_else(|| {
                        return if self.duration > 0.0 {
                            Some(Duration::from_secs_f64(self.duration))
                        } else {
                            None
                        };
                    });
                    if run_time.is_some() {
                        self.checked_mpv_chapters = true;
                        let is_direct = self
                            .info
                            .as_ref()
                            .is_some_and(|i| return i.is_direct_play);
                        if is_direct {
                            let mpv_chapters = convert_mpv_chapters(&snap.chapters);
                            if self.segments.is_empty() {
                                let fallback = fallback_segments_from_mpv(
                                    true,
                                    &self.segments,
                                    &snap.chapters,
                                    run_time,
                                );
                                if !fallback.is_empty() {
                                    self.segments = fallback;
                                    dirty = true;
                                }
                            }
                            if let Some(info) = &mut self.info
                                && info.chapters.is_empty()
                                && !mpv_chapters.is_empty()
                            {
                                info.chapters = mpv_chapters;
                                dirty = true;
                            }
                        }
                    }
                }
                if !self.reported_start {
                    self.reported_start = true;
                    self.last_report = now;
                    need_report_start = true;
                }
            }
            if self.show_stats && now.duration_since(self.last_stats) >= STATS_INTERVAL {
                self.last_stats = now;
                mpv.refresh_stats();
                dirty = true;
            }
            if let Some(frame) = mpv.take_frame()
                && let Some(rgba) = RgbaImage::from_raw(frame.width, frame.height, frame.bytes)
            {
                let next_img = Arc::new(RenderImage::new(vec![Frame::new(rgba)]));
                if let Some(old) = self.frame.replace(next_img) {
                    cx.drop_image(old, None);
                }
                dirty = true;
            }
        }
        if need_track_prefs {
            self.apply_initial_track_prefs();
        }
        if need_report_start {
            self.report_playing_bg();
        }

        // Report progress every 3 seconds and auto-mark watched at configured threshold.
        if item_ready && self.reported_start && now.duration_since(self.last_report) >= REPORT_INTERVAL {
            self.last_report = now;
            self.report_progress_bg();
        }
        if item_ready && self.reported_start && !self.marked_watched && self.duration > 0.0 {
            let threshold = f64::from(self.settings.watched_threshold.clamp(50, 100)) / 100.0;
            if self.position / self.duration >= threshold {
                self.marked_watched = true;
                if let Some(id) = self.active_item_id.clone() {
                    let session = self.session.clone();
                    cx.background_executor()
                        .spawn(async move {
                            let _ = jellyfin::played(&session, &id, true);
                        })
                        .detach();
                }
            }
        }

        // Handle intro/outro segment skipping.
        if item_ready {
            self.handle_segments(now, cx);
        }

        // Handle Up Next countdown strictly during the final `UP_NEXT_COUNTDOWN_SECS` seconds
        // (never during a long outro), tied directly to playback position so it counts
        // exhaustively (10 -> 1) and freezes naturally while paused.
        if item_ready && self.duration >= UP_NEXT_MIN_DURATION {
            let remaining = (self.duration - self.position).max(0.0);
            if remaining > UP_NEXT_COUNTDOWN_SECS {
                if self.up_next_remaining.is_some() || self.up_next_cancelled {
                    self.up_next_remaining = None;
                    self.up_next_cancelled = false;
                    dirty = true;
                }
            } else if self.auto_play_next && !self.up_next_cancelled && self.queue.has_next() {
                if remaining <= 0.05 && !self.paused {
                    self.up_next_remaining = None;
                    self.play_next(cx);
                    return;
                }
                let prev_secs = self
                    .up_next_remaining
                    .map(|r| return r.ceil() as i64)
                    .unwrap_or(-1);
                let next_secs = remaining.ceil().max(1.0) as i64;
                self.up_next_remaining = Some(remaining);
                if next_secs != prev_secs {
                    dirty = true;
                }
            } else if self.up_next_remaining.is_some() {
                self.up_next_remaining = None;
                dirty = true;
            }
        } else if self.up_next_remaining.is_some() {
            self.up_next_remaining = None;
            dirty = true;
        }

        // Auto-advance or exit when playback ends.
        if eof_now {
            if self.auto_play_next && self.queue.has_next() {
                self.play_next(cx);
            } else {
                self.emit_exit(cx);
            }
            return;
        }

        // Auto-hide controls and cursor after 3 seconds of idle while playing.
        if self.controls_visible
            && !self.paused
            && !self.dragging_seek
            && !self.dragging_volume
            && self.popover == Popover::None
            && !self.queue_open
            && now.duration_since(self.last_input) >= HIDE_AFTER
        {
            self.controls_visible = false;
            self.hover_fraction = None;
            cx.hide_cursor();
            dirty = true;
        } else if self.controls_visible
            || self.paused
            || self.dragging_seek
            || self.dragging_volume
            || self.popover != Popover::None
            || self.queue_open
        {
            cx.show_cursor();
        }

        // Expire transient OSDs.
        if self.seek_osd.as_ref().is_some_and(|o| return now >= o.expires) {
            self.seek_osd = None;
            dirty = true;
        }
        if self.volume_osd.as_ref().is_some_and(|o| return now >= o.expires) {
            self.volume_osd = None;
            dirty = true;
        }
        if self.auto_skip_undo.as_ref().is_some_and(|o| return now >= o.expires) {
            self.auto_skip_undo = None;
            dirty = true;
        }

        // Handle incoming external media commands (MPRIS).
        for cmd in SystemState::drain_commands(cx) {
            match cmd {
                MediaCommand::Play => {
                    if self.paused {
                        self.toggle_pause(cx);
                    }
                }
                MediaCommand::Pause => {
                    if !self.paused {
                        self.toggle_pause(cx);
                    }
                }
                MediaCommand::PlayPause => self.toggle_pause(cx),
                MediaCommand::Stop => {
                    self.emit_exit(cx);
                    return;
                }
                MediaCommand::Next => {
                    self.play_next(cx);
                    return;
                }
                MediaCommand::Previous => {
                    self.play_prev(cx);
                    return;
                }
                MediaCommand::SeekBy(delta) => self.seek_by(delta, false, cx),
                MediaCommand::SetPosition(secs) => self.seek_to(secs, cx),
                MediaCommand::SetVolume(vol) => self.set_volume(vol * 100.0, false, cx),
            }
        }

        // Publish normalized playback state to MPRIS and Discord Rich Presence.
        if item_ready
            && let Some(item_id) = &self.active_item_id
            && let Some(item) = self.queue.current()
        {
            let subtitle = match (&item.series, item.season, item.episode) {
                (Some(_), Some(s), Some(e)) => Some(format!("S{s} · E{e} · {}", item.name)),
                (Some(_), None, Some(e)) => Some(format!("E{e} · {}", item.name)),
                _ => item.year.map(|y| return y.to_string()),
            };
            SystemState::publish_now_playing(
                NowPlaying {
                    active: true,
                    item_id: item_id.clone(),
                    title: item.name.clone(),
                    subtitle,
                    series_name: item.series.clone(),
                    playing: !self.paused,
                    position_secs: self.position.round(),
                    duration_secs: self.duration,
                    volume: (self.volume / 100.0).clamp(0.0, 1.0),
                    artwork_url: jellyfin::cover(&self.session, item, 512),
                },
                cx,
            );
        }

        if dirty {
            cx.notify();
        }
    }

    fn apply_initial_track_prefs(&mut self) {
        let Some(mpv) = &mut self.mpv else {
            return;
        };
        let audio_prefs = split_langs(&self.settings.audio_languages);
        let sub_prefs = split_langs(&self.settings.subtitle_languages);
        let mut chosen_audio_lang: Option<String> = None;

        if !audio_prefs.is_empty() {
            for pref in &audio_prefs {
                if let Some(track) = self.tracks.iter().find(|t| {
                    return t.kind == TrackKind::Audio
                        && t.lang
                            .as_deref()
                            .is_some_and(|l| return lang_matches(l, pref));
                }) {
                    mpv.set_audio_track(Some(track.id));
                    chosen_audio_lang = track.lang.clone();
                    break;
                }
            }
        }
        let audio_lang = chosen_audio_lang.or_else(|| {
            return self
                .tracks
                .iter()
                .find(|t| return t.kind == TrackKind::Audio && t.selected)
                .and_then(|t| return t.lang.clone());
        });

        match self.settings.subtitle_mode {
            SubtitleMode::Off => mpv.set_subtitle_track(None),
            SubtitleMode::Smart => {
                let same_as_first_pref = match (audio_lang.as_deref(), audio_prefs.first()) {
                    (Some(a), Some(p)) => lang_matches(a, p),
                    _ => false,
                };
                if !same_as_first_pref {
                    if let Some(track) = pick_subtitle_track(
                        &self.tracks,
                        &sub_prefs,
                        self.settings.prefer_sdh,
                    ) {
                        mpv.set_subtitle_track(Some(track.id));
                    }
                } else {
                    mpv.set_subtitle_track(None);
                }
            }
            SubtitleMode::Always => {
                if let Some(track) = pick_subtitle_track(
                    &self.tracks,
                    &sub_prefs,
                    self.settings.prefer_sdh,
                ) {
                    mpv.set_subtitle_track(Some(track.id));
                }
            }
            SubtitleMode::ForcedOnly => {
                if let Some(track) = self.tracks.iter().find(|t| {
                    return t.kind == TrackKind::Sub
                        && t.title.to_ascii_lowercase().contains("forced");
                }) {
                    mpv.set_subtitle_track(Some(track.id));
                } else {
                    mpv.set_subtitle_track(None);
                }
            }
        }
    }

    fn active_skip_segment(&self) -> Option<&MediaSegment> {
        let pos = Duration::from_secs_f64(self.position.max(0.0));
        return self
            .segments
            .iter()
            .find(|seg| return seg.kind.is_skip_candidate() && pos >= seg.start && pos < seg.end);
    }

    fn handle_segments(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.settings.skip_intros != SkipMode::Auto {
            return;
        }
        let Some(seg) = self.active_skip_segment().cloned() else {
            return;
        };
        if self.skipped_segments.iter().any(|id| return id == &seg.id) {
            return;
        }
        self.skipped_segments.push(seg.id.clone());
        let restore_pos = self.position;
        if let Some(mpv) = &mut self.mpv {
            mpv.seek_absolute(seg.end.as_secs_f64());
        }
        self.position = seg.end.as_secs_f64();
        self.auto_skip_undo = Some(UndoSkip {
            kind: seg.kind,
            restore_pos,
            expires: now + UNDO_LIFETIME,
        });
        cx.notify();
    }

    fn skip_active_segment(&mut self, cx: &mut Context<Self>) {
        let Some(seg) = self.active_skip_segment().cloned() else {
            return;
        };
        self.skipped_segments.push(seg.id.clone());
        if let Some(mpv) = &mut self.mpv {
            mpv.seek_absolute(seg.end.as_secs_f64());
        }
        self.position = seg.end.as_secs_f64();
        self.report_progress_bg();
        cx.notify();
    }

    fn wake_controls(&mut self) {
        self.controls_visible = true;
        self.last_input = Instant::now();
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(mpv) = &mut self.mpv {
            self.paused = mpv.toggle_pause();
        } else {
            self.paused = !self.paused;
        }
        self.wake_controls();
        self.report_progress_bg();
        cx.notify();
    }

    fn seek_by(&mut self, delta: f64, show_osd: bool, cx: &mut Context<Self>) {
        if let Some(mpv) = &mut self.mpv {
            mpv.seek_relative(delta);
        }
        self.position = (self.position + delta).max(0.0);
        if self.duration > 0.0 {
            self.position = self.position.min(self.duration);
        }
        if show_osd {
            let (label, forward) = format_seek_osd(delta);
            self.seek_osd = Some(SeekOsd {
                label,
                forward,
                expires: Instant::now() + OSD_LIFETIME,
            });
        }
        self.report_progress_bg();
        cx.notify();
    }

    fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let clamped = if self.duration > 0.0 {
            seconds.clamp(0.0, self.duration)
        } else {
            seconds.max(0.0)
        };
        if let Some(mpv) = &mut self.mpv {
            mpv.seek_absolute(clamped);
        }
        self.position = clamped;
        self.report_progress_bg();
        cx.notify();
    }

    fn set_volume(&mut self, next: f64, show_osd: bool, cx: &mut Context<Self>) {
        let clamped = next.clamp(0.0, 100.0);
        self.volume = clamped;
        if let Some(mpv) = &mut self.mpv {
            mpv.set_volume(clamped);
            if clamped > 0.0 && self.muted {
                self.muted = false;
                mpv.set_muted(false);
            }
        }
        if self.settings.remember_volume {
            let vol_int = clamped.round() as u32;
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::set_setting("default_volume", &vol_int.to_string());
                })
                .detach();
        }
        if show_osd {
            self.volume_osd = Some(VolumeOsd {
                expires: Instant::now() + OSD_LIFETIME,
            });
        }
        cx.notify();
    }

    fn toggle_mute(&mut self, show_osd: bool, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        if let Some(mpv) = &mut self.mpv {
            mpv.set_muted(self.muted);
        }
        if show_osd {
            self.volume_osd = Some(VolumeOsd {
                expires: Instant::now() + OSD_LIFETIME,
            });
        }
        cx.notify();
    }

    fn open_external_subtitle(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let req = ashpd::desktop::file_chooser::OpenFileRequest::default()
                        .title("Select subtitle file")
                        .multiple(false)
                        .send()
                        .await;
                    let response = match req {
                        Ok(req) => match req.response() {
                            Ok(resp) => resp,
                            Err(_) => return None,
                        },
                        Err(_) => return None,
                    };
                    let uri = match response.uris().first() {
                        Some(uri) => uri,
                        None => return None,
                    };
                    let raw = uri.as_str();
                    if let Some(rest) = raw.strip_prefix("file://") {
                        return Some(std::path::PathBuf::from(rest));
                    }
                    return Some(std::path::PathBuf::from(raw));
                })
                .await;
            let Some(path) = picked else {
                return;
            };
            let path_str = path.to_string_lossy().into_owned();
            let _ = this.update(cx, |this, cx| {
                if let Some(mpv) = &mut this.mpv {
                    match mpv.add_external_subtitle(&path_str) {
                        Ok(()) => {
                            this.tracks = mpv.refresh_tracks();
                            Toasts::show(ToastKind::Success, t!("player-external-sub-loaded"), cx);
                        }
                        Err(err) => {
                            Toasts::with_detail(
                                ToastKind::Failed,
                                t!("player-external-sub-failed"),
                                err.to_string(),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn ensure_trickplay_tile(&mut self, tile_index: u32, info: &TrickplayInfo, cx: &mut Context<Self>) {
        let Some(item) = self.queue.current() else {
            return;
        };
        let key = (item.id.clone(), tile_index);
        if self.trickplay_tiles.contains_key(&key)
            || self.trickplay_fetching.iter().any(|k| return k == &key)
        {
            return;
        }
        self.trickplay_fetching.push(key.clone());
        let session = self.session.clone();
        let item_id = item.id.clone();
        let width = info.width;
        cx.spawn(async move |this, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    let bytes = match jellyfin::trickplay_tile(&session, &item_id, width, tile_index) {
                        Ok(bytes) => bytes,
                        Err(_) => return None,
                    };
                    return image::load_from_memory(&bytes)
                        .ok()
                        .map(|img| return Arc::new(img.to_rgba8()));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.trickplay_fetching.retain(|k| return k != &key);
                if let Some(sheet) = decoded {
                    this.trickplay_tiles.insert(key, sheet);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn hover_thumbnail(&mut self, hover_secs: f64, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let info = self.info.as_ref()?.trickplay.clone()?;
        let item_id = self.queue.current()?.id.clone();
        let (tile, col, row) = info.tile_coords(Duration::from_secs_f64(hover_secs.max(0.0)))?;
        let key = (item_id, tile);
        let sheet = match self.trickplay_tiles.get(&key) {
            Some(sheet) => sheet.clone(),
            None => {
                self.ensure_trickplay_tile(tile, &info, cx);
                return None;
            }
        };
        if let Some((cached_tile, cached_cell, ref img)) = self.trickplay_preview
            && cached_tile == tile
            && cached_cell == row * info.tile_width + col
        {
            return Some(img.clone());
        }
        let x = col * info.width;
        let y = row * info.height;
        if x + info.width > sheet.width() || y + info.height > sheet.height() {
            return None;
        }
        let cropped = imageops::crop_imm(&*sheet, x, y, info.width, info.height).to_image();
        let render = Arc::new(RenderImage::new(vec![Frame::new(cropped)]));
        self.trickplay_preview = Some((tile, row * info.tile_width + col, render.clone()));
        return Some(render);
    }

    fn report_playing_bg(&self) {
        let (Some(item_id), Some(info)) = (self.active_item_id.clone(), &self.info) else {
            return;
        };
        let session = self.session.clone();
        let ms_id = info.media_source_id.clone();
        let ps_id = info.play_session_id.clone();
        let pos = Duration::from_secs_f64(self.position.max(0.0));
        let paused = self.paused;
        let muted = self.muted;
        let vol = self.volume.round() as u32;
        std::thread::spawn(move || {
            jellyfin::report_playing(&session, &item_id, &ms_id, &ps_id, pos, paused, muted, vol);
        });
    }

    fn report_progress_bg(&self) {
        if !self.reported_start {
            return;
        }
        let (Some(item_id), Some(info)) = (self.active_item_id.clone(), &self.info) else {
            return;
        };
        let session = self.session.clone();
        let ms_id = info.media_source_id.clone();
        let ps_id = info.play_session_id.clone();
        let pos = Duration::from_secs_f64(self.position.max(0.0));
        let paused = self.paused;
        let muted = self.muted;
        let vol = self.volume.round() as u32;
        std::thread::spawn(move || {
            jellyfin::report_progress(&session, &item_id, &ms_id, &ps_id, pos, paused, muted, vol);
        });
    }

    fn report_stopped_bg(&self) {
        if !self.reported_start {
            return;
        }
        let (Some(item_id), Some(info)) = (self.active_item_id.clone(), &self.info) else {
            return;
        };
        let session = self.session.clone();
        let ms_id = info.media_source_id.clone();
        let ps_id = info.play_session_id.clone();
        let pos = Duration::from_secs_f64(self.position.max(0.0));
        std::thread::spawn(move || {
            jellyfin::report_stopped(&session, &item_id, &ms_id, &ps_id, pos);
        });
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let short = f64::from(self.settings.seek_short_secs.max(1));
        let long = f64::from(self.settings.seek_long_secs.max(1));
        let vol_step = f64::from(self.settings.volume_step.max(1));
        let shift = event.keystroke.modifiers.shift;

        match event.keystroke.key.as_str() {
            "space" | "k" => {
                self.toggle_pause(cx);
                cx.stop_propagation();
            }
            "left" => {
                let delta = if shift { -long } else { -short };
                self.seek_by(delta, !self.controls_visible || shift, cx);
                cx.stop_propagation();
            }
            "right" => {
                let delta = if shift { long } else { short };
                self.seek_by(delta, !self.controls_visible || shift, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.set_volume(self.volume + vol_step, !self.controls_visible, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.set_volume(self.volume - vol_step, !self.controls_visible, cx);
                cx.stop_propagation();
            }
            "m" => {
                self.toggle_mute(!self.controls_visible, cx);
                cx.stop_propagation();
            }
            "f" => {
                self.fullscreen = !self.fullscreen;
                window.toggle_fullscreen();
                cx.stop_propagation();
            }
            "s" => {
                if self.settings.skip_intros != SkipMode::Off {
                    self.skip_active_segment(cx);
                }
                cx.stop_propagation();
            }
            "n" => {
                self.play_next(cx);
                cx.stop_propagation();
            }
            "p" => {
                self.play_prev(cx);
                cx.stop_propagation();
            }
            "escape" => {
                if self.popover != Popover::None {
                    self.popover = Popover::None;
                    self.wake_controls();
                    cx.notify();
                } else if self.queue_open {
                    self.queue_open = false;
                    self.wake_controls();
                    cx.notify();
                } else {
                    self.emit_exit(cx);
                }
                cx.stop_propagation();
            }
            _ => {
                self.wake_controls();
                cx.notify();
            }
        }
    }

    fn volume_icon(&self) -> &'static str {
        if self.muted || self.volume <= 0.5 {
            return "icons/volume-x.svg";
        }
        if self.volume < 50.0 {
            return "icons/volume-1.svg";
        }
        return "icons/volume-2.svg";
    }

    fn title_parts(item: &Item) -> (String, Option<String>) {
        if item.kind == ItemKind::Episode {
            let show = item.series.clone().unwrap_or_else(|| return item.name.clone());
            let mut parts = Vec::new();
            if let (Some(s), Some(e)) = (item.season, item.episode) {
                parts.push(t!("card-episode", season = s, episode = e).to_string());
            }
            parts.push(item.name.clone());
            return (show, Some(parts.join(" · ")));
        }
        let sub = item.year.map(|y| return y.to_string());
        return (item.name.clone(), sub);
    }

    fn top_bar(&self, item: &Item, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, subtitle) = Self::title_parts(item);
        let status_label = self.info.as_ref().map(|info| {
            let mode = match info.is_direct_play {
                true => t!("player-direct-play"),
                false => t!("player-transcode"),
            };
            let mut bits = vec![mode.to_string()];
            if let Some(h) = info.height {
                bits.push(match h {
                    2000.. => "4K".to_owned(),
                    1000.. => "1080p".to_owned(),
                    700.. => "720p".to_owned(),
                    _ => format!("{h}p"),
                });
            }
            if let Some(dr) = &info.dynamic_range {
                bits.push(dr.clone());
            }
            if let Some(mpv_info) = &self.info {
                let _ = mpv_info;
            }
            let hw = hwdec_label(self.hwdec);
            if self.hwdec != HwDec::Off {
                bits.push(hw.to_owned());
            }
            return (info.is_direct_play, bits.join(" · "));
        });

        return div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .px(px(28.0))
            .pt(px(22.0))
            .pb(px(56.0))
            .bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(Hsla::black().opacity(0.75), 0.0),
                gpui::linear_color_stop(Hsla::transparent_black(), 1.0),
            ))
            .flex()
            .items_center()
            .gap_4()
            .child(
                Button::new("player-back")
                    .ghost()
                    .w(px(38.0))
                    .h(px(38.0))
                    .rounded_full()
                    .fill(rgb(0x181825).opacity(0.65).into(), theme.secondary_hover)
                    .icon("icons/chevron-left.svg")
                    .name(t!("player-back"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.emit_exit(cx);
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        Label::new(title)
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::white()),
                    )
                    .when_some(subtitle, |this, sub| {
                        return this.child(
                            Label::new(sub)
                                .text_size(theme.text(Text::Label))
                                .text_color(gpui::white().opacity(0.78)),
                        );
                    }),
            )
            .child(div().flex_1())
            .when_some(status_label, |this, (is_direct, text)| {
                return this.child(
                    div()
                        .h(px(28.0))
                        .px(px(12.0))
                        .rounded_full()
                        .bg(rgb(0x181825).opacity(0.65))
                        .border_1()
                        .border_color(gpui::white().opacity(0.12))
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            div()
                                .size(px(7.0))
                                .rounded_full()
                                .bg(match is_direct {
                                    true => theme.status_success,
                                    false => theme.status_warning,
                                }),
                        )
                        .child(
                            Label::new(text)
                                .text_size(theme.text(Text::Small))
                                .text_color(gpui::white().opacity(0.85)),
                        ),
                );
            })
            .child(
                Button::new("player-stats-toggle")
                    .ghost()
                    .w(px(36.0))
                    .h(px(36.0))
                    .rounded_full()
                    .fill(
                        match self.show_stats {
                            true => gpui::white().opacity(0.18),
                            false => rgb(0x181825).opacity(0.65).into(),
                        },
                        theme.secondary_hover,
                    )
                    .icon("icons/info.svg")
                    .name(t!("player-stats"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.show_stats = !this.show_stats;
                        this.wake_controls();
                        cx.notify();
                    })),
            );
    }

    fn dock(&mut self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let elapsed = format_clock(self.position);
        let remaining = if self.duration > self.position {
            format!("−{}", format_clock(self.duration - self.position))
        } else {
            "−0:00".to_owned()
        };
        let progress = if self.duration > 0.0 {
            (self.position / self.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let buffered = if self.duration > 0.0 {
            (self.cache_time / self.duration).clamp(progress as f64, 1.0) as f32
        } else {
            progress
        };

        let hover_preview = self.hover_fraction.and_then(|frac| {
            if self.duration <= 0.0 {
                return None;
            }
            let hover_secs = f64::from(frac) * self.duration;
            let chapter = self.info.as_ref().and_then(|info| {
                return info
                    .chapters
                    .iter()
                    .rev()
                    .find(|c| return c.start.as_secs_f64() <= hover_secs)
                    .map(|c| return c.name.clone());
            });
            let thumb = self.hover_thumbnail(hover_secs, cx);
            return Some((frac, hover_secs, chapter, thumb));
        });

        let segments = self.segments.clone();
        let chapters = self
            .info
            .as_ref()
            .map(|i| return i.chapters.clone())
            .unwrap_or_default();
        let dur = self.duration;
        let short_secs = self.settings.seek_short_secs.max(1);
        let has_prev = self.queue.has_prev();
        let has_next = self.queue.has_next();
        let speed_label = format_speed(self.speed);
        let vol_pct = (self.volume.round() as u32).clamp(0, 100);
        let vol_frac = if self.muted {
            0.0
        } else {
            (self.volume / 100.0).clamp(0.0, 1.0) as f32
        };

        return div()
            .absolute()
            .left(px(DOCK_PAD))
            .right(px(DOCK_PAD))
            .bottom(px(DOCK_PAD))
            .rounded(px(16.0))
            .bg(theme.sidebar.opacity(0.68))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.12))
            .px(px(20.0))
            .pt(px(14.0))
            .pb(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        Label::new(elapsed)
                            .text_size(theme.text(Text::Small))
                            .text_color(gpui::white().opacity(0.75)),
                    )
                    .child(
                        div()
                            .id("player-seek-track")
                            .relative()
                            .flex_1()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if !hovered && !this.dragging_seek && this.hover_fraction.is_some() {
                                    this.hover_fraction = None;
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                    this.dragging_seek = true;
                                    this.wake_controls();
                                    this.seek_from_x(event.position.x, true, cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                                this.wake_controls();
                                if this.dragging_seek {
                                    this.seek_from_x(event.position.x, false, cx);
                                    return;
                                }
                                if let Some(bounds) = this.seek_bounds {
                                    let w = f32::from(bounds.size.width).max(1.0);
                                    let rel = (f32::from(event.position.x - bounds.origin.x) / w)
                                        .clamp(0.0, 1.0);
                                    this.hover_fraction = Some(rel);
                                    cx.notify();
                                }
                            }))
                            .child({
                                let weak = cx.weak_entity();
                                gpui::canvas(
                                    move |bounds, _, cx| {
                                        let _ = weak.update(cx, |this, _| {
                                            this.seek_bounds = Some(bounds);
                                        });
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0()
                            })
                            // Seek track base
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(SEEK_HEIGHT))
                                    .rounded_full()
                                    .bg(gpui::white().opacity(0.18))
                                    // Segment tints (always visible even when skip is Off)
                                    .when(dur > 0.0, |this| {
                                        return this.children(
                                            segments
                                                .iter()
                                                .filter(|s| return s.kind.is_skip_candidate())
                                                .map(|seg| {
                                                    let left = (seg.start.as_secs_f64() / dur)
                                                        .clamp(0.0, 1.0)
                                                        as f32;
                                                    let right = (seg.end.as_secs_f64() / dur)
                                                        .clamp(0.0, 1.0)
                                                        as f32;
                                                    let width = (right - left).max(0.004);
                                                    return div()
                                                        .absolute()
                                                        .top(px(-2.0))
                                                        .bottom(px(-2.0))
                                                        .left(gpui::relative(left))
                                                        .w(gpui::relative(width))
                                                        .rounded(px(3.0))
                                                        .bg(theme.primary.opacity(0.30))
                                                        .border_1()
                                                        .border_color(theme.primary.opacity(0.55));
                                                }),
                                        );
                                    })
                                    // Chapter ticks
                                    .when(dur > 0.0, |this| {
                                        return this.children(chapters.iter().filter_map(|c| {
                                            let frac = (c.start.as_secs_f64() / dur) as f32;
                                            if frac <= 0.005 || frac >= 0.995 {
                                                return None;
                                            }
                                            return Some(
                                                div()
                                                    .absolute()
                                                    .top_0()
                                                    .bottom_0()
                                                    .left(gpui::relative(frac))
                                                    .w(px(2.0))
                                                    .bg(theme.sidebar),
                                            );
                                        }));
                                    })
                                    // Buffered range
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .left_0()
                                            .w(gpui::relative(buffered))
                                            .rounded_full()
                                            .bg(gpui::white().opacity(0.28)),
                                    )
                                    // Played fill
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .left_0()
                                            .w(gpui::relative(progress))
                                            .rounded_full()
                                            .bg(theme.primary),
                                    )
                                    // Scrub knob
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(-4.5))
                                            .left(gpui::relative(progress))
                                            .ml(px(-7.5))
                                            .size(px(15.0))
                                            .rounded_full()
                                            .bg(theme.primary),
                                    ),
                            )
                            // Hover preview card
                            .when_some(hover_preview, |this, (frac, secs, chapter, thumb)| {
                                let clamped = frac.clamp(0.08, 0.92);
                                return this.child(
                                    div()
                                        .absolute()
                                        .bottom(px(26.0))
                                        .left(gpui::relative(clamped))
                                        .ml(px(-90.0))
                                        .w(px(180.0))
                                        .rounded(px(10.0))
                                        .overflow_hidden()
                                        .bg(theme.sidebar.opacity(0.76))
                                        .when(ui::blurring(cx), |this| {
                                            return this
                                                .backdrop_blur(PLAYER_BLUR)
                                                .backdrop_saturate(PLAYER_SATURATE);
                                        })
                                        .border_1()
                                        .border_color(gpui::white().opacity(0.14))
                                        .shadow_lg()
                                        .when_some(thumb, |card, image| {
                                            return card.child(
                                                img(image)
                                                    .w_full()
                                                    .h(px(101.0))
                                                    .object_fit(gpui::ObjectFit::Cover),
                                            );
                                        })
                                        .child(
                                            div().px(px(10.0)).py(px(6.0)).child(
                                                Label::new(match chapter {
                                                    Some(name) => {
                                                        format!("{} · {name}", format_clock(secs))
                                                    }
                                                    None => format_clock(secs),
                                                })
                                                .text_size(theme.text(Text::Small))
                                                .text_color(gpui::white()),
                                            ),
                                        ),
                                );
                            }),
                    )
                    .child(
                        Label::new(remaining)
                            .text_size(theme.text(Text::Small))
                            .text_color(gpui::white().opacity(0.75)),
                    ),
            )
            // Controls row
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    // Left: Volume
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new("player-mute")
                                    .ghost()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_full()
                                    .icon(self.volume_icon())
                                    .name(t!("player-volume"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.toggle_mute(false, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("player-volume-track")
                                    .relative()
                                    .w(px(VOL_WIDTH))
                                    .h(px(28.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                            this.dragging_volume = true;
                                            this.wake_controls();
                                            this.volume_from_x(event.position.x, false, cx);
                                            cx.stop_propagation();
                                        }),
                                    )
                                    .child({
                                        let weak = cx.weak_entity();
                                        gpui::canvas(
                                            move |bounds, _, cx| {
                                                let _ = weak.update(cx, |this, _| {
                                                    this.vol_bounds = Some(bounds);
                                                });
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .inset_0()
                                    })
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(4.0))
                                            .rounded_full()
                                            .bg(gpui::white().opacity(0.22))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top_0()
                                                    .bottom_0()
                                                    .left_0()
                                                    .w(gpui::relative(vol_frac))
                                                    .rounded_full()
                                                    .bg(gpui::white()),
                                            ),
                                    ),
                            )
                            .child(
                                Label::new(format!("{vol_pct}%"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(gpui::white().opacity(0.65)),
                            ),
                    )
                    // Center: Transport
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("player-prev")
                                    .ghost()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .disabled(!has_prev)
                                    .icon("icons/skip-back.svg")
                                    .name(t!("player-previous"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.play_prev(cx);
                                    })),
                            )
                            .child(
                                Button::new("player-seek-back")
                                    .ghost()
                                    .h(px(36.0))
                                    .px(px(10.0))
                                    .rounded_full()
                                    .label(format!("−{short_secs}"))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.seek_by(-f64::from(short_secs), false, cx);
                                    })),
                            )
                            .child(
                                Button::new("player-play-pause")
                                    .primary()
                                    .w(px(44.0))
                                    .h(px(44.0))
                                    .rounded_full()
                                    .icon(match self.paused {
                                        true => "icons/play-filled.svg",
                                        false => "icons/pause-filled.svg",
                                    })
                                    .name(match self.paused {
                                        true => t!("player-play"),
                                        false => t!("player-pause"),
                                    })
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.toggle_pause(cx);
                                    })),
                            )
                            .child(
                                Button::new("player-seek-forward")
                                    .ghost()
                                    .h(px(36.0))
                                    .px(px(10.0))
                                    .rounded_full()
                                    .label(format!("+{short_secs}"))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.seek_by(f64::from(short_secs), false, cx);
                                    })),
                            )
                            .child(
                                Button::new("player-next")
                                    .ghost()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .disabled(!has_next)
                                    .icon("icons/skip-forward.svg")
                                    .name(t!("player-next"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.play_next(cx);
                                    })),
                            ),
                    )
                    // Right: Speed, Audio, CC, Settings, Queue, Fullscreen
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(4.0))
                            .child(
                                Button::new("player-speed-btn")
                                    .ghost()
                                    .h(px(34.0))
                                    .px(px(8.0))
                                    .rounded_full()
                                    .label(speed_label)
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.popover = match this.popover {
                                            Popover::Playback => Popover::None,
                                            _ => Popover::Playback,
                                        };
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("player-audio-btn")
                                    .ghost()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_full()
                                    .fill(
                                        match self.popover {
                                            Popover::Tracks(TrackTab::Audio) => {
                                                gpui::white().opacity(0.16)
                                            }
                                            _ => Hsla::transparent_black(),
                                        },
                                        theme.secondary_hover,
                                    )
                                    .icon("icons/music.svg")
                                    .name(t!("player-audio-tab"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.popover = match this.popover {
                                            Popover::Tracks(TrackTab::Audio) => Popover::None,
                                            _ => Popover::Tracks(TrackTab::Audio),
                                        };
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("player-sub-btn")
                                    .ghost()
                                    .h(px(34.0))
                                    .px(px(8.0))
                                    .rounded_full()
                                    .fill(
                                        match self.popover {
                                            Popover::Tracks(TrackTab::Subtitles) => {
                                                gpui::white().opacity(0.16)
                                            }
                                            _ => Hsla::transparent_black(),
                                        },
                                        theme.secondary_hover,
                                    )
                                    .label("CC")
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.popover = match this.popover {
                                            Popover::Tracks(TrackTab::Subtitles) => Popover::None,
                                            _ => Popover::Tracks(TrackTab::Subtitles),
                                        };
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("player-settings-btn")
                                    .ghost()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_full()
                                    .fill(
                                        match self.popover {
                                            Popover::Playback => gpui::white().opacity(0.16),
                                            _ => Hsla::transparent_black(),
                                        },
                                        theme.secondary_hover,
                                    )
                                    .icon("icons/settings.svg")
                                    .name(t!("player-settings"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.popover = match this.popover {
                                            Popover::Playback => Popover::None,
                                            _ => Popover::Playback,
                                        };
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("player-queue-btn")
                                    .ghost()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_full()
                                    .fill(
                                        match self.queue_open {
                                            true => gpui::white().opacity(0.16),
                                            false => Hsla::transparent_black(),
                                        },
                                        theme.secondary_hover,
                                    )
                                    .icon("icons/list.svg")
                                    .name(t!("player-queue-heading"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.queue_open = !this.queue_open;
                                        if this.queue_open {
                                            this.popover = Popover::None;
                                        }
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("player-fullscreen-btn")
                                    .ghost()
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded_full()
                                    .icon(match self.fullscreen {
                                        true => "icons/minimize.svg",
                                        false => "icons/maximize.svg",
                                    })
                                    .name(t!("player-fullscreen"))
                                    .on_click(cx.listener(|this, _event, window, cx| {
                                        this.fullscreen = !this.fullscreen;
                                        window.toggle_fullscreen();
                                        this.wake_controls();
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
    }

    fn tracks_popover(
        &self,
        tab: TrackTab,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        let tab_options = [
            (TrackTab::Audio, t!("player-audio-tab")),
            (TrackTab::Subtitles, t!("player-subtitles-tab")),
        ];
        let mut body = div().flex().flex_col().gap(px(2.0));

        match tab {
            TrackTab::Audio => {
                let audio_tracks: Vec<TrackInfo> = self
                    .tracks
                    .iter()
                    .filter(|t| return t.kind == TrackKind::Audio)
                    .cloned()
                    .collect();
                for track in audio_tracks {
                    let id = track.id;
                    let selected = track.selected;
                    let mut label = if !track.title.is_empty() {
                        track.title.clone()
                    } else if let Some(lang) = &track.lang {
                        lang.clone()
                    } else {
                        format!("Track {id}")
                    };
                    if let Some(ch) = track.channels {
                        label.push_str(&format!(" · {ch}ch"));
                    }
                    body = body.child(
                        Button::new(SharedString::from(format!("player-audio-{id}")))
                            .ghost()
                            .w_full()
                            .justify_between()
                            .fill(
                                match selected {
                                    true => gpui::white().opacity(0.10),
                                    false => Hsla::transparent_black(),
                                },
                                theme.secondary_hover,
                            )
                            .label(label)
                            .when(selected, |b| return b.trailing("icons/check.svg"))
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                if let Some(mpv) = &mut this.mpv {
                                    mpv.set_audio_track(Some(id));
                                    this.tracks = mpv.refresh_tracks();
                                }
                                cx.notify();
                            })),
                    );
                }
            }
            TrackTab::Subtitles => {
                let sub_tracks: Vec<TrackInfo> = self
                    .tracks
                    .iter()
                    .filter(|t| return t.kind == TrackKind::Sub)
                    .cloned()
                    .collect();
                let none_selected = sub_tracks.iter().all(|t| return !t.selected);
                body = body.child(
                    Button::new("player-sub-off")
                        .ghost()
                        .w_full()
                        .justify_between()
                        .fill(
                            match none_selected {
                                true => gpui::white().opacity(0.10),
                                false => Hsla::transparent_black(),
                            },
                            theme.secondary_hover,
                        )
                        .label(t!("player-off"))
                        .when(none_selected, |b| return b.trailing("icons/check.svg"))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            if let Some(mpv) = &mut this.mpv {
                                mpv.set_subtitle_track(None);
                                this.tracks = mpv.refresh_tracks();
                            }
                            cx.notify();
                        })),
                );
                for track in sub_tracks {
                    let id = track.id;
                    let selected = track.selected;
                    let label = if !track.title.is_empty() {
                        track.title.clone()
                    } else if let Some(lang) = &track.lang {
                        lang.clone()
                    } else {
                        format!("Subtitle {id}")
                    };
                    body = body.child(
                        Button::new(SharedString::from(format!("player-sub-{id}")))
                            .ghost()
                            .w_full()
                            .justify_between()
                            .fill(
                                match selected {
                                    true => gpui::white().opacity(0.10),
                                    false => Hsla::transparent_black(),
                                },
                                theme.secondary_hover,
                            )
                            .label(label)
                            .when(selected, |b| return b.trailing("icons/check.svg"))
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                if let Some(mpv) = &mut this.mpv {
                                    mpv.set_subtitle_track(Some(id));
                                    this.tracks = mpv.refresh_tracks();
                                }
                                cx.notify();
                            })),
                    );
                }
                let step = f64::from(self.settings.subtitle_delay_step_ms.max(50)) / 1000.0;
                body = body
                    .child(div().h(px(1.0)).my(px(6.0)).bg(gpui::white().opacity(0.10)))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(Label::new(t!("player-sub-delay")).text_size(theme.text(Text::Small)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        Button::new("player-sub-delay-down")
                                            .ghost()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded_full()
                                            .icon("icons/minus.svg")
                                            .name(t!("player-sub-delay"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.sub_delay -= step;
                                                if let Some(mpv) = &mut this.mpv {
                                                    mpv.set_subtitle_delay(this.sub_delay);
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Label::new(format!("{:.2} s", self.sub_delay))
                                            .text_size(theme.text(Text::Small)),
                                    )
                                    .child(
                                        Button::new("player-sub-delay-up")
                                            .ghost()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded_full()
                                            .icon("icons/plus.svg")
                                            .name(t!("player-sub-delay"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.sub_delay += step;
                                                if let Some(mpv) = &mut this.mpv {
                                                    mpv.set_subtitle_delay(this.sub_delay);
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(Label::new(t!("player-sub-size")).text_size(theme.text(Text::Small)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        Button::new("player-sub-scale-down")
                                            .ghost()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded_full()
                                            .icon("icons/minus.svg")
                                            .name(t!("player-sub-size"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sub_scale = (this.sub_scale - 0.1).max(0.5);
                                                if let Some(mpv) = &mut this.mpv {
                                                    mpv.set_subtitle_scale(this.sub_scale);
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Label::new(format!("{}%", (self.sub_scale * 100.0).round()))
                                            .text_size(theme.text(Text::Small)),
                                    )
                                    .child(
                                        Button::new("player-sub-scale-up")
                                            .ghost()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded_full()
                                            .icon("icons/plus.svg")
                                            .name(t!("player-sub-size"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sub_scale = (this.sub_scale + 0.1).min(2.5);
                                                if let Some(mpv) = &mut this.mpv {
                                                    mpv.set_subtitle_scale(this.sub_scale);
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(div().h(px(1.0)).my(px(6.0)).bg(gpui::white().opacity(0.10)))
                    .child(
                        Button::new("player-load-ext-sub")
                            .ghost()
                            .w_full()
                            .justify_start()
                            .label(t!("player-load-external-sub"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_external_subtitle(cx);
                            })),
                    )
                    .child(
                        div().px(px(8.0)).pt(px(4.0)).child(
                            Label::new(t!("player-sub-settings-hint"))
                                .text_size(theme.text(Text::Tiny))
                                .text_color(theme.muted_foreground),
                        ),
                    );
            }
        }

        return div()
            .absolute()
            .right(px(DOCK_PAD))
            .bottom(px(136.0))
            .w(px(POPOVER_WIDTH))
            .p(px(10.0))
            .rounded(px(14.0))
            .bg(theme.sidebar.opacity(0.74))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.14))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(TabBar::segmented(
                "player-tracks-tab",
                tab_options,
                tab,
                move |next, _, cx| {
                    let next = *next;
                    let _ = weak.update(cx, |this, cx| {
                        this.popover = Popover::Tracks(next);
                        cx.notify();
                    });
                },
            ))
            .child(body)
            .into_any_element();
    }

    fn playback_popover(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        const SPEEDS: [f64; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
        return div()
            .absolute()
            .right(px(DOCK_PAD))
            .bottom(px(136.0))
            .w(px(POPOVER_WIDTH))
            .p(px(12.0))
            .rounded(px(14.0))
            .bg(theme.sidebar.opacity(0.74))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.14))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                Label::new(t!("player-speed-heading"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div().flex().flex_wrap().gap(px(6.0)).children(
                    SPEEDS.into_iter().map(|spd| {
                        let active = (self.speed - spd).abs() < 0.01;
                        return Button::new(SharedString::from(format!("player-spd-{spd}")))
                            .h(px(30.0))
                            .px(px(10.0))
                            .rounded_full()
                            .fill(
                                match active {
                                    true => theme.primary,
                                    false => theme.secondary,
                                },
                                theme.secondary_hover,
                            )
                            .tint(match active {
                                true => theme.primary_foreground,
                                false => theme.foreground,
                            })
                            .label(format_speed(spd))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.speed = spd;
                                if let Some(mpv) = &mut this.mpv {
                                    mpv.set_speed(spd);
                                }
                                cx.notify();
                            }));
                    }),
                ),
            )
            .child(div().h(px(1.0)).bg(gpui::white().opacity(0.10)))
            .child(
                Label::new(t!("player-quality-heading"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div().flex().flex_col().gap(px(2.0)).children(
                    QualityOverride::ALL.into_iter().map(|q| {
                        let active = self.quality == q;
                        let label = match q.detail() {
                            Some(d) => SharedString::from(format!("{} · {d}", q.label())),
                            None => q.label(),
                        };
                        return Button::new(SharedString::from(format!("player-q-{q:?}")))
                            .ghost()
                            .w_full()
                            .justify_between()
                            .fill(
                                match active {
                                    true => gpui::white().opacity(0.10),
                                    false => Hsla::transparent_black(),
                                },
                                theme.secondary_hover,
                            )
                            .label(label)
                            .when(active, |b| return b.trailing("icons/check.svg"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.reload_quality(q, cx);
                            }));
                    }),
                ),
            )
            .child(div().h(px(1.0)).bg(gpui::white().opacity(0.10)))
            .child(
                Label::new(t!("player-picture-heading"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("player-aspect-btn")
                    .ghost()
                    .w_full()
                    .justify_between()
                    .label(format!("{}: {}", t!("player-aspect-ratio"), self.aspect.label()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.aspect = this.aspect.next();
                        if let Some(mpv) = &mut this.mpv {
                            mpv.set_aspect_override(this.aspect.mpv_value());
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("player-hwdec-btn")
                    .ghost()
                    .w_full()
                    .justify_between()
                    .label(format!("{}: {}", t!("player-hwdec"), hwdec_label(this_hwdec_copy(self.hwdec))))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hwdec = next_hwdec(this.hwdec);
                        if let Some(mpv) = &mut this.mpv {
                            mpv.set_hwdec(hwdec_mpv(this.hwdec));
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(Label::new(t!("player-stats")).text_size(theme.text(Text::Small)))
                    .child(
                        Switch::new("player-stats-switch", self.show_stats)
                            .name(t!("player-stats"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_stats = !this.show_stats;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element();
    }

    fn stats_overlay(&self, theme: &ui::Theme) -> impl IntoElement {
        let info = self.info.as_ref();
        let mode = match info.map(|i| return i.is_direct_play).unwrap_or(true) {
            true => t!("player-direct-play"),
            false => t!("player-transcode"),
        };
        let video = match info {
            Some(i) => {
                let codec = i.video_codec.as_deref().unwrap_or("—");
                let res = match (i.width, i.height) {
                    (Some(w), Some(h)) => format!("{w}×{h}"),
                    _ => String::new(),
                };
                format!("{codec} {res}").trim().to_owned()
            }
            None => "—".to_owned(),
        };
        let audio = match info {
            Some(i) => {
                let codec = i.audio_codec.as_deref().unwrap_or("—");
                let ch = i
                    .audio_channels
                    .map(|c| return format!("{c}ch"))
                    .unwrap_or_default();
                format!("{codec} {ch}").trim().to_owned()
            }
            None => "—".to_owned(),
        };
        let bitrate = info
            .and_then(|i| return i.bitrate)
            .map(|b| return format!("{:.1} Mbps", b as f64 / 1_000_000.0))
            .unwrap_or_else(|| return "—".to_owned());
        let buffer = format!("{:.0} s", (self.cache_time - self.position).max(0.0));

        let stat_row = |k: SharedString, v: String| {
            return div()
                .flex()
                .justify_between()
                .gap_4()
                .child(
                    Label::new(k)
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                )
                .child(
                    Label::new(v)
                        .text_size(theme.text(Text::Small))
                        .text_color(gpui::white()),
                );
        };

        return div()
            .absolute()
            .left(px(28.0))
            .top(px(88.0))
            .w(px(290.0))
            .p(px(14.0))
            .rounded(px(12.0))
            .bg(theme.sidebar.opacity(0.72))
            .when(theme.blur, |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.14))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Label::new(t!("player-stats"))
                    .text_size(theme.text(Text::Small))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(stat_row(t!("player-stats-mode"), mode.to_string()))
            .child(stat_row(t!("player-stats-video"), video))
            .child(stat_row(
                t!("player-stats-decoder"),
                hwdec_label(self.hwdec).to_owned(),
            ))
            .child(stat_row(t!("player-stats-audio"), audio))
            .child(stat_row(t!("player-stats-bitrate"), bitrate))
            .child(stat_row(t!("player-stats-buffer"), buffer));
    }

    fn queue_panel(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.queue.items();
        let current_idx = self.queue.current_index();
        let label = self.queue.label();

        return div()
            .absolute()
            .right(px(DOCK_PAD))
            .top(px(DOCK_PAD))
            .bottom(px(136.0))
            .w(px(QUEUE_WIDTH))
            .rounded(px(16.0))
            .bg(theme.sidebar.opacity(0.74))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.14))
            .shadow_lg()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        Label::new(t!("player-queue-heading"))
                            .text_size(theme.text(Text::Heading))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when_some(label, |this, l| {
                        return this.child(
                            Label::new(l)
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        );
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(
                        Scroller::new("player-queue-scroll", &self.queue_scrollbar)
                            .size_full()
                            .child(
                                div().flex().flex_col().gap(px(4.0)).children(
                                    items.iter().enumerate().map(|(idx, item)| {
                                        let active = idx == current_idx;
                                        let cover = views::image_quality::cover(&self.session, item, 220, cx);
                                        let title = match (item.episode, item.kind) {
                                            (Some(ep), ItemKind::Episode) => {
                                                format!("{ep} · {}", item.name)
                                            }
                                            _ => item.name.clone(),
                                        };
                                        let status = if active {
                                            t!("player-playing").to_string()
                                        } else if idx == current_idx + 1 {
                                            t!("player-queue-next").to_string()
                                        } else if item.played {
                                            t!("player-played").to_string()
                                        } else {
                                            String::new()
                                        };
                                        let rt = item
                                            .runtime
                                            .map(ui::runtime)
                                            .unwrap_or_default();
                                        let sub = match (status.is_empty(), rt.is_empty()) {
                                            (true, true) => String::new(),
                                            (true, false) => rt.to_string(),
                                            (false, true) => status,
                                            (false, false) => format!("{status} · {rt}"),
                                        };
                                        return div()
                                            .id(SharedString::from(format!("player-q-item-{idx}")))
                                            .w_full()
                                            .p(px(8.0))
                                            .rounded(px(10.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(12.0))
                                            .cursor_pointer()
                                            .bg(match active {
                                                true => gpui::white().opacity(0.10),
                                                false => Hsla::transparent_black(),
                                            })
                                            .hover(|s| return s.bg(theme.secondary_hover))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(target) = this.queue.jump_to(idx) {
                                                    let start = start_position(&target, false);
                                                    this.start_item(target, start, cx);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .w(px(96.0))
                                                    .h(px(54.0))
                                                    .flex_none()
                                                    .rounded(px(6.0))
                                                    .overflow_hidden()
                                                    .bg(theme.secondary)
                                                    .child(
                                                        Artwork::new(cover)
                                                            .size(px(96.0))
                                                            .wide(px(54.0))
                                                            .corner_radius(px(6.0)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .child(
                                                        Label::new(title)
                                                            .text_size(theme.text(Text::Small))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .truncate(),
                                                    )
                                                    .when(!sub.is_empty(), |this| {
                                                        return this.child(
                                                            Label::new(sub)
                                                                .text_size(theme.text(Text::Tiny))
                                                                .text_color(theme.muted_foreground),
                                                        );
                                                    }),
                                            );
                                    }),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(gpui::white().opacity(0.10))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        Label::new(t!("player-play-next-auto"))
                            .text_size(theme.text(Text::Small)),
                    )
                    .child(
                        Switch::new("player-auto-next-switch", self.auto_play_next)
                            .name(t!("player-play-next-auto"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.auto_play_next = !this.auto_play_next;
                                cx.notify();
                            })),
                    ),
            );
    }

    fn pause_veil(&self, item: &Item, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, subtitle) = Self::title_parts(item);
        let overview = self
            .info
            .as_ref()
            .and_then(|i| return i.overview.clone())
            .filter(|text| return should_show_overview(text));
        return div()
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.55))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .left(px(56.0))
                    .top(px(180.0))
                    .max_w(px(520.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        Label::new(t!("player-you-are-watching"))
                            .text_size(theme.text(Text::Label))
                            .text_color(gpui::white().opacity(0.75)),
                    )
                    .child(
                        Label::new(item.name.clone())
                            .text_size(px(38.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::white()),
                    )
                    .child(
                        Label::new(match subtitle {
                            Some(s) => format!("{s} · {title}"),
                            None => title,
                        })
                        .text_size(theme.text(Text::Label))
                        .text_color(gpui::white().opacity(0.75)),
                    )
                    .when_some(overview, |this, text| {
                        return this.child(
                            Label::new(text)
                                .text_size(theme.text(Text::Body))
                                .text_color(gpui::white().opacity(0.9)),
                        );
                    }),
            )
            .child(
                Button::new("player-veil-play")
                    .primary()
                    .w(px(88.0))
                    .h(px(88.0))
                    .rounded_full()
                    .icon("icons/play-filled.svg")
                    .name(t!("player-play"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_pause(cx);
                    })),
            );
    }

    fn skip_pill(
        &self,
        kind: SegmentKind,
        remaining_frac: f32,
        progress: f32,
        controls_p: f32,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = match kind {
            SegmentKind::Intro => t!("player-skip-intro"),
            _ => t!("player-skip-credits"),
        };
        let settled_bottom = 44.0 + 98.0 * controls_p;
        let bottom = settled_bottom - 24.0 * (1.0 - progress);
        return div()
            .id("player-skip-pill")
            .absolute()
            .right(px(36.0))
            .bottom(px(bottom))
            .when(progress < 0.995, |this| return this.opacity(progress.clamp(0.0, 1.0)))
            .h(px(46.0))
            .px(px(22.0))
            .rounded_full()
            .bg(theme.sidebar.opacity(0.72))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.16))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(12.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.skip_active_segment(cx);
            }))
            .child(
                svg()
                    .path("icons/skip-forward.svg")
                    .size(px(16.0))
                    .text_color(gpui::white()),
            )
            .child(
                Label::new(label)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::white()),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(gpui::white().opacity(0.25))
                    .text_size(theme.text(Text::Tiny))
                    .text_color(gpui::white().opacity(0.75))
                    .child("S"),
            )
            // Inset inside the pill's flat bottom span (23px matches the 46px pill radius)
            // so the timer line never overflows past the rounded ends.
            .child(
                div()
                    .absolute()
                    .left(px(23.0))
                    .right(px(23.0))
                    .bottom(px(3.0))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(gpui::white().opacity(0.14))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(gpui::relative(remaining_frac.clamp(0.0, 1.0)))
                            .bg(theme.primary),
                    ),
            )
            .into_any_element();
    }

    fn up_next_card(
        &self,
        next: &Item,
        secs: u64,
        progress: f32,
        controls_p: f32,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cover = views::image_quality::cover(&self.session, next, 280, cx);
        let (title, sub) = Self::title_parts(next);
        let settled_bottom = 44.0 + 98.0 * controls_p;
        let bottom = settled_bottom - 28.0 * (1.0 - progress);
        return div()
            .absolute()
            .right(px(36.0))
            .bottom(px(bottom))
            .when(progress < 0.995, |this| return this.opacity(progress.clamp(0.0, 1.0)))
            .w(px(360.0))
            .p(px(14.0))
            .rounded(px(16.0))
            .bg(theme.sidebar.opacity(0.74))
            .when(ui::blurring(cx), |this| {
                return this
                    .backdrop_blur(PLAYER_BLUR)
                    .backdrop_saturate(PLAYER_SATURATE);
            })
            .border_1()
            .border_color(gpui::white().opacity(0.14))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .gap(px(14.0))
                    .child(
                        div()
                            .relative()
                            .w(px(136.0))
                            .h(px(76.0))
                            .flex_none()
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .bg(theme.secondary)
                            .child(
                                Artwork::new(cover)
                                    .size(px(136.0))
                                    .wide(px(76.0))
                                    .corner_radius(px(8.0)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .size(px(38.0))
                                            .rounded_full()
                                            .bg(theme.sidebar.opacity(0.88))
                                            .border_2()
                                            .border_color(theme.primary)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_color(gpui::white())
                                            .font_weight(FontWeight::BOLD)
                                            .child(secs.to_string()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                Label::new(t!("player-up-next-in", seconds = secs))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(title)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .when_some(sub, |this, s| {
                                return this.child(
                                    Label::new(s)
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground)
                                        .truncate(),
                                );
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        Button::new("player-up-next-play")
                            .primary()
                            .flex_1()
                            .label(t!("player-play-now"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.up_next_remaining = None;
                                this.play_next(cx);
                            })),
                    )
                    .child(
                        Button::new("player-up-next-cancel")
                            .outline()
                            .flex_1()
                            .label(t!("player-cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.up_next_remaining = None;
                                this.up_next_cancelled = true;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element();
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        let bounds = window.bounds();
        let vw = (f32::from(bounds.size.width).round() as u32).clamp(320, 3840);
        let vh = (f32::from(bounds.size.height).round() as u32).clamp(180, 2160);
        self.video_size = (vw, vh);
        if let Some(mpv) = &self.mpv {
            mpv.set_viewport(vw, vh);
        }

        let theme = *cx.theme();
        let current_item = self.queue.current().cloned();
        let show_controls = self.controls_visible
            || self.paused
            || self.dragging_seek
            || self.dragging_volume
            || self.popover != Popover::None
            || self.queue_open;

        // Drive spring animations (each lands immediately when reduce_motion is enabled).
        let controls_p = self
            .controls_anim
            .follow(f32::from(show_controls), Springs::RESPONSIVE, 0.005, window, cx)
            .clamp(0.0, 1.0);
        let pause_target = self.paused && !self.queue_open && self.popover == Popover::None;
        let pause_p = self
            .pause_anim
            .follow(f32::from(pause_target), Springs::RESPONSIVE, 0.005, window, cx)
            .clamp(0.0, 1.0);

        let up_next_active = self.up_next_remaining.is_some() && self.queue.next_item().is_some();
        if let (Some(rem), Some(next)) = (self.up_next_remaining, self.queue.next_item()) {
            let secs = rem.ceil().clamp(1.0, UP_NEXT_COUNTDOWN_SECS) as u64;
            self.last_up_next = Some((next.clone(), secs));
        }
        let up_next_p = self
            .up_next_anim
            .follow(f32::from(up_next_active), Springs::UNFOLD, 0.005, window, cx)
            .clamp(0.0, 1.0);

        let skip_active = !up_next_active
            && self.settings.skip_intros == SkipMode::Ask
            && self.active_skip_segment().is_some();
        if skip_active && let Some(seg) = self.active_skip_segment() {
            let total = (seg.end.as_secs_f64() - seg.start.as_secs_f64()).max(0.1);
            let elapsed = (self.position - seg.start.as_secs_f64()).clamp(0.0, total);
            let frac = (1.0 - elapsed / total).clamp(0.0, 1.0) as f32;
            self.last_skip = (seg.kind, frac);
        }
        let skip_p = self
            .skip_anim
            .follow(f32::from(skip_active), Springs::UNFOLD, 0.005, window, cx)
            .clamp(0.0, 1.0);

        let queue_p = self
            .queue_anim
            .follow(f32::from(self.queue_open), Springs::RESPONSIVE, 0.005, window, cx)
            .clamp(0.0, 1.0);

        if self.popover != Popover::None {
            self.last_popover = self.popover;
        }
        let popover_p = self
            .popover_anim
            .follow(
                f32::from(self.popover != Popover::None),
                Springs::RESPONSIVE,
                0.005,
                window,
                cx,
            )
            .clamp(0.0, 1.0);

        if let Some(undo) = &self.auto_skip_undo {
            self.last_undo = Some(undo.clone());
        }
        let undo_p = self
            .undo_anim
            .follow(
                f32::from(self.auto_skip_undo.is_some()),
                Springs::UNFOLD,
                0.005,
                window,
                cx,
            )
            .clamp(0.0, 1.0);

        let vol_osd_p = self
            .vol_osd_anim
            .follow(
                f32::from(self.volume_osd.is_some()),
                Springs::RESPONSIVE,
                0.005,
                window,
                cx,
            )
            .clamp(0.0, 1.0);

        if let Some(osd) = &self.seek_osd {
            self.last_seek_label = osd.label.clone();
            self.last_seek_forward = osd.forward;
        }
        let seek_osd_p = self
            .seek_osd_anim
            .follow(
                f32::from(self.seek_osd.is_some()),
                Springs::RESPONSIVE,
                0.005,
                window,
                cx,
            )
            .clamp(0.0, 1.0);

        let last_skip = self.last_skip;
        let last_up_next = self.last_up_next.clone();
        let last_popover = self.last_popover;
        let last_undo = self.last_undo.clone();
        let last_seek_label = self.last_seek_label.clone();
        let last_seek_forward = self.last_seek_forward;

        return div()
            .id("player-root")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .bg(Hsla::black())
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let was_hidden = !this.controls_visible;
                this.wake_controls();
                if this.dragging_seek {
                    this.seek_from_x(event.position.x, false, cx);
                    return;
                }
                if this.dragging_volume {
                    this.volume_from_x(event.position.x, false, cx);
                    return;
                }
                if this.hover_fraction.is_some() {
                    let still_inside = this
                        .seek_bounds
                        .map(|b| return b.contains(&event.position))
                        .unwrap_or(false);
                    if !still_inside {
                        this.hover_fraction = None;
                        cx.notify();
                        return;
                    }
                }
                if was_hidden {
                    cx.show_cursor();
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    if this.dragging_seek {
                        this.dragging_seek = false;
                        this.seek_from_x(event.position.x, true, cx);
                        let inside = this
                            .seek_bounds
                            .map(|b| return b.contains(&event.position))
                            .unwrap_or(false);
                        if !inside {
                            this.hover_fraction = None;
                        }
                        cx.notify();
                    }
                    if this.dragging_volume {
                        this.dragging_volume = false;
                        this.volume_from_x(event.position.x, true, cx);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    if this.dragging_seek {
                        this.dragging_seek = false;
                        this.seek_from_x(event.position.x, true, cx);
                        this.hover_fraction = None;
                        cx.notify();
                    }
                    if this.dragging_volume {
                        this.dragging_volume = false;
                        this.volume_from_x(event.position.x, true, cx);
                    }
                }),
            )
            // Video frame surface
            .when_some(self.frame.clone(), |this, frame| {
                return this.child(
                    img(frame)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                );
            })
            // Fallback banner if libmpv failed to load or initialize
            .when_some(self.mpv_error.clone(), |this, err| {
                return this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .p(px(20.0))
                                .rounded(theme.radius)
                                .bg(theme.sidebar.opacity(0.9))
                                .border_1()
                                .border_color(theme.danger)
                                .child(Label::new(err).text_color(theme.danger)),
                        ),
                );
            })
            // Loading indicator before stream starts
            .when(self.loading_item && self.frame.is_none() && self.mpv_error.is_none(), |this| {
                return this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Label::new(t!("player-loading"))
                                .text_color(gpui::white().opacity(0.75)),
                        ),
                );
            })
            // Pause veil (fades smoothly under top bar & dock while paused)
            .when(pause_p > 0.01, |this| {
                return this.when_some(current_item.as_ref(), |this, item| {
                    return this.child(
                        div()
                            .absolute()
                            .inset_0()
                            .opacity(pause_p)
                            .child(self.pause_veil(item, &theme, cx)),
                    );
                });
            })
            // Controls (auto-hide smoothly after 3s idle; NO mini progress bar when hidden!)
            .when(controls_p > 0.01, |this| {
                return this
                    .when_some(current_item.as_ref(), |this, item| {
                        return this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(-18.0 * (1.0 - controls_p)))
                                .opacity(controls_p)
                                .child(self.top_bar(item, &theme, cx)),
                        );
                    })
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(-22.0 * (1.0 - controls_p)))
                            .when(controls_p < 0.995, |this| return this.opacity(controls_p))
                            .child(self.dock(&theme, cx)),
                    );
            })
            // Playback stats overlay
            .when(self.show_stats && controls_p > 0.01, |this| {
                return this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .when(controls_p < 0.995, |this| return this.opacity(controls_p))
                        .child(self.stats_overlay(&theme)),
                );
            })
            // Popovers & queue drawer
            .when(popover_p > 0.01 && last_popover != Popover::None, |this| {
                let inner = match last_popover {
                    Popover::Tracks(tab) => self.tracks_popover(tab, &theme, cx),
                    Popover::Playback => self.playback_popover(&theme, cx),
                    Popover::None => div().into_any_element(),
                };
                return this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .mb(px(-18.0 * (1.0 - popover_p)))
                        .when(popover_p < 0.995, |this| return this.opacity(popover_p))
                        .child(inner),
                );
            })
            .when(queue_p > 0.01, |this| {
                return this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .mr(px(-40.0 * (1.0 - queue_p)))
                        .when(queue_p < 0.995, |this| return this.opacity(queue_p))
                        .child(self.queue_panel(&theme, cx)),
                );
            })
            // Interrupts shown EVEN when controls are hidden (animated bottom -> up / up -> down):
            .when(skip_p > 0.01, |this| {
                return this.child(self.skip_pill(
                    last_skip.0,
                    last_skip.1,
                    skip_p,
                    controls_p,
                    &theme,
                    cx,
                ));
            })
            .when(up_next_p > 0.01, |this| {
                return this.when_some(last_up_next.as_ref(), |this, (next, secs)| {
                    return this.child(self.up_next_card(
                        next,
                        *secs,
                        up_next_p,
                        controls_p,
                        &theme,
                        cx,
                    ));
                });
            })
            // Transient OSD pills (volume / seek) when controls are hidden
            .when(vol_osd_p > 0.01, |this| {
                let pct = if self.muted {
                    0.0
                } else {
                    (self.volume / 100.0).clamp(0.0, 1.0) as f32
                };
                return this.child(
                    div()
                        .absolute()
                        .top(px(36.0 - 16.0 * (1.0 - vol_osd_p)))
                        .when(vol_osd_p < 0.995, |this| return this.opacity(vol_osd_p))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .rounded_full()
                                .px(px(20.0))
                                .py(px(10.0))
                                .bg(theme.sidebar.opacity(0.72))
                                .when(ui::blurring(cx), |this| {
                                    return this
                                        .backdrop_blur(PLAYER_BLUR)
                                        .backdrop_saturate(PLAYER_SATURATE);
                                })
                                .border_1()
                                .border_color(gpui::white().opacity(0.14))
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    svg()
                                        .path(self.volume_icon())
                                        .size(px(18.0))
                                        .text_color(gpui::white()),
                                )
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .h(px(5.0))
                                        .rounded_full()
                                        .bg(gpui::white().opacity(0.22))
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(pct))
                                                .rounded_full()
                                                .bg(theme.primary),
                                        ),
                                )
                                .child(
                                    Label::new(format!("{}%", self.volume.round() as u32))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::white()),
                                ),
                        ),
                );
            })
            .when(seek_osd_p > 0.01 && !last_seek_label.is_empty(), |this| {
                return this.child(
                    div()
                        .absolute()
                        .when(last_seek_forward, |this| return this.right(px(84.0)))
                        .when(!last_seek_forward, |this| return this.left(px(84.0)))
                        .when(seek_osd_p < 0.995, |this| return this.opacity(seek_osd_p))
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .rounded_full()
                                .px(px(20.0))
                                .py(px(10.0))
                                .bg(theme.sidebar.opacity(0.72))
                                .when(ui::blurring(cx), |this| {
                                    return this
                                        .backdrop_blur(PLAYER_BLUR)
                                        .backdrop_saturate(PLAYER_SATURATE);
                                })
                                .border_1()
                                .border_color(gpui::white().opacity(0.14))
                                .child(
                                    Label::new(last_seek_label)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::white()),
                                ),
                        ),
                );
            })
            // Automatic skip toast with Undo
            .when(undo_p > 0.01, |this| {
                return this.when_some(last_undo.clone(), |this, undo| {
                    let msg = match undo.kind {
                        SegmentKind::Intro => t!("player-intro-skipped"),
                        _ => t!("player-outro-skipped"),
                    };
                    return this.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(44.0 - 20.0 * (1.0 - undo_p)))
                            .when(undo_p < 0.995, |this| return this.opacity(undo_p))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .rounded(px(14.0))
                                    .pl(px(16.0))
                                    .pr(px(10.0))
                                    .py(px(8.0))
                                    .bg(theme.sidebar.opacity(0.74))
                                    .when(ui::blurring(cx), |this| {
                                        return this
                                            .backdrop_blur(PLAYER_BLUR)
                                            .backdrop_saturate(PLAYER_SATURATE);
                                    })
                                    .border_1()
                                    .border_color(gpui::white().opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .gap(px(14.0))
                                    .child(Label::new(msg).text_color(gpui::white()))
                                    .child(
                                        Button::new("player-undo-skip")
                                            .ghost()
                                            .small()
                                            .tint(theme.primary)
                                            .label(t!("player-undo"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.seek_to(undo.restore_pos, cx);
                                                this.auto_skip_undo = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    );
                });
            });
    }
}

fn hwdec_mpv(hwdec: HwDec) -> &'static str {
    return match hwdec {
        HwDec::Auto => "auto",
        HwDec::Off => "no",
        HwDec::Vaapi => "vaapi",
        HwDec::Nvdec => "nvdec",
        HwDec::Vulkan => "vulkan",
    };
}

fn hwdec_label(hwdec: HwDec) -> &'static str {
    return match hwdec {
        HwDec::Auto => "auto",
        HwDec::Off => "off",
        HwDec::Vaapi => "vaapi",
        HwDec::Nvdec => "nvdec",
        HwDec::Vulkan => "vulkan",
    };
}

fn this_hwdec_copy(hwdec: HwDec) -> HwDec {
    return hwdec;
}

fn next_hwdec(hwdec: HwDec) -> HwDec {
    return match hwdec {
        HwDec::Auto => HwDec::Vaapi,
        HwDec::Vaapi => HwDec::Nvdec,
        HwDec::Nvdec => HwDec::Vulkan,
        HwDec::Vulkan => HwDec::Off,
        HwDec::Off => HwDec::Auto,
    };
}

fn settings_max_bitrate(q: MaxQuality) -> Option<u64> {
    return match q {
        MaxQuality::Auto => None,
        MaxQuality::Uhd4k => Some(40_000_000),
        MaxQuality::Hd1080p => Some(12_000_000),
        MaxQuality::Hd720p => Some(6_000_000),
        MaxQuality::Sd480p => Some(2_000_000),
        MaxQuality::Mbps8 => Some(8_000_000),
        MaxQuality::Mbps4 => Some(4_000_000),
        MaxQuality::Mbps2 => Some(2_000_000),
    };
}

fn subtitle_opts(settings: &Settings) -> SubtitleOptions {
    let color = match settings.subtitle_color {
        SubtitleColor::White => "#FFFFFFFF",
        SubtitleColor::Yellow => "#FFFFE066",
        SubtitleColor::Green => "#FFA6E3A1",
        SubtitleColor::Cyan => "#FF89DCEB",
    }
    .to_owned();
    let edge = match settings.subtitle_edge {
        SubtitleEdge::Outline => "outline",
        SubtitleEdge::Shadow => "shadow",
        SubtitleEdge::None => "none",
    };
    return SubtitleOptions {
        font: settings.subtitle_font.clone(),
        size: (55u32.saturating_mul(settings.subtitle_size.clamp(50, 250))) / 100,
        color,
        edge,
        background_box: settings.subtitle_bg_box,
        vertical_pos: settings.subtitle_position,
        ass_override: settings.use_embedded_ass_style,
    };
}

fn split_langs(raw: &str) -> Vec<String> {
    return raw
        .split([',', ';'])
        .map(|s| return s.trim().to_ascii_lowercase())
        .filter(|s| return !s.is_empty())
        .collect();
}

fn lang_matches(track_lang: &str, pref: &str) -> bool {
    let tl = track_lang.to_ascii_lowercase();
    if tl == pref || tl.starts_with(pref) || pref.starts_with(&tl) {
        return true;
    }
    return matches!(
        (tl.as_str(), pref),
        ("en" | "eng", "en" | "eng" | "english")
            | ("ja" | "jpn", "ja" | "jpn" | "japanese")
            | ("es" | "spa", "es" | "spa" | "spanish")
            | ("fr" | "fre" | "fra", "fr" | "fre" | "fra" | "french")
            | ("de" | "ger" | "deu", "de" | "ger" | "deu" | "german")
    );
}

fn pick_subtitle_track<'a>(
    tracks: &'a [TrackInfo],
    prefs: &[String],
    prefer_sdh: bool,
) -> Option<&'a TrackInfo> {
    let subs: Vec<&TrackInfo> = tracks
        .iter()
        .filter(|t| return t.kind == TrackKind::Sub)
        .collect();
    for pref in prefs {
        let mut matches: Vec<&TrackInfo> = subs
            .iter()
            .copied()
            .filter(|t| return t.lang.as_deref().is_some_and(|l| return lang_matches(l, pref)))
            .collect();
        if !matches.is_empty() {
            if prefer_sdh {
                matches.sort_by_key(|t| {
                    let lower = t.title.to_ascii_lowercase();
                    return if lower.contains("sdh") || !lower.contains("forced") {
                        0
                    } else {
                        1
                    };
                });
            }
            return matches.first().copied();
        }
    }
    return subs.first().copied();
}

fn format_clock(seconds: f64) -> String {
    let secs = seconds.max(0.0).floor() as u64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        return format!("{h}:{m:02}:{s:02}");
    }
    return format!("{m}:{s:02}");
}

fn format_speed(speed: f64) -> String {
    if (speed - speed.round()).abs() < 0.01 {
        return format!("{:.1}×", speed);
    }
    return format!("{speed:.2}×");
}

fn should_show_overview(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    return trimmed.chars().count() <= MAX_OVERVIEW_CHARS
        && trimmed.lines().count() <= MAX_OVERVIEW_LINES;
}

fn convert_mpv_chapters(chapters: &[ChapterInfo]) -> Vec<Chapter> {
    let mut out = Vec::new();
    for ch in chapters {
        let name = ch.title.trim();
        if name.is_empty() || ch.start_secs < 0.0 || !ch.start_secs.is_finite() {
            continue;
        }
        out.push(Chapter {
            name: name.to_owned(),
            start: Duration::from_secs_f64(ch.start_secs),
        });
    }
    return out;
}

fn fallback_segments_from_mpv(
    is_direct_play: bool,
    existing_segments: &[MediaSegment],
    mpv_chapters: &[ChapterInfo],
    run_time: Option<Duration>,
) -> Vec<MediaSegment> {
    if !is_direct_play || !existing_segments.is_empty() || mpv_chapters.is_empty() {
        return Vec::new();
    }
    let converted = convert_mpv_chapters(mpv_chapters);
    return jellyfin::segments_from_chapters(&converted, run_time);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_filter_hides_long_or_multiline_descriptions() {
        assert!(!should_show_overview(""));
        assert!(should_show_overview("A short episode summary."));
        assert!(!should_show_overview("line 1\nline 2\nline 3\nline 4"));
        let long = "a".repeat(MAX_OVERVIEW_CHARS + 1);
        assert!(!should_show_overview(&long));
    }

    #[test]
    fn seek_osd_uses_configured_delta_and_matching_side() {
        assert_eq!(format_seek_osd(-5.0), ("−5 s".to_owned(), false));
        assert_eq!(format_seek_osd(5.0), ("+5 s".to_owned(), true));
        assert_eq!(format_seek_osd(-30.0), ("−30 s".to_owned(), false));
        assert_eq!(format_seek_osd(15.0), ("+15 s".to_owned(), true));
    }

    #[test]
    fn mpv_chapter_fallback_only_runs_for_direct_play_without_segments() {
        let chapters = vec![
            ChapterInfo {
                title: "Prologue".to_owned(),
                start_secs: 0.0,
            },
            ChapterInfo {
                title: "Opening".to_owned(),
                start_secs: 60.0,
            },
            ChapterInfo {
                title: "Episode".to_owned(),
                start_secs: 150.0,
            },
            ChapterInfo {
                title: "Ending".to_owned(),
                start_secs: 1320.0,
            },
        ];
        let rt = Some(Duration::from_secs(1410));

        // Direct play with no server segments populates Intro & Outro.
        let found = fallback_segments_from_mpv(true, &[], &chapters, rt);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, SegmentKind::Intro);
        assert_eq!(found[1].kind, SegmentKind::Outro);

        // Transcoded stream is skipped.
        assert!(fallback_segments_from_mpv(false, &[], &chapters, rt).is_empty());

        // Existing Jellyfin segments are never overridden.
        assert!(fallback_segments_from_mpv(true, &found, &chapters, rt).is_empty());
    }
}
