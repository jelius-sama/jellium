/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, Context, ElementId, EventEmitter, FontWeight, Hsla, IntoElement, MouseButton,
    MouseDownEvent, Point, Pixels, Render, Window, div, prelude::*, px,
};

use jellyfin::{Item, Kind};
use router::Destination;
use ui::{ActiveTheme as _, Artwork, Label, Pressing as _, PRESS_SCALE_CARD, Text};

use crate::dropdown::Row;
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

/// The acts the card's menu performs on its item through the screen holding it, which
/// answers them and draws what the server answers back.
#[derive(Clone)]
pub enum Act {
    Favorite(String),
    Watched(String),
    Refresh(String),
}

/// The screen's answer to an act, carried by the menu's rows.
pub type OnAct = Rc<dyn Fn(Act, &mut App)>;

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
    /// Whether the keyboard rests on this card, which draws the ring over it.
    focused: bool,
}

impl CardView {
    pub fn new(item: Item, cover: Option<String>, wide: bool, to: Destination) -> Self {
        return Self {
            item,
            cover,
            wide,
            to,
            focused: false,
        };
    }

    /// Whether the keyboard rests on this card.
    pub fn focused(&self) -> bool {
        return self.focused;
    }

    /// Rests or takes off the keyboard, drawing the ring over the card accordingly.
    pub fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        self.focused = focused;
        cx.notify();
    }

    /// The item the card draws, which the screen reads to build its menu.
    pub fn item(&self) -> &Item {
        return &self.item;
    }

    /// Replaces the item the card draws, for the screen drawing a state the server just
    /// answered back over it.
    pub fn apply(&mut self, item: Item, cx: &mut Context<Self>) {
        self.item = item;
        cx.notify();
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
                    // The ring the keyboard's focus wears, laid outside the artwork the way
                    // the design lays its focus outline out.
                    .when(self.focused, |this| {
                        return this.child(
                            div()
                                .absolute()
                                .inset(px(-3.))
                                .border_2()
                                .border_color(theme.primary)
                                .rounded(px(ART_RADIUS + 3.)),
                        );
                    })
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

/// The rows of the dropdown a card's right button or the hero's more button opens: the
/// acts the design gives a poster. The acts that walk — play, play from start — stand in
/// with the watch or the detail page for the item; the acts that change the item go to the
/// screen holding it, which answers them and draws the mark afterwards; the collection
/// entry opens the collections beside the menu.
pub fn rows(item: &Item, to: Destination, on_act: OnAct) -> Vec<Row> {
    let walk = item.clone();
    let walk_to = to.clone();
    let playback = move |cx: &mut App| {
        pick::set(walk_to.clone(), walk.clone(), cx);
        router::navigate(walk_to.clone(), cx);
    };
    let from_start = item.clone();
    let from_to = to.clone();
    let play_from_start = move |cx: &mut App| {
        pick::set(from_to.clone(), from_start.clone(), cx);
        router::navigate(from_to.clone(), cx);
    };
    let favorite = item.id.clone();
    let watched = item.id.clone();
    let refreshed = item.id.clone();
    let act_favorite = on_act.clone();
    let act_watched = on_act.clone();
    let act_refresh = on_act.clone();
    let watched_label = match item.played {
        true => "Mark as unwatched",
        false => "Mark as watched",
    };
    let favorite_label = match item.favorite {
        true => "Remove from favorites",
        false => "Add to favorites",
    };
    let favorite_icon = match item.favorite {
        true => "icons/heart-filled.svg",
        false => "icons/heart.svg",
    };
    return vec![
        Row::act("Play", Some("icons/play.svg"), playback),
        Row::act("Play from start", Some("icons/play.svg"), play_from_start),
        Row::rule(),
        Row::act(
            favorite_label,
            Some(favorite_icon),
            move |cx: &mut App| {
                (act_favorite)(Act::Favorite(favorite.clone()), cx);
            },
        ),
        Row::act(
            watched_label,
            Some("icons/circle-check.svg"),
            move |cx: &mut App| {
                (act_watched)(Act::Watched(watched.clone()), cx);
            },
        ),
        Row::rule(),
        Row::act(
            "Refresh metadata",
            Some("icons/refresh-cw.svg"),
            move |cx: &mut App| {
                (act_refresh)(Act::Refresh(refreshed.clone()), cx);
            },
        ),
        Row::Collection,
    ];
}