/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyDownEvent, MouseButton, Pixels, Point, Render, ScrollHandle, SharedString,
    Window, div, point, prelude::*, px,
};

use i18n::t;
use jellyfin::{Item, Session};
use router::Destination;
use state::toast::{Kind, Toasts};
use ui::{
    ActiveTheme as _, Button, CoverPalette, Glide, Label, Scrollbar, Scroller, Skeleton, Text,
};

use views::cards::{
    self, Act, CARD_FOCUS_INSET, CardEvent, CardView, POSTER_HEIGHT, POSTER_WIDTH, WIDE_HEIGHT,
    WIDE_WIDTH,
};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dropdown::DropdownView;
use views::nav_keys::{self, NavDirection};
use views::pick;

const PANEL_PAD: f32 = 32.0;
const SECTION_GAP: f32 = 26.0;
const SECTION_HEAD: f32 = 12.0;
/// Visual gap between card artworks; actual flex gap shrinks by each card's focus inset.
const ROW_GAP: f32 = 16.0;
/// Extra padding inside horizontal scroll rows so HiDPI focus ring edges never clip.
const ROW_SCROLL_PAD: f32 = 2.0;
/// Vertical clearance above a focused row so its section heading scrolls into view too.
const SECTION_REVEAL_PAD: f32 = 48.0;
const WASH_HEIGHT: f32 = 360.0;
const WASH_ALPHA: f32 = 0.5;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const ROUND_BUTTON: f32 = 40.0;
const BUTTON_GAP: f32 = 10.0;
const RESUME_LIMIT: usize = 12;
const RECENT_LIMIT: usize = 12;
const PALETTE_EDGE: u32 = 300;

pub enum HomeEvent {
    Dropdown(gpui::Entity<DropdownView>),
}

impl EventEmitter<HomeEvent> for HomeView {}

