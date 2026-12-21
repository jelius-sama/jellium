/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, FontWeight, IntoElement, Render, Window, div, prelude::*};

use router::Destination;
use ui::{ActiveTheme as _, Label, Text};

/// A stand-in for a page whose view is not built yet: the page's name over one muted line,
/// centered on the panel, so walking to the page and marking it open in the sidebar both
/// work while the view waits.
pub struct PlaceholderView {
    title: &'static str,
}

impl PlaceholderView {
    pub fn new(destination: &Destination) -> Self {
        let title = match destination {
            Destination::Login => "Sign in",
            Destination::Home => "Home",
            Destination::Search => "Search",
            Destination::Recents => "Recents",
            Destination::Movies => "Movies",
            Destination::Shows => "Shows",
            Destination::Favorites => "Favorites",
            Destination::Settings => "Settings",
            Destination::Account => "Account",
        };
        return Self { title };
    }
}

impl Render for PlaceholderView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        return div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_2()
            .child(
                Label::new(self.title)
                    .text_size(theme.text(Text::Large))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                Label::new("This page is a stand-in until its view is built.")
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            );
    }
}
