/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

//! Safe wrapper around `libmpv` using the software render API (`MPV_RENDER_API_TYPE_SW`)
//! on a dedicated render thread so video plays at full frame rate inside GPUI without
//! blocking the UI thread or requiring an OpenGL/Vulkan context handoff.

#[cfg(feature = "mpv")]
mod ffi;

use std::fmt;

/// Kind of elementary stream reported by mpv.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

/// One audio, video, or subtitle track loaded by mpv.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: TrackKind,
    pub title: String,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<u32>,
    pub selected: bool,
    pub external: bool,
}

/// One chapter marker reported by mpv's `chapter-list` property.
#[derive(Clone, Debug, PartialEq)]
pub struct ChapterInfo {
    pub title: String,
    pub start_secs: f64,
}

/// One rendered BGRA video frame ready to hand straight to GPUI without copying.
pub struct RenderedFrame {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// Snapshot of playback telemetry exposed by mpv.
#[derive(Clone, Debug, Default)]
pub struct PlayerSnapshot {
    pub position: f64,
    pub duration: f64,
    pub cache_time: f64,
    pub paused: bool,
    pub eof_reached: bool,
    pub file_loaded: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub hwdec_current: String,
    pub video_codec: Option<String>,
    pub video_width: i64,
    pub video_height: i64,
    pub video_bitrate: Option<i64>,
    pub audio_codec: Option<String>,
    pub audio_channels: i64,
    pub dropped_frames: i64,
    pub tracks: Vec<TrackInfo>,
    pub chapters: Vec<ChapterInfo>,
}

/// Errors produced when initializing or commanding `libmpv`.
#[derive(Clone, Debug)]
pub enum MpvError {
    Init(String),
    Command(String),
}

impl fmt::Display for MpvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        return match self {
            MpvError::Init(msg) => write!(f, "mpv initialization failed: {msg}"),
            MpvError::Command(msg) => write!(f, "mpv command failed: {msg}"),
        };
    }
}

/// Subtitle rendering preferences applied to mpv.
#[derive(Clone, Debug)]
pub struct SubtitleOptions {
    pub font: String,
    pub size: u32,
    pub color: String,
    pub edge: &'static str,
    pub background_box: bool,
    pub vertical_pos: u32,
    pub ass_override: bool,
}

/// Computes the target software-render dimensions: fits inside `(max_w, max_h)` while
/// never upscaling beyond the native `(video_w, video_h)` on the CPU.
pub fn fit_frame_size(video_w: u32, video_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let max_w = max_w.clamp(320, 1920);
    let max_h = max_h.clamp(180, 1080);
    if video_w == 0 || video_h == 0 {
        return (max_w & !1, max_h & !1);
    }
    let scale_w = f64::from(max_w) / f64::from(video_w);
    let scale_h = f64::from(max_h) / f64::from(video_h);
    let scale = scale_w.min(scale_h).min(1.0);
    let w = ((f64::from(video_w) * scale).round() as u32).max(2) & !1;
    let h = ((f64::from(video_h) * scale).round() as u32).max(2) & !1;
    return (w, h);
}

#[cfg(feature = "mpv")]
mod backend {
    use std::ffi::{CStr, CString, c_int, c_void};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::{self, JoinHandle};

    use crate::ffi;
    use crate::{
        ChapterInfo, MpvError, PlayerSnapshot, RenderedFrame, SubtitleOptions, TrackInfo,
        TrackKind, fit_frame_size,
    };

    const OBS_TIME_POS: u64 = 1;
    const OBS_DURATION: u64 = 2;
    const OBS_PAUSE: u64 = 3;
    const OBS_CACHE_END: u64 = 4;
    const OBS_VOLUME: u64 = 5;
    const OBS_MUTE: u64 = 6;
    const OBS_SPEED: u64 = 7;
    const OBS_EOF_REACHED: u64 = 8;

    struct WakeState {
        dirty: bool,
        stop: bool,
        max_w: u32,
        max_h: u32,
        video_w: u32,
        video_h: u32,
    }

    struct RenderShared {
        wake: Mutex<WakeState>,
        cvar: Condvar,
        mailbox: Mutex<Option<RenderedFrame>>,
        recycle: Mutex<Option<Vec<u8>>>,
        has_frame: AtomicBool,
    }

    struct SendRenderPtr(*mut ffi::mpv_render_context);
    unsafe impl Send for SendRenderPtr {}

