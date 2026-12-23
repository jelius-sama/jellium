/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, AnyElement, Context, EventEmitter, FontWeight, Hsla, IntoElement, Render, Window, div,
    point, prelude::*, px,
};

use jellyfin::{Item, Session};
use router::Destination;
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, CoverPalette, Label, Scroller, Scrollbar, Skeleton, Text};

use crate::cards::{
    self, POSTER_HEIGHT, POSTER_WIDTH, WIDE_HEIGHT, WIDE_WIDTH, Act, CardEvent, CardView,
};
use crate::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use crate::dropdown::DropdownView;
use crate::pick;

/// The room the design leaves around the page's columns, in pixels.
const PANEL_PAD: f32 = 32.0;
/// The gap the sections leave between them, and the room a section title leaves above its
/// row.
const SECTION_GAP: f32 = 26.0;
const SECTION_HEAD: f32 = 12.0;
/// The gap the cards of one row leave between them.
const ROW_GAP: f32 = 16.0;
/// How far down the panel the wash reaches, the head the page's colours tint.
const WASH_HEIGHT: f32 = 360.0;
/// The share of each wash blob's colour that lays down, so the panel reads through it.
const WASH_ALPHA: f32 = 0.5;
/// The side the hero's round buttons stand at, and the gap the buttons leave between them.
const ROUND_BUTTON: f32 = 40.0;
const BUTTON_GAP: f32 = 10.0;
/// How many items each row reads from the server.
const RESUME_LIMIT: usize = 12;
const RECENT_LIMIT: usize = 12;
/// The edge the hero's cover is sampled at for the wash's hues.
const PALETTE_EDGE: u32 = 300;

/// What the home page tells the rest of the app.
pub enum HomeEvent {
    /// A right button or the more button opened the item's dropdown, which the shell draws
    /// at the window's foot so it stands over whatever opened it.
    Dropdown(gpui::Entity<DropdownView>),
}

impl EventEmitter<HomeEvent> for HomeView {}

/// The room the narrow column leaves above itself: the floating bar's height and the
/// design's column padding, less the gutter the shell already leaves above the narrow
/// panel, so the hero stands at the same height in both modes.
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;

/// What the home page has read so far: the rows on their way, the server's answer, or the
/// failure that stopped them.
enum Load {
    Loading,
    Failed(String),
    Ready {
        resume: Vec<Item>,
        recent: Vec<Item>,
    },
}

/// The first page after a sign-in: the hero of what the user left watching, the row it
/// continues from, and the newest items the library carries. The hero's controls and the
/// cards' own acts wait on playback, favorites and the detail pages; the page reads, lays
/// out and answers the right button with the card's menu.
pub struct HomeView {
    session: Session,
    load: Load,
    /// The palette of the hero's cover, sampled once the rows are in and the cover has
    /// decoded small enough to read; its hues are the wash the panel's head wears.
    tint: Option<CoverPalette>,
    /// The scrollbar of the page's column, which the scroller draws beside it.
    scrollbar: gpui::Entity<Scrollbar>,
    /// The cards of the two rows, as the screen holds them so the right button can ask for
    /// their menus.
    resume_cards: Vec<gpui::Entity<CardView>>,
    recent_cards: Vec<gpui::Entity<CardView>>,
    /// Where the keyboard rests: the row and the card, until the arrow keys take it.
    focus: Option<(usize, usize)>,
    /// The scroll of each row, so the resting card can be brought into its view.
    resume_scroll: gpui::ScrollHandle,
    recent_scroll: gpui::ScrollHandle,
    /// The glide of each row, which walks the scroll to the resting card the way the rails
    /// walk theirs.
    resume_glide: ui::Glide,
    recent_glide: ui::Glide,
}

