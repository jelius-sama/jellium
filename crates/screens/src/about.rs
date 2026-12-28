/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

//! Redesigned About screen cards, build/license helpers, and root-level glass modals.

use std::process::Command;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementId, Entity, FontWeight, Hsla, IntoElement,
    Render, ScrollHandle, SharedString, Window, div, img, prelude::*, px, svg,
};

use i18n::t;
use state::toast::{Kind, Toasts};
use ui::{
    ActiveTheme as _, Artwork, Button, Input, Label, PRESS_SCALE_CARD, Pressing as _, Scrollbar,
    Scroller, Text,
};
use views::branding;
use views::dialog::{self, ConfirmDialogSpec, DIALOG_WIDTH, DialogOverlay};

include!(concat!(env!("OUT_DIR"), "/about_data.rs"));

const SOURCE_URL: &str = "https://git.jelius.dev/jelius-sama/jellium";
const WIKI_URL: &str = "https://git.jelius.dev/jelius-sama/jellium/wiki";
const MAINTAINER_URL: &str = "https://jelius.dev";
const MAINTAINER_HANDLE: &str = "jelius.dev · git.jelius.dev/jelius-sama";
const DEFAULT_CHANNEL: &str = "Local build";
const UNKNOWN: &str = "unknown";

const HERO_LOGO_SIZE: f32 = 64.0;
const HERO_LOGO_RADIUS: f32 = 14.0;
const AVATAR_MAINTAINER: f32 = 44.0;
const AVATAR_CONTRIBUTOR: f32 = 34.0;
const LICENSE_DIALOG_WIDTH: f32 = 620.0;
const LIBRARIES_DIALOG_WIDTH: f32 = 560.0;
const MODAL_LIST_HEIGHT: f32 = 340.0;
const LICENSE_BODY_HEIGHT: f32 = 380.0;

const JELLIUM_LICENSE: &str = include_str!("../../../LICENSE");
const INTER_LICENSE: &str = include_str!("../../../assets/fonts/LICENSE.txt");
const CATPPUCCIN_LICENSE: &str = include_str!("../../../assets/themes/LICENSE");
const ICONS_OVERVIEW_LICENSE: &str = include_str!("../../../assets/icons/LICENSE");
const ICONS_COMMON_LICENSE: &str = include_str!("../../../assets/icons/common/LICENSE");
const ICONS_SOLAR_LICENSE: &str = include_str!("../../../assets/icons/solar/LICENSE");
const ICONS_LUCIDE_LICENSE: &str = include_str!("../../../assets/icons/lucide/LICENSE");
const ICONS_ICONOIR_LICENSE: &str = include_str!("../../../assets/icons/iconoir/LICENSE");
const ICONS_REMIX_LICENSE: &str = include_str!("../../../assets/icons/remix/LICENSE");

/// Responsive column count matching `settings::LayoutMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AboutLayout {
    Narrow,
    Medium,
    Wide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LicenseFilter {
    #[default]
    All,
    Mit,
    Apache2,
    Other,
}

impl LicenseFilter {
    const ALL: [Self; 4] = [Self::All, Self::Mit, Self::Apache2, Self::Other];

    fn id(self) -> &'static str {
        return match self {
            Self::All => "about-lib-filter-all",
            Self::Mit => "about-lib-filter-mit",
            Self::Apache2 => "about-lib-filter-apache",
            Self::Other => "about-lib-filter-other",
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::All => t!("settings-about-filter-all"),
            Self::Mit => t!("settings-about-filter-mit"),
            Self::Apache2 => t!("settings-about-filter-apache"),
            Self::Other => t!("settings-about-filter-other"),
        };
    }

    fn matches(self, license: &str) -> bool {
        let lower = license.to_ascii_lowercase();
        return match self {
            Self::All => true,
            Self::Mit => lower.contains("mit"),
            Self::Apache2 => lower.contains("apache-2.0") || lower.contains("apache 2.0"),
            Self::Other => {
                !lower.contains("mit")
                    && !lower.contains("apache-2.0")
                    && !lower.contains("apache 2.0")
            }
        };
    }
}

/// Snapshot of compile-time and runtime metadata shown in the Build card and copied as JSON.
#[derive(Clone, Debug)]
struct BuildInfo {
    version: String,
    commit: String,
    built: String,
    channel: String,
    libmpv: String,
    display_server: String,
    renderer: String,
    jellyfin_server: String,
}

impl BuildInfo {
    fn collect(server_version: Option<&str>, window: &Window) -> Self {
        let version = env!("CARGO_PKG_VERSION").to_owned();
        let commit = option_env!("JELLIUM_COMMIT")
            .map(str::trim)
            .filter(|s| return !s.is_empty())
            .unwrap_or(UNKNOWN)
            .to_owned();
        let built = option_env!("JELLIUM_BUILD_DATE")
            .map(str::trim)
            .filter(|s| return !s.is_empty())
            .unwrap_or(UNKNOWN)
            .to_owned();
        let channel = option_env!("JELLIUM_CHANNEL")
            .map(str::trim)
            .filter(|s| return !s.is_empty())
            .unwrap_or(DEFAULT_CHANNEL)
            .to_owned();
        let jellyfin_server = server_version
            .map(str::trim)
            .filter(|s| return !s.is_empty())
            .unwrap_or(UNKNOWN)
            .to_owned();
        return Self {
            version,
            commit,
            built,
            channel,
            libmpv: mpv::client_version(),
            display_server: detect_display_server(),
            renderer: detect_renderer(window),
            jellyfin_server,
        };
    }

