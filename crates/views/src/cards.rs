/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, ClickEvent, Context, ElementId, EventEmitter, FontWeight, Hsla, IntoElement, MouseButton,
    MouseDownEvent, Point, Pixels, Render, Window, div, prelude::*, px,
};

use jellyfin::{Item, Kind};
use router::Destination;
use state::toast::Toasts;
use ui::{
    ActiveTheme as _, Artwork, Label, Menu, MenuItem, Pressing as _, PRESS_SCALE_CARD, Text,
};

use crate::pick;

/// The width of the wide card the design gives the Continue watching rows, and of the poster
/// of the rows under it; the wide card keeps its sixteen to nine and the poster its two to
/// three.
pub const WIDE_WIDTH: f32 = 272.0;
pub const WIDE_HEIGHT: f32 = 153.0;
pub const POSTER_WIDTH: f32 = 150.0;
pub const POSTER_HEIGHT: f32 = 225.0;
/// The corner a piece of artwork takes, the height of the progress bar along a wide card's
/// foot, and the room the name over the artwork leaves.
pub const ART_RADIUS: f32 = 8.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
const OVERLAY_INSET: f32 = 10.0;
/// The edges the covers of each kind of card are asked at, past the size they are drawn so a
/// HiDPI window finds them ready.
const WIDE_EDGE: u32 = 640;
const POSTER_EDGE: u32 = 320;

/// What a card tells the screen holding it.
pub enum CardEvent {
    /// The card's left button went down on it, asking the screen to walk to the page the
    /// item belongs in.
    Press,
    /// The card's right button went down at this place, asking for its menu there.
    ContextMenu { position: Point<Pixels> },
}

impl EventEmitter<CardEvent> for CardView {}

/// One piece of the library as a card: its artwork with the progress a stopped playback left,
/// its name and the caption that places it, and the press and the right button the design
/// gives it. The screens that lay cards out in rows build them and place them; the card
/// answers for its own drawing alone.
pub struct CardView {
    item: Item,
    cover: Option<String>,
    wide: bool,
    /// The page the card's press walks to: the watch page for what playback left behind, the
    /// detail page for the newest items.
    to: Destination,
}

impl CardView {
    pub fn new(item: Item, cover: Option<String>, wide: bool, to: Destination) -> Self {
        return Self {
            item,
            cover,
            wide,
            to,
        };
    }

    /// The item the card draws, which the screen reads to build its menu.
    pub fn item(&self) -> &Item {
        return &self.item;
    }

    /// The page the card's press walks to.
    pub fn destination(&self) -> &Destination {
        return &self.to;
    }

    /// The key the card stands under: the page it walks to and the item, so an item in two
    /// rows keeps two cards apart.
    fn key(&self) -> String {
        let page = match self.to {
            Destination::Watch => "watch",
            _ => "detail",
        };
        return format!("card-{page}-{}", self.item.id);
    }

    fn width(&self) -> f32 {
        return match self.wide {
            true => WIDE_WIDTH,
            false => POSTER_WIDTH,
        };
    }

    fn height(&self) -> f32 {
        return match self.wide {
            true => WIDE_HEIGHT,
            false => POSTER_HEIGHT,
        };
    }

    /// The line under the card: where an episode sits in its series and what is left of it,
    /// the seasons a series counts, else the year.
    fn caption(&self) -> String {
        let item = &self.item;
        match item.kind {
            Kind::Episode => {
                let mut parts: Vec<String> = Vec::new();
                match (item.season, item.episode) {
                    (Some(season), Some(episode)) => parts.push(format!("S{season} · E{episode}")),
                    _ => {
                        if let Some(series) = &item.series {
                            parts.push(series.clone());
                        }
                    }
                }
                if let Some(left) = item.remaining() {
                    parts.push(format!("{} left", ui::runtime(left)));
                }
                return parts.join(" · ");
            }
            Kind::Series if item.children > 0 => {
                let seasons = if item.children == 1 { "season" } else { "seasons" };
                return format!("{} {seasons}", item.children);
            }
            _ => {}
        }
        return match item.year {
            Some(year) => year.to_string(),
            None => String::new(),
        };
    }
}

