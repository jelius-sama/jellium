/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use serde::Deserialize;

use ui::{Look, Rounding, RowSize, Theme, ThemeKind, ThemeOverrides};

/// The version of the theme file format the app reads, which Sonora's files carry.
const FORMAT_VERSION: u32 = 1;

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

/// The theme the app wears while it has no appearance settings: Catppuccin Mocha from the
/// file Sonora bundles, laid over the framework's own dark palette with the recessed field
/// fill the design asks for.
pub fn install(cx: &mut gpui::App) {
    let file: ThemeFile =
        match serde_json::from_str(include_str!("../assets/themes/catppuccin/mocha.json")) {
            Ok(file) => file,
            Err(err) => {
                eprintln!("[themes] the bundled theme could not be read: {err}");
                return;
            }
        };
    if file.version != FORMAT_VERSION {
        eprintln!("[themes] the bundled theme speaks format {}", file.version);
        return;
    }

    let look = Look {
        kind: ThemeKind::Dark,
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
    Theme::init(look, &file.theme, cx);
}