    fn to_json(&self) -> String {
        let value = serde_json::json!({
            "version": self.version,
            "commit": self.commit,
            "built": self.built,
            "channel": self.channel,
            "libmpv": self.libmpv,
            "display_server": self.display_server,
            "renderer": self.renderer,
            "jellyfin_server": self.jellyfin_server,
        });
        return serde_json::to_string_pretty(&value).unwrap_or_else(|_| return value.to_string());
    }
}

fn detect_display_server() -> String {
    if let Ok(session) = std::env::var("XDG_SESSION_TYPE") {
        let trimmed = session.trim();
        if trimmed.eq_ignore_ascii_case("wayland") {
            return "Wayland".to_owned();
        }
        if trimmed.eq_ignore_ascii_case("x11") {
            return "X11".to_owned();
        }
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return "Wayland".to_owned();
    }
    if std::env::var_os("DISPLAY").is_some() {
        return "X11".to_owned();
    }
    return UNKNOWN.to_owned();
}

fn detect_renderer(window: &Window) -> String {
    let Some(specs) = window.gpu_specs() else {
        return UNKNOWN.to_owned();
    };
    let driver = specs.driver_name.trim();
    let device = specs.device_name.trim();
    if !driver.is_empty() {
        return format!("Vulkan · {driver}");
    }
    if !device.is_empty() {
        return format!("Vulkan · {device}");
    }
    return "Vulkan".to_owned();
}

fn open_url(url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return;
    }
    let _ = Command::new("xdg-open").arg(trimmed).spawn();
}

fn icons_license_bundle() -> String {
    return format!(
        "{ICONS_OVERVIEW_LICENSE}\n\n\
         ============================================================\n\
         common/\n\
         ============================================================\n\n\
         {ICONS_COMMON_LICENSE}\n\n\
         ============================================================\n\
         solar/\n\
         ============================================================\n\n\
         {ICONS_SOLAR_LICENSE}\n\n\
         ============================================================\n\
         lucide/\n\
         ============================================================\n\n\
         {ICONS_LUCIDE_LICENSE}\n\n\
         ============================================================\n\
         iconoir/\n\
         ============================================================\n\n\
         {ICONS_ICONOIR_LICENSE}\n\n\
         ============================================================\n\
         remix/\n\
         ============================================================\n\n\
         {ICONS_REMIX_LICENSE}"
    );
}

fn filter_crates(query: &str, filter: LicenseFilter) -> Vec<&'static ThirdPartyCrate> {
    let q = query.trim().to_ascii_lowercase();
    return THIRD_PARTY_CRATES
        .iter()
        .filter(|item| {
            if !filter.matches(item.license) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            return item.name.to_ascii_lowercase().contains(&q)
                || item.version.to_ascii_lowercase().contains(&q)
                || item.license.to_ascii_lowercase().contains(&q);
        })
        .collect();
}

fn crates_to_json(crates: &[&ThirdPartyCrate]) -> String {
    let items: Vec<serde_json::Value> = crates
        .iter()
        .map(|item| {
            return serde_json::json!({
                "name": item.name,
                "version": item.version,
                "license": item.license,
            });
        })
        .collect();
    return serde_json::to_string_pretty(&items).unwrap_or_else(|_| return "[]".to_owned());
}

fn patch_label(patches: u64) -> SharedString {
    if patches == 1 {
        return t!("settings-about-patch-one");
    }
    return t!("settings-about-patches", count = patches);
}

fn initial_letter(name: &str) -> SharedString {
    let ch = name
        .chars()
        .find(|c| return c.is_alphanumeric())
        .map(|c| return c.to_ascii_uppercase())
        .unwrap_or('?');
    return SharedString::from(ch.to_string());
}

fn avatar_tint(index: usize, theme: &ui::Theme) -> Hsla {
    return match index % 4 {
        0 => theme.status_warning,
        1 => theme.status_success,
        2 => theme.status_info,
        _ => theme.primary,
    };
}

fn card_surface(theme: &ui::Theme) -> gpui::Div {
    return div()
        .w_full()
        .rounded(theme.radius + px(4.0))
        .bg(theme.popover.opacity(0.65))
        .border_1()
        .border_color(theme.border.opacity(0.75));
}

fn chip(label: impl Into<SharedString>, theme: &ui::Theme) -> gpui::Div {
    return div()
        .px(px(9.0))
        .py(px(3.0))
        .rounded_full()
        .bg(theme.secondary.opacity(0.65))
        .border_1()
        .border_color(theme.border.opacity(0.7))
        .child(
            Label::new(label)
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground),
        );
}

fn build_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: &ui::Theme,
) -> gpui::Div {
    return div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py(px(7.0))
        .border_b_1()
        .border_color(theme.border.opacity(0.45))
        .child(
            Label::new(label)
                .text_size(theme.text(Text::Label))
                .text_color(theme.muted_foreground),
        )
        .child(
            Label::new(value)
                .text_size(theme.text(Text::Label))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.foreground)
                .truncate(),
        );
}

