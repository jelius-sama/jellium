/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{App, Global, Rgba, rgba};

/// Which of the two palettes a theme draws from.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Dark,
    Light,
}

/// The colors every view reads. Nothing in a view names a color itself: a token is added
/// here when a second view needs it, the way Sonora keeps its design system. The two
/// palettes are Catppuccin Mocha for dark and Catppuccin Latte for light, with mauve as the
/// accent in both.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Which palette the tokens came from. The switch between the two waits for a settings
    /// view, so both palettes are built while dark is what the app starts on.
    #[allow(dead_code)]
    pub appearance: Appearance,
    /// The fill behind everything, which the window shows where no view paints.
    pub background: Rgba,
    /// The color of the main text.
    pub foreground: Rgba,
    /// The color of secondary text, such as labels and subtitles.
    pub muted_foreground: Rgba,
    /// The color a field shows in place of text while it is empty.
    pub placeholder: Rgba,
    /// The fill of cards and popovers that sit on the background.
    pub surface: Rgba,
    /// The hairline around a surface.
    pub surface_border: Rgba,
    /// The fill inside a field.
    pub input: Rgba,
    /// The hairline around a field, and the one it takes while it holds the keyboard.
    pub input_border: Rgba,
    pub input_border_focus: Rgba,
    /// The accent the app acts with: filled buttons and the marks that lead the eye.
    pub primary: Rgba,
    /// The text on a filled primary button.
    pub primary_foreground: Rgba,
    pub primary_hover: Rgba,
    /// The color that reports something went wrong.
    pub danger: Rgba,
    /// The fill behind an error banner on a surface. The sign-in form now reports its
    /// problems in toasts, so the fill waits for the next surface that needs it.
    #[allow(dead_code)]
    pub danger_surface: Rgba,
    /// The color that reports something went well.
    #[allow(dead_code)]
    pub success: Rgba,
    /// The color of a caution that is not a failure yet.
    pub warning: Rgba,
    /// The fill behind text a selection covers.
    pub selection: Rgba,
    /// The color of the caret a focused field shows.
    pub caret: Rgba,
}

impl Theme {
    /// Catppuccin Mocha, the dark palette.
    pub fn dark() -> Self {
        return Self {
            appearance: Appearance::Dark,
            background: rgba(0x1e1e2eff),
            foreground: rgba(0xcdd6f4ff),
            muted_foreground: rgba(0xa6adc8ff),
            placeholder: rgba(0xa6adc880),
            surface: rgba(0x313244ff),
            surface_border: rgba(0x6c708652),
            input: rgba(0x181825ff),
            input_border: rgba(0x6c708652),
            input_border_focus: rgba(0x89b4faff),
            primary: rgba(0xcba6f7ff),
            primary_foreground: rgba(0x1e1e2eff),
            primary_hover: rgba(0xd4b3f9ff),
            danger: rgba(0xf38ba8ff),
            danger_surface: rgba(0xf38ba81f),
            success: rgba(0xa6e3a1ff),
            warning: rgba(0xf9e2afff),
            selection: rgba(0xcba6f74d),
            caret: rgba(0xcdd6f4ff),
        };
    }

    /// Catppuccin Latte, the light palette. Nothing switches to it yet: the choice waits
    /// for a settings view, and the app starts dark.
    #[allow(dead_code)]
    pub fn light() -> Self {
        return Self {
            appearance: Appearance::Light,
            background: rgba(0xeff1f5ff),
            foreground: rgba(0x4c4f69ff),
            muted_foreground: rgba(0x6c6f85ff),
            placeholder: rgba(0x6c6f8580),
            surface: rgba(0xccd0daff),
            surface_border: rgba(0x9ca0b052),
            input: rgba(0xe6e9efff),
            input_border: rgba(0x9ca0b066),
            input_border_focus: rgba(0x1e66f5ff),
            primary: rgba(0x8839efff),
            primary_foreground: rgba(0xeff1f5ff),
            primary_hover: rgba(0x9a52f1ff),
            danger: rgba(0xd20f39ff),
            danger_surface: rgba(0xd20f391f),
            success: rgba(0x40a02bff),
            warning: rgba(0xdf8e1dff),
            selection: rgba(0x8839ef40),
            caret: rgba(0x4c4f69ff),
        };
    }
}

impl Global for Theme {}

/// Reads the theme the app installed at startup.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        return self.global::<Theme>();
    }
}

/// `color` with its alpha replaced by `opacity`, which is how the window background keeps
/// to the opacity Hyprland's compensation asks for.
pub fn with_opacity(color: Rgba, opacity: f32) -> Rgba {
    return Rgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: opacity.clamp(0.0, 1.0),
    };
}
