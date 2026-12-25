/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;

use rusqlite::Connection;

use crate::StorageError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "light" => Self::Light,
            "system" => Self::System,
            _ => Self::Dark,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HwDec {
    #[default]
    Auto,
    Off,
    Vaapi,
    Nvdec,
    Vulkan,
}

impl HwDec {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Off, Self::Vaapi, Self::Nvdec, Self::Vulkan];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Auto => "auto",
            Self::Off => "off",
            Self::Vaapi => "vaapi",
            Self::Nvdec => "nvdec",
            Self::Vulkan => "vulkan",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "off" => Self::Off,
            "vaapi" => Self::Vaapi,
            "nvdec" => Self::Nvdec,
            "vulkan" => Self::Vulkan,
            _ => Self::Auto,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaxQuality {
    #[default]
    Auto,
    Uhd4k,
    Hd1080p,
    Hd720p,
    Sd480p,
    Mbps8,
    Mbps4,
    Mbps2,
}

impl MaxQuality {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::Uhd4k,
        Self::Hd1080p,
        Self::Hd720p,
        Self::Sd480p,
        Self::Mbps8,
        Self::Mbps4,
        Self::Mbps2,
    ];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Auto => "auto",
            Self::Uhd4k => "4k",
            Self::Hd1080p => "1080p",
            Self::Hd720p => "720p",
            Self::Sd480p => "480p",
            Self::Mbps8 => "8mbps",
            Self::Mbps4 => "4mbps",
            Self::Mbps2 => "2mbps",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "4k" => Self::Uhd4k,
            "1080p" => Self::Hd1080p,
            "720p" => Self::Hd720p,
            "480p" => Self::Sd480p,
            "8mbps" => Self::Mbps8,
            "4mbps" => Self::Mbps4,
            "2mbps" => Self::Mbps2,
            _ => Self::Auto,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkipMode {
    Off,
    #[default]
    Ask,
    Auto,
}

impl SkipMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Ask, Self::Auto];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Off => "off",
            Self::Ask => "ask",
            Self::Auto => "auto",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "off" => Self::Off,
            "auto" => Self::Auto,
            _ => Self::Ask,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubtitleMode {
    Off,
    #[default]
    Smart,
    Always,
    ForcedOnly,
}

impl SubtitleMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Smart, Self::Always, Self::ForcedOnly];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Off => "off",
            Self::Smart => "smart",
            Self::Always => "always",
            Self::ForcedOnly => "forced",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "off" => Self::Off,
            "always" => Self::Always,
            "forced" => Self::ForcedOnly,
            _ => Self::Smart,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubtitleColor {
    #[default]
    White,
    Yellow,
    Green,
    Cyan,
}

impl SubtitleColor {
    pub const ALL: [Self; 4] = [Self::White, Self::Yellow, Self::Green, Self::Cyan];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::White => "white",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Cyan => "cyan",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "cyan" => Self::Cyan,
            _ => Self::White,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubtitleEdge {
    #[default]
    Outline,
    Shadow,
    None,
}

impl SubtitleEdge {
    pub const ALL: [Self; 3] = [Self::Outline, Self::Shadow, Self::None];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Outline => "outline",
            Self::Shadow => "shadow",
            Self::None => "none",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "shadow" => Self::Shadow,
            "none" => Self::None,
            _ => Self::Outline,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VimNavigation {
    #[default]
    Default,
    On,
    Off,
}

impl VimNavigation {
    pub const ALL: [Self; 3] = [Self::Default, Self::On, Self::Off];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Default => "default",
            Self::On => "on",
            Self::Off => "off",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "on" => Self::On,
            "off" => Self::Off,
            _ => Self::Default,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageQuality {
    Original,
    #[default]
    High,
    Medium,
    Low,
}

impl ImageQuality {
    pub const ALL: [Self; 4] = [Self::Original, Self::High, Self::Medium, Self::Low];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Original => "original",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "original" => Self::Original,
            "medium" => Self::Medium,
            "low" => Self::Low,
            _ => Self::High,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

impl LogLevel {
    pub const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "error" => Self::Error,
            "warn" => Self::Warn,
            "debug" => Self::Debug,
            _ => Self::Info,
        };
    }
}

/// How long sharded log entries are retained before the background cleanup removes them.
/// Capped at one year.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogRetention {
    TwelveHours,
    OneDay,
    #[default]
    OneWeek,
    ThreeMonths,
    SixMonths,
    OneYear,
}

impl LogRetention {
    pub const ALL: [Self; 6] = [
        Self::TwelveHours,
        Self::OneDay,
        Self::OneWeek,
        Self::ThreeMonths,
        Self::SixMonths,
        Self::OneYear,
    ];

