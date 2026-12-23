/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px};

use i18n::t;
use views::branding;
use ui::{ActiveTheme as _, Label, Text};

/// The side the splash's icon stands at, in pixels: the mark alone at the centre of the
/// window while the startup's check runs.
const SPLASH_ICON: f32 = 112.0;

/// The splash the startup wears while it looks for a kept session and asks the server
/// whether it still answers: the brand icon at the centre of the window and nothing else,
/// so the first thing the app shows is the app's own mark and not a page in passing.
pub struct SplashView;

impl SplashView {
    pub fn new() -> Self {
        return Self;
    }
}

impl Default for SplashView {
    fn default() -> Self {
        return Self::new();
    }
}

impl Render for SplashView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(match branding::mark(cx) {
                Some(mark) => gpui::img(mark).size(px(SPLASH_ICON)).into_any_element(),
                // The mark failed to rasterize, so the name stands in for it.
                None => Label::new(t!("app-name"))
                    .text_size(theme.text(Text::Large))
                    .into_any_element(),
            });
    }
}
