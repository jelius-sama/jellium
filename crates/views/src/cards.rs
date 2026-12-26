/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Context, ElementId, EventEmitter, FontWeight, Hsla, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, Render, Window, div, prelude::*, px,
};

use i18n::t;
use jellyfin::{Item, Kind, RefreshMode};
use router::Destination;
use ui::{ActiveTheme as _, Artwork, Button, Label, PRESS_SCALE_CARD, Pressing as _, Text};

use crate::dropdown::{Row, Tile};
use crate::image_quality;
use crate::pick;
use crate::playback::{self, PlayRequest};

/// Artwork dimensions for Continue watching (16:9) and Recently added (2:3) cards.
pub const WIDE_WIDTH: f32 = 272.0;
pub const WIDE_HEIGHT: f32 = 153.0;
pub const WIDE_MIN_WIDTH: f32 = 230.0;
pub const POSTER_WIDTH: f32 = 150.0;
pub const POSTER_HEIGHT: f32 = 225.0;
pub const POSTER_MIN_WIDTH: f32 = 140.0;
pub const ART_RADIUS: f32 = 8.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
const PROGRESS_UNWATCHED: f32 = 0.05;
const PROGRESS_MIN_ACTIVE: f32 = 0.04;
const PROGRESS_MAX_INCOMPLETE: f32 = 0.96;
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

/// Computed responsive grid geometry for a row of `CardView` items.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub cols: usize,
    pub card_width: f32,
    pub card_height: f32,
    pub outer_width: f32,
    pub col_gap: f32,
}