    pub fn as_str(self) -> &'static str {
        return match self {
            Self::TwelveHours => "12h",
            Self::OneDay => "1d",
            Self::OneWeek => "1w",
            Self::ThreeMonths => "3m",
            Self::SixMonths => "6m",
            Self::OneYear => "1y",
        };
    }

    /// Maximum age of retained log entries in seconds.
    pub fn secs(self) -> u64 {
        return match self {
            Self::TwelveHours => 12 * 3_600,
            Self::OneDay => 86_400,
            Self::OneWeek => 7 * 86_400,
            Self::ThreeMonths => 90 * 86_400,
            Self::SixMonths => 180 * 86_400,
            Self::OneYear => 365 * 86_400,
        };
    }

    /// How often the background cleanup thread should run a retention pass for this horizon.
    pub fn cleanup_interval_secs(self) -> u64 {
        return match self {
            Self::TwelveHours => 3_600,
            Self::OneDay => 6 * 3_600,
            Self::OneWeek => 86_400,
            Self::ThreeMonths => 7 * 86_400,
            Self::SixMonths => 7 * 86_400,
            Self::OneYear => 7 * 86_400,
        };
    }

    fn parse(raw: &str) -> Self {
        return match raw {
            "12h" => Self::TwelveHours,
            "1d" => Self::OneDay,
            "3m" => Self::ThreeMonths,
            "6m" => Self::SixMonths,
            "1y" => Self::OneYear,
            _ => Self::OneWeek,
        };
    }
}

/// All persisted user preferences stored in the `settings` table of `jellium.db`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    // Appearance
    pub theme: ThemeChoice,
    pub reduce_motion: bool,
    // Playback
    pub hwdec: HwDec,
    pub max_quality: MaxQuality,
    pub prefer_direct_play: bool,
    pub auto_play_next: bool,
    pub skip_intros: SkipMode,
    pub remember_volume: bool,
    pub default_volume: u32,
    pub volume_step: u32,
    pub seek_short_secs: u32,
    pub seek_long_secs: u32,
    pub watched_threshold: u32,
    // Audio and subtitles
    pub audio_languages: String,
    pub subtitle_mode: SubtitleMode,
    pub subtitle_languages: String,
    pub prefer_sdh: bool,
    pub subtitle_font: String,
    pub subtitle_size: u32,
    pub subtitle_color: SubtitleColor,
    pub subtitle_edge: SubtitleEdge,
    pub subtitle_bg_box: bool,
    pub subtitle_position: u32,
    pub subtitle_delay_step_ms: u32,
    pub use_embedded_ass_style: bool,
    // Keyboard and navigation
    pub vim_navigation: VimNavigation,
    // Library and content
    pub default_movies_sort: String,
    pub default_movies_filter: String,
    pub default_movies_order: String,
    pub default_shows_sort: String,
    pub default_shows_filter: String,
    pub default_shows_order: String,
    pub default_favorites_sort: String,
    pub default_favorites_filter: String,
    pub default_favorites_order: String,
    pub default_music_videos_sort: String,
    pub default_music_videos_filter: String,
    pub default_music_videos_order: String,
    pub default_playlists_sort: String,
    pub default_playlists_filter: String,
    pub default_playlists_order: String,
    pub image_quality: ImageQuality,
    // Network and server
    pub connection_timeout_secs: u32,
    pub retry_count: u32,
    pub allow_self_signed: bool,
    pub custom_ca_path: String,
    pub http_proxy_enabled: bool,
    pub http_proxy_url: String,
    pub cache_max_mb: u32,
    // System and privacy
    pub notifications_enabled: bool,
    pub mpris_enabled: bool,
    pub rich_presence_enabled: bool,
    pub log_level: LogLevel,
    pub log_retention: LogRetention,
}

