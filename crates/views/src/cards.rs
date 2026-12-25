/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, Context, ElementId, EventEmitter, FontWeight, Hsla, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, Render, Window, div, prelude::*, px,
};

use i18n::t;
use jellyfin::{Item, Kind};
use router::Destination;
use ui::{ActiveTheme as _, Artwork, Button, Label, PRESS_SCALE_CARD, Pressing as _, Text};

use crate::dropdown::Row;
use crate::image_quality;
use crate::pick;
use crate::playback::{self, PlayRequest};

/// Artwork dimensions for Continue watching (16:9) and Recently added (2:3) cards.
pub const WIDE_WIDTH: f32 = 272.0;
pub const WIDE_HEIGHT: f32 = 153.0;
pub const POSTER_WIDTH: f32 = 150.0;
pub const POSTER_HEIGHT: f32 = 225.0;
pub const ART_RADIUS: f32 = 8.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
/// Inner padding and border reserved inside `CardView` so the focus ring never clips against
/// horizontal scroll containers or `.pressing(...)` layer bounds.
pub const CARD_FOCUS_PAD: f32 = 4.0;
pub const CARD_FOCUS_BORDER: f32 = 2.0;
pub const CARD_FOCUS_INSET: f32 = CARD_FOCUS_PAD + CARD_FOCUS_BORDER;
const OVERLAY_INSET: f32 = 10.0;
const FAVORITE_BUTTON_SIZE: f32 = 28.0;
const FAVORITE_BUTTON_INSET: f32 = 8.0;
const WIDE_EDGE: u32 = 640;
const POSTER_EDGE: u32 = 320;

/// Events emitted from a card to the screen that owns it.
pub enum CardEvent {
    Press,
    ContextMenu { position: Point<Pixels> },
    ToggleFavorite,
}

impl EventEmitter<CardEvent> for CardView {}

/// Actions triggered from a card's context menu.
#[derive(Clone)]
pub enum Act {
    Favorite(String),
    Watched(String),
    Refresh(String),
}

pub type OnAct = Rc<dyn Fn(Act, &mut App)>;

pub struct CardView {
    item: Item,
    cover: Option<String>,
    wide: bool,
    to: Destination,
    focused: bool,
    favorite_button: bool,
}

impl CardView {
    pub fn new(item: Item, cover: Option<String>, wide: bool, to: Destination) -> Self {
        return Self {
            item,
            cover,
            wide,
            to,
            focused: false,
            favorite_button: false,
        };
    }

    /// Shows a small button in the top-right corner of the artwork to toggle favorite state.
    pub fn with_favorite_button(mut self) -> Self {
        self.favorite_button = true;
        return self;
    }

    pub fn item(&self) -> &Item {
        return &self.item;
    }

    pub fn apply(&mut self, item: Item, cx: &mut Context<Self>) {
        self.item = item;
        cx.notify();
    }