enum Load {
    Loading,
    Failed(String),
    Ready {
        resume: Vec<Item>,
        recent: Vec<Item>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusRow {
    Resume,
    Recent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FocusPos {
    row: FocusRow,
    col: usize,
}

pub struct HomeView {
    session: Session,
    load: Load,
    tint: Option<CoverPalette>,
    scrollbar: gpui::Entity<Scrollbar>,
    resume_cards: Vec<gpui::Entity<CardView>>,
    recent_cards: Vec<gpui::Entity<CardView>>,
    resume_scroll: ScrollHandle,
    recent_scroll: ScrollHandle,
    resume_glide: Glide,
    recent_glide: Glide,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    resume_row_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    recent_row_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    resume_card_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    recent_card_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    focused: Option<FocusPos>,
}

impl Focusable for HomeView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl HomeView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let mut resume_glide = Glide::default();
        resume_glide.watch(me);
        let mut recent_glide = Glide::default();
        recent_glide.watch(me);
        let mut this = Self {
            session,
            load: Load::Loading,
            tint: None,
            scrollbar,
            resume_cards: Vec::new(),
            recent_cards: Vec::new(),
            resume_scroll: ScrollHandle::new(),
            recent_scroll: ScrollHandle::new(),
            resume_glide,
            recent_glide,
            scroller_bounds: Rc::new(Cell::new(None)),
            resume_row_bounds: Rc::new(Cell::new(None)),
            recent_row_bounds: Rc::new(Cell::new(None)),
            resume_card_bounds: Rc::new(RefCell::new(Vec::new())),
            recent_card_bounds: Rc::new(RefCell::new(Vec::new())),
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            focused: None,
        };
        this.fetch(cx);
        return this;
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        self.tint = None;
        self.focused = None;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let resume = jellyfin::resume(&session, RESUME_LIMIT);
                    let recent = jellyfin::recent(&session, RECENT_LIMIT);
                    return (resume, recent);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (resume, recent) = match (read.0, read.1) {
                    (Ok(resume), Ok(recent)) => (resume, recent),
                    (Err(err), _) | (_, Err(err)) => {
                        this.load = Load::Failed(err.to_string());
                        return;
                    }
                };
                let session = &this.session;
                this.resume_cards = resume
                    .iter()
                    .map(|item| {
                        return Self::open_card(session, item, true, Destination::Watch, cx);
                    })
                    .collect();
                this.recent_cards = recent
                    .iter()
                    .map(|item| {
                        let kind = match item.kind {
                            jellyfin::Kind::Series => router::DetailKind::Series,
                            _ => router::DetailKind::Movie,
                        };
                        return Self::open_card(
                            session,
                            item,
                            false,
                            Destination::Detail {
                                id: item.id.clone(),
                                kind,
                            },
                            cx,
                        );
                    })
                    .collect();
                this.sample_tint(cx);
                this.load = Load::Ready { resume, recent };
                cx.notify();
            });
        })
        .detach();
    }

    fn open_card(
        session: &Session,
        item: &Item,
        wide: bool,
        to: Destination,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<CardView> {
        let card = cx.new(|cx| return cards::card(session, item, wide, to, cx));
        cx.subscribe(&card, Self::on_card_event).detach();
        return card;
    }

    fn open_cards(
        &self,
        items: &[Item],
        wide: bool,
        to: Destination,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Entity<CardView>> {
        return items
            .iter()
            .map(|item| return Self::open_card(&self.session, item, wide, to.clone(), cx))
            .collect();
    }

    fn row_cards(&self, row: FocusRow) -> &[gpui::Entity<CardView>] {
        return match row {
            FocusRow::Resume => &self.resume_cards,
            FocusRow::Recent => &self.recent_cards,
        };
    }

    fn first_non_empty_row(&self) -> Option<FocusRow> {
        if !self.resume_cards.is_empty() {
            return Some(FocusRow::Resume);
        }
        if !self.recent_cards.is_empty() {
            return Some(FocusRow::Recent);
        }
        return None;
    }

    fn set_card_focused(&self, pos: FocusPos, focused: bool, cx: &mut Context<Self>) {
        if let Some(card) = self.row_cards(pos.row).get(pos.col) {
            card.update(cx, |card, cx| {
                card.set_focused(focused, cx);
            });
        }
    }

    fn clear_focus(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.focused.take() {
            self.set_card_focused(prev, false, cx);
            cx.notify();
        }
    }

    fn set_focus(&mut self, next: Option<FocusPos>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.focused
            && self.focused != next {
                self.set_card_focused(prev, false, cx);
            }
        self.focused = next;
        if let Some(pos) = next {
            self.set_card_focused(pos, true, cx);
            self.scroll_focused_into_view(pos, window, cx);
        }
        cx.notify();
    }

    /// Scrolls the active row horizontally (using GPUI's negative X scroll offsets) and the page
    /// vertically so the focused card and its full focus ring stay visible.
    fn scroll_focused_into_view(&self, pos: FocusPos, window: &mut Window, cx: &mut Context<Self>) {
        let (handle, glide, row_bounds_cell, content_w) = match pos.row {
            FocusRow::Resume => (
                &self.resume_scroll,
                &self.resume_glide,
                &self.resume_row_bounds,
                WIDE_WIDTH,
            ),
            FocusRow::Recent => (
                &self.recent_scroll,
                &self.recent_glide,
                &self.recent_row_bounds,
                POSTER_WIDTH,
            ),
        };

        if let Some(row_vp) = row_bounds_cell.get() {
            let viewport_w = f32::from(row_vp.size.width);
            if viewport_w > 0.0 {
                let outer_w = content_w + CARD_FOCUS_INSET * 2.0;
                let gap = (ROW_GAP - CARD_FOCUS_INSET * 2.0).max(4.0);
                let card_left = ROW_SCROLL_PAD + pos.col as f32 * (outer_w + gap);
                let card_right = card_left + outer_w;
                let current_x = (-f32::from(handle.offset().x)).max(0.0);
                let max_x = f32::from(handle.max_offset().x).max(0.0);
                let mut target_x = current_x;
                if card_left - ROW_SCROLL_PAD < current_x {
                    target_x = (card_left - ROW_SCROLL_PAD).max(0.0);
                } else if card_right + ROW_SCROLL_PAD > current_x + viewport_w {
                    target_x = (card_right + ROW_SCROLL_PAD - viewport_w).max(0.0);
                }
                target_x = target_x.clamp(0.0, max_x);
                if (target_x - current_x).abs() > 0.5 {
                    if cx.reduce_motion() {
                        glide.jump(handle, point(px(-target_x), px(0.0)));
                    } else {
                        glide.aim(handle, point(px(-target_x), px(0.0)), window);
                    }
                }
            }

            if let Some(scroller_vp) = self.scroller_bounds.get() {
                let scroller_top = f32::from(scroller_vp.origin.y);
                let scroller_bottom = f32::from(scroller_vp.bottom());
                let row_top = f32::from(row_vp.origin.y);
                let row_bottom = f32::from(row_vp.bottom());
                let current_y = f32::from(self.scrollbar.read(cx).offset()).max(0.0);
                let max_y = f32::from(self.scrollbar.read(cx).hidden()).max(0.0);
                let mut target_y = current_y;
                if row_bottom + PANEL_PAD > scroller_bottom {
                    target_y = current_y + (row_bottom + PANEL_PAD - scroller_bottom);
                } else if row_top - SECTION_REVEAL_PAD < scroller_top {
                    target_y = current_y - (scroller_top - (row_top - SECTION_REVEAL_PAD));
                }
                target_y = target_y.clamp(0.0, max_y);
                if (target_y - current_y).abs() > 1.0 {
                    if cx.reduce_motion() {
                        self.scrollbar.update(cx, |bar, _| {
                            bar.place(px(-target_y));
                        });
                    } else {
                        self.scrollbar.update(cx, |bar, _| {
                            bar.aim(px(-target_y), window);
                        });
                    }
                }
            }
        }
    }

    fn focused_anchor(&self, pos: FocusPos) -> Point<Pixels> {
        let (card_bounds, row_bounds) = match pos.row {
            FocusRow::Resume => (&self.resume_card_bounds, &self.resume_row_bounds),
            FocusRow::Recent => (&self.recent_card_bounds, &self.recent_row_bounds),
        };
        if let Some(rect) = card_bounds.borrow().get(pos.col).copied() {
            return point(rect.origin.x + px(16.0), rect.origin.y + px(16.0));
        }
        if let Some(row_rect) = row_bounds.get() {
            return point(row_rect.origin.x + px(16.0), row_rect.origin.y + px(16.0));
        }
        return point(px(PANEL_PAD), px(PANEL_PAD));
    }

    fn play_request_for(&self, item: &Item, from_start: bool) -> views::playback::PlayRequest {
        if let Load::Ready { resume, .. } = &self.load
            && let Some(pos) = resume.iter().position(|r| return r.id == item.id)
        {
            return views::playback::PlayRequest {
                initial: item.clone(),
                from_start,
                context: views::playback::QueueContext::List {
                    items: resume.clone(),
                    start_index: pos,
                },
            };
        }
        return match item.kind {
            jellyfin::Kind::Series => views::playback::PlayRequest {
                initial: item.clone(),
                from_start,
                context: views::playback::QueueContext::Series {
                    series_id: item.id.clone(),
                    series_name: item.name.clone(),
                    start_from_first: from_start,
                },
            },
            _ => views::playback::PlayRequest::single(item.clone(), from_start),
        };
    }

    fn open_dropdown_for(
        &self,
        item: &Item,
        _to: Destination,
        position: Point<Pixels>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let on_act = Rc::new(move |act: Act, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.act(act, cx));
        });
        let weak_play = cx.weak_entity();
        let play_item = item.clone();
        let on_play: cards::OnPlay = Rc::new(move |from_start, cx| {
            let req = weak_play
                .update(cx, |this, _| return this.play_request_for(&play_item, from_start))
                .unwrap_or_else(|_| {
                    return views::playback::PlayRequest::single(play_item.clone(), from_start);
                });
            views::playback::launch(req, cx);
        });
        let tiles = cards::item_tiles(item, on_act.clone());
        let rows = cards::rows_with_play(item, on_play, on_act);
        let session = self.session.clone();
        let item_id = item.id.clone();
        let dropdown = cx.new(|cx| {
            let mut view =
                DropdownView::new(position, rows, session, item_id, cx).with_tiles(tiles);
            if keyboard {
                view.select_first();
            }
            return view;
        });
        cx.emit(HomeEvent::Dropdown(dropdown));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.load, Load::Ready { .. }) {
            return;
        }
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();

        // Open context menu on the focused card via Menu/ContextMenu key or Shift+F10.
        if key == "menu" || key == "contextmenu" || (key == "f10" && mods.shift) {
            let Some(pos) = self.focused else {
                return;
            };
            let Some(card) = self.row_cards(pos.row).get(pos.col) else {
                return;
            };
            let item = card.read(cx).item().clone();
            let to = card.read(cx).destination().clone();
            let anchor = self.focused_anchor(pos);
            self.open_dropdown_for(&item, to, anchor, true, cx);
            cx.stop_propagation();
            return;
        }

        // Ignore modified shortcuts (Ctrl/Alt/Super) so global bindings keep working.
        if mods.control || mods.alt || mods.platform || mods.function {
            return;
        }

        if let Some(dir) = nav_keys::direction(key, cx) {
            let next = match dir {
                NavDirection::Left => match self.focused {
                    Some(pos) => Some(FocusPos {
                        row: pos.row,
                        col: pos.col.saturating_sub(1),
                    }),
                    None => self
                        .first_non_empty_row()
                        .map(|row| return FocusPos { row, col: 0 }),
                },
                NavDirection::Right => match self.focused {
                    Some(pos) => {
                        let len = self.row_cards(pos.row).len();
                        match len > 0 {
                            true => Some(FocusPos {
                                row: pos.row,
                                col: (pos.col + 1).min(len - 1),
                            }),
                            false => None,
                        }
                    }
                    None => self
                        .first_non_empty_row()
                        .map(|row| return FocusPos { row, col: 0 }),
                },
                NavDirection::Down => match self.focused {
                    Some(pos) => match pos.row {
                        FocusRow::Resume if !self.recent_cards.is_empty() => Some(FocusPos {
                            row: FocusRow::Recent,
                            col: pos.col.min(self.recent_cards.len() - 1),
                        }),
                        _ => Some(pos),
                    },
                    None => self
                        .first_non_empty_row()
                        .map(|row| return FocusPos { row, col: 0 }),
                },
                NavDirection::Up => match self.focused {
                    Some(pos) => match pos.row {
                        FocusRow::Recent if !self.resume_cards.is_empty() => Some(FocusPos {
                            row: FocusRow::Resume,
                            col: pos.col.min(self.resume_cards.len() - 1),
                        }),
                        _ => Some(pos),
                    },
                    None => self
                        .first_non_empty_row()
                        .map(|row| return FocusPos { row, col: 0 }),
                },
            };
            if next.is_some() {
                self.set_focus(next, window, cx);
                cx.stop_propagation();
            }
            return;
        }

        match key {
            "enter" => {
                let Some(pos) = self.focused else {
                    return;
                };
                let Some(card) = self.row_cards(pos.row).get(pos.col) else {
                    return;
                };
                let item = card.read(cx).item().clone();
                let to = card.read(cx).destination().clone();
                self.press(&item, &to, cx);
                cx.stop_propagation();
            }
            "escape"
                if self.focused.is_some() => {
                    self.clear_focus(cx);
                    cx.stop_propagation();
                }
            _ => {}
        }
    }

    fn press(&mut self, item: &Item, to: &Destination, cx: &mut Context<Self>) {
        if *to == Destination::Watch {
            let req = self.play_request_for(item, false);
            views::playback::launch(req, cx);
            return;
        }
        pick::set(to.clone(), item.clone(), cx);
        router::navigate(to.clone(), cx);
    }

    fn state_of(&self, id: &str, read: impl Fn(&Item) -> bool) -> Option<bool> {
        if let Load::Ready { resume, recent } = &self.load {
            return resume
                .iter()
                .chain(recent.iter())
                .find(|item| return item.id == id)
                .map(read);
        }
        return None;
    }

    fn apply_state(&mut self, id: &str, apply: &dyn Fn(&mut Item), cx: &mut Context<Self>) {
        if let Load::Ready { resume, recent } = &mut self.load {
            for item in resume.iter_mut().chain(recent.iter_mut()) {
                if item.id == id {
                    apply(item);
                }
            }
        }
        for card in self.resume_cards.iter().chain(self.recent_cards.iter()) {
            card.update(cx, |card, cx| {
                if card.item().id == id {
                    let mut item = card.item().clone();
                    apply(&mut item);
                    card.apply(item, cx);
                }
            });
        }
        cx.notify();
    }

    fn drops_from_resume(&self, id: &str) -> bool {
        return match &self.load {
            Load::Ready { resume, .. } => resume.iter().any(|item| return item.id == id),
            _ => false,
        };
    }

    fn drop_resume(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Load::Ready { resume, .. } = &mut self.load {
            resume.retain(|item| return item.id != id);
        }
        let rest = match &self.load {
            Load::Ready { resume, .. } => resume.clone(),
            _ => Vec::new(),
        };
        self.resume_cards = self.open_cards(&rest, true, Destination::Watch, cx);
        // Keep keyboard focus valid when a watched item is removed from Continue watching.
        if let Some(pos) = self.focused
            && pos.row == FocusRow::Resume {
                if !self.resume_cards.is_empty() {
                    let clamped = FocusPos {
                        row: FocusRow::Resume,
                        col: pos.col.min(self.resume_cards.len() - 1),
                    };
                    self.focused = Some(clamped);
                    self.set_card_focused(clamped, true, cx);
                } else if !self.recent_cards.is_empty() {
                    let fallback = FocusPos {
                        row: FocusRow::Recent,
                        col: 0,
                    };
                    self.focused = Some(fallback);
                    self.set_card_focused(fallback, true, cx);
                } else {
                    self.focused = None;
                }
            }
        self.sample_tint(cx);
        cx.notify();
    }

    fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        let session = self.session.clone();
        match act {
            Act::Favorite(id) => {
                let favorite = self
                    .state_of(&id, |item| return item.favorite)
                    .unwrap_or(false);
                cx.spawn(async move |this, cx| {
                    let answer = cx
                        .background_executor()
                        .spawn({
                            let session = session.clone();
                            let id = id.clone();
                            async move {
                                return jellyfin::favorite(&session, &id, !favorite);
                            }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        match answer {
                            Ok(state) => {
                                let favorite = state.favorite;
                                this.apply_state(
                                    &id,
                                    &|item| {
                                        item.favorite = favorite;
                                    },
                                    cx,
                                );
                                Toasts::show(
                                    Kind::Success,
                                    match favorite {
                                        true => t!("toast-favorite-added"),
                                        false => t!("toast-favorite-removed"),
                                    },
                                    cx,
                                );
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                t!("toast-favorite-failed"),
                                err.to_string(),
                                cx,
                            ),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Act::Watched(id) => {
                let played = self
                    .state_of(&id, |item| return item.played)
                    .unwrap_or(false);
                cx.spawn(async move |this, cx| {
                    let answer = cx
                        .background_executor()
                        .spawn({
                            let session = session.clone();
                            let id = id.clone();
                            async move {
                                return jellyfin::played(&session, &id, !played);
                            }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        match answer {
                            Ok(state) => {
                                let (played, position) = (state.played, state.position);
                                this.apply_state(
                                    &id,
                                    &|item| {
                                        item.played = played;
                                        item.position = position;
                                    },
                                    cx,
                                );
                                Toasts::show(
                                    Kind::Success,
                                    match played {
                                        true => t!("toast-watched"),
                                        false => t!("toast-unwatched"),
                                    },
                                    cx,
                                );
                                if played && this.drops_from_resume(&id) {
                                    this.drop_resume(&id, cx);
                                }
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                t!("toast-watched-failed"),
                                err.to_string(),
                                cx,
                            ),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Act::Refresh(id, mode) => {
                cx.spawn(async move |this, cx| {
                    let answer = cx
                        .background_executor()
                        .spawn({
                            let session = session.clone();
                            let id = id.clone();
                            async move {
                                return match jellyfin::refresh(&session, &id, mode) {
                                    Ok(_) => jellyfin::item(&session, &id),
                                    Err(err) => Err(err),
                                };
                            }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        match answer {
                            Ok(item) => {
                                this.apply_state(
                                    &id,
                                    &|into| {
                                        *into = item.clone();
                                    },
                                    cx,
                                );
                                Toasts::show(Kind::Success, t!("toast-metadata-refreshed"), cx);
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                t!("toast-metadata-failed"),
                                err.to_string(),
                                cx,
                            ),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn on_card_event(
        this: &mut Self,
        card: gpui::Entity<CardView>,
        event: &CardEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            CardEvent::Press => {
                let item = card.read(cx).item().clone();
                let to = card.read(cx).destination().clone();
                this.press(&item, &to, cx);
            }
            CardEvent::ContextMenu { position } => {
                let to = card.read(cx).destination().clone();
                let item = card.read(cx).item().clone();
                this.open_dropdown_for(&item, to, *position, false, cx);
            }
            CardEvent::ToggleFavorite => {
                let id = card.read(cx).item().id.clone();
                this.act(Act::Favorite(id), cx);
            }
        }
    }

    fn sample_tint(&self, cx: &mut Context<Self>) {
        let url = match &self.load {
            Load::Ready { resume, .. } => resume
                .first()
                .and_then(|item| return jellyfin::cover(&self.session, item, PALETTE_EDGE)),
            _ => return,
        };
        let Some(url) = url else {
            return;
        };
        let palette = ui::palette(url, cx);
        cx.spawn(async move |this, cx| {
            let palette = palette.await;
            let _ = this.update(cx, |this, cx| {
                this.tint = Some(palette);
                cx.notify();
            });
        })
        .detach();
    }

    fn wash(&self, radius: Pixels) -> Option<AnyElement> {
        let Some(palette) = self.tint else {
            return None;
        };
        let mut wash = ui::Wash::new().corner_radius(radius);
        let mut blobs = 0;
        if let Some(primary) = palette.primary {
            wash = wash.blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..primary
                },
                [0.15, 0.20],
                [0.40, 0.70],
            );
            blobs += 1;
        }
        if let Some(secondary) = palette.secondary {
            wash = wash.blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..secondary
                },
                [0.55, 0.],
                [0.45, 0.80],
            );
            blobs += 1;
        }
        if blobs == 0 {
            return None;
        }
        return Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(WASH_HEIGHT))
                .child(wash)
                .into_any_element(),
        );
    }

    fn hero(&self, item: &Item, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let head = match item.remaining() {
            Some(left) => {
                let remaining = ui::runtime(left);
                t!("home-continue-remaining", remaining = &remaining)
            }
            None => t!("home-continue"),
        };
        let meta = [
            item.year.map(|year| return year.to_string()),
            item.genres.first().cloned(),
            item.runtime.map(|run| return ui::runtime(run).to_string()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" · ");
        return div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(
                Label::new(head)
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Label::new(item.name.clone())
                    .heading("home-hero-title", 1)
                    .text_size(theme.text(Text::Display))
                    .font_weight(FontWeight::BOLD),
            )
            .when(!meta.is_empty(), |this| {
                return this.child(
                    Label::new(meta)
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                );
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(BUTTON_GAP))
                    .pt(px(8.))
                    .child(
                        Button::new("home-hero-resume")
                            .label(t!("home-resume"))
                            .reserve([t!("home-resume")])
                            .icon("icons/play-filled.svg")
                            .primary()
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                let hero = match &this.load {
                                    Load::Ready { resume, .. } => resume.first(),
                                    _ => None,
                                };
                                let Some(hero) = hero else {
                                    return;
                                };
                                let hero = hero.clone();
                                let req = this.play_request_for(&hero, false);
                                views::playback::launch(req, cx);
                            })),
                    )
                    .child(
                        Self::round(
                            "home-hero-favorite",
                            match item.favorite {
                                true => "icons/heart-filled.svg",
                                false => "icons/heart.svg",
                            },
                            match item.favorite {
                                true => t!("action-remove-favorite"),
                                false => t!("action-add-favorite"),
                            },
                        )
                        .on_click(cx.listener({
                            let id = item.id.clone();
                            move |this, _event, _window, cx| {
                                this.act(Act::Favorite(id.clone()), cx);
                            }
                        })),
                    )
                    .child({
                        let trigger = Rc::new(Cell::new(None));
                        let read = trigger.clone();
                        views::dropdown::track_trigger(
                            &trigger,
                            Self::round(
                                "home-hero-menu",
                                "icons/ellipsis.svg",
                                t!("home-more-actions"),
                            )
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                let at = views::dropdown::anchor_below(
                                    read.get(),
                                    window.mouse_position(),
                                );
                                let item = match &this.load {
                                    Load::Ready { resume, .. } => resume.first(),
                                    _ => None,
                                };
                                let Some(item) = item else {
                                    return;
                                };
                                let item = item.clone();
                                this.open_dropdown_for(&item, Destination::Watch, at, false, cx);
                            })),
                        )
                    }),
            );
    }

    fn round(id: &'static str, icon: &'static str, name: SharedString) -> Button {
        return Button::new(id)
            .ghost()
            .h(px(ROUND_BUTTON))
            .w(px(ROUND_BUTTON))
            .icon(icon)
            .name(name);
    }

    fn section(
        &self,
        title: SharedString,
        id: &'static str,
        row: impl IntoElement,
        theme: &ui::Theme,
    ) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_HEAD))
            .child(
                Label::new(title)
                    .heading(id, 2)
                    .text_size(theme.text(Text::Title))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(row);
    }

    fn row(
        &self,
        id: &'static str,
        focus_row: FocusRow,
        window: &mut Window,
        cx: &App,
    ) -> impl IntoElement {
        let (cards, scroll, glide, row_bounds, card_bounds) = match focus_row {
            FocusRow::Resume => (
                &self.resume_cards,
                &self.resume_scroll,
                &self.resume_glide,
                &self.resume_row_bounds,
                &self.resume_card_bounds,
            ),
            FocusRow::Recent => (
                &self.recent_cards,
                &self.recent_scroll,
                &self.recent_glide,
                &self.recent_row_bounds,
                &self.recent_card_bounds,
            ),
        };
        let gap = (ROW_GAP - CARD_FOCUS_INSET * 2.0).max(4.0);
        let row_bounds = row_bounds.clone();
        let card_bounds = card_bounds.clone();
        let reduce_motion = cx.reduce_motion();
        glide.set_reduce_motion(reduce_motion);
        glide.sync(scroll);
        glide.revive(scroll, window);
        let overscroll_x = glide.overscroll().x;
        let scroll_cb = scroll.clone();
        let glide_cb = glide.clone();
        return div()
            .overflow_hidden()
            .on_children_prepainted(move |bounds, _window, _cx| {
                row_bounds.set(bounds.into_iter().next());
            })
            .child(
                div()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        *card_bounds.borrow_mut() = bounds;
                    })
                    .id(id)
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(scroll)
                    .layer_translate(point(overscroll_x, px(0.0)))
                    .on_scroll(move |event: &gpui::ScrollEvent, window, cx| {
                        let reduce_motion = cx.reduce_motion();
                        let line_height = window.line_height();
                        match event.delta.precise() {
                            true => glide_cb.handle_precise(
                                &scroll_cb,
                                event,
                                gpui::Axis::Horizontal,
                                line_height,
                                reduce_motion,
                                window,
                            ),
                            false => {
                                if event.delta.pixel_delta(line_height).x == px(0.0) {
                                    return;
                                }
                                glide_cb.nudge_axis(
                                    &scroll_cb,
                                    Some(gpui::Axis::Horizontal),
                                    reduce_motion,
                                    window,
                                );
                            }
                        }
                    })
                    .p(px(ROW_SCROLL_PAD))
                    .pb(px(ROW_SCROLL_PAD + 2.0))
                    .flex()
                    .gap(px(gap))
                    .children(
                        cards
                            .iter()
                            .cloned()
                            .map(|card| return card.into_any_element()),
                    ),
            );
    }

    fn skeleton(&self) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Skeleton::new().w(px(320.)).h(px(14.)))
                    .child(Skeleton::new().w(px(480.)).h(px(38.)))
                    .child(Skeleton::new().w(px(260.)).h(px(14.)))
                    .child(Skeleton::new().w(px(220.)).h(px(ROUND_BUTTON))),
            )
            .child(div().flex().gap(px(ROW_GAP)).children((0..3).map(|_| {
                return Skeleton::new()
                    .w(px(WIDE_WIDTH))
                    .h(px(WIDE_HEIGHT))
                    .rounded(px(8.));
            })))
            .child(div().flex().gap(px(ROW_GAP)).children((0..5).map(|_| {
                return Skeleton::new()
                    .w(px(POSTER_WIDTH))
                    .h(px(POSTER_HEIGHT))
                    .rounded(px(8.));
            })));
    }

    fn failed(&self, err: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(Label::new(t!("home-load-failed")).vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("home-retry")
                    .ghost()
                    .label(t!("home-retry"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.fetch(cx);
                    })),
            );
    }

    fn ready(
        &self,
        resume: &[Item],
        recent: &[Item],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *cx.theme();
        let mut column = div().flex().flex_col().gap(px(SECTION_GAP));
        if let Some(hero) = resume.first() {
            column = column.child(self.hero(hero, &theme, cx));
        }
        if !resume.is_empty() {
            column = column.child(self.section(
                t!("home-continue"),
                "home-continue",
                self.row("home-resume-row", FocusRow::Resume, window, cx),
                &theme,
            ));
        }
        if !recent.is_empty() {
            column = column.child(self.section(
                t!("home-recent"),
                "home-recent",
                self.row("home-recent-row", FocusRow::Recent, window, cx),
                &theme,
            ));
        }
        if resume.is_empty() && recent.is_empty() {
            column = column.child(Label::new(t!("home-empty")).vacant());
        }
        return column.into_any_element();
    }
}

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&handle, cx);
                }
            });
        }

        let narrow = f32::from(window.bounds().size.width) < NARROW_WIDTH;
        let head = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let wash_radius = match narrow {
            true => px(0.),
            false => cx.theme().radius,
        };
        let body = match &self.load {
            Load::Loading => self.skeleton().into_any_element(),
            Load::Failed(err) => self.failed(err, cx).into_any_element(),
            Load::Ready { resume, recent } => self.ready(resume, recent, window, cx),
        };
        let scroller_bounds = self.scroller_bounds.clone();
        return div()
            .id("home-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    this.clear_focus(cx);
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _event, _window, cx| {
                this.clear_focus(cx);
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .children(self.wash(wash_radius))
            .child(
                div()
                    .size_full()
                    .flex_1()
                    .min_h_0()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        scroller_bounds.set(bounds.into_iter().next());
                    })
                    .child(
                        Scroller::new("home-scroll", &self.scrollbar)
                            .size_full()
                            .px(px(PANEL_PAD))
                            .pt(px(head))
                            .pb(px(PANEL_PAD))
                            .child(body),
                    ),
            );
    }
}