fn avatar_view(
    name: &str,
    avatar_url: Option<&str>,
    size: f32,
    tint: Hsla,
    theme: &ui::Theme,
) -> AnyElement {
    if let Some(url) = avatar_url
        && !url.trim().is_empty()
    {
        return div()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .overflow_hidden()
            .child(
                Artwork::new(Some(SharedString::from(url.to_owned())))
                    .size(px(size))
                    .circle(),
            )
            .into_any_element();
    }
    return div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(tint.opacity(0.88))
        .flex()
        .items_center()
        .justify_center()
        .child(
            Label::new(initial_letter(name))
                .text_size(px((size * 0.42).round()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.background),
        )
        .into_any_element();
}

type DialogCallback = Rc<dyn Fn(Option<Entity<DialogOverlay>>, &mut App) + 'static>;

/// Callback bundle passed from `SettingsView` into the About renderer.
pub struct AboutCallbacks {
    pub on_dialog: DialogCallback,
    pub on_open_data: Rc<dyn Fn(&mut App) + 'static>,
    pub on_reset_confirmed: Rc<dyn Fn(&mut App) + 'static>,
}

/// Renders the full redesigned About section.
pub fn render_about_section(
    server_version: Option<&str>,
    layout: AboutLayout,
    theme: &ui::Theme,
    window: &mut Window,
    cx: &mut App,
    callbacks: AboutCallbacks,
) -> AnyElement {
    let build = BuildInfo::collect(server_version, window);

    let hero = render_hero_card(&build.version, layout, theme, cx);
    let build_card = render_build_card(&build, layout, theme);
    let made_by_card = render_made_by_card(layout, theme, window, cx);
    let built_with = render_built_with_section(layout, theme);
    let licenses = render_licenses_card(theme, callbacks.on_dialog.clone());
    let telemetry = render_telemetry_card(theme);
    let maintenance = render_maintenance_card(
        theme,
        callbacks.on_dialog,
        callbacks.on_open_data,
        callbacks.on_reset_confirmed,
    );
    let trademark = div()
        .px(px(4.0))
        .child(
            Label::new(t!("settings-about-trademark"))
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground.opacity(0.85)),
        );

    return div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(hero)
        .child(build_card)
        .child(made_by_card)
        .child(built_with)
        .child(licenses)
        .child(telemetry)
        .child(maintenance)
        .child(trademark)
        .into_any_element();
}

fn render_hero_card(
    version: &str,
    layout: AboutLayout,
    theme: &ui::Theme,
    cx: &App,
) -> AnyElement {
    let logo_el = match branding::logo(cx) {
        Some(image) => div()
            .flex_none()
            .size(px(HERO_LOGO_SIZE))
            .rounded(px(HERO_LOGO_RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border.opacity(0.6))
            .child(img(image).size(px(HERO_LOGO_SIZE)))
            .into_any_element(),
        None => div()
            .flex_none()
            .size(px(HERO_LOGO_SIZE))
            .rounded(px(HERO_LOGO_RADIUS))
            .bg(theme.primary.opacity(0.25))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Label::new("J")
                    .text_size(px(28.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.primary),
            )
            .into_any_element(),
    };

    let identity = div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .flex_1()
        .min_w_0()
        .child(logo_el)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Label::new(t!("settings-about-app-name"))
                                .text_size(px(26.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.foreground),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(theme.secondary.opacity(0.75))
                                .border_1()
                                .border_color(theme.border.opacity(0.7))
                                .child(
                                    Label::new(SharedString::from(version.to_owned()))
                                        .text_size(theme.text(Text::Small))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.muted_foreground),
                                ),
                        ),
                )
                .child(
                    Label::new(t!("settings-about-tagline"))
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pt(px(2.0))
                        .child(chip("GPL-3.0-or-later", theme))
                        .child(chip("Rust", theme))
                        .child(chip("GPUI", theme))
                        .child(chip("libmpv", theme)),
                ),
        );

    let buttons = div()
        .flex()
        .flex_none()
        .map(|el| {
            return match layout {
                AboutLayout::Narrow => el.flex_row().flex_wrap().gap_2(),
                _ => el.flex_col().gap_2().w(px(148.0)),
            };
        })
        .child(
            Button::new("about-source-code")
                .primary()
                .small()
                .icon("icons/external-link.svg")
                .label(t!("settings-about-source-code"))
                .on_click(|_, _, _| {
                    open_url(SOURCE_URL);
                }),
        )
        .child(
            Button::new("about-wiki-docs")
                .outline()
                .small()
                .icon("icons/external-link.svg")
                .label(t!("settings-about-wiki-docs"))
                .on_click(|_, _, _| {
                    open_url(WIKI_URL);
                }),
        );

    return card_surface(theme)
        .p(px(20.0))
        .flex()
        .gap_4()
        .map(|el| {
            return match layout {
                AboutLayout::Narrow => el.flex_col().items_stretch(),
                _ => el.flex_row().items_center().justify_between(),
            };
        })
        .child(identity)
        .child(buttons)
        .into_any_element();
}

