/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, FontWeight, IntoElement, Render, Window, div, prelude::*};

use i18n::{lookup, t};
use router::Destination;
use ui::{ActiveTheme as _, Label, Text};

use views::pick;

/// A stand-in for a page whose view is not built yet: the page's name over one muted line,
/// centered on the panel, so walking to the page and marking it open in the sidebar both
/// work while the view waits.
pub struct PlaceholderView {
    destination: Destination,
}

impl PlaceholderView {
    pub fn new(destination: &Destination) -> Self {
        return Self {
            destination: destination.clone(),
        };
    }

    /// The page the stand-in stands in for, which the shell compares against the destination
    /// it walks to before keeping the view on show.
    pub fn destination(&self) -> &Destination {
        return &self.destination;
    }

    fn title(&self) -> &'static str {
        match self.destination {
            Destination::Login => "nav-login",
            Destination::Home => "nav-home",
            Destination::Search => "nav-search",
            Destination::Recents => "nav-recents",
            Destination::Movies => "nav-movies",
            Destination::Shows => "nav-shows",
            Destination::Favorites => "nav-favorites",
            Destination::Settings => "nav-settings",
            Destination::Account => "nav-account",
            Destination::Watch => "nav-watch",
            Destination::Detail => "nav-detail",
        }
    }
}

impl Render for PlaceholderView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // The page walked to for an item stands in for that item by name; the page walked to
        // from the sidebar keeps its own name.
        let title = match pick::current(&self.destination, cx) {
            Some(item) => item.name.into(),
            None => lookup(self.title(), None),
        };
        return div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_2()
            .child(
                Label::new(title)
                    .text_size(theme.text(Text::Large))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                Label::new(t!("placeholder-body"))
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            );
    }
}