impl Default for Settings {
    fn default() -> Self {
        return Self {
            theme: ThemeChoice::default(),
            reduce_motion: false,
            hwdec: HwDec::default(),
            max_quality: MaxQuality::default(),
            prefer_direct_play: true,
            auto_play_next: true,
            skip_intros: SkipMode::default(),
            remember_volume: true,
            default_volume: 100,
            volume_step: 5,
            seek_short_secs: 5,
            seek_long_secs: 30,
            watched_threshold: 90,
            audio_languages: "English, Original".to_owned(),
            subtitle_mode: SubtitleMode::default(),
            subtitle_languages: "English".to_owned(),
            prefer_sdh: false,
            subtitle_font: "Inter".to_owned(),
            subtitle_size: 100,
            subtitle_color: SubtitleColor::default(),
            subtitle_edge: SubtitleEdge::default(),
            subtitle_bg_box: false,
            subtitle_position: 90,
            subtitle_delay_step_ms: 100,
            use_embedded_ass_style: true,
            vim_navigation: VimNavigation::default(),
            default_movies_sort: "date_added".to_owned(),
            default_movies_filter: "all".to_owned(),
            default_movies_order: String::new(),
            default_shows_sort: "date_added".to_owned(),
            default_shows_filter: "all".to_owned(),
            default_shows_order: String::new(),
            default_favorites_sort: "date_added".to_owned(),
            default_favorites_filter: "all".to_owned(),
            default_favorites_order: String::new(),
            default_music_videos_sort: "date_added".to_owned(),
            default_music_videos_filter: "all".to_owned(),
            default_music_videos_order: String::new(),
            default_playlists_sort: "date_added".to_owned(),
            default_playlists_filter: "all".to_owned(),
            default_playlists_order: String::new(),
            image_quality: ImageQuality::default(),
            connection_timeout_secs: 15,
            retry_count: 2,
            allow_self_signed: false,
            custom_ca_path: String::new(),
            http_proxy_enabled: false,
            http_proxy_url: String::new(),
            cache_max_mb: 512,
            notifications_enabled: true,
            mpris_enabled: true,
            rich_presence_enabled: false,
            log_level: LogLevel::default(),
            log_retention: LogRetention::default(),
        };
    }
}

fn parse_bool(map: &HashMap<String, String>, key: &str, default: bool) -> bool {
    return match map.get(key).map(String::as_str) {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    };
}

fn parse_u32(map: &HashMap<String, String>, key: &str, default: u32) -> u32 {
    return match map.get(key).and_then(|value| return value.parse().ok()) {
        Some(value) => value,
        None => default,
    };
}

fn parse_str(map: &HashMap<String, String>, key: &str, default: String) -> String {
    return match map.get(key) {
        Some(value) => value.clone(),
        None => default,
    };
}

