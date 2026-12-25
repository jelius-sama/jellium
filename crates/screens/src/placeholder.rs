/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*};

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

    fn title(&self) -> SharedString {
        return match &self.destination {
            Destination::Login => lookup("nav-login", None),
            Destination::Home => lookup("nav-home", None),
            Destination::Search => lookup("nav-search", None),
            Destination::Recents => lookup("nav-recents", None),
            Destination::Movies => lookup("nav-movies", None),
            Destination::Shows => lookup("nav-shows", None),
            Destination::Favorites => lookup("nav-favorites", None),
            Destination::Library { name, .. } => SharedString::from(name.clone()),
            Destination::Settings => lookup("nav-settings", None),
            Destination::Account => lookup("nav-account", None),
            Destination::Watch => lookup("nav-watch", None),
            Destination::Detail { .. } => lookup("nav-detail", None),
            Destination::Playlist { name, .. } => SharedString::from(name.clone()),
        };
    }
}

impl Render for PlaceholderView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // The page walked to for an item stands in for that item by name; the page walked to
        // from the sidebar keeps its own name.
        let title = match pick::current(&self.destination, cx) {
            Some(item) => item.name.into(),
            None => self.title(),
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