impl Render for CardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let item = &self.item;
        let caption = self.caption();
        let width = self.width();
        let height = self.height();
        let card = div()
            .id(self.key())
            .flex()
            .flex_col()
            .gap_2()
            .w(px(width))
            .flex_none()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .h(px(height))
                    .child(
                        Artwork::new(self.cover.clone())
                            .size(px(width))
                            .wide(px(height))
                            .corner_radius(px(ART_RADIUS)),
                    )
                    // The wide card carries the progress a stopped playback left and the name
                    // over the artwork; the poster carries neither.
                    .when(self.wide, |this| {
                        this.when_some(item.progress(), |this, share| {
                            return this.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(PROGRESS_HEIGHT))
                                    .bg(Hsla::black().opacity(0.4))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(px(width * share))
                                            .bg(theme.primary),
                                    ),
                            );
                        })
                        .child(
                            div()
                                .absolute()
                                .left(px(OVERLAY_INSET))
                                .right(px(OVERLAY_INSET))
                                .bottom(px(OVERLAY_INSET + PROGRESS_HEIGHT))
                                .child(
                                    Label::new(item.name.clone())
                                        .text_size(theme.text(Text::Label))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::white()),
                                ),
                        )
                    }),
            )
            .child(
                Label::new(item.name.clone())
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when(!caption.is_empty(), |this| {
                return this.child(
                    Label::new(caption)
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                );
            })
            .on_mouse_down(MouseButton::Right, cx.listener(|_this, event: &MouseDownEvent, _, cx| {
                cx.emit(CardEvent::ContextMenu {
                    position: event.position,
                });
            }))
            .on_click(cx.listener(|_this, _event, _window, cx| {
                cx.emit(CardEvent::Press);
            }));
        // The press the buttons wear, at the shallower depth the design gives a card.
        return card.pressing(
            &ElementId::Name(self.key().into()),
            PRESS_SCALE_CARD,
            window,
            cx,
        );
    }
}

/// Builds the card for an item at its kind's edge, for the screens that lay cards out.
pub fn card(
    session: &jellyfin::Session,
    item: &Item,
    wide: bool,
    to: Destination,
) -> CardView {
    return CardView::new(
        item.clone(),
        jellyfin::cover(session, item, edge_of(wide)),
        wide,
        to,
    );
}

/// The edge a card of the kind is asked at.
fn edge_of(wide: bool) -> u32 {
    return match wide {
        true => WIDE_EDGE,
        false => POSTER_EDGE,
    };
}

/// The menu a card's right button opens: the acts the design gives a poster. The acts that
/// walk — play, play from start — stand in with the watch or the detail page for the item;
/// the acts that ask the server for something say so plainly until the read behind them
/// exists, and the toast they carry is the one the real act will carry once it is hooked.
// TODO: hook the favorite, watched, metadata and collection acts to their reads as those
// arrive; the toast they show is the notice the real act owes the user.
pub fn menu(item: &Item, to: Destination) -> Menu {
    let walk = item.clone();
    let walk_to = to.clone();
    let playback = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        pick::set(walk_to.clone(), walk.clone(), cx);
        router::navigate(walk_to.clone(), cx);
    };
    let watched = match item.played {
        true => "Mark as unwatched",
        false => "Mark as watched",
    };
    return Menu::new("card-menu")
        .item(
            MenuItem::new("card-play", "Play")
                .icon("icons/play.svg")
                .on_click(playback.clone()),
        )
        .item(
            MenuItem::new("card-play-start", "Play from start")
                .icon("icons/play.svg")
                .on_click(playback),
        )
        .item(
            MenuItem::new("card-favorite", "Add to favorites")
                .icon("icons/heart.svg")
                .on_click(unhooked("Adding to favorites is not hooked yet.")),
        )
        .item(
            MenuItem::new("card-watched", watched)
                .icon("icons/circle-check.svg")
                .on_click(unhooked("Marking an item as watched is not hooked yet.")),
        )
        .item(MenuItem::separator("card-separator"))
        .item(
            MenuItem::new("card-refresh", "Refresh metadata")
                .icon("icons/refresh-cw.svg")
                .on_click(unhooked("Refreshing metadata is not hooked yet.")),
        )
        .item(
            MenuItem::new("card-collection", "Add to collection")
                .icon("icons/list-plus.svg")
                .on_click(unhooked("Adding to a collection is not hooked yet.")),
        );
}

/// One of the menu's handlers for an act whose read does not exist yet: it says so, in the
/// words the real act will carry once it is hooked.
fn unhooked(what: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        Toasts::show(state::toast::Kind::Info, what, cx);
    }
}