    pub fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        cx.notify();
    }

    pub fn destination(&self) -> &Destination {
        return &self.to;
    }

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

    fn caption(&self) -> String {
        let item = &self.item;
        match item.kind {
            Kind::Episode => {
                let mut parts: Vec<String> = Vec::new();
                match (item.season, item.episode) {
                    (Some(season), Some(episode)) => {
                        parts.push(t!("card-episode", season = season, episode = episode).to_string());
                    }
                    _ => {
                        if let Some(series) = &item.series {
                            parts.push(series.clone());
                        }
                    }
                }
                if let Some(left) = item.remaining() {
                    let remaining = ui::runtime(left);
                    parts.push(t!("media-time-left", remaining = &remaining).to_string());
                }
                return parts.join(" · ");
            }
            Kind::Series if item.children > 0 => {
                return t!("card-seasons", count = item.children).to_string();
            }
            Kind::Playlist if item.children > 0 => {
                return t!("playlist-items", count = item.children).to_string();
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
        let outer_width = width + CARD_FOCUS_INSET * 2.0;
        let ring_color = match self.focused {
            true => theme.primary,
            false => Hsla::transparent_black(),
        };

        let card = div()
            .id(self.key())
            .flex()
            .flex_col()
            .gap_2()
            .w(px(outer_width))
            .p(px(CARD_FOCUS_PAD))
            .border(px(CARD_FOCUS_BORDER))
            .border_color(ring_color)
            .rounded(px(ART_RADIUS + CARD_FOCUS_INSET))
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
                    .when(self.wide, |this| {
                        return this
                            .when_some(item.progress(), |this, share| {
                                return this.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .right_0()
                                        .bottom_0()
                                        .h(px(PROGRESS_HEIGHT))
                                        .bg(Hsla::black().opacity(0.4))
                                        .child(
                                            div().h_full().w(px(width * share)).bg(theme.primary),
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
                            );
                    })
                    .when(self.favorite_button, |this| {
                        let favorite_label = match item.favorite {
                            true => t!("action-remove-favorite"),
                            false => t!("action-add-favorite"),
                        };
                        let favorite_icon = match item.favorite {
                            true => "icons/heart-filled.svg",
                            false => "icons/heart.svg",
                        };
                        let button_id = format!("card-fav-{}", item.id);
                        return this.child(
                            div()
                                .absolute()
                                .top(px(FAVORITE_BUTTON_INSET))
                                .right(px(FAVORITE_BUTTON_INSET))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    Button::new(button_id)
                                        .ghost()
                                        .h(px(FAVORITE_BUTTON_SIZE))
                                        .w(px(FAVORITE_BUTTON_SIZE))
                                        .rounded(px(FAVORITE_BUTTON_SIZE / 2.0))
                                        .fill(
                                            Hsla::black().opacity(0.55),
                                            Hsla::black().opacity(0.78),
                                        )
                                        .icon(favorite_icon)
                                        .tint(theme.primary)
                                        .name(favorite_label)
                                        .on_click(cx.listener(|_this, _event, _window, cx| {
                                            cx.stop_propagation();
                                            cx.emit(CardEvent::ToggleFavorite);
                                        })),
                                ),
                        );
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_this, event: &MouseDownEvent, _, cx| {
                    cx.emit(CardEvent::ContextMenu {
                        position: event.position,
                    });
                }),
            )
            .on_click(cx.listener(|_this, _event, _window, cx| {
                cx.emit(CardEvent::Press);
            }));

        return card.pressing(
            &ElementId::Name(self.key().into()),
            PRESS_SCALE_CARD,
            window,
            cx,
        );
    }
}

pub fn card(
    session: &jellyfin::Session,
    item: &Item,
    wide: bool,
    to: Destination,
    cx: &App,
) -> CardView {
    return CardView::new(
        item.clone(),
        image_quality::cover(session, item, edge_of(wide), cx),
        wide,
        to,
    );
}

fn edge_of(wide: bool) -> u32 {
    return match wide {
        true => WIDE_EDGE,
        false => POSTER_EDGE,
    };
}

/// Callback invoked by the context menu's Play (`from_start = false`) and
/// Play from start (`from_start = true`) rows so each screen attaches its own queue context.
pub type OnPlay = Rc<dyn Fn(bool, &mut App)>;

pub fn rows(item: &Item, to: Destination, on_act: OnAct) -> Vec<Row> {
    let walk = item.clone();
    let walk_to = to.clone();
    let on_play: OnPlay = Rc::new(move |from_start, cx| {
        if walk_to == Destination::Watch {
            playback::launch(PlayRequest::single(walk.clone(), from_start), cx);
        } else {
            pick::set(walk_to.clone(), walk.clone(), cx);
            router::navigate(walk_to.clone(), cx);
        }
    });
    return rows_with_play(item, on_play, on_act);
}

pub fn rows_with_play(item: &Item, on_play: OnPlay, on_act: OnAct) -> Vec<Row> {
    let play_cb = on_play.clone();
    let playback = move |cx: &mut App| {
        (play_cb)(false, cx);
    };
    let start_cb = on_play;
    let play_from_start = move |cx: &mut App| {
        (start_cb)(true, cx);
    };
    let favorite = item.id.clone();
    let watched = item.id.clone();
    let refreshed = item.id.clone();
    let act_favorite = on_act.clone();
    let act_watched = on_act.clone();
    let act_refresh = on_act.clone();
    let watched_label = match item.played {
        true => t!("action-mark-unwatched"),
        false => t!("action-mark-watched"),
    };
    let favorite_label = match item.favorite {
        true => t!("action-remove-favorite"),
        false => t!("action-add-favorite"),
    };
    let favorite_icon = match item.favorite {
        true => "icons/heart-filled.svg",
        false => "icons/heart.svg",
    };
    return vec![
        Row::act(t!("action-play"), Some("icons/play.svg"), playback),
        Row::act(
            t!("action-play-from-start"),
            Some("icons/play.svg"),
            play_from_start,
        ),
        Row::rule(),
        Row::act(favorite_label, Some(favorite_icon), move |cx: &mut App| {
            (act_favorite)(Act::Favorite(favorite.clone()), cx);
        }),
        Row::act(
            watched_label,
            Some("icons/circle-check.svg"),
            move |cx: &mut App| {
                (act_watched)(Act::Watched(watched.clone()), cx);
            },
        ),
        Row::rule(),
        Row::act(
            t!("action-refresh-metadata"),
            Some("icons/refresh-cw.svg"),
            move |cx: &mut App| {
                (act_refresh)(Act::Refresh(refreshed.clone()), cx);
            },
        ),
        Row::Collection,
    ];
}

/// Builds the context menu rows for a user playlist card (wide 16:9 card in Media → Playlists).
pub fn playlist_rows(
    item: &Item,
    on_open: impl Fn(&mut App) + 'static,
    on_play: impl Fn(&mut App) + 'static,
    on_favorite: impl Fn(&mut App) + 'static,
    on_delete: impl Fn(&mut App) + 'static,
) -> Vec<Row> {
    let favorite_label = match item.favorite {
        true => t!("action-remove-favorite"),
        false => t!("action-add-favorite"),
    };
    let favorite_icon = match item.favorite {
        true => "icons/heart-filled.svg",
        false => "icons/heart.svg",
    };
    return vec![
        Row::act(t!("action-open-playlist"), Some("icons/folder-open.svg"), on_open),
        Row::act(t!("action-play"), Some("icons/play.svg"), on_play),
        Row::rule(),
        Row::act(favorite_label, Some(favorite_icon), on_favorite),
        Row::rule(),
        Row::act(t!("action-delete-playlist"), Some("icons/trash-2.svg"), on_delete),
    ];
}