impl HomeView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar =
            cx.new(move |_| Scrollbar::new(gpui::ScrollHandle::new()).watching(me));
        let mut this = Self {
            session,
            load: Load::Loading,
            tint: None,
            scrollbar,
            resume_cards: Vec::new(),
            recent_cards: Vec::new(),
            focus: None,
            resume_scroll: gpui::ScrollHandle::new(),
            recent_scroll: gpui::ScrollHandle::new(),
            resume_glide: ui::Glide::default(),
            recent_glide: ui::Glide::default(),
        };
        let me = cx.entity_id();
        this.resume_glide.watch(me);
        this.recent_glide.watch(me);
        this.fetch(cx);
        // The arrow keys walk the keyboard's rest across the rows and the enter key opens
        // it, the way the pointer walks the cards.
        let weak = cx.weak_entity();
        gpui::App::observe_keystrokes(&mut *cx, move |event, window, cx| {
            let step = match event.keystroke.key.as_str() {
                "left" => (-1, 0, false),
                "right" => (1, 0, false),
                "up" => (0, -1, false),
                "down" => (0, 1, false),
                "enter" => (0, 0, true),
                _ => (0, 0, false),
            };
            if step.0 == 0 && step.1 == 0 && !step.2 {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                if step.2 {
                    this.open_focused(cx);
                } else {
                    this.shift(step.0, step.1, window, cx);
                }
            });
        })
        .detach();
        return this;
    }

    /// Asks the server for both rows on a task of its own, so the page keeps drawing while
    /// the network answers, lays the cards out, and samples the hero's palette once they are
    /// in.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        self.tint = None;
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
                        Self::open_card(session, item, true, Destination::Watch, cx)
                    })
                    .collect();
                this.recent_cards = recent
                    .iter()
                    .map(|item| {
                        Self::open_card(session, item, false, Destination::Detail, cx)
                    })
                    .collect();
                this.focus = None;
                this.sample_tint(cx);
                this.load = Load::Ready { resume, recent };
                cx.notify();
            });
        })
        .detach();
    }

    /// Builds one card of a row and signs the page up for the menu and the walk its right
    /// button and press ask for.
    fn open_card(
        session: &Session,
        item: &Item,
        wide: bool,
        to: Destination,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<CardView> {
        let card = cx.new(|_| return cards::card(session, item, wide, to));
        cx.subscribe(&card, Self::on_card_event).detach();
        return card;
    }

    /// The cards of one row, for the rows rebuilt when an act changes them.
    fn open_cards(
        &self,
        items: &[Item],
        wide: bool,
        to: Destination,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Entity<CardView>> {
        return items
            .iter()
            .map(|item| Self::open_card(&self.session, item, wide, to.clone(), cx))
            .collect();
    }

    /// The card the keyboard rests on, by row and card.
    fn card_at<'a>(
        resume: &'a [gpui::Entity<CardView>],
        recent: &'a [gpui::Entity<CardView>],
        row: usize,
        col: usize,
    ) -> &'a gpui::Entity<CardView> {
        return match row {
            0 => &resume[col],
            _ => &recent[col],
        };
    }

    /// Moves the keyboard's rest across the rows, clamping to what the rows hold and taking
    /// the other row when this one holds nothing to rest on.
    fn shift(&mut self, dx: i32, dy: i32, window: &mut Window, cx: &mut Context<Self>) {
        let lens = [self.resume_cards.len(), self.recent_cards.len()];
        if lens.iter().all(|len| *len == 0) {
            return;
        }
        let mut at = self.focus.unwrap_or((0, 0));
        if self.focus.is_some() {
            at.0 = (at.0 as i32 + dy).clamp(0, 1) as usize;
            at.1 = (at.1 as i32 + dx).clamp(0, lens[at.0] as i32 - 1) as usize;
        }
        at.1 = at.1.min(lens[at.0].saturating_sub(1));
        if lens[at.0] == 0 {
            let other = 1 - at.0;
            if lens[other] == 0 {
                return;
            }
            at.0 = other;
            at.1 = 0;
        }
        if let Some((row, col)) = self.focus {
            Self::card_at(&self.resume_cards, &self.recent_cards, row, col)
                .update(cx, |card, cx| card.set_focused(false, cx));
        }
        Self::card_at(&self.resume_cards, &self.recent_cards, at.0, at.1)
            .update(cx, |card, cx| card.set_focused(true, cx));
        self.focus = Some(at);
        self.reveal(at, window);
        cx.notify();
    }

    /// Brings the resting card into its row's view, centred and clamped to what the row
    /// holds, so the ring never rests out of sight. The row's glide walks the scroll there
    /// the way the rails walk theirs, since a handle moved on its own does not always draw.
    fn reveal(&self, at: (usize, usize), window: &mut Window) {
        let (row, col) = at;
        let (cards, handle, glide) = match row {
            0 => (
                self.resume_cards.len(),
                &self.resume_scroll,
                &self.resume_glide,
            ),
            _ => (self.recent_cards.len(), &self.recent_scroll, &self.recent_glide),
        };
        let width = match row {
            0 => WIDE_WIDTH,
            _ => POSTER_WIDTH,
        };
        let step = width + ROW_GAP;
        // The row's content and its viewport, from what the scroll has left to travel.
        let content = cards as f32 * step - ROW_GAP + 8.0;
        let max = f32::from(handle.max_offset().x);
        if max <= 0.0 {
            return;
        }
        let viewport = content - max;
        let centre = col as f32 * step + 4.0 + width / 2.0 - viewport / 2.0;
        let to = centre.clamp(0.0, max);
        glide.sync(handle);
        glide.aim(handle, point(px(to), handle.offset().y), window);
    }

    /// Takes the keyboard's rest away when the pointer clicks the page's own ground, so the
    /// ring does not stand over a page the pointer has left behind.
    fn clear_focus(&mut self, cx: &mut Context<Self>) {
        if let Some((row, col)) = self.focus {
            Self::card_at(&self.resume_cards, &self.recent_cards, row, col)
                .update(cx, |card, cx| card.set_focused(false, cx));
        }
        self.focus = None;
        cx.notify();
    }

    /// Walks to the page the keyboard rests on opens, the way the card's press does.
    fn open_focused(&mut self, cx: &mut Context<Self>) {
        let Some((row, col)) = self.focus else {
            return;
        };
        let card = Self::card_at(&self.resume_cards, &self.recent_cards, row, col).clone();
        let item = card.read(cx).item().clone();
        let to = card.read(cx).destination().clone();
        self.press(&item, &to, cx);
    }

    /// Walks to the page an item belongs in, holding it as the stand-in page's item.
    fn press(&mut self, item: &Item, to: &Destination, cx: &mut Context<Self>) {
        pick::set(to.clone(), item.clone(), cx);
        router::navigate(to.clone(), cx);
    }

    /// The state of one item as the rows hold it, for the act to invert.
    fn state_of(&self, id: &str, read: impl Fn(&Item) -> bool) -> Option<bool> {
        if let Load::Ready { resume, recent } = &self.load {
            return resume
                .iter()
                .chain(recent.iter())
                .find(|item| item.id == id)
                .map(read);
        }
        return None;
    }

    /// Draws a state the server answered back over the item in both rows and over the card
    /// that draws it, so the mark wears the state the user just gave it.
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

    /// Whether the item rests in the Continue watching row, which a watched mark empties.
    fn drops_from_resume(&self, id: &str) -> bool {
        return match &self.load {
            Load::Ready { resume, .. } => resume.iter().any(|item| item.id == id),
            _ => false,
        };
    }

    /// Takes a watched item out of the Continue watching row and rebuilds it without the
    /// card, the hero passing to the item behind it.
    fn drop_resume(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Load::Ready { resume, .. } = &mut self.load {
            resume.retain(|item| item.id != id);
        }
        let rest = match &self.load {
            Load::Ready { resume, .. } => resume.clone(),
            _ => Vec::new(),
        };
        self.resume_cards = self.open_cards(&rest, true, Destination::Watch, cx);
        self.focus = None;
        self.sample_tint(cx);
        cx.notify();
    }

    /// Performs one act on the item through the server and draws what it answers back, the
    /// way the marks wear the state the user just gave them.
    fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        let session = self.session.clone();
        match act {
            Act::Favorite(id) => {
                let favorite = self.state_of(&id, |item| item.favorite).unwrap_or(false);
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
                                        true => "Added to favorites",
                                        false => "Removed from favorites",
                                    },
                                    cx,
                                );
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                "The mark did not stick",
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
                let played = self.state_of(&id, |item| item.played).unwrap_or(false);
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
                                        true => "Marked as watched",
                                        false => "Marked as unwatched",
                                    },
                                    cx,
                                );
                                if played && this.drops_from_resume(&id) {
                                    this.drop_resume(&id, cx);
                                }
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                "The mark did not stick",
                                err.to_string(),
                                cx,
                            ),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Act::Refresh(id) => {
                cx.spawn(async move |this, cx| {
                    let answer = cx
                        .background_executor()
                        .spawn({
                            let session = session.clone();
                            let id = id.clone();
                            async move {
                                return match jellyfin::refresh(&session, &id) {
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
                                Toasts::show(Kind::Success, "Metadata refreshed", cx);
                            }
                            Err(err) => Toasts::with_detail(
                                Kind::Failed,
                                "The metadata did not refresh",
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
                let weak = cx.weak_entity();
                let on_act = Rc::new(move |act: Act, cx: &mut App| {
                    let _ = weak.update(cx, |this, cx| this.act(act, cx));
                });
                let rows = cards::rows(&item, to, on_act);
                let session = this.session.clone();
                let item_id = item.id.clone();
                let dropdown =
                    cx.new(|cx| return DropdownView::new(*position, rows, session, item_id, cx));
                cx.emit(HomeEvent::Dropdown(dropdown));
            }
        }
    }

    /// Samples the palette of the hero's cover, the colours the wash lays over the panel's
    /// head. A hero without a cover tints nothing.
    fn sample_tint(&self, cx: &mut Context<Self>) {
        let url = match &self.load {
            Load::Ready { resume, .. } => {
                resume.first().and_then(|item| jellyfin::cover(&self.session, item, PALETTE_EDGE))
            }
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

    /// The wash over the panel's head: one blob per hue the hero's cover names, laid where
    /// the design lays them. None while the palette has not answered or names no hue.
    fn wash(&self) -> Option<AnyElement> {
        let palette = self.tint?;
        let mut wash = ui::Wash::new();
        let mut blobs = 0;
        if let Some(primary) = palette.primary {
            wash = wash.blob(Hsla { a: WASH_ALPHA, ..primary }, [0.15, 0.20], [0.40, 0.70]);
            blobs += 1;
        }
        if let Some(secondary) = palette.secondary {
            wash = wash.blob(Hsla { a: WASH_ALPHA, ..secondary }, [0.55, 0.], [0.45, 0.80]);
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

    /// The hero: the item playback left behind, named by what is left of it, its year, its
    /// first genre and its run, and the row of controls the design gives it. The controls
    /// wait on playback and favorites; for now they stand as the design lays them out and do
    /// nothing.
    // TODO: wire the hero's press to playback and favorites once those views exist.
    fn hero(
        &self,
        item: &Item,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let head = match item.remaining() {
            Some(left) => format!("Continue watching · {} left", ui::runtime(left)),
            None => "Continue watching".to_owned(),
        };
        let meta = [
            item.year.map(|year| year.to_string()),
            item.genres.first().cloned(),
            item.runtime.map(|run| ui::runtime(run).to_string()),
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
                            .label("Resume")
                            .reserve(["Resume"])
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
                                pick::set(Destination::Watch, hero, cx);
                                router::navigate(Destination::Watch, cx);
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
                                true => "Remove from favorites",
                                false => "Add to favorites",
                            },
                        )
                        .on_click(cx.listener({
                            let id = item.id.clone();
                            move |this, _event, _window, cx| {
                                this.act(Act::Favorite(id.clone()), cx);
                            }
                        })),
                    )
                    .child(
                        Self::round("home-hero-menu", "icons/ellipsis.svg", "More actions")
                            .on_click(cx.listener(|this, _event, window, cx| {
                                let at = window.mouse_position();
                                let item = match &this.load {
                                    Load::Ready { resume, .. } => resume.first(),
                                    _ => None,
                                };
                                let Some(item) = item else {
                                    return;
                                };
                                let item = item.clone();
                                let weak = cx.weak_entity();
                                let on_act = Rc::new(move |act: Act, cx: &mut App| {
                                    let _ = weak.update(cx, |this, cx| this.act(act, cx));
                                });
                                let rows = cards::rows(&item, Destination::Watch, on_act);
                                let session = this.session.clone();
                                let item_id = item.id.clone();
                                let dropdown = cx.new(|cx| {
                                    return DropdownView::new(at, rows, session, item_id, cx);
                                });
                                cx.emit(HomeEvent::Dropdown(dropdown));
                            })),
                    ),
            );
    }

    /// One of the hero's round buttons: an icon and a name for screen readers, and no press
    /// until the action behind it exists.
    fn round(id: &'static str, icon: &'static str, name: &'static str) -> Button {
        return Button::new(id)
            .ghost()
            .h(px(ROUND_BUTTON))
            .w(px(ROUND_BUTTON))
            .icon(icon)
            .name(name);
    }

    /// One section of the page: its title over its row, the room the design leaves between
    /// them.
    fn section(
        &self,
        title: &'static str,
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

    /// One row of cards: the cards laid out sideways in a region that scrolls sideways. The
    /// vertical motion of a gesture passes through to the page, and the horizontal motion
    /// only moves the row the gesture started over.
    fn row(
        &self,
        id: &'static str,
        cards: &[gpui::Entity<CardView>],
        scroll: &gpui::ScrollHandle,
    ) -> impl IntoElement {
        return div()
            .id(id)
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(scroll)
            // The room the focus ring lays outside a card, so the ring at either end of
            // the row stands inside the scrollable content instead of being clipped by
            // it.
            .px(px(4.))
            .pb(px(4.))
            .flex()
            .gap(px(ROW_GAP))
            .children(
                cards
                    .iter()
                    .cloned()
                    .map(|card| card.into_any_element()),
            );
    }

    /// The page while the rows are on their way: the shape of the page in still covers.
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
            .child(
                div()
                    .flex()
                    .gap(px(ROW_GAP))
                    .children(
                        (0..3).map(|_| {
                            return Skeleton::new()
                                .w(px(WIDE_WIDTH))
                                .h(px(WIDE_HEIGHT))
                                .rounded(px(8.));
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(ROW_GAP))
                    .children(
                        (0..5).map(|_| {
                            return Skeleton::new()
                                .w(px(POSTER_WIDTH))
                                .h(px(POSTER_HEIGHT))
                                .rounded(px(8.));
                        }),
                    ),
            );
    }

    /// The page the server's answer did not arrive: what went wrong, and the way to ask
    /// again.
    fn failed(&self, err: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(Label::new("The library could not be read.").vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("home-retry")
                    .ghost()
                    .label("Try again")
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.fetch(cx);
                    })),
            );
    }

    /// The page as it stands once the rows are in: the hero, the row it continues from and
    /// the newest items, or the quiet line of an empty library.
    fn ready(
        &self,
        resume: &[Item],
        recent: &[Item],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *cx.theme();
        let mut column = div().flex().flex_col().gap(px(SECTION_GAP));
        if let Some(hero) = resume.first() {
            column = column.child(self.hero(hero, &theme, cx));
        }
        if !resume.is_empty() {
            column = column.child(
                self.section(
                    "Continue watching",
                    "home-continue",
                    self.row(
                        "home-resume-row",
                        &self.resume_cards,
                        &self.resume_scroll,
                    ),
                    &theme,
                ),
            );
        }
        if !recent.is_empty() {
            column = column.child(
                self.section(
                    "Recently added",
                    "home-recent",
                    self.row(
                        "home-recent-row",
                        &self.recent_cards,
                        &self.recent_scroll,
                    ),
                    &theme,
                ),
            );
        }
        if resume.is_empty() && recent.is_empty() {
            column = column.child(Label::new("Your library is empty.").vacant());
        }
        return column.into_any_element();
    }
}

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The narrow window's bar floats over the panel instead of standing above it, so the
        // column leaves the bar's room itself where the wide window's bar does not.
        let narrow = f32::from(window.bounds().size.width) < NARROW_WIDTH;
        let head = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let body = match &self.load {
            Load::Loading => self.skeleton().into_any_element(),
            Load::Failed(err) => self.failed(err, cx).into_any_element(),
            Load::Ready { resume, recent } => self.ready(resume, recent, cx),
        };
        return div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .id("home-page")
            // A click on the page's own ground takes the keyboard's rest away, so the ring
            // does not stand over a page the pointer has left behind.
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.clear_focus(cx);
            }))
            .children(self.wash())
            .child(
                Scroller::new("home-scroll", &self.scrollbar)
                    .size_full()
                    .px(px(PANEL_PAD))
                    .pt(px(head))
                    .pb(px(PANEL_PAD))
                    .child(body),
            );
    }
}