    unsafe extern "C" fn on_render_update(ctx: *mut c_void) {
        if !ctx.is_null() {
            let shared = unsafe { &*(ctx as *const RenderShared) };
            if let Ok(mut state) = shared.wake.lock() {
                state.dirty = true;
            }
            shared.cvar.notify_one();
        }
    }

    fn run_render_thread(render_ptr: SendRenderPtr, shared: Arc<RenderShared>) {
        let render = render_ptr.0;
        let mut scratch: Vec<u8> = Vec::new();
        loop {
            let (max_w, max_h, video_w, video_h) = {
                let mut state = match shared.wake.lock() {
                    Ok(guard) => guard,
                    Err(_) => break,
                };
                while !state.dirty && !state.stop {
                    state = match shared.cvar.wait(state) {
                        Ok(guard) => guard,
                        Err(_) => return,
                    };
                }
                if state.stop {
                    break;
                }
                state.dirty = false;
                (state.max_w, state.max_h, state.video_w, state.video_h)
            };

            let flags = unsafe { ffi::mpv_render_context_update(render) };
            if flags & ffi::MPV_RENDER_UPDATE_FRAME == 0 {
                continue;
            }

            let (width, height) = fit_frame_size(video_w, video_h, max_w, max_h);
            let stride = (width as usize) * 4;
            let needed = stride * (height as usize);
            if scratch.len() != needed {
                // Prefer reusing a recycled buffer from the UI thread before allocating.
                let recycled = shared
                    .recycle
                    .lock()
                    .ok()
                    .and_then(|mut r| return r.take());
                match recycled {
                    Some(mut buf) => {
                        buf.resize(needed, 0);
                        scratch = buf;
                    }
                    None => {
                        scratch = vec![0u8; needed];
                    }
                }
            }

            let mut size = [width as c_int, height as c_int];
            let mut stride_c = stride;
            let mut block: c_int = 0;
            let mut params = [
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_SW_SIZE,
                    data: size.as_mut_ptr() as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_SW_FORMAT,
                    data: ffi::MPV_SW_FORMAT_BGRA.as_ptr() as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_SW_STRIDE,
                    data: (&mut stride_c) as *mut usize as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_SW_POINTER,
                    data: scratch.as_mut_ptr() as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                    data: (&mut block) as *mut c_int as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let status = unsafe { ffi::mpv_render_context_render(render, params.as_mut_ptr()) };
            if status < 0 {
                continue;
            }

            // Move the rendered buffer into the single-slot mailbox and reclaim any older
            // unconsumed frame buffer straight into `scratch` (zero allocation!).
            let delivered = std::mem::take(&mut scratch);
            if let Ok(mut slot) = shared.mailbox.lock() {
                if let Some(stale) = slot.replace(RenderedFrame {
                    width,
                    height,
                    bytes: delivered,
                }) {
                    scratch = stale.bytes;
                }
                shared.has_frame.store(true, Ordering::Release);
            }
        }

        unsafe {
            ffi::mpv_render_context_set_update_callback(render, None, ptr::null_mut());
            ffi::mpv_render_context_free(render);
        }
    }

    pub struct MpvPlayer {
        handle: *mut ffi::mpv_handle,
        shared: Arc<RenderShared>,
        render_thread: Option<JoinHandle<()>>,
        snapshot: PlayerSnapshot,
        /// Incremented on every `load_url` / `stop` so events from a previous item are ignored.
        load_gen: u64,
        loaded_gen: u64,
    }

    unsafe impl Send for MpvPlayer {}

    impl MpvPlayer {
        pub fn new(hwdec: &str, volume: f64, muted: bool) -> Result<Self, MpvError> {
            let handle = unsafe { ffi::mpv_create() };
            if handle.is_null() {
                return Err(MpvError::Init("mpv_create returned null".to_owned()));
            }
            let set_opt = |name: &str, val: &str| {
                if let (Ok(c_name), Ok(c_val)) = (CString::new(name), CString::new(val)) {
                    unsafe {
                        ffi::mpv_set_option_string(handle, c_name.as_ptr(), c_val.as_ptr());
                    }
                }
            };
            set_opt("vo", "libmpv");
            set_opt("hwdec", hwdec);
            set_opt("hwdec-codecs", "all");
            set_opt("vd-lavc-threads", "0");
            set_opt("sws-fast", "yes");
            set_opt("sws-scaler", "fast-bilinear");
            set_opt("video-sync", "audio");
            set_opt("keep-open", "yes");
            set_opt("idle", "yes");
            set_opt("ytdl", "no");
            set_opt("input-default-bindings", "no");
            set_opt("input-vo-keyboard", "no");
            set_opt("osd-level", "0");
            set_opt("volume-max", "150");
            set_opt("volume", &format!("{volume:.1}"));
            set_opt("mute", if muted { "yes" } else { "no" });

            let status = unsafe { ffi::mpv_initialize(handle) };
            if status < 0 {
                let err = mpv_err(status);
                unsafe { ffi::mpv_terminate_destroy(handle) };
                return Err(MpvError::Init(err));
            }

            let mut render: *mut ffi::mpv_render_context = ptr::null_mut();
            let mut params = [
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_API_TYPE,
                    data: ffi::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
                },
                ffi::mpv_render_param {
                    kind: ffi::MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let r_status =
                unsafe { ffi::mpv_render_context_create(&mut render, handle, params.as_mut_ptr()) };
            if r_status < 0 {
                let err = mpv_err(r_status);
                unsafe { ffi::mpv_terminate_destroy(handle) };
                return Err(MpvError::Init(format!("render context: {err}")));
            }

            let shared = Arc::new(RenderShared {
                wake: Mutex::new(WakeState {
                    dirty: false,
                    stop: false,
                    max_w: 1280,
                    max_h: 720,
                    video_w: 0,
                    video_h: 0,
                }),
                cvar: Condvar::new(),
                mailbox: Mutex::new(None),
                recycle: Mutex::new(None),
                has_frame: AtomicBool::new(false),
            });

            // The Arc pointer stays valid because we join the render thread (which clears the
            // update callback and frees `render`) before `MpvPlayer` finishes dropping.
            let cb_ctx = Arc::as_ptr(&shared) as *mut c_void;
            unsafe {
                ffi::mpv_render_context_set_update_callback(render, Some(on_render_update), cb_ctx);
            }

            let thread_shared = Arc::clone(&shared);
            let render_ptr = SendRenderPtr(render);
            let render_thread = thread::Builder::new()
                .name("mpv-render".to_owned())
                .spawn(move || {
                    run_render_thread(render_ptr, thread_shared);
                })
                .ok();

            let observe = |id: u64, name: &str, fmt: ffi::mpv_format| {
                if let Ok(c_name) = CString::new(name) {
                    unsafe {
                        ffi::mpv_observe_property(handle, id, c_name.as_ptr(), fmt);
                    }
                }
            };
            observe(OBS_TIME_POS, "time-pos", ffi::MPV_FORMAT_DOUBLE);
            observe(OBS_DURATION, "duration", ffi::MPV_FORMAT_DOUBLE);
            observe(OBS_PAUSE, "pause", ffi::MPV_FORMAT_FLAG);
            observe(OBS_CACHE_END, "demuxer-cache-time", ffi::MPV_FORMAT_DOUBLE);
            observe(OBS_VOLUME, "volume", ffi::MPV_FORMAT_DOUBLE);
            observe(OBS_MUTE, "mute", ffi::MPV_FORMAT_FLAG);
            observe(OBS_SPEED, "speed", ffi::MPV_FORMAT_DOUBLE);
            observe(OBS_EOF_REACHED, "eof-reached", ffi::MPV_FORMAT_FLAG);

            return Ok(Self {
                handle,
                shared,
                render_thread,
                snapshot: PlayerSnapshot {
                    volume,
                    muted,
                    speed: 1.0,
                    ..PlayerSnapshot::default()
                },
                load_gen: 0,
                loaded_gen: 0,
            });
        }

        /// Updates the viewport bounds used by the background software render thread.
        pub fn set_viewport(&self, max_w: u32, max_h: u32) {
            if let Ok(mut state) = self.shared.wake.lock()
                && (state.max_w != max_w || state.max_h != max_h)
            {
                state.max_w = max_w;
                state.max_h = max_h;
                state.dirty = true;
                self.shared.cvar.notify_one();
            }
        }

        /// Takes the newest rendered BGRA frame, if one is ready (zero-copy).
        pub fn take_frame(&self) -> Option<RenderedFrame> {
            if !self.shared.has_frame.swap(false, Ordering::AcqRel) {
                return None;
            }
            return self
                .shared
                .mailbox
                .lock()
                .ok()
                .and_then(|mut slot| return slot.take());
        }

        /// Returns a spent frame buffer back to the render thread to avoid reallocations.
        pub fn recycle_buffer(&self, bytes: Vec<u8>) {
            if let Ok(mut slot) = self.shared.recycle.lock() {
                *slot = Some(bytes);
            }
        }

        pub fn load_url(
            &mut self,
            url: &str,
            start_secs: f64,
            auth_header: &str,
        ) -> Result<(), MpvError> {
            self.load_gen += 1;
            self.drain_events();
            self.snapshot.eof_reached = false;
            self.snapshot.file_loaded = false;
            self.snapshot.position = start_secs.max(0.0);
            self.snapshot.duration = 0.0;
            self.snapshot.cache_time = 0.0;
            self.snapshot.video_width = 0;
            self.snapshot.video_height = 0;
            self.snapshot.tracks.clear();
            self.snapshot.chapters.clear();
            if let Ok(mut state) = self.shared.wake.lock() {
                state.video_w = 0;
                state.video_h = 0;
            }

            if !auth_header.is_empty() {
                self.set_string_prop("http-header-fields", &format!("Authorization: {auth_header}"));
            }
            if start_secs > 0.0 {
                self.set_string_prop("start", &format!("{start_secs:.3}"));
            } else {
                self.set_string_prop("start", "none");
            }
            self.set_flag_prop("pause", false);
            return self.command(&["loadfile", url, "replace"]);
        }

        pub fn stop(&mut self) {
            self.load_gen += 1;
            let _ = self.command(&["stop"]);
            self.drain_events();
            self.snapshot.file_loaded = false;
            self.snapshot.eof_reached = false;
            self.snapshot.position = 0.0;
            self.snapshot.duration = 0.0;
            self.snapshot.cache_time = 0.0;
            self.snapshot.tracks.clear();
            self.snapshot.chapters.clear();
        }

        fn drain_events(&self) {
            loop {
                let ev_ptr = unsafe { ffi::mpv_wait_event(self.handle, 0.0) };
                if ev_ptr.is_null() {
                    break;
                }
                let ev = unsafe { &*ev_ptr };
                if ev.event_id == ffi::MPV_EVENT_NONE {
                    break;
                }
            }
        }

        pub fn set_paused(&mut self, paused: bool) {
            self.set_flag_prop("pause", paused);
            self.snapshot.paused = paused;
        }

        pub fn toggle_pause(&mut self) -> bool {
            let next = !self.snapshot.paused;
            self.set_paused(next);
            return next;
        }

        pub fn seek_absolute(&mut self, seconds: f64) {
            let clamped = seconds.max(0.0);
            let _ = self.command(&["seek", &format!("{clamped:.3}"), "absolute"]);
            self.snapshot.position = clamped;
            self.snapshot.eof_reached = false;
        }

        pub fn seek_relative(&mut self, delta: f64) {
            let _ = self.command(&["seek", &format!("{delta:.3}"), "relative"]);
            self.snapshot.position = (self.snapshot.position + delta).max(0.0);
            self.snapshot.eof_reached = false;
        }

        pub fn set_volume(&mut self, volume: f64) {
            let clamped = volume.clamp(0.0, 150.0);
            self.set_double_prop("volume", clamped);
            self.snapshot.volume = clamped;
        }

        pub fn set_muted(&mut self, muted: bool) {
            self.set_flag_prop("mute", muted);
            self.snapshot.muted = muted;
        }

        pub fn set_speed(&mut self, speed: f64) {
            let clamped = speed.clamp(0.25, 4.0);
            self.set_double_prop("speed", clamped);
            self.snapshot.speed = clamped;
        }

        pub fn set_hwdec(&mut self, hwdec: &str) {
            self.set_string_prop("hwdec", hwdec);
        }

        pub fn set_aspect_override(&mut self, ratio: &str) {
            self.set_string_prop("video-aspect-override", ratio);
        }

        pub fn set_audio_track(&mut self, track_id: Option<i64>) {
            match track_id {
                Some(id) => self.set_string_prop("aid", &id.to_string()),
                None => self.set_string_prop("aid", "no"),
            }
        }

        pub fn set_subtitle_track(&mut self, track_id: Option<i64>) {
            match track_id {
                Some(id) => self.set_string_prop("sid", &id.to_string()),
                None => self.set_string_prop("sid", "no"),
            }
        }

        pub fn set_subtitle_delay(&mut self, seconds: f64) {
            self.set_double_prop("sub-delay", seconds);
        }

        pub fn set_subtitle_scale(&mut self, scale: f64) {
            self.set_double_prop("sub-scale", scale.clamp(0.4, 3.0));
        }

        pub fn apply_subtitle_style(&mut self, opts: &SubtitleOptions) {
            if !opts.font.trim().is_empty() {
                self.set_string_prop("sub-font", opts.font.trim());
            }
            self.set_double_prop("sub-font-size", f64::from(opts.size.clamp(16, 120)));
            self.set_string_prop("sub-color", &opts.color);
            match opts.edge {
                "outline" => {
                    self.set_double_prop("sub-border-size", 2.5);
                    self.set_double_prop("sub-shadow-offset", 0.0);
                }
                "shadow" => {
                    self.set_double_prop("sub-border-size", 0.0);
                    self.set_double_prop("sub-shadow-offset", 2.0);
                }
                _ => {
                    self.set_double_prop("sub-border-size", 0.0);
                    self.set_double_prop("sub-shadow-offset", 0.0);
                }
            }
            if opts.background_box {
                self.set_string_prop("sub-back-color", "#80000000");
            } else {
                self.set_string_prop("sub-back-color", "#00000000");
            }
            self.set_double_prop("sub-pos", f64::from(opts.vertical_pos.clamp(0, 100)));
            self.set_string_prop(
                "sub-ass-override",
                if opts.ass_override { "no" } else { "force" },
            );
        }

        pub fn add_external_subtitle(&mut self, path: &str) -> Result<(), MpvError> {
            return self.command(&["sub-add", path, "select"]);
        }

        /// Lightweight event drain safe to call at 60 Hz without querying string properties.
        pub fn poll(&mut self) -> (PlayerSnapshot, bool) {
            let mut tracks_dirty = false;
            let mut eof_now = false;
            loop {
                let ev_ptr = unsafe { ffi::mpv_wait_event(self.handle, 0.0) };
                if ev_ptr.is_null() {
                    break;
                }
                let ev = unsafe { &*ev_ptr };
                if ev.event_id == ffi::MPV_EVENT_NONE {
                    break;
                }
                match ev.event_id {
                    ffi::MPV_EVENT_FILE_LOADED => {
                        self.loaded_gen = self.load_gen;
                        self.snapshot.file_loaded = true;
                        self.snapshot.eof_reached = false;
                        self.snapshot.chapters = self.read_chapters();
                        tracks_dirty = true;
                        let vw = self.get_i64_prop("width").unwrap_or(0).max(0) as u32;
                        let vh = self.get_i64_prop("height").unwrap_or(0).max(0) as u32;
                        if vw > 0 && vh > 0 {
                            self.snapshot.video_width = i64::from(vw);
                            self.snapshot.video_height = i64::from(vh);
                            if let Ok(mut state) = self.shared.wake.lock() {
                                state.video_w = vw;
                                state.video_h = vh;
                                state.dirty = true;
                                self.shared.cvar.notify_one();
                            }
                        }
                    }
                    ffi::MPV_EVENT_END_FILE => {
                        if self.loaded_gen == self.load_gen && !ev.data.is_null() {
                            let end = unsafe { &*(ev.data as *const ffi::mpv_event_end_file) };
                            if end.reason == ffi::MPV_END_FILE_REASON_EOF {
                                self.snapshot.eof_reached = true;
                                eof_now = true;
                            }
                        }
                    }
                    ffi::MPV_EVENT_PROPERTY_CHANGE if !ev.data.is_null() => {
                        let is_current = self.snapshot.file_loaded && self.loaded_gen == self.load_gen;
                        let prop = unsafe { &*(ev.data as *const ffi::mpv_event_property) };
                        match ev.reply_userdata {
                            OBS_TIME_POS
                                if is_current
                                    && prop.format == ffi::MPV_FORMAT_DOUBLE
                                    && !prop.data.is_null() =>
                            {
                                self.snapshot.position =
                                    unsafe { *(prop.data as *const f64) }.max(0.0);
                            }
                            OBS_DURATION
                                if is_current
                                    && prop.format == ffi::MPV_FORMAT_DOUBLE
                                    && !prop.data.is_null() =>
                            {
                                self.snapshot.duration =
                                    unsafe { *(prop.data as *const f64) }.max(0.0);
                            }
                            OBS_CACHE_END
                                if is_current
                                    && prop.format == ffi::MPV_FORMAT_DOUBLE
                                    && !prop.data.is_null() =>
                            {
                                self.snapshot.cache_time =
                                    unsafe { *(prop.data as *const f64) }.max(0.0);
                            }
                            OBS_PAUSE
                                if prop.format == ffi::MPV_FORMAT_FLAG && !prop.data.is_null() =>
                            {
                                self.snapshot.paused =
                                    unsafe { *(prop.data as *const c_int) } != 0;
                            }
                            OBS_VOLUME
                                if prop.format == ffi::MPV_FORMAT_DOUBLE && !prop.data.is_null() =>
                            {
                                self.snapshot.volume = unsafe { *(prop.data as *const f64) };
                            }
                            OBS_MUTE
                                if prop.format == ffi::MPV_FORMAT_FLAG && !prop.data.is_null() =>
                            {
                                self.snapshot.muted = unsafe { *(prop.data as *const c_int) } != 0;
                            }
                            OBS_SPEED
                                if prop.format == ffi::MPV_FORMAT_DOUBLE && !prop.data.is_null() =>
                            {
                                self.snapshot.speed = unsafe { *(prop.data as *const f64) };
                            }
                            OBS_EOF_REACHED
                                if prop.format == ffi::MPV_FORMAT_FLAG && !prop.data.is_null() =>
                            {
                                let eof = unsafe { *(prop.data as *const c_int) } != 0;
                                if eof
                                    && self.snapshot.file_loaded
                                    && self.loaded_gen == self.load_gen
                                    && !self.snapshot.eof_reached
                                {
                                    eof_now = true;
                                }
                                self.snapshot.eof_reached = eof;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }

            if tracks_dirty {
                self.snapshot.tracks = self.read_tracks();
            }
            if self.snapshot.file_loaded && self.snapshot.video_width == 0 {
                let vw = self.get_i64_prop("width").unwrap_or(0).max(0) as u32;
                let vh = self.get_i64_prop("height").unwrap_or(0).max(0) as u32;
                if vw > 0 && vh > 0 {
                    self.snapshot.video_width = i64::from(vw);
                    self.snapshot.video_height = i64::from(vh);
                    if let Ok(mut state) = self.shared.wake.lock() {
                        state.video_w = vw;
                        state.video_h = vh;
                        state.dirty = true;
                        self.shared.cvar.notify_one();
                    }
                }
            }
            return (self.snapshot.clone(), eof_now);
        }

        /// Queries heavier playback stats strings (call only when stats overlay is open).
        pub fn refresh_stats(&mut self) {
            if !self.snapshot.file_loaded {
                return;
            }
            self.snapshot.hwdec_current = self.get_string_prop("hwdec-current").unwrap_or_default();
            self.snapshot.video_codec = self.get_string_prop("video-codec");
            self.snapshot.video_bitrate = self.get_i64_prop("video-bitrate");
            self.snapshot.audio_codec = self.get_string_prop("audio-codec-name");
            self.snapshot.audio_channels = self
                .get_i64_prop("audio-params/channel-count")
                .unwrap_or(0);
            self.snapshot.dropped_frames = self.get_i64_prop("frame-drop-count").unwrap_or(0);
        }

        /// Re-reads the mpv track list (call after adding an external subtitle or switching tracks).
        pub fn refresh_tracks(&mut self) -> Vec<TrackInfo> {
            self.snapshot.tracks = self.read_tracks();
            return self.snapshot.tracks.clone();
        }

        fn command(&self, args: &[&str]) -> Result<(), MpvError> {
            let mut cstrings = Vec::with_capacity(args.len());
            for arg in args {
                match CString::new(*arg) {
                    Ok(s) => cstrings.push(s),
                    Err(_) => return Err(MpvError::Command("invalid argument".to_owned())),
                }
            }
            let mut ptrs: Vec<*const std::ffi::c_char> =
                cstrings.iter().map(|s| return s.as_ptr()).collect();
            ptrs.push(ptr::null());
            let status = unsafe { ffi::mpv_command(self.handle, ptrs.as_ptr()) };
            if status < 0 {
                return Err(MpvError::Command(mpv_err(status)));
            }
            return Ok(());
        }

        fn set_string_prop(&self, name: &str, value: &str) {
            if let (Ok(c_name), Ok(c_val)) = (CString::new(name), CString::new(value)) {
                unsafe {
                    ffi::mpv_set_property_string(self.handle, c_name.as_ptr(), c_val.as_ptr());
                }
            }
        }

        fn set_flag_prop(&self, name: &str, value: bool) {
            let mut flag: c_int = if value { 1 } else { 0 };
            if let Ok(c_name) = CString::new(name) {
                unsafe {
                    ffi::mpv_set_property(
                        self.handle,
                        c_name.as_ptr(),
                        ffi::MPV_FORMAT_FLAG,
                        (&mut flag) as *mut c_int as *mut c_void,
                    );
                }
            }
        }

        fn set_double_prop(&self, name: &str, value: f64) {
            let mut val = value;
            if let Ok(c_name) = CString::new(name) {
                unsafe {
                    ffi::mpv_set_property(
                        self.handle,
                        c_name.as_ptr(),
                        ffi::MPV_FORMAT_DOUBLE,
                        (&mut val) as *mut f64 as *mut c_void,
                    );
                }
            }
        }

        fn get_string_prop(&self, name: &str) -> Option<String> {
            let c_name = match CString::new(name) {
                Ok(c_name) => c_name,
                Err(_) => return None,
            };
            let ptr = unsafe { ffi::mpv_get_property_string(self.handle, c_name.as_ptr()) };
            if ptr.is_null() {
                return None;
            }
            let text = unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned();
            unsafe { ffi::mpv_free(ptr as *mut c_void) };
            return if text.is_empty() { None } else { Some(text) };
        }

        fn get_i64_prop(&self, name: &str) -> Option<i64> {
            let c_name = match CString::new(name) {
                Ok(c_name) => c_name,
                Err(_) => return None,
            };
            let mut val: i64 = 0;
            let status = unsafe {
                ffi::mpv_get_property(
                    self.handle,
                    c_name.as_ptr(),
                    ffi::MPV_FORMAT_INT64,
                    (&mut val) as *mut i64 as *mut c_void,
                )
            };
            return if status >= 0 { Some(val) } else { None };
        }

        fn get_f64_prop(&self, name: &str) -> Option<f64> {
            let c_name = match CString::new(name) {
                Ok(c_name) => c_name,
                Err(_) => return None,
            };
            let mut val: f64 = 0.0;
            let status = unsafe {
                ffi::mpv_get_property(
                    self.handle,
                    c_name.as_ptr(),
                    ffi::MPV_FORMAT_DOUBLE,
                    (&mut val) as *mut f64 as *mut c_void,
                )
            };
            return if status >= 0 && val.is_finite() {
                Some(val)
            } else {
                None
            };
        }

        fn read_chapters(&self) -> Vec<ChapterInfo> {
            let count = self.get_i64_prop("chapter-list/count").unwrap_or(0);
            let mut out = Vec::new();
            for idx in 0..count {
                let prefix = format!("chapter-list/{idx}");
                let Some(start_secs) = self.get_f64_prop(&format!("{prefix}/time")) else {
                    continue;
                };
                if start_secs < 0.0 {
                    continue;
                }
                let title = self
                    .get_string_prop(&format!("{prefix}/title"))
                    .map(|t| return t.trim().to_owned())
                    .unwrap_or_default();
                out.push(ChapterInfo { title, start_secs });
            }
            out.sort_by(|a, b| return a.start_secs.total_cmp(&b.start_secs));
            return out;
        }

        fn read_tracks(&self) -> Vec<TrackInfo> {
            let count = self.get_i64_prop("track-list/count").unwrap_or(0);
            let mut out = Vec::new();
            for idx in 0..count {
                let prefix = format!("track-list/{idx}");
                let kind_str = self.get_string_prop(&format!("{prefix}/type"));
                let kind = match kind_str.as_deref() {
                    Some("video") => TrackKind::Video,
                    Some("audio") => TrackKind::Audio,
                    Some("sub") => TrackKind::Sub,
                    _ => continue,
                };
                let id = self
                    .get_i64_prop(&format!("{prefix}/id"))
                    .unwrap_or(idx + 1);
                let title = self
                    .get_string_prop(&format!("{prefix}/title"))
                    .unwrap_or_default();
                let lang = self.get_string_prop(&format!("{prefix}/lang"));
                let codec = self.get_string_prop(&format!("{prefix}/codec"));
                let channels = self
                    .get_i64_prop(&format!("{prefix}/demux-channel-count"))
                    .filter(|c| return *c > 0)
                    .map(|c| return c as u32);
                let selected = self
                    .get_string_prop(&format!("{prefix}/selected"))
                    .map(|v| return v == "yes")
                    .unwrap_or(false);
                let external = self
                    .get_string_prop(&format!("{prefix}/external"))
                    .map(|v| return v == "yes")
                    .unwrap_or(false);
                out.push(TrackInfo {
                    id,
                    kind,
                    title,
                    lang,
                    codec,
                    channels,
                    selected,
                    external,
                });
            }
            return out;
        }
    }

    impl Drop for MpvPlayer {
        fn drop(&mut self) {
            if let Ok(mut state) = self.shared.wake.lock() {
                state.stop = true;
            }
            self.shared.cvar.notify_all();
            if let Some(handle) = self.render_thread.take() {
                let _ = handle.join();
            }
            if !self.handle.is_null() {
                unsafe {
                    ffi::mpv_terminate_destroy(self.handle);
                }
                self.handle = ptr::null_mut();
            }
        }
    }

    fn mpv_err(code: c_int) -> String {
        let ptr = unsafe { ffi::mpv_error_string(code) };
        if ptr.is_null() {
            return format!("error {code}");
        }
        return unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
    }
}

#[cfg(not(feature = "mpv"))]
mod backend {
    use crate::{MpvError, PlayerSnapshot, RenderedFrame, SubtitleOptions, TrackInfo};

    pub struct MpvPlayer {
        snapshot: PlayerSnapshot,
    }

    impl MpvPlayer {
        pub fn new(_hwdec: &str, volume: f64, muted: bool) -> Result<Self, MpvError> {
            return Ok(Self {
                snapshot: PlayerSnapshot {
                    volume,
                    muted,
                    speed: 1.0,
                    ..PlayerSnapshot::default()
                },
            });
        }

        pub fn set_viewport(&self, _max_w: u32, _max_h: u32) {}
        pub fn take_frame(&self) -> Option<RenderedFrame> {
            return None;
        }
        pub fn recycle_buffer(&self, _bytes: Vec<u8>) {}
        pub fn load_url(
            &mut self,
            _url: &str,
            start_secs: f64,
            _auth_header: &str,
        ) -> Result<(), MpvError> {
            self.snapshot.position = start_secs.max(0.0);
            self.snapshot.file_loaded = false;
            return Err(MpvError::Init("built without libmpv feature".to_owned()));
        }
        pub fn stop(&mut self) {}
        pub fn set_paused(&mut self, paused: bool) {
            self.snapshot.paused = paused;
        }
        pub fn toggle_pause(&mut self) -> bool {
            self.snapshot.paused = !self.snapshot.paused;
            return self.snapshot.paused;
        }
        pub fn seek_absolute(&mut self, seconds: f64) {
            self.snapshot.position = seconds.max(0.0);
        }
        pub fn seek_relative(&mut self, delta: f64) {
            self.snapshot.position = (self.snapshot.position + delta).max(0.0);
        }
        pub fn set_volume(&mut self, volume: f64) {
            self.snapshot.volume = volume.clamp(0.0, 150.0);
        }
        pub fn set_muted(&mut self, muted: bool) {
            self.snapshot.muted = muted;
        }
        pub fn set_speed(&mut self, speed: f64) {
            self.snapshot.speed = speed.clamp(0.25, 4.0);
        }
        pub fn set_hwdec(&mut self, _hwdec: &str) {}
        pub fn set_aspect_override(&mut self, _ratio: &str) {}
        pub fn set_audio_track(&mut self, _track_id: Option<i64>) {}
        pub fn set_subtitle_track(&mut self, _track_id: Option<i64>) {}
        pub fn set_subtitle_delay(&mut self, _seconds: f64) {}
        pub fn set_subtitle_scale(&mut self, _scale: f64) {}
        pub fn apply_subtitle_style(&mut self, _opts: &SubtitleOptions) {}
        pub fn add_external_subtitle(&mut self, _path: &str) -> Result<(), MpvError> {
            return Err(MpvError::Command("built without libmpv feature".to_owned()));
        }
        pub fn poll(&mut self) -> (PlayerSnapshot, bool) {
            return (self.snapshot.clone(), false);
        }
        pub fn refresh_stats(&mut self) {}
        pub fn refresh_tracks(&mut self) -> Vec<TrackInfo> {
            return Vec::new();
        }
    }
}

pub use backend::MpvPlayer;

/// Returns the linked `libmpv` client API version (for example `"API 2.3"`),
/// or `"unknown"` when built without the `mpv` feature.
pub fn client_version() -> String {
    #[cfg(feature = "mpv")]
    {
        let version = unsafe { ffi::mpv_client_api_version() };
        let major = version >> 16;
        let minor = version & 0xffff;
        if version == 0 {
            return "unknown".to_owned();
        }
        return format!("API {major}.{minor}");
    }
    #[cfg(not(feature = "mpv"))]
    {
        return "unknown".to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_frame_size_caps_to_native_and_window_even_dims() {
        assert_eq!(fit_frame_size(1280, 720, 1920, 1080), (1280, 720));
        assert_eq!(fit_frame_size(3840, 2160, 1280, 720), (1280, 720));
        assert_eq!(fit_frame_size(1920, 1080, 1920, 1080), (1920, 1080));
        assert_eq!(fit_frame_size(0, 0, 1280, 720), (1280, 720));
    }
}