pub(crate) fn read_settings(connection: &Connection) -> Settings {
    let mut statement = match connection.prepare("SELECT key, value FROM settings") {
        Ok(statement) => statement,
        Err(_) => return Settings::default(),
    };
    let rows = match statement.query_map([], |row| {
        let key: String = match row.get(0) {
            Ok(value) => value,
            Err(err) => return Err(err),
        };
        let value: String = match row.get(1) {
            Ok(value) => value,
            Err(err) => return Err(err),
        };
        return Ok((key, value));
    }) {
        Ok(rows) => rows,
        Err(_) => return Settings::default(),
    };
    let mut map: HashMap<String, String> = HashMap::new();
    for entry in rows.flatten() {
        map.insert(entry.0, entry.1);
    }
    let defaults = Settings::default();
    return Settings {
        theme: map
            .get("theme")
            .map(|v| return ThemeChoice::parse(v))
            .unwrap_or(defaults.theme),
        reduce_motion: parse_bool(&map, "reduce_motion", defaults.reduce_motion),
        hwdec: map
            .get("hwdec")
            .map(|v| return HwDec::parse(v))
            .unwrap_or(defaults.hwdec),
        max_quality: map
            .get("max_quality")
            .map(|v| return MaxQuality::parse(v))
            .unwrap_or(defaults.max_quality),
        prefer_direct_play: parse_bool(&map, "prefer_direct_play", defaults.prefer_direct_play),
        auto_play_next: parse_bool(&map, "auto_play_next", defaults.auto_play_next),
        skip_intros: map
            .get("skip_intros")
            .map(|v| return SkipMode::parse(v))
            .unwrap_or(defaults.skip_intros),
        remember_volume: parse_bool(&map, "remember_volume", defaults.remember_volume),
        default_volume: parse_u32(&map, "default_volume", defaults.default_volume),
        volume_step: parse_u32(&map, "volume_step", defaults.volume_step),
        seek_short_secs: parse_u32(&map, "seek_short_secs", defaults.seek_short_secs),
        seek_long_secs: parse_u32(&map, "seek_long_secs", defaults.seek_long_secs),
        watched_threshold: parse_u32(&map, "watched_threshold", defaults.watched_threshold),
        audio_languages: parse_str(&map, "audio_languages", defaults.audio_languages),
        subtitle_mode: map
            .get("subtitle_mode")
            .map(|v| return SubtitleMode::parse(v))
            .unwrap_or(defaults.subtitle_mode),
        subtitle_languages: parse_str(&map, "subtitle_languages", defaults.subtitle_languages),
        prefer_sdh: parse_bool(&map, "prefer_sdh", defaults.prefer_sdh),
        subtitle_font: parse_str(&map, "subtitle_font", defaults.subtitle_font),
        subtitle_size: parse_u32(&map, "subtitle_size", defaults.subtitle_size),
        subtitle_color: map
            .get("subtitle_color")
            .map(|v| return SubtitleColor::parse(v))
            .unwrap_or(defaults.subtitle_color),
        subtitle_edge: map
            .get("subtitle_edge")
            .map(|v| return SubtitleEdge::parse(v))
            .unwrap_or(defaults.subtitle_edge),
        subtitle_bg_box: parse_bool(&map, "subtitle_bg_box", defaults.subtitle_bg_box),
        subtitle_position: parse_u32(&map, "subtitle_position", defaults.subtitle_position),
        subtitle_delay_step_ms: parse_u32(
            &map,
            "subtitle_delay_step_ms",
            defaults.subtitle_delay_step_ms,
        ),
        use_embedded_ass_style: parse_bool(
            &map,
            "use_embedded_ass_style",
            defaults.use_embedded_ass_style,
        ),
        vim_navigation: map
            .get("vim_navigation")
            .map(|v| return VimNavigation::parse(v))
            .unwrap_or(defaults.vim_navigation),
        default_movies_sort: parse_str(&map, "default_movies_sort", defaults.default_movies_sort),
        default_movies_filter: parse_str(
            &map,
            "default_movies_filter",
            defaults.default_movies_filter,
        ),
        default_movies_order: parse_str(
            &map,
            "default_movies_order",
            defaults.default_movies_order,
        ),
        default_shows_sort: parse_str(&map, "default_shows_sort", defaults.default_shows_sort),
        default_shows_filter: parse_str(
            &map,
            "default_shows_filter",
            defaults.default_shows_filter,
        ),
        default_shows_order: parse_str(
            &map,
            "default_shows_order",
            defaults.default_shows_order,
        ),
        default_favorites_sort: parse_str(
            &map,
            "default_favorites_sort",
            defaults.default_favorites_sort,
        ),
        default_favorites_filter: parse_str(
            &map,
            "default_favorites_filter",
            defaults.default_favorites_filter,
        ),
        default_favorites_order: parse_str(
            &map,
            "default_favorites_order",
            defaults.default_favorites_order,
        ),
        default_music_videos_sort: parse_str(
            &map,
            "default_music_videos_sort",
            defaults.default_music_videos_sort,
        ),
        default_music_videos_filter: parse_str(
            &map,
            "default_music_videos_filter",
            defaults.default_music_videos_filter,
        ),
        default_music_videos_order: parse_str(
            &map,
            "default_music_videos_order",
            defaults.default_music_videos_order,
        ),
        default_playlists_sort: parse_str(
            &map,
            "default_playlists_sort",
            defaults.default_playlists_sort,
        ),
        default_playlists_filter: parse_str(
            &map,
            "default_playlists_filter",
            defaults.default_playlists_filter,
        ),
        default_playlists_order: parse_str(
            &map,
            "default_playlists_order",
            defaults.default_playlists_order,
        ),
        image_quality: map
            .get("image_quality")
            .map(|v| return ImageQuality::parse(v))
            .unwrap_or(defaults.image_quality),
        connection_timeout_secs: parse_u32(
            &map,
            "connection_timeout_secs",
            defaults.connection_timeout_secs,
        ),
        retry_count: parse_u32(&map, "retry_count", defaults.retry_count),
        allow_self_signed: parse_bool(&map, "allow_self_signed", defaults.allow_self_signed),
        custom_ca_path: parse_str(&map, "custom_ca_path", defaults.custom_ca_path),
        http_proxy_enabled: parse_bool(&map, "http_proxy_enabled", defaults.http_proxy_enabled),
        http_proxy_url: parse_str(&map, "http_proxy_url", defaults.http_proxy_url),
        cache_max_mb: parse_u32(&map, "cache_max_mb", defaults.cache_max_mb),
        notifications_enabled: parse_bool(
            &map,
            "notifications_enabled",
            defaults.notifications_enabled,
        ),
        mpris_enabled: parse_bool(&map, "mpris_enabled", defaults.mpris_enabled),
        rich_presence_enabled: parse_bool(
            &map,
            "rich_presence_enabled",
            defaults.rich_presence_enabled,
        ),
        log_level: map
            .get("log_level")
            .map(|v| return LogLevel::parse(v))
            .unwrap_or(defaults.log_level),
        log_retention: map
            .get("log_retention")
            .map(|v| return LogRetention::parse(v))
            .unwrap_or(defaults.log_retention),
    };
}

pub(crate) fn write_setting(
    connection: &Connection,
    key: &str,
    value: &str,
) -> Result<(), StorageError> {
    return match connection.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}

pub(crate) fn clear_settings(connection: &Connection) -> Result<(), StorageError> {
    return match connection.execute("DELETE FROM settings", []) {
        Ok(_) => Ok(()),
        Err(err) => Err(StorageError::Sqlite(err)),
    };
}
