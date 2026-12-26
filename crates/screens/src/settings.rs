/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, KeyDownEvent, Pixels,
    Point, Render, ScrollHandle, SharedString, Window, div, ease_out_quint, point, prelude::*, px,
    svg,
};

use i18n::t;
use jellyfin::Session;
use router::Destination;
use state::SystemState;
use state::toast::{Kind, Toasts};
use storage::{
    HwDec, ImageQuality, LogLevel, LogRetention, MaxQuality, Settings, SkipMode, SubtitleColor,
    SubtitleEdge, SubtitleMode, ThemeChoice, VimNavigation,
};
use ui::{
    ActiveTheme as _, Button, Input, Label, PRESS_SCALE_CARD, Pressing as _, Scrollbar, Scroller,
    Switch, TabBar, Text, Wash,
};

use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dropdown::{self, DropdownView, Row};
use views::image_quality::{self, ArtQuality};
use views::nav_keys::{self, NavMode};

const PANEL_PAD: f32 = 32.0;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const NAV_WIDTH: f32 = 192.0;
const NAV_GAP: f32 = 28.0;
const CONTENT_MAX_WIDTH: f32 = 740.0;
const WASH_HEIGHT: f32 = 300.0;
const WASH_ALPHA: f32 = 0.35;
const ENTRY_HEIGHT: f32 = 36.0;
const ENTRY_ICON: f32 = 16.0;
const SECTION_ENTER_SPAN: Duration = Duration::from_millis(220);
const SECTION_ENTER_SCALE: f32 = 0.965;
const NARROW_BREAKPOINT: f32 = 600.0;
const MEDIUM_BREAKPOINT: f32 = 900.0;
const INDEX_ICON_TILE: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    Narrow,
    Medium,
    Wide,
}

fn layout_mode(width: f32) -> LayoutMode {
    if width < NARROW_BREAKPOINT {
        return LayoutMode::Narrow;
    }
    if width < MEDIUM_BREAKPOINT {
        return LayoutMode::Medium;
    }
    return LayoutMode::Wide;
}

type ChoiceOption = (&'static str, fn() -> SharedString);

pub enum SettingsEvent {
    Dropdown(Entity<DropdownView>),
    AppearanceChanged {
        theme: ThemeChoice,
        reduce_motion: bool,
    },
}

impl EventEmitter<SettingsEvent> for SettingsView {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Appearance,
    Playback,
    AudioSubtitles,
    Keyboard,
    Library,
    Network,
    System,
    About,
}

impl Section {
    const ALL: [Self; 8] = [
        Self::Appearance,
        Self::Playback,
        Self::AudioSubtitles,
        Self::Keyboard,
        Self::Library,
        Self::Network,
        Self::System,
        Self::About,
    ];

    fn id(self) -> &'static str {
        return match self {
            Self::Appearance => "settings-nav-appearance",
            Self::Playback => "settings-nav-playback",
            Self::AudioSubtitles => "settings-nav-audio-subtitles",
            Self::Keyboard => "settings-nav-keyboard",
            Self::Library => "settings-nav-library",
            Self::Network => "settings-nav-network",
            Self::System => "settings-nav-system",
            Self::About => "settings-nav-about",
        };
    }

    fn icon(self) -> &'static str {
        return match self {
            Self::Appearance => "icons/palette.svg",
            Self::Playback => "icons/play.svg",
            Self::AudioSubtitles => "icons/audio-lines.svg",
            Self::Keyboard => "icons/keyboard.svg",
            Self::Library => "icons/folder.svg",
            Self::Network => "icons/lock.svg",
            Self::System => "icons/bell.svg",
            Self::About => "icons/info.svg",
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::Appearance => t!("settings-sec-appearance"),
            Self::Playback => t!("settings-sec-playback"),
            Self::AudioSubtitles => t!("settings-sec-audio-subtitles"),
            Self::Keyboard => t!("settings-sec-keyboard"),
            Self::Library => t!("settings-sec-library"),
            Self::Network => t!("settings-sec-network"),
            Self::System => t!("settings-sec-system"),
            Self::About => t!("settings-sec-about"),
        };
    }

    fn summary(self) -> SharedString {
        return match self {
            Self::Appearance => t!("settings-sec-appearance-summary"),
            Self::Playback => t!("settings-sec-playback-summary"),
            Self::AudioSubtitles => t!("settings-sec-audio-subtitles-summary"),
            Self::Keyboard => t!("settings-sec-keyboard-summary"),
            Self::Library => t!("settings-sec-library-summary"),
            Self::Network => t!("settings-sec-network-summary"),
            Self::System => t!("settings-sec-system-summary"),
            Self::About => t!("settings-sec-about-summary"),
        };
    }
}