fn render_build_card(build: &BuildInfo, layout: AboutLayout, theme: &ui::Theme) -> AnyElement {
    let json = build.to_json();
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .pb(px(10.0))
        .child(
            Label::new(t!("settings-about-build"))
                .text_size(theme.text(Text::Body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground),
        )
        .child(
            Button::new("about-copy-build-info")
                .outline()
                .small()
                .icon("icons/copy.svg")
                .label(t!("settings-about-copy-build"))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(json.clone()));
                    Toasts::show(Kind::Success, t!("settings-about-build-copied"), cx);
                }),
        );

    let left_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(build_row(t!("settings-about-field-version"), &build.version, theme))
        .child(build_row(t!("settings-about-field-commit"), &build.commit, theme))
        .child(build_row(t!("settings-about-field-built"), &build.built, theme))
        .child(build_row(t!("settings-about-field-channel"), &build.channel, theme));

    let right_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(build_row(t!("settings-about-field-libmpv"), &build.libmpv, theme))
        .child(build_row(
            t!("settings-about-field-display"),
            &build.display_server,
            theme,
        ))
        .child(build_row(
            t!("settings-about-field-renderer"),
            &build.renderer,
            theme,
        ))
        .child(build_row(
            t!("settings-about-field-server"),
            &build.jellyfin_server,
            theme,
        ));

    let grid = match layout {
        AboutLayout::Narrow => div()
            .w_full()
            .flex()
            .flex_col()
            .child(left_col)
            .child(right_col),
        _ => div()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(28.0))
            .child(left_col)
            .child(right_col),
    };

    return card_surface(theme)
        .p(px(20.0))
        .flex()
        .flex_col()
        .child(header)
        .child(grid)
        .into_any_element();
}

