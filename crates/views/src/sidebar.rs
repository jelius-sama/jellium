/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, Context, FontWeight, Hsla, IntoElement, Render, Window, div, prelude::*, px, svg,
};

use crate::chrome::top_bar::search_scope;
use jellyfin::Session;
use router::Destination;
use ui::{ActiveTheme as _, Button, Label, Sprung, Springs, Text};

/// The geometry the design gives the sidebar, in pixels: its width and padding, the gap
/// between its rows, the room an entry leaves around its icon and name, the room a section
/// label leaves, and the side of the avatar in the account row.
const SIDEBAR_WIDTH: f32 = 208.0;
const SIDEBAR_PAD_TOP: f32 = 6.0;
const SIDEBAR_PAD_SIDE: f32 = 10.0;
const SIDEBAR_PAD_BOTTOM: f32 = 12.0;
const SIDEBAR_GAP: f32 = 2.0;
const ENTRY_ICON: f32 = 18.0;
const SECTION_TOP: f32 = 18.0;
const SECTION_BOTTOM: f32 = 6.0;
/// The room the rule over the foot group leaves below itself.
const ACCOUNT_PAD_Y: f32 = 8.0;
const ACCOUNT_GAP: f32 = 10.0;
const AVATAR_SIDE: f32 = 30.0;
/// The height an entry stands at, the room the design's padding leaves around its row, and
/// the height the account row's avatar and two lines stand in.
const ENTRY_HEIGHT: f32 = 38.0;
/// The room the sidebar leaves above itself for the bar floating over it on the pages that
/// float it, the design's own padding-top for them.
const BAR_FLOAT_TOP: f32 = 54.0;
const ACCOUNT_HEIGHT: f32 = 53.0;
/// The gap an entry leaves between its icon and its name, and the side padding the
/// design's entries wear.
const ENTRY_GAP: f32 = 12.0;
const ENTRY_PAD_X: f32 = 10.0;

/// One entry in the sidebar's walking lists: where it leads, the icon drawn before its name,
/// and the name.
struct Entry {
    destination: Destination,
    icon: &'static str,
    label: &'static str,
}

/// The walking lists above the library, the library's own entries, and the settings entry
/// at the foot, each with the icon the design's glyph stands for.
const WALK: [Entry; 3] = [
    Entry {
        destination: Destination::Home,
        icon: "icons/house.svg",
        label: "Home",
    },
    Entry {
        destination: Destination::Search,
        icon: "icons/search.svg",
        label: "Search",
    },
    Entry {
        destination: Destination::Recents,
        icon: "icons/rotate-ccw-clock.svg",
        label: "Recents",
    },
];
const LIBRARY: [Entry; 3] = [
    Entry {
        destination: Destination::Movies,
        icon: "icons/disc-3.svg",
        label: "Movies",
    },
    Entry {
        destination: Destination::Shows,
        icon: "icons/tv.svg",
        label: "Shows",
    },
    Entry {
        destination: Destination::Favorites,
        icon: "icons/heart.svg",
        label: "Favorites",
    },
];
const SETTINGS: Entry = Entry {
    destination: Destination::Settings,
    icon: "icons/settings.svg",
    label: "Settings",
};

/// The sidebar the window walks its pages from: the walking lists, the libraries, and the
/// settings and account at its foot. Which entry is open is read from the navigation at
/// draw time, and an entry's press walks the navigation itself.
pub struct SidebarView {
    session: Session,
    open: bool,
    /// The width the fold springs between, resting at the design's width or at nothing.
    width: Sprung,
}

impl SidebarView {
    pub fn new(session: Session) -> Self {
        return Self {
            session,
            open: true,
            width: Sprung::at(SIDEBAR_WIDTH),
        };
    }