pub struct SettingsView {
    session: Session,
    section: Section,
    narrow_detail: bool,
    root_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    settings: Settings,
    audio_languages: Entity<Input>,
    subtitle_languages: Entity<Input>,
    subtitle_font: Entity<Input>,
    custom_ca_path: Entity<Input>,
    http_proxy_url: Entity<Input>,
    scrollbar: Entity<Scrollbar>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    suppress_input_save: bool,
    section_anim_gen: u64,
    cache_bytes: u64,
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl SettingsView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let settings = storage::load_settings();
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));

        let audio_languages = Self::make_input(
            t!("settings-audio-languages-placeholder"),
            &settings.audio_languages,
            "audio_languages",
            cx,
        );
        let subtitle_languages = Self::make_input(
            t!("settings-subtitle-languages-placeholder"),
            &settings.subtitle_languages,
            "subtitle_languages",
            cx,
        );
        let subtitle_font = Self::make_input(
            t!("settings-subtitle-font-placeholder"),
            &settings.subtitle_font,
            "subtitle_font",
            cx,
        );
        let custom_ca_path = Self::make_input(
            t!("settings-ca-path-placeholder"),
            &settings.custom_ca_path,
            "custom_ca_path",
            cx,
        );
        let http_proxy_url = Self::make_input(
            t!("settings-proxy-url-placeholder"),
            &settings.http_proxy_url,
            "http_proxy_url",
            cx,
        );

        return Self {
            session,
            section: Section::default(),
            narrow_detail: false,
            root_bounds: Rc::new(Cell::new(None)),
            settings,
            audio_languages,
            subtitle_languages,
            subtitle_font,
            custom_ca_path,
            http_proxy_url,
            scrollbar,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            suppress_input_save: false,
            section_anim_gen: 0,
            cache_bytes: storage::cache_total_bytes(),
        };
    }

    fn make_input(
        placeholder: SharedString,
        initial: &str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Entity<Input> {
        let initial = initial.to_owned();
        let input = cx.new(|cx| {
            let mut field = Input::new(placeholder, cx);
            field.set_text(&initial, cx);
            return field;
        });
        cx.observe(&input, move |this, field, cx| {
            if this.suppress_input_save {
                return;
            }
            let text = field.read(cx).text().to_owned();
            this.persist(key, text, cx);
        })
        .detach();
        return input;
    }

    fn persist(&self, key: &'static str, value: String, cx: &mut Context<Self>) {
        let is_network = matches!(
            key,
            "connection_timeout_secs"
                | "retry_count"
                | "allow_self_signed"
                | "custom_ca_path"
                | "cache_max_mb"
                | "http_proxy_enabled"
                | "http_proxy_url"
        );
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return storage::set_setting(key, &value);
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                if let Err(err) = result {
                    Toasts::with_detail(Kind::Failed, t!("settings-save-failed"), err.to_string(), cx);
                } else if is_network {
                    SystemState::notify_settings_changed(cx);
                }
            });
        })
        .detach();
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    if let Ok(dir) = storage::http_cache_dir()
                        && let Ok(entries) = std::fs::read_dir(&dir)
                    {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_file() {
                                let _ = std::fs::remove_file(path);
                            }
                        }
                    }
                    let _ = storage::clear_cache_index();
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.cache_bytes = storage::cache_total_bytes();
                Toasts::show(Kind::Success, t!("settings-cache-cleared"), cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn format_cache_bytes(bytes: u64) -> String {
        const MIB: f64 = 1024.0 * 1024.0;
        const KIB: f64 = 1024.0;
        if bytes as f64 >= MIB {
            return format!("{:.1} MiB", bytes as f64 / MIB);
        }
        if bytes as f64 >= KIB {
            return format!("{:.1} KiB", bytes as f64 / KIB);
        }
        return format!("{bytes} B");
    }

    fn format_cache_limit(mb: u32) -> String {
        if mb >= 1024 && mb.is_multiple_of(1024) {
            return format!("{} GiB", mb / 1024);
        }
        return format!("{mb} MiB");
    }

    fn persist_bool(&self, key: &'static str, value: bool, cx: &mut Context<Self>) {
        self.persist(
            key,
            match value {
                true => "true".to_owned(),
                false => "false".to_owned(),
            },
            cx,
        );
    }

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section == section && self.narrow_detail {
            return;
        }
        self.section = section;
        self.narrow_detail = true;
        if section == Section::Network {
            self.cache_bytes = storage::cache_total_bytes();
        }
        self.section_anim_gen = self.section_anim_gen.wrapping_add(1);
        self.scrollbar
            .read(cx)
            .scroll()
            .set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn back_to_index(&mut self, cx: &mut Context<Self>) {
        if !self.narrow_detail {
            return;
        }
        self.narrow_detail = false;
        self.section_anim_gen = self.section_anim_gen.wrapping_add(1);
        self.scrollbar
            .read(cx)
            .scroll()
            .set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.narrow_detail {
            let width = match self.root_bounds.get() {
                Some(bounds) => f32::from(bounds.size.width),
                None => MEDIUM_BREAKPOINT,
            };
            if layout_mode(width) == LayoutMode::Narrow {
                self.back_to_index(cx);
                cx.stop_propagation();
            }
        }
    }

    fn open_menu(&self, position: Point<Pixels>, rows: Vec<Row>, cx: &mut Context<Self>) {
        let dropdown = cx.new(|cx| return DropdownView::menu(position, rows, cx).align_right());
        cx.emit(SettingsEvent::Dropdown(dropdown));
    }

    fn test_connection(&self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::verify_session(&session);
                })
                .await;
            let _ = this.update(cx, |_, cx| match result {
                Ok(()) => Toasts::show(Kind::Success, t!("settings-connection-ok"), cx),
                Err(err) => Toasts::with_detail(
                    Kind::Failed,
                    t!("settings-connection-failed"),
                    err.to_string(),
                    cx,
                ),
            });
        })
        .detach();
    }

    fn open_data_folder(&self) {
        if let Ok(dir) = storage::data_dir() {
            let _ = Command::new("xdg-open").arg(dir).spawn();
        }
    }

    fn open_log_folder(&self) {
        if let Ok(dir) = storage::log_dir() {
            let _ = Command::new("xdg-open").arg(dir).spawn();
        }
    }

    fn reset_all(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async {
                    return storage::reset_settings();
                })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => {
                    let defaults = Settings::default();
                    this.suppress_input_save = true;
                    this.audio_languages
                        .update(cx, |f, cx| f.set_text(&defaults.audio_languages, cx));
                    this.subtitle_languages
                        .update(cx, |f, cx| f.set_text(&defaults.subtitle_languages, cx));
                    this.subtitle_font
                        .update(cx, |f, cx| f.set_text(&defaults.subtitle_font, cx));
                    this.custom_ca_path
                        .update(cx, |f, cx| f.set_text(&defaults.custom_ca_path, cx));
                    this.http_proxy_url
                        .update(cx, |f, cx| f.set_text(&defaults.http_proxy_url, cx));
                    this.suppress_input_save = false;
                    this.settings = defaults;
                    nav_keys::set(Self::to_nav_mode(this.settings.vim_navigation), cx);
                    image_quality::set(Self::to_art_quality(this.settings.image_quality), cx);
                    cx.emit(SettingsEvent::AppearanceChanged {
                        theme: this.settings.theme,
                        reduce_motion: this.settings.reduce_motion,
                    });
                    SystemState::notify_settings_changed(cx);
                    Toasts::show(Kind::Success, t!("settings-about-reset-done"), cx);
                    cx.notify();
                }
                Err(err) => {
                    Toasts::with_detail(
                        Kind::Failed,
                        t!("settings-about-reset-failed"),
                        err.to_string(),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn wash(&self, theme: &ui::Theme) -> impl IntoElement {
        let wash = Wash::new()
            .corner_radius(theme.radius)
            .blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..theme.primary
                },
                [0.18, 0.15],
                [0.45, 0.70],
            )
            .blob(
                Hsla {
                    a: WASH_ALPHA * 0.85,
                    ..theme.status_info
                },
                [0.72, 0.05],
                [0.45, 0.80],
            );
        return div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(WASH_HEIGHT))
            .child(wash);
    }

    /// Renders one setting row with a yellow warning tint while `wired` is false.
    /// Flip `wired` to `true` once the rest of the app reads and applies this setting.
    fn setting_row(
        title: SharedString,
        description: SharedString,
        control: impl IntoElement,
        _wired: bool,
        theme: &ui::Theme,
    ) -> impl IntoElement {
        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(16.0))
            .gap_y(px(10.0))
            .px(px(14.0))
            .py(px(14.0))
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                div()
                    .flex_1()
                    .min_w(px(170.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Label::new(title).font_weight(FontWeight::MEDIUM))
                    .child(
                        Label::new(description)
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(div().flex_none().child(control));
    }

    fn info_row(title: SharedString, description: SharedString, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .px(px(14.0))
            .py(px(14.0))
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(Label::new(title).font_weight(FontWeight::MEDIUM))
            .child(
                Label::new(description)
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            );
    }

    fn picker_button(
        id: &'static str,
        label: SharedString,
        on_click: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> gpui::Div {
        let trigger: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let read = trigger.clone();
        return dropdown::track_trigger(
            &trigger,
            Button::new(id)
                .outline()
                .small()
                .min_w(px(120.0))
                .label(label)
                .trailing("icons/chevron-down.svg")
                .on_click(move |_, window, cx| {
                    let at = dropdown::anchor_below_right(read.get(), window.mouse_position());
                    on_click(at, window, cx);
                }),
        );
    }

    fn narrow_index(
        &self,
        theme: &ui::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let last = Section::ALL.len().saturating_sub(1);
        let rows: Vec<AnyElement> = Section::ALL
            .into_iter()
            .enumerate()
            .map(|(idx, section)| {
                let row_id = ElementId::Name(SharedString::from(format!(
                    "settings-index-{}",
                    section.id()
                )));
                let row = div()
                    .id(row_id.clone())
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .cursor_pointer()
                    .when(idx < last, |this| {
                        return this
                            .border_b_1()
                            .border_color(theme.border.opacity(0.45));
                    })
                    .hover(|style| return style.bg(theme.secondary_hover.opacity(0.6)))
                    .child(
                        div()
                            .w(px(INDEX_ICON_TILE))
                            .h(px(INDEX_ICON_TILE))
                            .flex_none()
                            .rounded(px(8.0))
                            .bg(theme.secondary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(icons::path(section.icon()))
                                    .size(px(ENTRY_ICON))
                                    .flex_none()
                                    .text_color(theme.primary),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(Label::new(section.label()).font_weight(FontWeight::MEDIUM))
                            .child(
                                Label::new(section.summary())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground)
                                    .truncate(),
                            ),
                    )
                    .child(
                        svg()
                            .path(icons::path("icons/chevron-right.svg"))
                            .size(px(14.0))
                            .flex_none()
                            .text_color(theme.muted_foreground),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_section(section, cx);
                    }));
                return row
                    .pressing(&row_id, PRESS_SCALE_CARD, window, cx)
                    .into_any_element();
            })
            .collect();
        return div()
            .rounded(theme.radius)
            .overflow_hidden()
            .border_1()
            .border_color(theme.border.opacity(0.6))
            .bg(theme.sidebar.opacity(0.55))
            .flex()
            .flex_col()
            .children(rows);
    }

    fn section_tabs(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        return div()
            .id("settings-section-tabs")
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .pb(px(4.0))
            .children(Section::ALL.into_iter().map(|section| {
                let active = self.section == section;
                return Button::new(SharedString::from(format!("tab-{}", section.id())))
                    .ghost()
                    .small()
                    .flex_none()
                    .rounded_full()
                    .px(px(14.0))
                    .fill(
                        match active {
                            true => theme.secondary_active,
                            false => Hsla::transparent_black(),
                        },
                        theme.secondary_hover,
                    )
                    .border_1()
                    .border_color(match active {
                        true => theme.border,
                        false => Hsla::transparent_black(),
                    })
                    .tint(match active {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .label(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_section(section, cx);
                    }));
            }));
    }

    fn nav_list(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        return div()
            .w(px(NAV_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(Section::ALL.into_iter().map(|section| {
                let active = self.section == section;
                return Button::new(section.id())
                    .ghost()
                    .w_full()
                    .h(px(ENTRY_HEIGHT))
                    .justify_start()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .fill(
                        match active {
                            true => theme.secondary,
                            false => Hsla::transparent_black(),
                        },
                        theme.secondary_hover,
                    )
                    .tint(match active {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .leading(
                        svg()
                            .path(icons::path(section.icon()))
                            .size(px(ENTRY_ICON))
                            .flex_none()
                            .text_color(match active {
                                true => theme.primary,
                                false => theme.muted_foreground,
                            }),
                    )
                    .label(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_section(section, cx);
                    }));
            }));
    }

    fn hwdec_label(value: HwDec) -> SharedString {
        return match value {
            HwDec::Auto => t!("settings-hwdec-auto"),
            HwDec::Off => t!("settings-hwdec-off"),
            HwDec::Vaapi => t!("settings-hwdec-vaapi"),
            HwDec::Nvdec => t!("settings-hwdec-nvdec"),
            HwDec::Vulkan => t!("settings-hwdec-vulkan"),
        };
    }

    fn quality_label(value: MaxQuality) -> SharedString {
        return match value {
            MaxQuality::Auto => t!("settings-max-quality-auto"),
            MaxQuality::Uhd4k => SharedString::new_static("4K"),
            MaxQuality::Hd1080p => SharedString::new_static("1080p"),
            MaxQuality::Hd720p => SharedString::new_static("720p"),
            MaxQuality::Sd480p => SharedString::new_static("480p"),
            MaxQuality::Mbps8 => SharedString::new_static("8 Mbps"),
            MaxQuality::Mbps4 => SharedString::new_static("4 Mbps"),
            MaxQuality::Mbps2 => SharedString::new_static("2 Mbps"),
        };
    }

    fn subtitle_mode_label(value: SubtitleMode) -> SharedString {
        return match value {
            SubtitleMode::Off => t!("settings-subtitle-mode-off"),
            SubtitleMode::Smart => t!("settings-subtitle-mode-smart"),
            SubtitleMode::Always => t!("settings-subtitle-mode-always"),
            SubtitleMode::ForcedOnly => t!("settings-subtitle-mode-forced"),
        };
    }

    fn subtitle_color_label(value: SubtitleColor) -> SharedString {
        return match value {
            SubtitleColor::White => t!("settings-subtitle-color-white"),
            SubtitleColor::Yellow => t!("settings-subtitle-color-yellow"),
            SubtitleColor::Green => t!("settings-subtitle-color-green"),
            SubtitleColor::Cyan => t!("settings-subtitle-color-cyan"),
        };
    }

    fn subtitle_edge_label(value: SubtitleEdge) -> SharedString {
        return match value {
            SubtitleEdge::Outline => t!("settings-subtitle-edge-outline"),
            SubtitleEdge::Shadow => t!("settings-subtitle-edge-shadow"),
            SubtitleEdge::None => t!("settings-subtitle-edge-none"),
        };
    }

    fn image_quality_label(value: ImageQuality) -> SharedString {
        return match value {
            ImageQuality::Original => t!("settings-image-original"),
            ImageQuality::High => t!("settings-image-high"),
            ImageQuality::Medium => t!("settings-image-medium"),
            ImageQuality::Low => t!("settings-image-low"),
        };
    }

    fn log_level_label(value: LogLevel) -> SharedString {
        return match value {
            LogLevel::Error => t!("settings-log-error"),
            LogLevel::Warn => t!("settings-log-warn"),
            LogLevel::Info => t!("settings-log-info"),
            LogLevel::Debug => t!("settings-log-debug"),
        };
    }

    fn log_retention_label(value: LogRetention) -> SharedString {
        return match value {
            LogRetention::TwelveHours => t!("settings-log-retention-12h"),
            LogRetention::OneDay => t!("settings-log-retention-1d"),
            LogRetention::OneWeek => t!("settings-log-retention-1w"),
            LogRetention::ThreeMonths => t!("settings-log-retention-3m"),
            LogRetention::SixMonths => t!("settings-log-retention-6m"),
            LogRetention::OneYear => t!("settings-log-retention-1y"),
        };
    }

    fn sort_key_label(key: &str) -> SharedString {
        return match key {
            "title" => t!("library-sort-title"),
            "year" => t!("library-sort-year"),
            "rating" => t!("library-sort-rating"),
            "runtime" => t!("library-sort-runtime"),
            "date_played" => t!("library-sort-date-played"),
            _ => t!("library-sort-date-added"),
        };
    }

    fn to_art_quality(val: ImageQuality) -> ArtQuality {
        return match val {
            ImageQuality::Original => ArtQuality::Original,
            ImageQuality::High => ArtQuality::High,
            ImageQuality::Medium => ArtQuality::Medium,
            ImageQuality::Low => ArtQuality::Low,
        };
    }

    fn filter_key_label(key: &str) -> SharedString {
        return match key {
            "continuing" => t!("shows-filter-continuing"),
            "unwatched" => t!("movies-filter-unwatched"),
            "favorites" => t!("movies-filter-favorites"),
            "movies" => t!("favorites-filter-movies"),
            "shows" => t!("favorites-filter-shows"),
            "episodes" => t!("favorites-filter-episodes"),
            _ => t!("movies-filter-all"),
        };
    }

    fn u32_picker(
        id: &'static str,
        key: &'static str,
        current: u32,
        options: &'static [u32],
        format: fn(u32) -> String,
        apply: fn(&mut Settings, u32),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let weak = cx.weak_entity();
        return Self::picker_button(id, SharedString::from(format(current)), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for &value in options {
                let weak_item = weak.clone();
                let icon = match current == value {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(format(value), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        apply(&mut this.settings, value);
                        this.persist(key, value.to_string(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });
    }

    fn string_picker(
        &self,
        id: &'static str,
        key: &'static str,
        current: &str,
        options: &'static [ChoiceOption],
        apply: fn(&mut Settings, String),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = options
            .iter()
            .find(|(k, _)| return *k == current)
            .map(|(_, f)| return f())
            .unwrap_or_else(|| return SharedString::from(current.to_owned()));
        let current = current.to_owned();
        let weak = cx.weak_entity();
        return Self::picker_button(id, label, move |pos, _window, cx| {
            let mut rows = Vec::new();
            for &(opt_key, label_fn) in options {
                let weak_item = weak.clone();
                let icon = match current == opt_key {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(label_fn(), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        apply(&mut this.settings, opt_key.to_owned());
                        this.persist(key, opt_key.to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });
    }

    fn appearance_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let theme_options = [
            (ThemeChoice::Dark, t!("settings-theme-dark")),
            (ThemeChoice::Light, t!("settings-theme-light")),
            (ThemeChoice::System, t!("settings-theme-system")),
        ];
        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-theme"),
                t!("settings-theme-desc"),
                TabBar::segmented("settings-theme", theme_options, self.settings.theme, move |val, _, cx| {
                    let val = *val;
                    let _ = weak.update(cx, |this, cx| {
                        this.settings.theme = val;
                        this.persist("theme", val.as_str().to_owned(), cx);
                        cx.emit(SettingsEvent::AppearanceChanged {
                            theme: this.settings.theme,
                            reduce_motion: this.settings.reduce_motion,
                        });
                        cx.notify();
                    });
                }),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-reduce-motion"),
                t!("settings-reduce-motion-desc"),
                Switch::new("settings-reduce-motion", self.settings.reduce_motion)
                    .name(t!("settings-reduce-motion"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.reduce_motion = !this.settings.reduce_motion;
                        this.persist_bool("reduce_motion", this.settings.reduce_motion, cx);
                        cx.emit(SettingsEvent::AppearanceChanged {
                            theme: this.settings.theme,
                            reduce_motion: this.settings.reduce_motion,
                        });
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .into_any_element();
    }

    fn playback_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let weak_hw = cx.weak_entity();
        let cur_hw = self.settings.hwdec;
        let hw_btn = Self::picker_button("settings-hwdec", Self::hwdec_label(cur_hw), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in HwDec::ALL {
                let weak_item = weak_hw.clone();
                let icon = match cur_hw == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::hwdec_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.hwdec = val;
                        this.persist("hwdec", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_hw.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        let weak_q = cx.weak_entity();
        let cur_q = self.settings.max_quality;
        let q_btn = Self::picker_button("settings-max-quality", Self::quality_label(cur_q), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in MaxQuality::ALL {
                let weak_item = weak_q.clone();
                let icon = match cur_q == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::quality_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.max_quality = val;
                        this.persist("max_quality", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_q.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        let weak_skip = cx.weak_entity();
        let skip_options = [
            (SkipMode::Off, t!("settings-skip-off")),
            (SkipMode::Ask, t!("settings-skip-ask")),
            (SkipMode::Auto, t!("settings-skip-auto")),
        ];
        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(t!("settings-hwdec"), t!("settings-hwdec-desc"), hw_btn, true, theme))
            .child(Self::setting_row(t!("settings-max-quality"), t!("settings-max-quality-desc"), q_btn, true, theme))
            .child(Self::setting_row(
                t!("settings-prefer-direct-play"),
                t!("settings-prefer-direct-play-desc"),
                Switch::new("settings-prefer-direct-play", self.settings.prefer_direct_play)
                    .name(t!("settings-prefer-direct-play"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.prefer_direct_play = !this.settings.prefer_direct_play;
                        this.persist_bool("prefer_direct_play", this.settings.prefer_direct_play, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-auto-play-next"),
                t!("settings-auto-play-next-desc"),
                Switch::new("settings-auto-play-next", self.settings.auto_play_next)
                    .name(t!("settings-auto-play-next"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.auto_play_next = !this.settings.auto_play_next;
                        this.persist_bool("auto_play_next", this.settings.auto_play_next, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-skip-intros"),
                t!("settings-skip-intros-desc"),
                TabBar::segmented("settings-skip-intros", skip_options, self.settings.skip_intros, move |val, _, cx| {
                    let val = *val;
                    let _ = weak_skip.update(cx, |this, cx| {
                        this.settings.skip_intros = val;
                        this.persist("skip_intros", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-remember-volume"),
                t!("settings-remember-volume-desc"),
                Switch::new("settings-remember-volume", self.settings.remember_volume)
                    .name(t!("settings-remember-volume"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.remember_volume = !this.settings.remember_volume;
                        this.persist_bool("remember_volume", this.settings.remember_volume, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-default-volume"),
                t!("settings-default-volume-desc"),
                Self::u32_picker(
                    "settings-default-volume",
                    "default_volume",
                    self.settings.default_volume,
                    &[25, 50, 75, 100],
                    |v| return format!("{v}%"),
                    |s, v| s.default_volume = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-volume-step"),
                t!("settings-volume-step-desc"),
                Self::u32_picker(
                    "settings-volume-step",
                    "volume_step",
                    self.settings.volume_step,
                    &[1, 2, 5, 10],
                    |v| return format!("{v}%"),
                    |s, v| s.volume_step = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-seek-short"),
                t!("settings-seek-short-desc"),
                Self::u32_picker(
                    "settings-seek-short",
                    "seek_short_secs",
                    self.settings.seek_short_secs,
                    &[5, 10, 15],
                    |v| return format!("{v} s"),
                    |s, v| s.seek_short_secs = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-seek-long"),
                t!("settings-seek-long-desc"),
                Self::u32_picker(
                    "settings-seek-long",
                    "seek_long_secs",
                    self.settings.seek_long_secs,
                    &[15, 30, 60],
                    |v| return format!("{v} s"),
                    |s, v| s.seek_long_secs = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-watched-threshold"),
                t!("settings-watched-threshold-desc"),
                Self::u32_picker(
                    "settings-watched-threshold",
                    "watched_threshold",
                    self.settings.watched_threshold,
                    &[75, 80, 85, 90, 95],
                    |v| return format!("{v}%"),
                    |s, v| s.watched_threshold = v,
                    cx,
                ),
                true,
                theme,
            ))
            .into_any_element();
    }

    fn audio_subtitles_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let weak_mode = cx.weak_entity();
        let cur_mode = self.settings.subtitle_mode;
        let mode_btn = Self::picker_button("settings-sub-mode", Self::subtitle_mode_label(cur_mode), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in SubtitleMode::ALL {
                let weak_item = weak_mode.clone();
                let icon = match cur_mode == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::subtitle_mode_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.subtitle_mode = val;
                        this.persist("subtitle_mode", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_mode.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        let weak_color = cx.weak_entity();
        let cur_color = self.settings.subtitle_color;
        let color_btn = Self::picker_button("settings-sub-color", Self::subtitle_color_label(cur_color), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in SubtitleColor::ALL {
                let weak_item = weak_color.clone();
                let icon = match cur_color == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::subtitle_color_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.subtitle_color = val;
                        this.persist("subtitle_color", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_color.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        let weak_edge = cx.weak_entity();
        let cur_edge = self.settings.subtitle_edge;
        let edge_btn = Self::picker_button("settings-sub-edge", Self::subtitle_edge_label(cur_edge), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in SubtitleEdge::ALL {
                let weak_item = weak_edge.clone();
                let icon = match cur_edge == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::subtitle_edge_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.subtitle_edge = val;
                        this.persist("subtitle_edge", val.as_str().to_owned(), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_edge.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-audio-languages"),
                t!("settings-audio-languages-desc"),
                div().w(px(220.0)).child(self.audio_languages.clone()),
                true,
                theme,
            ))
            .child(Self::setting_row(t!("settings-subtitle-mode"), t!("settings-subtitle-mode-desc"), mode_btn, true, theme))
            .child(Self::setting_row(
                t!("settings-subtitle-languages"),
                t!("settings-subtitle-languages-desc"),
                div().w(px(220.0)).child(self.subtitle_languages.clone()),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-prefer-sdh"),
                t!("settings-prefer-sdh-desc"),
                Switch::new("settings-prefer-sdh", self.settings.prefer_sdh)
                    .name(t!("settings-prefer-sdh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.prefer_sdh = !this.settings.prefer_sdh;
                        this.persist_bool("prefer_sdh", this.settings.prefer_sdh, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-subtitle-font"),
                t!("settings-subtitle-font-desc"),
                div().w(px(200.0)).child(self.subtitle_font.clone()),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-subtitle-size"),
                t!("settings-subtitle-size-desc"),
                Self::u32_picker(
                    "settings-sub-size",
                    "subtitle_size",
                    self.settings.subtitle_size,
                    &[75, 100, 125, 150, 175],
                    |v| return format!("{v}%"),
                    |s, v| s.subtitle_size = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(t!("settings-subtitle-color"), t!("settings-subtitle-color-desc"), color_btn, true, theme))
            .child(Self::setting_row(t!("settings-subtitle-edge"), t!("settings-subtitle-edge-desc"), edge_btn, true, theme))
            .child(Self::setting_row(
                t!("settings-subtitle-bg-box"),
                t!("settings-subtitle-bg-box-desc"),
                Switch::new("settings-subtitle-bg-box", self.settings.subtitle_bg_box)
                    .name(t!("settings-subtitle-bg-box"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.subtitle_bg_box = !this.settings.subtitle_bg_box;
                        this.persist_bool("subtitle_bg_box", this.settings.subtitle_bg_box, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-subtitle-position"),
                t!("settings-subtitle-position-desc"),
                Self::u32_picker(
                    "settings-sub-pos",
                    "subtitle_position",
                    self.settings.subtitle_position,
                    &[70, 80, 85, 90, 95],
                    |v| return format!("{v}%"),
                    |s, v| s.subtitle_position = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-subtitle-delay-step"),
                t!("settings-subtitle-delay-step-desc"),
                Self::u32_picker(
                    "settings-sub-delay-step",
                    "subtitle_delay_step_ms",
                    self.settings.subtitle_delay_step_ms,
                    &[50, 100, 250, 500],
                    |v| return format!("{v} ms"),
                    |s, v| s.subtitle_delay_step_ms = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-subtitle-embedded-ass"),
                t!("settings-subtitle-embedded-ass-desc"),
                Switch::new("settings-sub-ass", self.settings.use_embedded_ass_style)
                    .name(t!("settings-subtitle-embedded-ass"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.use_embedded_ass_style = !this.settings.use_embedded_ass_style;
                        this.persist_bool("use_embedded_ass_style", this.settings.use_embedded_ass_style, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .into_any_element();
    }

    fn to_nav_mode(val: VimNavigation) -> NavMode {
        return match val {
            VimNavigation::Default => NavMode::Default,
            VimNavigation::On => NavMode::Vim,
            VimNavigation::Off => NavMode::Off,
        };
    }

    fn keyboard_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let options = [
            (VimNavigation::Default, t!("settings-vim-default")),
            (VimNavigation::On, t!("settings-vim-on")),
            (VimNavigation::Off, t!("settings-vim-off")),
        ];
        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-vim-nav"),
                t!("settings-vim-nav-desc"),
                TabBar::segmented("settings-vim-nav", options, self.settings.vim_navigation, move |val, _, cx| {
                    let val = *val;
                    let _ = weak.update(cx, |this, cx| {
                        this.settings.vim_navigation = val;
                        this.persist("vim_navigation", val.as_str().to_owned(), cx);
                        nav_keys::set(Self::to_nav_mode(val), cx);
                        cx.notify();
                    });
                }),
                true,
                theme,
            ))
            .into_any_element();
    }

    fn library_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        const SORTS: &[ChoiceOption] = &[
            ("date_added", || return SettingsView::sort_key_label("date_added")),
            ("title", || return SettingsView::sort_key_label("title")),
            ("year", || return SettingsView::sort_key_label("year")),
            ("rating", || return SettingsView::sort_key_label("rating")),
            ("runtime", || return SettingsView::sort_key_label("runtime")),
            ("date_played", || return SettingsView::sort_key_label("date_played")),
        ];
        const MOVIE_FILTERS: &[ChoiceOption] = &[
            ("all", || return SettingsView::filter_key_label("all")),
            ("unwatched", || return SettingsView::filter_key_label("unwatched")),
            ("favorites", || return SettingsView::filter_key_label("favorites")),
        ];
        const SHOW_FILTERS: &[ChoiceOption] = &[
            ("all", || return SettingsView::filter_key_label("all")),
            ("continuing", || return SettingsView::filter_key_label("continuing")),
            ("unwatched", || return SettingsView::filter_key_label("unwatched")),
            ("favorites", || return SettingsView::filter_key_label("favorites")),
        ];
        const FAVORITE_FILTERS: &[ChoiceOption] = &[
            ("all", || return SettingsView::filter_key_label("all")),
            ("movies", || return SettingsView::filter_key_label("movies")),
            ("shows", || return SettingsView::filter_key_label("shows")),
            ("episodes", || return SettingsView::filter_key_label("episodes")),
        ];
        const PLAYLIST_FILTERS: &[ChoiceOption] = &[
            ("all", || return SettingsView::filter_key_label("all")),
            ("favorites", || return SettingsView::filter_key_label("favorites")),
        ];

        let weak_img = cx.weak_entity();
        let cur_img = self.settings.image_quality;
        let img_btn = Self::picker_button("settings-image-quality", Self::image_quality_label(cur_img), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in ImageQuality::ALL {
                let weak_item = weak_img.clone();
                let icon = match cur_img == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::image_quality_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.image_quality = val;
                        this.persist("image_quality", val.as_str().to_owned(), cx);
                        image_quality::set(Self::to_art_quality(val), cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_img.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-library-movies-sort"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-movies-sort",
                    "default_movies_sort",
                    &self.settings.default_movies_sort,
                    SORTS,
                    |s, v| s.default_movies_sort = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-movies-filter"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-movies-filter",
                    "default_movies_filter",
                    &self.settings.default_movies_filter,
                    MOVIE_FILTERS,
                    |s, v| s.default_movies_filter = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-shows-sort"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-shows-sort",
                    "default_shows_sort",
                    &self.settings.default_shows_sort,
                    SORTS,
                    |s, v| s.default_shows_sort = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-shows-filter"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-shows-filter",
                    "default_shows_filter",
                    &self.settings.default_shows_filter,
                    SHOW_FILTERS,
                    |s, v| s.default_shows_filter = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-favorites-sort"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-favorites-sort",
                    "default_favorites_sort",
                    &self.settings.default_favorites_sort,
                    SORTS,
                    |s, v| s.default_favorites_sort = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-favorites-filter"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-favorites-filter",
                    "default_favorites_filter",
                    &self.settings.default_favorites_filter,
                    FAVORITE_FILTERS,
                    |s, v| s.default_favorites_filter = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-music-videos-sort"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-music-videos-sort",
                    "default_music_videos_sort",
                    &self.settings.default_music_videos_sort,
                    SORTS,
                    |s, v| s.default_music_videos_sort = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-music-videos-filter"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-music-videos-filter",
                    "default_music_videos_filter",
                    &self.settings.default_music_videos_filter,
                    MOVIE_FILTERS,
                    |s, v| s.default_music_videos_filter = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-playlists-sort"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-playlists-sort",
                    "default_playlists_sort",
                    &self.settings.default_playlists_sort,
                    SORTS,
                    |s, v| s.default_playlists_sort = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-library-playlists-filter"),
                t!("settings-library-sort-filter-desc"),
                self.string_picker(
                    "settings-playlists-filter",
                    "default_playlists_filter",
                    &self.settings.default_playlists_filter,
                    PLAYLIST_FILTERS,
                    |s, v| s.default_playlists_filter = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(t!("settings-image-quality"), t!("settings-image-quality-desc"), img_btn, true, theme))
            .into_any_element();
    }

    fn network_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let used = Self::format_cache_bytes(self.cache_bytes);
        let limit = Self::format_cache_limit(self.settings.cache_max_mb);
        let cache_desc = format!("{used} / {limit}");
        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-server-address"),
                t!("settings-server-address-desc", server = &self.session.server),
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("settings-test-connection")
                            .outline()
                            .small()
                            .label(t!("settings-connection-test"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.test_connection(cx);
                            })),
                    )
                    .child(
                        Button::new("settings-open-account")
                            .ghost()
                            .small()
                            .label(t!("settings-open-account"))
                            .on_click(|_, _, cx| {
                                router::navigate(Destination::Account, cx);
                            }),
                    ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-timeout"),
                t!("settings-timeout-desc"),
                Self::u32_picker(
                    "settings-timeout",
                    "connection_timeout_secs",
                    self.settings.connection_timeout_secs,
                    &[5, 10, 15, 30, 60],
                    |v| return format!("{v} s"),
                    |s, v| s.connection_timeout_secs = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-retry-count"),
                t!("settings-retry-count-desc"),
                Self::u32_picker(
                    "settings-retry-count",
                    "retry_count",
                    self.settings.retry_count,
                    &[0, 1, 2, 3, 5],
                    |v| return v.to_string(),
                    |s, v| s.retry_count = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-self-signed"),
                t!("settings-self-signed-desc"),
                Switch::new("settings-self-signed", self.settings.allow_self_signed)
                    .name(t!("settings-self-signed"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.allow_self_signed = !this.settings.allow_self_signed;
                        this.persist_bool("allow_self_signed", this.settings.allow_self_signed, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-ca-path"),
                t!("settings-ca-path-desc"),
                div().w(px(240.0)).child(self.custom_ca_path.clone()),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-cache-max"),
                t!("settings-cache-max-desc"),
                Self::u32_picker(
                    "settings-cache-max",
                    "cache_max_mb",
                    self.settings.cache_max_mb,
                    &[128, 256, 512, 1024, 2048, 4096],
                    Self::format_cache_limit,
                    |s, v| s.cache_max_mb = v,
                    cx,
                ),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-cache"),
                t!("settings-cache-desc", size = cache_desc.as_str()),
                Button::new("settings-clear-cache")
                    .outline()
                    .small()
                    .disabled(self.cache_bytes == 0)
                    .label(t!("settings-cache-clear"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_cache(cx);
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-proxy-enabled"),
                t!("settings-proxy-enabled-desc"),
                Switch::new("settings-proxy-enabled", self.settings.http_proxy_enabled)
                    .name(t!("settings-proxy-enabled"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.http_proxy_enabled = !this.settings.http_proxy_enabled;
                        this.persist_bool("http_proxy_enabled", this.settings.http_proxy_enabled, cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-proxy-url"),
                t!("settings-proxy-url-desc"),
                div().w(px(240.0)).child(self.http_proxy_url.clone()),
                true,
                theme,
            ))
            .into_any_element();
    }

    fn system_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let weak_log = cx.weak_entity();
        let cur_log = self.settings.log_level;
        let log_btn = Self::picker_button("settings-log-level", Self::log_level_label(cur_log), move |pos, _window, cx| {
            let mut rows = Vec::new();
            for val in LogLevel::ALL {
                let weak_item = weak_log.clone();
                let icon = match cur_log == val {
                    true => Some("icons/check.svg"),
                    false => None,
                };
                rows.push(Row::act(Self::log_level_label(val), icon, move |cx: &mut App| {
                    let _ = weak_item.update(cx, |this, cx| {
                        this.settings.log_level = val;
                        this.persist("log_level", val.as_str().to_owned(), cx);
                        SystemState::notify_settings_changed(cx);
                        cx.notify();
                    });
                }));
            }
            let _ = weak_log.update(cx, |this, cx| {
                this.open_menu(pos, rows, cx);
            });
        });

        let weak_ret = cx.weak_entity();
        let cur_ret = self.settings.log_retention;
        let retention_btn = Self::picker_button(
            "settings-log-retention",
            Self::log_retention_label(cur_ret),
            move |pos, _window, cx| {
                let mut rows = Vec::new();
                for val in LogRetention::ALL {
                    let weak_item = weak_ret.clone();
                    let icon = match cur_ret == val {
                        true => Some("icons/check.svg"),
                        false => None,
                    };
                    rows.push(Row::act(
                        Self::log_retention_label(val),
                        icon,
                        move |cx: &mut App| {
                            let _ = weak_item.update(cx, |this, cx| {
                                this.settings.log_retention = val;
                                this.persist("log_retention", val.as_str().to_owned(), cx);
                                SystemState::notify_settings_changed(cx);
                                cx.notify();
                            });
                        },
                    ));
                }
                let _ = weak_ret.update(cx, |this, cx| {
                    this.open_menu(pos, rows, cx);
                });
            },
        );

        return div()
            .flex()
            .flex_col()
            .child(Self::setting_row(
                t!("settings-notifications"),
                t!("settings-notifications-desc"),
                Switch::new("settings-notifications", self.settings.notifications_enabled)
                    .name(t!("settings-notifications"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.notifications_enabled = !this.settings.notifications_enabled;
                        this.persist_bool("notifications_enabled", this.settings.notifications_enabled, cx);
                        SystemState::notify_settings_changed(cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-mpris"),
                t!("settings-mpris-desc"),
                Switch::new("settings-mpris", self.settings.mpris_enabled)
                    .name(t!("settings-mpris"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.mpris_enabled = !this.settings.mpris_enabled;
                        this.persist_bool("mpris_enabled", this.settings.mpris_enabled, cx);
                        SystemState::notify_settings_changed(cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-rich-presence"),
                t!("settings-rich-presence-desc"),
                Switch::new("settings-rich-presence", self.settings.rich_presence_enabled)
                    .name(t!("settings-rich-presence"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.rich_presence_enabled = !this.settings.rich_presence_enabled;
                        this.persist_bool("rich_presence_enabled", this.settings.rich_presence_enabled, cx);
                        SystemState::notify_settings_changed(cx);
                        cx.notify();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-log-level"),
                t!("settings-log-level-desc"),
                log_btn,
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-log-retention"),
                t!("settings-log-retention-desc"),
                retention_btn,
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-open-log-folder"),
                t!("settings-open-log-folder-desc"),
                Button::new("settings-open-logs")
                    .outline()
                    .small()
                    .label(t!("settings-action-open"))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.open_log_folder();
                    })),
                true,
                theme,
            ))
            .child(Self::info_row(
                t!("settings-telemetry"),
                t!("settings-telemetry-desc"),
                theme,
            ))
            .into_any_element();
    }

    fn about_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let version = env!("CARGO_PKG_VERSION");
        let commit = option_env!("JELLIUM_COMMIT").unwrap_or("dev");
        let date = option_env!("JELLIUM_BUILD_DATE").unwrap_or("unknown");
        return div()
            .flex()
            .flex_col()
            .child(Self::info_row(
                t!("settings-about-build"),
                t!(
                    "settings-about-build-desc",
                    version = version,
                    commit = commit,
                    date = date
                ),
                theme,
            ))
            .child(Self::info_row(
                t!("settings-about-contributors"),
                t!("settings-about-contributors-desc"),
                theme,
            ))
            .child(Self::info_row(
                t!("settings-about-license"),
                t!("settings-about-license-desc"),
                theme,
            ))
            .child(Self::info_row(
                t!("settings-telemetry"),
                t!("settings-telemetry-desc"),
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-about-open-data"),
                t!("settings-about-open-data-desc"),
                Button::new("settings-open-data")
                    .outline()
                    .small()
                    .label(t!("settings-action-open"))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.open_data_folder();
                    })),
                true,
                theme,
            ))
            .child(Self::setting_row(
                t!("settings-about-reset"),
                t!("settings-about-reset-desc"),
                Button::new("settings-reset-all")
                    .outline()
                    .small()
                    .label(t!("settings-about-reset-action"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reset_all(cx);
                    })),
                true,
                theme,
            ))
            .into_any_element();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&handle, cx);
                }
            });
        }
        let theme = *cx.theme();
        let window_width = f32::from(window.bounds().size.width);
        let narrow_chrome = window_width < NARROW_WIDTH;
        let head = match narrow_chrome {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let panel_width = match self.root_bounds.get() {
            Some(bounds) if f32::from(bounds.size.width) > 0.0 => f32::from(bounds.size.width),
            _ => window_width,
        };
        let mode = layout_mode(panel_width);
        let section_body = match self.section {
            Section::Appearance => self.appearance_section(&theme, cx),
            Section::Playback => self.playback_section(&theme, cx),
            Section::AudioSubtitles => self.audio_subtitles_section(&theme, cx),
            Section::Keyboard => self.keyboard_section(&theme, cx),
            Section::Library => self.library_section(&theme, cx),
            Section::Network => self.network_section(&theme, cx),
            Section::System => self.system_section(&theme, cx),
            Section::About => self.about_section(&theme, cx),
        };
        let animate = |id: String, content: gpui::Div, cx: &App| -> AnyElement {
            if cx.reduce_motion() {
                return content.into_any_element();
            }
            return content
                .with_animation(
                    ElementId::Name(id.into()),
                    Animation::new(SECTION_ENTER_SPAN).with_easing(ease_out_quint()),
                    |this, delta| {
                        let scale = SECTION_ENTER_SCALE + (1.0 - SECTION_ENTER_SCALE) * delta;
                        return this
                            .layer_scale(scale)
                            .when(delta < 0.995, |el| {
                                return el.opacity(0.25 + 0.75 * delta);
                            });
                    },
                )
                .into_any_element();
        };

        let root_bounds = self.root_bounds.clone();
        let content = match mode {
            LayoutMode::Narrow => {
                if self.narrow_detail {
                    let body = animate(
                        format!("settings-narrow-detail-{}", self.section_anim_gen),
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .children(Some(section_body)),
                        cx,
                    );
                    div()
                        .relative()
                        .size_full()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .px(px(PANEL_PAD))
                        .pt(px(head))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("settings-back-to-index")
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .cursor_pointer()
                                        .text_size(theme.text(Text::Label))
                                        .text_color(theme.muted_foreground)
                                        .hover(|style| return style.text_color(theme.foreground))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.back_to_index(cx);
                                        }))
                                        .child(
                                            svg()
                                                .path(icons::path("icons/chevron-left.svg"))
                                                .size(px(14.0))
                                                .flex_none()
                                                .text_color(theme.muted_foreground),
                                        )
                                        .child(t!("settings-title")),
                                )
                                .child(
                                    Label::new(self.section.label())
                                        .heading("settings-title", 1)
                                        .text_size(theme.text(Text::Display))
                                        .font_weight(FontWeight::BOLD),
                                ),
                        )
                        .child(
                            div().flex_1().min_w_0().min_h_0().child(
                                Scroller::new("settings-scroll", &self.scrollbar)
                                    .size_full()
                                    .pb(px(PANEL_PAD))
                                    .child(body),
                            ),
                        )
                        .into_any_element()
                } else {
                    let index = animate(
                        format!("settings-narrow-index-{}", self.section_anim_gen),
                        self.narrow_index(&theme, window, cx),
                        cx,
                    );
                    div()
                        .relative()
                        .size_full()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(22.0))
                        .px(px(PANEL_PAD))
                        .pt(px(head))
                        .child(
                            Label::new(t!("settings-title"))
                                .heading("settings-title", 1)
                                .text_size(theme.text(Text::Display))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            div().flex_1().min_w_0().min_h_0().child(
                                Scroller::new("settings-scroll", &self.scrollbar)
                                    .size_full()
                                    .pb(px(PANEL_PAD))
                                    .child(index),
                            ),
                        )
                        .into_any_element()
                }
            }
            LayoutMode::Medium => {
                let card = animate(
                    format!("settings-medium-section-{}", self.section_anim_gen),
                    div()
                        .w_full()
                        .rounded(theme.radius)
                        .overflow_hidden()
                        .border_1()
                        .border_color(theme.border.opacity(0.6))
                        .child(section_body),
                    cx,
                );
                div()
                    .relative()
                    .size_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .px(px(PANEL_PAD))
                    .pt(px(head))
                    .child(
                        Label::new(t!("settings-title"))
                            .heading("settings-title", 1)
                            .text_size(theme.text(Text::Display))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(self.section_tabs(&theme, cx))
                    .child(
                        div().flex_1().min_w_0().min_h_0().child(
                            Scroller::new("settings-scroll", &self.scrollbar)
                                .size_full()
                                .pb(px(PANEL_PAD))
                                .child(card),
                        ),
                    )
                    .into_any_element()
            }
            LayoutMode::Wide => {
                let section_content = div()
                    .max_w(px(CONTENT_MAX_WIDTH))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        Label::new(self.section.label())
                            .heading("settings-section-title", 2)
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .rounded(theme.radius)
                            .overflow_hidden()
                            .border_1()
                            .border_color(theme.border.opacity(0.6))
                            .child(section_body),
                    );
                let animated_section = animate(
                    format!("settings-section-enter-{}", self.section_anim_gen),
                    section_content,
                    cx,
                );
                let layout = div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(NAV_GAP))
                    .child(self.nav_list(&theme, cx))
                    .child(
                        div().flex_1().min_w_0().min_h_0().child(
                            Scroller::new("settings-scroll", &self.scrollbar)
                                .size_full()
                                .pb(px(PANEL_PAD))
                                .child(animated_section),
                        ),
                    );
                div()
                    .relative()
                    .size_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(22.0))
                    .px(px(PANEL_PAD))
                    .pt(px(head))
                    .child(
                        Label::new(t!("settings-title"))
                            .heading("settings-title", 1)
                            .text_size(theme.text(Text::Display))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(layout)
                    .into_any_element()
            }
        };
        return div()
            .id("settings-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.wash(&theme))
            .child(
                div()
                    .size_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        root_bounds.set(bounds.into_iter().next());
                    })
                    .child(content),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_mode_matches_responsive_breakpoints() {
        assert_eq!(layout_mode(420.0), LayoutMode::Narrow);
        assert_eq!(layout_mode(599.0), LayoutMode::Narrow);
        assert_eq!(layout_mode(600.0), LayoutMode::Medium);
        assert_eq!(layout_mode(899.0), LayoutMode::Medium);
        assert_eq!(layout_mode(900.0), LayoutMode::Wide);
        assert_eq!(layout_mode(1280.0), LayoutMode::Wide);
    }
}