/// Computes how many cards fit in `available_width` and scales their size so each row fills
/// the available width without leaving large trailing gaps.
pub fn grid_layout(available_width: f32, wide: bool, grid_gap: f32) -> GridLayout {
    let (base_width, base_height, min_width) = match wide {
        true => (WIDE_WIDTH, WIDE_HEIGHT, WIDE_MIN_WIDTH),
        false => (POSTER_WIDTH, POSTER_HEIGHT, POSTER_MIN_WIDTH),
    };
    let col_gap = (grid_gap - CARD_FOCUS_INSET * 2.0).max(4.0);
    let available = available_width.max(0.0);
    let min_outer = min_width + CARD_FOCUS_INSET * 2.0;
    let cols = (((available + col_gap) / (min_outer + col_gap)).floor() as usize).max(1);
    let total_gaps = (cols.saturating_sub(1) as f32) * col_gap;
    let outer_width = ((available - total_gaps) / cols as f32).floor().max(1.0);
    let card_width = (outer_width - CARD_FOCUS_INSET * 2.0).max(1.0);
    let card_height = (card_width * (base_height / base_width)).round().max(1.0);
    return GridLayout {
        cols,
        card_width,
        card_height,
        outer_width,
        col_gap,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum WatchState {
    Unwatched,
    InProgress(f32),
    Complete,
}

/// Classifies a card's watch progress bar state, clamping partial bars so they stay
/// visibly started and visibly distinct from a completed (100%) item.
fn watch_state(item: &Item) -> Option<WatchState> {
    if matches!(item.kind, Kind::Playlist | Kind::Other) {
        return None;
    }
    if item.played {
        return Some(WatchState::Complete);
    }
    let raw = item.progress().or(item.played_percentage).unwrap_or(0.0);
    if raw > 0.0 {
        return Some(WatchState::InProgress(
            raw.clamp(PROGRESS_MIN_ACTIVE, PROGRESS_MAX_INCOMPLETE),
        ));
    }
    return Some(WatchState::Unwatched);
}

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
    Refresh(String, RefreshMode),
}

pub type OnAct = Rc<dyn Fn(Act, &mut App)>;

pub struct CardView {
    item: Item,
    cover: Option<String>,
    wide: bool,
    to: Destination,
    focused: bool,
    favorite_button: bool,
    shared_width: Option<Rc<Cell<f32>>>,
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
            shared_width: None,
        };
    }

    /// Shares a responsive artwork width managed by a parent grid layout.
    pub fn with_shared_width(mut self, width: Rc<Cell<f32>>) -> Self {
        self.shared_width = Some(width);
        return self;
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
        if let Some(shared) = &self.shared_width {
            return shared.get().max(1.0);
        }
        return match self.wide {
            true => WIDE_WIDTH,
            false => POSTER_WIDTH,
        };
    }

    fn height(&self) -> f32 {
        let (base_w, base_h) = match self.wide {
            true => (WIDE_WIDTH, WIDE_HEIGHT),
            false => (POSTER_WIDTH, POSTER_HEIGHT),
        };
        if let Some(shared) = &self.shared_width {
            return (shared.get().max(1.0) * (base_h / base_w))
                .round()
                .max(1.0);
        }
        return base_h;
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
        let sample_width = match self.wide {
            true => WIDE_WIDTH,
            false => POSTER_WIDTH,
        };
        let outer_width = width + CARD_FOCUS_INSET * 2.0;
        let ring_color = match self.focused {
            true => theme.primary,
            false => Hsla::transparent_black(),
        };

        let watch = watch_state(item).map(|state| {
            return match state {
                WatchState::Unwatched => (PROGRESS_UNWATCHED, theme.status_warning),
                WatchState::InProgress(share) => (share, theme.progress_bar),
                WatchState::Complete => (1.0, theme.status_success),
            };
        });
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
                    .rounded(px(ART_RADIUS))
                    .overflow_hidden()
                    .child(
                        Artwork::new(self.cover.clone())
                            .size(px(width))
                            .wide(px(height))
                            .sampled_at(px(sample_width))
                            .corner_radius(px(ART_RADIUS)),
                    )
                    .when_some(watch, |this, (share, color)| {
                        return this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(PROGRESS_HEIGHT))
                                .bg(Hsla::black().opacity(0.45))
                                .child(div().h_full().w(px(width * share)).bg(color)),
                        );
                    })
                    .when(self.wide, |this| {
                        return this.child(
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

/// Builds the quick-action icon tiles shown at the top of an item's context menu.
pub fn item_tiles(item: &Item, on_act: OnAct) -> Vec<Tile> {
    let favorite = item.id.clone();
    let watched = item.id.clone();
    let act_favorite = on_act.clone();
    let act_watched = on_act;
    let (fav_icon, fav_tip) = match item.favorite {
        true => ("icons/heart-filled.svg", "action-remove-favorite"),
        false => ("icons/heart.svg", "action-add-favorite"),
    };
    let watched_tip = match item.played {
        true => "action-mark-unwatched",
        false => "action-mark-watched",
    };
    return vec![
        Tile::new("tile-favorite", fav_icon, fav_tip, move |cx: &mut App| {
            (act_favorite)(Act::Favorite(favorite.clone()), cx);
        })
        .active(item.favorite),
        Tile::new(
            "tile-watched",
            "icons/circle-check.svg",
            watched_tip,
            move |cx: &mut App| {
                (act_watched)(Act::Watched(watched.clone()), cx);
            },
        )
        .active(item.played),
    ];
}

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
    let scan_id = item.id.clone();
    let missing_id = item.id.clone();
    let replace_id = item.id.clone();
    let act_scan = on_act.clone();
    let act_missing = on_act.clone();
    let act_replace = on_act;
    return vec![
        Row::act(t!("action-play"), Some("icons/play.svg"), playback),
        Row::act(
            t!("action-play-from-start"),
            Some("icons/play.svg"),
            play_from_start,
        ),
        Row::rule(),
        Row::Collection,
        Row::rule(),
        Row::act(
            t!("action-refresh-scan"),
            Some("icons/refresh-cw.svg"),
            move |cx: &mut App| {
                (act_scan)(Act::Refresh(scan_id.clone(), RefreshMode::Scan), cx);
            },
        ),
        Row::act(
            t!("action-refresh-missing"),
            Some("icons/search.svg"),
            move |cx: &mut App| {
                (act_missing)(Act::Refresh(missing_id.clone(), RefreshMode::Missing), cx);
            },
        ),
        Row::act(
            t!("action-refresh-replace-all"),
            Some("icons/download.svg"),
            move |cx: &mut App| {
                (act_replace)(
                    Act::Refresh(replace_id.clone(), RefreshMode::ReplaceAll),
                    cx,
                );
            },
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_layout_fills_narrow_and_wide_rows_without_overflow() {
        let widths = [32.0, 200.0, 400.0, 500.0, 540.0, 760.0, 1036.0, 1212.0, 1636.0];
        for wide in [true, false] {
            for available in widths {
                let layout = grid_layout(available, wide, 16.0);
                let total = (layout.cols as f32) * layout.outer_width
                    + ((layout.cols - 1) as f32) * layout.col_gap;
                assert!(layout.cols >= 1);
                assert!(layout.card_width >= 1.0);
                assert!(layout.card_height >= 1.0);
                if available >= 20.0 {
                    assert!(
                        total <= available,
                        "wide={wide} available={available} total={total} cols={}",
                        layout.cols
                    );
                }
                if layout.cols >= 2 {
                    let remainder = available - total;
                    assert!(
                        remainder < layout.cols as f32,
                        "wide={wide} available={available} remainder={remainder}"
                    );
                }
            }
        }
    }

    #[test]
    fn grid_layout_avoids_large_gaps_on_half_screen_and_desktop() {
        // Half-screen narrow window (~540px inner width) fits 2 wide cards instead of 1.
        let half = grid_layout(540.0, true, 16.0);
        assert_eq!(half.cols, 2);
        assert_eq!(half.card_width, 256.0);
        assert_eq!(half.card_height, 144.0);

        // Full window with sidebar open (~1036px inner width) fits 4 wide cards instead of 3.
        let desktop = grid_layout(1036.0, true, 16.0);
        assert_eq!(desktop.cols, 4);
        assert_eq!(desktop.card_width, 244.0);
        assert_eq!(desktop.card_height, 137.0);

        // Poster grids scale cleanly from narrow to desktop widths.
        assert_eq!(grid_layout(32.0, false, 16.0).cols, 1);
        assert_eq!(grid_layout(332.0, false, 16.0).cols, 2);
        assert_eq!(grid_layout(536.0, false, 16.0).cols, 3);
        assert_eq!(grid_layout(1212.0, false, 16.0).cols, 7);
    }

    #[test]
    fn grid_layout_handles_zero_width() {
        let layout = grid_layout(0.0, true, 16.0);
        assert_eq!(layout.cols, 1);
        assert_eq!(layout.outer_width, 1.0);
        assert_eq!(layout.card_width, 1.0);
        assert_eq!(layout.card_height, 1.0);
    }

    fn sample_item(kind: Kind, played: bool, played_percentage: Option<f32>) -> Item {
        return Item {
            id: "i1".into(),
            name: "Item".into(),
            kind,
            year: None,
            genres: vec![],
            runtime: None,
            position: None,
            played,
            played_percentage,
            favorite: false,
            series: None,
            season: None,
            episode: None,
            children: 0,
            cover: None,
            entry: None,
            last_played: None,
        };
    }

    #[test]
    fn watch_state_distinguishes_unwatched_partial_and_complete() {
        assert_eq!(
            watch_state(&sample_item(Kind::Movie, false, None)),
            Some(WatchState::Unwatched)
        );
        assert_eq!(
            watch_state(&sample_item(Kind::Series, false, Some(0.0))),
            Some(WatchState::Unwatched)
        );
        assert_eq!(
            watch_state(&sample_item(Kind::Series, false, Some(0.005))),
            Some(WatchState::InProgress(PROGRESS_MIN_ACTIVE))
        );
        assert_eq!(
            watch_state(&sample_item(Kind::Series, false, Some(0.5))),
            Some(WatchState::InProgress(0.5))
        );
        assert_eq!(
            watch_state(&sample_item(Kind::Series, false, Some(0.995))),
            Some(WatchState::InProgress(PROGRESS_MAX_INCOMPLETE))
        );
        assert_eq!(
            watch_state(&sample_item(Kind::Series, true, Some(1.0))),
            Some(WatchState::Complete)
        );
        assert_eq!(watch_state(&sample_item(Kind::Playlist, false, None)), None);
    }
}