fn render_made_by_card(
    layout: AboutLayout,
    theme: &ui::Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let maintainer = CONTRIBUTORS.iter().find(|c| {
        return c.role.is_some();
    });
    let maintainer_name = maintainer.map_or("Jelius Basumatary", |c| return c.name);
    let maintainer_role = maintainer
        .and_then(|c| return c.role)
        .unwrap_or("Creator and maintainer");
    let maintainer_url = maintainer
        .and_then(|c| return c.url)
        .unwrap_or(MAINTAINER_URL);
    let maintainer_avatar = maintainer.and_then(|c| return c.avatar_url);

    let others: Vec<&ContributorInfo> = CONTRIBUTORS
        .iter()
        .filter(|c| return c.role.is_none())
        .collect();

    let header = Label::new(t!("settings-about-made-by"))
        .text_size(theme.text(Text::Body))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.foreground);

    let maintainer_row = div()
        .flex()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_3()
        .py(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .min_w_0()
                .child(avatar_view(
                    maintainer_name,
                    maintainer_avatar,
                    AVATAR_MAINTAINER,
                    theme.primary,
                    theme,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    Label::new(SharedString::from(maintainer_name.to_owned()))
                                        .text_size(theme.text(Text::Body))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground),
                                )
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded_full()
                                        .bg(theme.primary.opacity(0.16))
                                        .border_1()
                                        .border_color(theme.primary.opacity(0.35))
                                        .child(
                                            Label::new(SharedString::from(
                                                maintainer_role.to_owned(),
                                            ))
                                            .text_size(theme.text(Text::Small))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.primary),
                                        ),
                                ),
                        )
                        .child(
                            Label::new(MAINTAINER_HANDLE)
                                .text_size(theme.text(Text::Label))
                                .text_color(theme.muted_foreground),
                        ),
                ),
        )
        .child(
            Button::new("about-maintainer-website")
                .outline()
                .small()
                .label(t!("settings-about-website"))
                .on_click(move |_, _, _| {
                    open_url(maintainer_url);
                }),
        );

    let cols = match layout {
        AboutLayout::Narrow => 1,
        AboutLayout::Medium => 2,
        AboutLayout::Wide => 3,
    };

    let mut card = card_surface(theme)
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(header)
        .child(maintainer_row);

    if !others.is_empty() {
        let mut grid = div().flex().flex_col().gap(px(8.0));
        for (row_idx, chunk) in others.chunks(cols).enumerate() {
            let mut row = div().flex().flex_row().gap(px(8.0));
            for (col_idx, person) in chunk.iter().enumerate() {
                let idx = row_idx * cols + col_idx;
                let tint = avatar_tint(idx, theme);
                let url = person.url;
                let card_id = ElementId::Name(SharedString::from(format!("about-contributor-{idx}")));
                let inner = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .rounded(theme.radius)
                    .bg(theme.background.opacity(0.45))
                    .border_1()
                    .border_color(theme.border.opacity(0.65))
                    .when(url.is_some(), |el| {
                        return el
                            .cursor_pointer()
                            .hover(|style| {
                                return style
                                    .bg(theme.secondary.opacity(0.45))
                                    .border_color(theme.primary.opacity(0.45));
                            });
                    })
                    .child(avatar_view(
                        person.name,
                        person.avatar_url,
                        AVATAR_CONTRIBUTOR,
                        tint,
                        theme,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .min_w_0()
                            .flex_1()
                            .child(
                                Label::new(SharedString::from(person.name.to_owned()))
                                    .text_size(theme.text(Text::Label))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .truncate(),
                            )
                            .child(
                                Label::new(patch_label(person.patches))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .when(url.is_some(), |el| {
                        return el.child(
                            svg()
                                .path(icons::path("icons/external-link.svg"))
                                .size(px(13.0))
                                .flex_none()
                                .text_color(theme.muted_foreground),
                        );
                    });

                let wrapped = div()
                    .id(card_id.clone())
                    .flex_1()
                    .min_w_0()
                    .child(inner)
                    .when_some(url, |el, target| {
                        return el
                            .on_click(move |_, _, _| {
                                open_url(target);
                            })
                            .pressing(&card_id, PRESS_SCALE_CARD, window, cx);
                    });
                row = row.child(wrapped);
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1().min_w_0());
            }
            grid = grid.child(row);
        }

        card = card
            .child(
                div()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(theme.border.opacity(0.45))
                    .child(
                        Label::new(t!("settings-about-contributors"))
                            .text_size(theme.text(Text::Label))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(grid);
    }

    return card.into_any_element();
}

fn render_built_with_section(layout: AboutLayout, theme: &ui::Theme) -> AnyElement {
    let items: [(&str, SharedString, SharedString); 6] = [
        (
            "icons/settings.svg",
            t!("settings-about-tech-rust"),
            t!("settings-about-tech-rust-desc"),
        ),
        (
            "icons/layout-grid.svg",
            t!("settings-about-tech-gpui"),
            t!("settings-about-tech-gpui-desc"),
        ),
        (
            "icons/play-filled.svg",
            t!("settings-about-tech-mpv"),
            t!("settings-about-tech-mpv-desc"),
        ),
        (
            "icons/list.svg",
            t!("settings-about-tech-sqlite"),
            t!("settings-about-tech-sqlite-desc"),
        ),
        (
            "icons/jellyfin.svg",
            t!("settings-about-tech-jellyfin"),
            t!("settings-about-tech-jellyfin-desc"),
        ),
        (
            "icons/sparkles.svg",
            t!("settings-about-tech-vulkan"),
            t!("settings-about-tech-vulkan-desc"),
        ),
    ];

    let cols = match layout {
        AboutLayout::Narrow => 1,
        AboutLayout::Medium => 2,
        AboutLayout::Wide => 3,
    };

    let mut grid = div().flex().flex_col().gap(px(10.0));
    for chunk in items.chunks(cols) {
        let mut row = div().flex().flex_row().gap(px(10.0));
        for (icon, title, desc) in chunk {
            row = row.child(
                card_surface(theme)
                    .flex_1()
                    .min_w_0()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(30.0))
                            .rounded(theme.radius)
                            .bg(theme.primary.opacity(0.14))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(icons::path(*icon))
                                    .size(px(15.0))
                                    .text_color(theme.primary),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                Label::new(title.clone())
                                    .text_size(theme.text(Text::Label))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new(desc.clone())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            );
        }
        for _ in chunk.len()..cols {
            row = row.child(div().flex_1().min_w_0());
        }
        grid = grid.child(row);
    }

    return div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .pt(px(4.0))
        .child(
            Label::new(t!("settings-about-built-with"))
                .text_size(theme.text(Text::Body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground),
        )
        .child(grid)
        .into_any_element();
}

fn license_row(
    id: &'static str,
    title: SharedString,
    desc: SharedString,
    button_label: SharedString,
    border_bottom: bool,
    theme: &ui::Theme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Div {
    return div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py(px(12.0))
        .when(border_bottom, |el| {
            return el.border_b_1().border_color(theme.border.opacity(0.45));
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w_0()
                .child(
                    Label::new(title)
                        .text_size(theme.text(Text::Label))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground),
                )
                .child(
                    Label::new(desc)
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
        )
        .child(
            Button::new(id)
                .outline()
                .small()
                .label(button_label)
                .on_click(move |_, window, cx| {
                    on_click(window, cx);
                }),
        );
}

fn open_license_dialog(
    title: SharedString,
    subtitle: SharedString,
    text: String,
    on_dialog: DialogCallback,
    cx: &mut App,
) {
    let dismiss = on_dialog.clone();
    let entity = cx.new(|cx| {
        let me = cx.entity_id();
        return LicenseDialog {
            title,
            subtitle,
            text: SharedString::from(text),
            scrollbar: cx.new(move |_| return Scrollbar::new(ScrollHandle::new()).watching(me)),
            on_close: dismiss.clone(),
        };
    });
    let close_for_escape = on_dialog.clone();
    let overlay = cx.new(|_| {
        return DialogOverlay::new(
            move |_, _| return Some(entity.clone().into_any_element()),
            move |cx| {
                close_for_escape(None, cx);
            },
        );
    });
    on_dialog(Some(overlay), cx);
}

fn open_libraries_dialog(
    on_dialog: DialogCallback,
    cx: &mut App,
) {
    let dismiss = on_dialog.clone();
    let entity = cx.new(|cx| {
        let me = cx.entity_id();
        let search = cx.new(|cx| return Input::new(t!("settings-about-search-libraries"), cx));
        cx.observe(&search, |_, _, cx| {
            cx.notify();
        })
        .detach();
        return LibrariesDialog {
            search,
            filter: LicenseFilter::All,
            scrollbar: cx.new(move |_| return Scrollbar::new(ScrollHandle::new()).watching(me)),
            on_close: dismiss.clone(),
        };
    });
    let close_for_escape = on_dialog.clone();
    let overlay = cx.new(|_| {
        return DialogOverlay::new(
            move |_, _| return Some(entity.clone().into_any_element()),
            move |cx| {
                close_for_escape(None, cx);
            },
        );
    });
    on_dialog(Some(overlay), cx);
}

fn render_licenses_card(
    theme: &ui::Theme,
    on_dialog: DialogCallback,
) -> AnyElement {
    let crate_count = THIRD_PARTY_CRATES.len();
    let view_label = t!("settings-about-view-license");

    let on_jellium = on_dialog.clone();
    let on_icons = on_dialog.clone();
    let on_inter = on_dialog.clone();
    let on_catppuccin = on_dialog.clone();
    let on_libs = on_dialog;

    let card = card_surface(theme)
        .px(px(20.0))
        .py(px(8.0))
        .flex()
        .flex_col()
        .child(license_row(
            "about-license-jellium",
            t!("settings-about-app-name"),
            t!("settings-about-lic-jellium-desc"),
            view_label.clone(),
            true,
            theme,
            move |_, cx| {
                open_license_dialog(
                    t!("settings-about-app-name"),
                    SharedString::from("GPL-3.0-or-later"),
                    JELLIUM_LICENSE.to_owned(),
                    on_jellium.clone(),
                    cx,
                );
            },
        ))
        .child(license_row(
            "about-license-icons",
            t!("settings-about-lic-icons"),
            t!("settings-about-lic-icons-desc"),
            view_label.clone(),
            true,
            theme,
            move |_, cx| {
                open_license_dialog(
                    t!("settings-about-lic-icons"),
                    t!("settings-about-lic-icons-desc"),
                    icons_license_bundle(),
                    on_icons.clone(),
                    cx,
                );
            },
        ))
        .child(license_row(
            "about-license-inter",
            t!("settings-about-lic-inter"),
            t!("settings-about-lic-inter-desc"),
            view_label.clone(),
            true,
            theme,
            move |_, cx| {
                open_license_dialog(
                    t!("settings-about-lic-inter"),
                    t!("settings-about-lic-inter-desc"),
                    INTER_LICENSE.to_owned(),
                    on_inter.clone(),
                    cx,
                );
            },
        ))
        .child(license_row(
            "about-license-catppuccin",
            t!("settings-about-lic-catppuccin"),
            t!("settings-about-lic-catppuccin-desc"),
            view_label,
            true,
            theme,
            move |_, cx| {
                open_license_dialog(
                    t!("settings-about-lic-catppuccin"),
                    t!("settings-about-lic-catppuccin-desc"),
                    CATPPUCCIN_LICENSE.to_owned(),
                    on_catppuccin.clone(),
                    cx,
                );
            },
        ))
        .child(license_row(
            "about-license-libraries",
            t!("settings-about-third-party"),
            t!("settings-about-third-party-desc", count = crate_count),
            t!("settings-about-browse"),
            false,
            theme,
            move |_, cx| {
                open_libraries_dialog(on_libs.clone(), cx);
            },
        ));

    return div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .pt(px(4.0))
        .child(
            Label::new(t!("settings-about-license"))
                .text_size(theme.text(Text::Body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground),
        )
        .child(card)
        .child(
            div().px(px(4.0)).child(
                Label::new(t!("settings-about-thanks"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            ),
        )
        .into_any_element();
}

fn render_telemetry_card(theme: &ui::Theme) -> AnyElement {
    return div()
        .w_full()
        .rounded(theme.radius + px(4.0))
        .bg(theme.status_success.opacity(0.11))
        .border_1()
        .border_color(theme.status_success.opacity(0.35))
        .p(px(16.0))
        .flex()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .flex_none()
                .size(px(28.0))
                .rounded_full()
                .bg(theme.status_success.opacity(0.18))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(icons::path("icons/circle-check.svg"))
                        .size(px(16.0))
                        .text_color(theme.status_success),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w_0()
                .flex_1()
                .child(
                    Label::new(t!("settings-telemetry"))
                        .text_size(theme.text(Text::Label))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.status_success),
                )
                .child(
                    Label::new(t!("settings-telemetry-desc"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
        )
        .into_any_element();
}

fn render_maintenance_card(
    theme: &ui::Theme,
    on_dialog: DialogCallback,
    on_open_data: Rc<dyn Fn(&mut App) + 'static>,
    on_reset_confirmed: Rc<dyn Fn(&mut App) + 'static>,
) -> AnyElement {
    return card_surface(theme)
        .px(px(20.0))
        .py(px(8.0))
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .py(px(12.0))
                .border_b_1()
                .border_color(theme.border.opacity(0.45))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .flex_1()
                        .min_w_0()
                        .child(
                            Label::new(t!("settings-about-open-data"))
                                .text_size(theme.text(Text::Label))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground),
                        )
                        .child(
                            Label::new(t!("settings-about-open-data-desc"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(
                    Button::new("settings-open-data")
                        .outline()
                        .small()
                        .icon("icons/folder-open.svg")
                        .label(t!("settings-action-open"))
                        .on_click(move |_, _, cx| {
                            on_open_data(cx);
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .py(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .flex_1()
                        .min_w_0()
                        .child(
                            Label::new(t!("settings-about-reset"))
                                .text_size(theme.text(Text::Label))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground),
                        )
                        .child(
                            Label::new(t!("settings-about-reset-desc"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(
                    dialog::danger_outline_button(
                        "settings-reset-all",
                        t!("settings-about-reset-action"),
                        theme,
                    )
                    .small()
                    .on_click(move |_, _, cx| {
                        let close_esc = on_dialog.clone();
                        let close_cancel = on_dialog.clone();
                        let close_confirm = on_dialog.clone();
                        let do_reset = on_reset_confirmed.clone();
                        let overlay = cx.new(|_| {
                            return DialogOverlay::new(
                                move |_, cx| {
                                    let theme = *cx.theme();
                                    let cancel_cb = close_cancel.clone();
                                    let confirm_cb = close_confirm.clone();
                                    let reset_cb = do_reset.clone();
                                    return Some(dialog::confirm_dialog(
                                        ConfirmDialogSpec {
                                            id: SharedString::from("about-reset-confirm"),
                                            title: t!("settings-about-reset"),
                                            message: t!("settings-about-reset-confirm-body"),
                                            cancel_label: t!("settings-about-cancel"),
                                            confirm_label: t!("settings-about-reset-action"),
                                            destructive: true,
                                            busy: false,
                                            on_cancel: Box::new(move |_, _, cx| {
                                                cancel_cb(None, cx);
                                            }),
                                            on_confirm: Box::new(move |_, _, cx| {
                                                confirm_cb(None, cx);
                                                reset_cb(cx);
                                            }),
                                        },
                                        &theme,
                                        cx,
                                    ));
                                },
                                move |cx| {
                                    close_esc(None, cx);
                                },
                            );
                        });
                        on_dialog(Some(overlay), cx);
                    }),
                ),
        )
        .into_any_element();
}

struct LicenseDialog {
    title: SharedString,
    subtitle: SharedString,
    text: SharedString,
    scrollbar: Entity<Scrollbar>,
    on_close: DialogCallback,
}

impl Render for LicenseDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let on_close_btn = self.on_close.clone();
        let on_close_scrim = self.on_close.clone();
        let on_copy_text = self.text.clone();

        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                Label::new(self.title.clone())
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(self.subtitle.clone())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .id("about-license-close")
                            .size(px(28.0))
                            .rounded_full()
                            .bg(theme.secondary.opacity(0.65))
                            .border_1()
                            .border_color(theme.border.opacity(0.75))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| return style.bg(theme.secondary))
                            .on_click(move |_, _, cx| {
                                on_close_btn(None, cx);
                            })
                            .child(
                                svg()
                                    .path(icons::path("icons/x.svg"))
                                    .size(px(14.0))
                                    .text_color(theme.foreground),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(LICENSE_BODY_HEIGHT))
                    .rounded(theme.radius)
                    .bg(theme.background.opacity(0.55))
                    .border_1()
                    .border_color(theme.border.opacity(0.65))
                    .overflow_hidden()
                    .child(
                        Scroller::new("about-license-scroll", &self.scrollbar)
                            .size_full()
                            .p(px(14.0))
                            .child(
                                Label::new(self.text.clone())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("about-license-copy")
                            .outline()
                            .small()
                            .icon("icons/copy.svg")
                            .label(t!("settings-about-copy-license"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    on_copy_text.to_string(),
                                ));
                                Toasts::show(
                                    Kind::Success,
                                    t!("settings-about-license-copied"),
                                    cx,
                                );
                            }),
                    ),
            );

        return dialog::dialog_shell(
            "about-license-dialog",
            LICENSE_DIALOG_WIDTH.max(DIALOG_WIDTH),
            &theme,
            cx,
            move |_, _, cx| {
                on_close_scrim(None, cx);
            },
            body,
        )
        .into_any_element();
    }
}

struct LibrariesDialog {
    search: Entity<Input>,
    filter: LicenseFilter,
    scrollbar: Entity<Scrollbar>,
    on_close: DialogCallback,
}

impl Render for LibrariesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let query = self.search.read(cx).text().to_owned();
        let filtered = filter_crates(&query, self.filter);
        let json = crates_to_json(&filtered);
        let total = THIRD_PARTY_CRATES.len();
        let on_close_btn = self.on_close.clone();
        let on_close_scrim = self.on_close.clone();

        let mut list = div().flex().flex_col();
        if filtered.is_empty() {
            list = list.child(
                div()
                    .py(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Label::new(t!("settings-about-no-libraries"))
                            .text_size(theme.text(Text::Label))
                            .text_color(theme.muted_foreground),
                    ),
            );
        } else {
            for (idx, item) in filtered.iter().enumerate() {
                list = list.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py(px(8.0))
                        .when(idx + 1 < filtered.len(), |el| {
                            return el.border_b_1().border_color(theme.border.opacity(0.4));
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    Label::new(SharedString::from(item.name))
                                        .text_size(theme.text(Text::Label))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .truncate(),
                                )
                                .child(
                                    Label::new(SharedString::from(item.version))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                        .child(
                            Label::new(SharedString::from(item.license))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground)
                                .truncate(),
                        ),
                );
            }
        }

        let mut filter_pills = div().flex().items_center().flex_wrap().gap(px(6.0));
        for filter in LicenseFilter::ALL {
            let active = self.filter == filter;
            filter_pills = filter_pills.child(
                div()
                    .id(ElementId::Name(filter.id().into()))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded_full()
                    .cursor_pointer()
                    .border_1()
                    .border_color(match active {
                        true => theme.primary.opacity(0.6),
                        false => theme.border.opacity(0.7),
                    })
                    .bg(match active {
                        true => theme.primary.opacity(0.2),
                        false => theme.secondary.opacity(0.45),
                    })
                    .hover(|style| {
                        return style.bg(theme.secondary.opacity(0.75));
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = filter;
                        cx.notify();
                    }))
                    .child(
                        Label::new(filter.label())
                            .text_size(theme.text(Text::Small))
                            .font_weight(match active {
                                true => FontWeight::SEMIBOLD,
                                false => FontWeight::NORMAL,
                            })
                            .text_color(match active {
                                true => theme.foreground,
                                false => theme.muted_foreground,
                            }),
                    ),
            );
        }

        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                Label::new(t!("settings-about-third-party"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("settings-about-libraries-subtitle", count = total))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .id("about-libraries-close")
                            .size(px(28.0))
                            .rounded_full()
                            .bg(theme.secondary.opacity(0.65))
                            .border_1()
                            .border_color(theme.border.opacity(0.75))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| return style.bg(theme.secondary))
                            .on_click(move |_, _, cx| {
                                on_close_btn(None, cx);
                            })
                            .child(
                                svg()
                                    .path(icons::path("icons/x.svg"))
                                    .size(px(14.0))
                                    .text_color(theme.foreground),
                            ),
                    ),
            )
            .child(self.search.clone())
            .child(
                div()
                    .w_full()
                    .h(px(MODAL_LIST_HEIGHT))
                    .overflow_hidden()
                    .child(
                        Scroller::new("about-libraries-scroll", &self.scrollbar)
                            .size_full()
                            .pr(px(8.0))
                            .child(list),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(theme.border.opacity(0.45))
                    .child(filter_pills)
                    .child(
                        Button::new("about-copy-libraries")
                            .outline()
                            .small()
                            .icon("icons/copy.svg")
                            .label(t!("settings-about-copy-list"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(json.clone()));
                                Toasts::show(
                                    Kind::Success,
                                    t!("settings-about-list-copied"),
                                    cx,
                                );
                            }),
                    ),
            );

        return dialog::dialog_shell(
            "about-libraries-dialog",
            LIBRARIES_DIALOG_WIDTH,
            &theme,
            cx,
            move |_, _, cx| {
                on_close_scrim(None, cx);
            },
            body,
        )
        .into_any_element();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_and_crates_are_embedded_from_build_script() {
        assert!(!CONTRIBUTORS.is_empty(), "CREDITS should yield contributors");
        assert!(
            !THIRD_PARTY_CRATES.is_empty(),
            "Cargo.lock should yield third-party crates"
        );
        let has_maintainer = CONTRIBUTORS.iter().any(|c| return c.role.is_some());
        assert!(has_maintainer, "CREDITS should include the maintainer");
    }

    #[test]
    fn license_filters_match_expected_categories() {
        assert!(LicenseFilter::Mit.matches("MIT"));
        assert!(LicenseFilter::Mit.matches("MIT OR Apache-2.0"));
        assert!(LicenseFilter::Apache2.matches("Apache-2.0"));
        assert!(LicenseFilter::Apache2.matches("MIT OR Apache-2.0"));
        assert!(!LicenseFilter::Other.matches("MIT OR Apache-2.0"));
        assert!(LicenseFilter::Other.matches("ISC"));
        assert!(LicenseFilter::All.matches("GPL-3.0-or-later"));
    }

    #[test]
    fn json_helpers_produce_valid_json() {
        let info = BuildInfo {
            version: "0.2.0".to_owned(),
            commit: "abc1234".to_owned(),
            built: "2026-12-28".to_owned(),
            channel: "Local build".to_owned(),
            libmpv: "API 2.3".to_owned(),
            display_server: "Wayland".to_owned(),
            renderer: "Vulkan · RADV".to_owned(),
            jellyfin_server: "10.11.0".to_owned(),
        };
        let parsed: serde_json::Value =
            serde_json::from_str(&info.to_json()).expect("valid build info json");
        assert_eq!(parsed["version"], "0.2.0");
        assert_eq!(parsed["display_server"], "Wayland");

        let subset: Vec<&ThirdPartyCrate> = THIRD_PARTY_CRATES.iter().take(2).collect();
        let list_parsed: serde_json::Value =
            serde_json::from_str(&crates_to_json(&subset)).expect("valid crates json");
        assert_eq!(list_parsed.as_array().map(Vec::len), Some(subset.len()));
    }
}