    /// Folds or unfolds the sidebar, the shell asking when the bar's fold entry is pressed.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open != open {
            self.open = open;
            cx.notify();
        }
    }

    /// One walking entry: its icon, its name, and the fill and colors of the page it marks
    /// as open. The entry is a button of the design system, so it wears the hover and press
    /// springs every other button in the app wears; the icon carries the open page's color
    /// as its leading slot, and the name takes the tint.
    fn entry(&self, entry: &Entry, current: &Destination, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let on = entry.destination == *current;
        return Button::new(format!("sidebar-entry-{}", entry.label))
            .ghost()
            .fill(
                match on {
                    true => theme.secondary,
                    false => Hsla::transparent_black(),
                },
                theme.secondary_hover,
            )
            .w_full()
            .justify_start()
            .gap(px(ENTRY_GAP))
            .px(px(ENTRY_PAD_X))
            .h(px(ENTRY_HEIGHT))
            .tint(match on {
                true => theme.foreground,
                false => theme.muted_foreground,
            })
            .on_click({
                let destination = entry.destination.clone();
                move |_, _, cx| {
                    router::navigate(destination.clone(), cx);
                }
            })
            .leading(
                svg()
                    .path(icons::path(entry.icon))
                    .size(px(ENTRY_ICON))
                    .flex_none()
                    .text_color(match on {
                        true => theme.primary,
                        false => theme.muted_foreground,
                    }),
            )
            .label(entry.label);
    }

    /// The label of a section, muted and small above its entries.
    fn section(&self, label: &'static str, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        return Label::new(label)
            .text_size(theme.text(Text::Small))
            .text_color(theme.muted_foreground)
            .pt(px(SECTION_TOP))
            .px(px(SIDEBAR_PAD_SIDE))
            .pb(px(SECTION_BOTTOM));
    }

    /// The account row at the foot, a button like the entries above: the avatar, the name
    /// and the server under it ride in its leading slot, the whole row's stack.
    fn account(&self, current: &Destination, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let on = *current == Destination::Account;
        let initial = self
            .session
            .username
            .chars()
            .next()
            .map(|character| character.to_uppercase().to_string())
            .unwrap_or_default();
        return Button::new("sidebar-account")
            .name(format!("{} at {}", self.session.username, self.session.server))
            .ghost()
            .fill(
                match on {
                    true => theme.secondary,
                    false => Hsla::transparent_black(),
                },
                theme.secondary_hover,
            )
            .w_full()
            .justify_start()
            .h(px(ACCOUNT_HEIGHT))
            .on_click(|_, _, cx| {
                router::navigate(Destination::Account, cx);
            })
            .leading(
                div()
                    .flex()
                    .items_center()
                    .gap(px(ACCOUNT_GAP))
                    .child(
                        div()
                            .size(px(AVATAR_SIDE))
                            .rounded(px(AVATAR_SIDE / 2.))
                            .bg(theme.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.primary_foreground)
                            .child(initial),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                Label::new(self.session.username.clone())
                                    .text_color(match on {
                                        true => theme.foreground,
                                        false => theme.muted_foreground,
                                    }),
                            )
                            .child(
                                Label::new(self.session.server.clone())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            );
    }
}

impl Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = router::trail(cx).read(cx).current();
        // The pages that carry no search pill float the bar over the sidebar, so the
        // sidebar reads the page on show to leave room above itself for it.
        let floating = search_scope(&current).is_none();
        let theme = cx.theme();
        // The fold springs the width between the design's and nothing, so the walk narrows
        // away with the springs rather than cutting; a desktop that asks for stillness gets
        // the fold at once.
        let target = if self.open { SIDEBAR_WIDTH } else { 0. };
        let width = if cx.reduce_motion() {
            self.width.jump(target);
            target
        } else {
            self.width.follow(target, Springs::RESPONSIVE, 0.5, window, cx)
        };
        return div()
            .w(px(width))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(SIDEBAR_GAP))
            .pt(if floating {
                px(BAR_FLOAT_TOP)
            } else {
                px(SIDEBAR_PAD_TOP)
            })
            .px(px(SIDEBAR_PAD_SIDE))
            .pb(px(SIDEBAR_PAD_BOTTOM))
            .flex_none()
            .children(WALK.iter().map(|entry| self.entry(entry, &current, cx)))
            .child(self.section("Library", cx))
            .children(LIBRARY.iter().map(|entry| self.entry(entry, &current, cx)))
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .flex_col()
                    .gap(px(SIDEBAR_GAP))
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .pt(px(ACCOUNT_PAD_Y))
                    .child(self.entry(&SETTINGS, &current, cx))
                    .child(self.account(&current, cx)),
            );
    }
}
