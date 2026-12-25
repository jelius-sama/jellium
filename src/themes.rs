/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::sync::atomic::{AtomicU64, Ordering};

use ashpd::desktop::settings::{ColorScheme, Settings as DesktopSettings};
use futures::StreamExt as _;
use gpui::App;
use serde::Deserialize;

use storage::ThemeChoice;
use ui::{Look, Pace, Rounding, RowSize, Stillness, Theme, ThemeKind, ThemeOverrides};

/// The version of the theme file format the app reads, which Sonora's files carry.
const FORMAT_VERSION: u32 = 1;

/// Monotonic generation counter so stale async portal reads never overwrite a newer choice.
static THEME_GENERATION: AtomicU64 = AtomicU64::new(0);

/// A theme file as Sonora's `assets/themes` lays them out: a name, an author, a format
/// version and the colors the base palette is laid over.
#[derive(Deserialize)]
struct ThemeFile {
    #[allow(dead_code)]
    name: String,
    #[allow(dead_code)]
    author: String,
    version: u32,
    theme: ThemeOverrides,
}

fn load_theme(kind: ThemeKind) -> Option<(Look, ThemeOverrides)> {
    let raw = match kind {
        ThemeKind::Dark | ThemeKind::System => include_str!("../assets/themes/catppuccin/mocha.json"),
        ThemeKind::Light => include_str!("../assets/themes/catppuccin/latte.json"),
    };
    let file: ThemeFile = match serde_json::from_str(raw) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("[themes] the bundled theme could not be read: {err}");
            return None;
        }
    };
    if file.version != FORMAT_VERSION {
        eprintln!("[themes] the bundled theme speaks format {}", file.version);
        return None;
    }
    let look = Look {
        kind,
        rounding: Rounding::Rounded,
        rows: RowSize::Regular,
        font: 14.,
        transparent: false,
        transparency: 1.,
        // The design's glass surfaces frost what they float on, and the window asks the
        // compositor to blur the desktop behind it.
        blur: true,
        blur_window: true,
        tint: None,
        tint_secondary: None,
    };
    return Some((look, file.theme));
}

fn kind_for_scheme(scheme: ColorScheme) -> ThemeKind {
    return match scheme {
        ColorScheme::PreferLight => ThemeKind::Light,
        ColorScheme::PreferDark | ColorScheme::NoPreference => ThemeKind::Dark,
    };
}

/// Installs the initial theme on startup from the persisted [`ThemeChoice`]. When set to
/// [`ThemeChoice::System`], starts with Dark and immediately resolves and watches the
/// desktop portal color scheme.
pub fn install(choice: ThemeChoice, cx: &mut App) {
    let generation = THEME_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let initial = match choice {
        ThemeChoice::Light => ThemeKind::Light,
        ThemeChoice::Dark | ThemeChoice::System => ThemeKind::Dark,
    };
    if let Some((look, overrides)) = load_theme(initial) {
        Theme::init(look, &overrides, cx);
    }
    if choice == ThemeChoice::System {
        watch_system_theme(generation, cx);
    }
}

/// Applies a new [`ThemeChoice`] live, cross-fading when motion is enabled or switching
/// immediately when reduced motion is active.
pub fn apply(choice: ThemeChoice, cx: &mut App) {
    let generation = THEME_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    match choice {
        ThemeChoice::Dark => apply_kind(ThemeKind::Dark, cx),
        ThemeChoice::Light => apply_kind(ThemeKind::Light, cx),
        ThemeChoice::System => watch_system_theme(generation, cx),
    }
}

/// Applies the user's reduced-motion setting immediately.
pub fn apply_motion(reduce_motion: bool, cx: &mut App) {
    let stillness = match reduce_motion {
        true => Stillness::Always,
        false => Stillness::System,
    };
    ui::motion::apply(stillness, Pace::Base, cx);
}

fn apply_kind(kind: ThemeKind, cx: &mut App) {
    let Some((look, overrides)) = load_theme(kind) else {
        return;
    };
    if cx.reduce_motion() {
        Theme::set(look, &overrides, cx);
    } else {
        Theme::fade(look, &overrides, cx);
    }
}

fn watch_system_theme(generation: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        let settings = match DesktopSettings::new().await {
            Ok(settings) => settings,
            Err(_) => return,
        };
        if let Ok(scheme) = settings.color_scheme().await {
            let kind = kind_for_scheme(scheme);
            cx.update(|cx| {
                if THEME_GENERATION.load(Ordering::SeqCst) == generation {
                    apply_kind(kind, cx);
                }
            });
        }
        let mut stream = match settings.receive_color_scheme_changed().await {
            Ok(stream) => stream,
            Err(_) => return,
        };
        while let Some(scheme) = stream.next().await {
            if THEME_GENERATION.load(Ordering::SeqCst) != generation {
                return;
            }
            let kind = kind_for_scheme(scheme);
            cx.update(|cx| {
                if THEME_GENERATION.load(Ordering::SeqCst) == generation {
                    apply_kind(kind, cx);
                }
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_portal_color_scheme_to_theme_kind() {
        assert_eq!(kind_for_scheme(ColorScheme::PreferLight), ThemeKind::Light);
        assert_eq!(kind_for_scheme(ColorScheme::PreferDark), ThemeKind::Dark);
        assert_eq!(kind_for_scheme(ColorScheme::NoPreference), ThemeKind::Dark);
    }

    #[test]
    fn both_bundled_themes_parse_with_matching_format_version() {
        let dark = load_theme(ThemeKind::Dark).expect("mocha parses");
        let light = load_theme(ThemeKind::Light).expect("latte parses");
        assert_eq!(dark.0.kind, ThemeKind::Dark);
        assert_eq!(light.0.kind, ThemeKind::Light);
    }
}
