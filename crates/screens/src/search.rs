/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Global, Hsla, IntoElement, KeyDownEvent, MouseButton, Pixels, Render, ScrollHandle,
    SharedString, Window, div, prelude::*, px, svg,
};

use i18n::{lookup, t};
use jellyfin::{Item, Kind as ItemKind, Person, SearchResults, SearchScope, Session};
use router::{Destination, DetailKind};
use ui::{
    ActiveTheme as _, Artwork, Button, Input, Kbd, Label, Scrollbar, Scroller, Springs, Sprung,
    TabBar, Text, Wash,
};
use views::cards::{self, CARD_FOCUS_INSET, CardEvent, CardView, GridLayout};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::image_quality;
use views::pick;
use views::playback::{self, PlayRequest};

const DEBOUNCE_SPAN: Duration = Duration::from_millis(160);
const PALETTE_WIDTH: f32 = 620.0;
const PALETTE_MAX_RESULTS_H: f32 = 420.0;
const PALETTE_LIMIT: usize = 20;
const PAGE_LIMIT: usize = 60;
const HISTORY_LIMIT: usize = 10;
const PANEL_PAD: f32 = 32.0;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const GRID_GAP: f32 = 16.0;
const WASH_HEIGHT: f32 = 300.0;
const PERSON_SIZE: f32 = 88.0;
const PALETTE_BLUR: f32 = 20.0;

/// Pending query forwarded from the Search Palette (`Tab`) to the dedicated Search page.
struct PendingQuery(String);

impl Global for PendingQuery {}

pub fn set_pending_query(query: String, cx: &mut App) {
    cx.set_global(PendingQuery(query));
}

pub fn take_pending_query(cx: &mut App) -> Option<String> {
    let query = match cx.try_global::<PendingQuery>() {
        Some(pending) => pending.0.clone(),
        None => return None,
    };
    cx.remove_global::<PendingQuery>();
    if query.is_empty() {
        return None;
    }
    return Some(query);
}

/// Active context scoping both search results and persisted per-context search history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchContext {
    All,
    Movies,
    Shows,
    Favorites,
    Recents,
    Library {
        id: String,
        name: String,
        collection_type: Option<String>,
    },
    Playlist {
        id: String,
        name: String,
    },
}

impl SearchContext {
    pub fn from_destination(destination: &Destination) -> Self {
        return match destination {
            Destination::Movies => Self::Movies,
            Destination::Shows => Self::Shows,
            Destination::Favorites => Self::Favorites,
            Destination::Recents => Self::Recents,
            Destination::Library {
                id,
                name,
                collection_type,
            } => Self::Library {
                id: id.clone(),
                name: name.clone(),
                collection_type: collection_type.clone(),
            },
            Destination::Playlist { id, name } => Self::Playlist {
                id: id.clone(),
                name: name.clone(),
            },
            _ => Self::All,
        };
    }

    pub fn history_key(&self) -> String {
        return match self {
            Self::All => "all".to_owned(),
            Self::Movies => "movies".to_owned(),
            Self::Shows => "shows".to_owned(),
            Self::Favorites => "favorites".to_owned(),
            Self::Recents => "recents".to_owned(),
            Self::Library { id, .. } => format!("library:{id}"),
            Self::Playlist { id, .. } => format!("playlist:{id}"),
        };
    }

    pub fn label(&self) -> SharedString {
        return match self {
            Self::All => lookup("search-scope-all-libraries", None),
            Self::Movies => lookup("nav-movies", None),
            Self::Shows => lookup("nav-shows", None),
            Self::Favorites => lookup("nav-favorites", None),
            Self::Recents => lookup("nav-recents", None),
            Self::Library { name, .. } | Self::Playlist { name, .. } => {
                SharedString::from(name.clone())
            }
        };
    }

    pub fn to_jellyfin_scope(&self) -> SearchScope {
        return match self {
            Self::All => SearchScope::all(),
            Self::Movies => SearchScope::of_types("Movie"),
            Self::Shows => SearchScope::of_types("Series"),
            Self::Favorites => SearchScope {
                item_types: "Movie,Series,Episode,MusicVideo,Playlist",
                parent_id: None,
                favorites_only: true,
                played_only: false,
                include_people: false,
            },
            Self::Recents => SearchScope {
                item_types: "Movie,Episode",
                parent_id: None,
                favorites_only: false,
                played_only: true,
                include_people: false,
            },
            Self::Library {
                id,
                collection_type,
                ..
            } => {
                let item_types = match collection_type.as_deref() {
                    Some("movies") => "Movie",
                    Some("tvshows") => "Series",
                    Some("musicvideos") => "MusicVideo",
                    Some("playlists") => "Playlist",
                    _ => "Movie,Series,Episode,MusicVideo,Playlist",
                };
                SearchScope {
                    item_types,
                    parent_id: Some(id.clone()),
                    favorites_only: false,
                    played_only: false,
                    include_people: false,
                }
            }
            Self::Playlist { .. } => SearchScope::of_types("Movie,Series,Episode,MusicVideo"),
        };
    }
}

fn destination_for_item(item: &Item) -> Destination {
    return match item.kind {
        ItemKind::Series => Destination::Detail {
            id: item.id.clone(),
            kind: DetailKind::Series,
        },
        ItemKind::Movie => Destination::Detail {
            id: item.id.clone(),
            kind: DetailKind::Movie,
        },
        ItemKind::Playlist => Destination::Playlist {
            id: item.id.clone(),
            name: item.name.clone(),
        },
        _ => Destination::Watch,
    };
}

fn item_meta(item: &Item) -> String {
    let mut parts: Vec<String> = Vec::new();
    match item.kind {
        ItemKind::Series if item.children > 0 => {
            parts.push(t!("card-seasons", count = item.children).to_string());
        }
        ItemKind::Playlist if item.children > 0 => {
            parts.push(t!("playlist-items", count = item.children).to_string());
        }
        ItemKind::Episode => {
            if let Some(series) = &item.series {
                parts.push(series.clone());
            }
            if let (Some(s), Some(e)) = (item.season, item.episode) {
                parts.push(t!("card-episode", season = s, episode = e).to_string());
            }
        }
        _ => {}
    }
    if let Some(year) = item.year {
        parts.push(year.to_string());
    }
    if let Some(rt) = item.runtime
        && item.kind != ItemKind::Series
    {
        parts.push(ui::runtime(rt).to_string());
    }
    return parts.join(" · ");
}

fn run_scoped_search(
    session: &Session,
    context: &SearchContext,
    query: &str,
    limit: usize,
) -> SearchResults {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return SearchResults::default();
    }
    if let SearchContext::Playlist { id, .. } = context {
        let lower = trimmed.to_lowercase();
        let items = jellyfin::playlist_entries(session, id)
            .unwrap_or_default()
            .into_iter()
            .filter(|item| return item.name.to_lowercase().contains(&lower))
            .take(limit)
            .collect();
        return SearchResults {
            items,
            people: Vec::new(),
        };
    }
    return jellyfin::search(session, trimmed, &context.to_jellyfin_scope(), limit)
        .unwrap_or_default();
}

/// Events emitted by [`SearchPaletteView`] to `RootView`.
pub enum SearchPaletteEvent {
    Close,
    OpenGlobalSearch(String),
}

impl EventEmitter<SearchPaletteEvent> for SearchPaletteView {}

#[derive(Clone)]
enum PaletteRow {
    History(String),
    Item(Item),
    Person(Person),
    OpenGlobal(String),
}

/// Command-palette search overlay opened from the top-bar search pill or `/` / `Ctrl+K`.
pub struct SearchPaletteView {
    session: Session,
    context: SearchContext,
    input: Entity<Input>,
    query: String,
    history: Vec<String>,
    results: SearchResults,
    rows: Vec<PaletteRow>,
    selected: usize,
    loading: bool,
    search_gen: u64,
    spring: Sprung,
    closing: bool,
    pending_global: Option<String>,
    emitted_close: bool,
    focus_handle: FocusHandle,
    needs_focus: bool,
    scrollbar: Entity<Scrollbar>,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    row_bounds: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
}

impl Focusable for SearchPaletteView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl SearchPaletteView {
    pub fn new(session: Session, context: SearchContext, cx: &mut Context<Self>) -> Self {
        let history = storage::search_history(&context.history_key(), HISTORY_LIMIT);
        let scope_label = context.label();
        let placeholder = t!("search-palette-placeholder", scope = scope_label.as_ref());
        let input = cx.new(|cx| return Input::new(placeholder, cx));
        cx.observe(&input, Self::on_input_changed).detach();
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let mut this = Self {
            session,
            context,
            input,
            query: String::new(),
            history,
            results: SearchResults::default(),
            rows: Vec::new(),
            selected: 0,
            loading: false,
            search_gen: 0,
            spring: Sprung::at(0.0),
            closing: false,
            pending_global: None,
            emitted_close: false,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            scrollbar,
            scroller_bounds: Rc::new(Cell::new(None)),
            row_bounds: Rc::new(RefCell::new(Vec::new())),
        };
        this.rebuild_rows();
        return this;
    }

    pub fn begin_close(&mut self, forward_global: bool, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        if forward_global {
            self.pending_global = Some(self.query.trim().to_owned());
        }
        if cx.reduce_motion() {
            self.finish_close(cx);
            return;
        }
        cx.notify();
    }

    fn finish_close(&mut self, cx: &mut Context<Self>) {
        if self.emitted_close {
            return;
        }
        self.emitted_close = true;
        if let Some(q) = self.pending_global.take() {
            cx.emit(SearchPaletteEvent::OpenGlobalSearch(q));
        } else {
            cx.emit(SearchPaletteEvent::Close);
        }
    }

    fn widen_to_all(&mut self, cx: &mut Context<Self>) {
        if self.context == SearchContext::All {
            return;
        }
        self.context = SearchContext::All;
        self.history = storage::search_history(&self.context.history_key(), HISTORY_LIMIT);
        let scope_label = self.context.label();
        let placeholder = t!(
            "search-palette-placeholder",
            scope = scope_label.as_ref()
        );
        let preserved = self.query.clone();
        self.input = cx.new(|cx| {
            let mut field = Input::new(placeholder, cx);
            if !preserved.is_empty() {
                field.set_text(&preserved, cx);
            }
            return field;
        });
        cx.observe(&self.input, Self::on_input_changed).detach();
        self.needs_focus = true;
        if self.query.trim().is_empty() {
            self.rebuild_rows();
        } else {
            self.schedule_search(self.query.clone(), cx);
        }
        cx.notify();
    }

    fn on_input_changed(&mut self, field: Entity<Input>, cx: &mut Context<Self>) {
        let next = field.read(cx).text().to_owned();
        if next == self.query {
            return;
        }
        self.query = next.clone();
        if next.trim().is_empty() {
            self.search_gen = self.search_gen.wrapping_add(1);
            self.results = SearchResults::default();
            self.loading = false;
            self.rebuild_rows();
            self.scrollbar.update(cx, |bar, _| {
                bar.place(px(0.0));
            });
            cx.notify();
            return;
        }
        self.schedule_search(next, cx);
    }

    fn schedule_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_gen = self.search_gen.wrapping_add(1);
        let generation = self.search_gen;
        self.loading = true;
        let session = self.session.clone();
        let context = self.context.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE_SPAN).await;
            let results = cx
                .background_executor()
                .spawn(async move {
                    return run_scoped_search(&session, &context, &query, PALETTE_LIMIT);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_gen != generation {
                    return;
                }
                this.loading = false;
                this.results = results;
                this.rebuild_rows();
                this.scrollbar.update(cx, |bar, _| {
                    bar.place(px(0.0));
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        if self.query.trim().is_empty() {
            for q in &self.history {
                rows.push(PaletteRow::History(q.clone()));
            }
        } else {
            for item in &self.results.items {
                rows.push(PaletteRow::Item(item.clone()));
            }
            for person in &self.results.people {
                rows.push(PaletteRow::Person(person.clone()));
            }
            rows.push(PaletteRow::OpenGlobal(self.query.trim().to_owned()));
        }
        self.rows = rows;
        self.selected = 0;
        self.row_bounds.borrow_mut().clear();
    }

    fn scroll_selected_into_view(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vp) = self.scroller_bounds.get() else {
            return;
        };
        let Some(row) = self
            .row_bounds
            .borrow()
            .get(self.selected)
            .copied()
            .flatten()
        else {
            return;
        };
        let current_y = f32::from(self.scrollbar.read(cx).offset()).max(0.0);
        let max_y = f32::from(self.scrollbar.read(cx).hidden()).max(0.0);
        let Some(target_y) = reveal_vertical_offset(
            current_y,
            max_y,
            f32::from(vp.origin.y),
            f32::from(vp.bottom()),
            f32::from(row.origin.y),
            f32::from(row.bottom()),
            8.0,
        ) else {
            return;
        };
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

    fn track_row(
        idx: usize,
        cells: &Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
        child: impl IntoElement,
    ) -> impl IntoElement {
        let cells = cells.clone();
        return div()
            .on_children_prepainted(move |bounds, _window, _cx| {
                let mut list = cells.borrow_mut();
                if list.len() <= idx {
                    list.resize(idx + 1, None);
                }
                list[idx] = bounds.into_iter().next();
            })
            .child(child);
    }

    fn activate_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(idx).cloned() else {
            return;
        };
        let key = self.context.history_key();
        match row {
            PaletteRow::History(q) => {
                self.query = q.clone();
                self.input.update(cx, |field, cx| {
                    field.set_text(&q, cx);
                });
                self.schedule_search(q, cx);
            }
            PaletteRow::Item(item) => {
                let q = self.query.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = storage::record_search(&key, &q);
                    })
                    .detach();
                let to = destination_for_item(&item);
                if to == Destination::Watch {
                    playback::launch(PlayRequest::single(item, false), cx);
                } else {
                    pick::set(to.clone(), item, cx);
                    router::navigate(to, cx);
                }
                self.begin_close(false, cx);
            }
            PaletteRow::Person(person) => {
                let q = self.query.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = storage::record_search(&key, &q);
                    })
                    .detach();
                self.pending_global = Some(person.name);
                self.begin_close(false, cx);
            }
            PaletteRow::OpenGlobal(q) => {
                let rec_q = q.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = storage::record_search(&key, &rec_q);
                    })
                    .detach();
                self.pending_global = Some(q);
                self.begin_close(false, cx);
            }
        }
    }

    fn remove_history(&mut self, query: &str, cx: &mut Context<Self>) {
        let key = self.context.history_key();
        let target = query.to_owned();
        self.history.retain(|entry| return entry != query);
        self.rebuild_rows();
        cx.background_executor()
            .spawn(async move {
                let _ = storage::delete_search_entry(Some(&key), &target);
            })
            .detach();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                self.begin_close(false, cx);
                cx.stop_propagation();
            }
            "tab" => {
                let key = self.context.history_key();
                let q = self.query.clone();
                if !q.trim().is_empty() {
                    cx.background_executor()
                        .spawn(async move {
                            let _ = storage::record_search(&key, &q);
                        })
                        .detach();
                }
                self.begin_close(true, cx);
                cx.stop_propagation();
            }
            "down" => {
                if !self.rows.is_empty() {
                    self.selected = (self.selected + 1) % self.rows.len();
                    self.scroll_selected_into_view(window, cx);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "up" => {
                if !self.rows.is_empty() {
                    self.selected = (self.selected + self.rows.len() - 1) % self.rows.len();
                    self.scroll_selected_into_view(window, cx);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                self.activate_row(self.selected, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn section_heading(label: SharedString, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .px(px(14.0))
            .pt(px(10.0))
            .pb(px(4.0))
            .child(
                Label::new(label)
                    .text_size(theme.text(Text::Small))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground),
            );
    }

    fn render_rows(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.query.trim().is_empty() {
            if self.history.is_empty() {
                return div()
                    .px(px(16.0))
                    .py(px(28.0))
                    .flex()
                    .justify_center()
                    .child(
                        Label::new(t!("search-palette-empty-history"))
                            .text_size(theme.text(Text::Label))
                            .text_color(theme.muted_foreground),
                    )
                    .into_any_element();
            }
            return div()
                .flex()
                .flex_col()
                .pb(px(6.0))
                .child(Self::section_heading(t!("search-recent-title"), theme))
                .children(self.history.iter().enumerate().map(|(idx, entry)| {
                    let selected = idx == self.selected;
                    let rm = entry.clone();
                    return Self::track_row(
                        idx,
                        &self.row_bounds,
                        div()
                            .id(SharedString::from(format!("pal-hist-{idx}")))
                            .px(px(14.0))
                            .py(px(9.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .border_l_2()
                            .border_color(match selected {
                                true => theme.primary,
                                false => Hsla::transparent_black(),
                            })
                            .bg(match selected {
                                true => theme.secondary,
                                false => Hsla::transparent_black(),
                            })
                            .hover(|s| return s.bg(theme.secondary_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_row(idx, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/clock.svg")
                                    .size(px(15.0))
                                    .flex_none()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(entry.clone()).truncate()),
                            )
                            .child(
                                Button::new(SharedString::from(format!("pal-hist-rm-{idx}")))
                                    .ghost()
                                    .small()
                                    .icon("icons/x.svg")
                                    .name(t!("search-remove-history"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.remove_history(&rm, cx);
                                    })),
                            ),
                    );
                }))
                .into_any_element();
        }

        if self.loading && self.results.items.is_empty() && self.results.people.is_empty() {
            return div()
                .px(px(16.0))
                .py(px(28.0))
                .flex()
                .justify_center()
                .child(
                    Label::new(t!("search-searching"))
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element();
        }

        let mut list = div().flex().flex_col().pb(px(6.0));
        let mut last_kind: Option<&'static str> = None;
        for (idx, row) in self.rows.iter().enumerate() {
            let selected = idx == self.selected;
            match row {
                PaletteRow::Item(item) => {
                    let group = match item.kind {
                        ItemKind::Movie => "movies",
                        ItemKind::Series => "shows",
                        ItemKind::Episode => "episodes",
                        ItemKind::MusicVideo => "music-videos",
                        ItemKind::Playlist => "playlists",
                        ItemKind::Other => "other",
                    };
                    if last_kind != Some(group) {
                        last_kind = Some(group);
                        let label = match group {
                            "movies" => t!("nav-movies"),
                            "shows" => t!("nav-shows"),
                            "episodes" => t!("favorites-filter-episodes"),
                            "music-videos" => t!("music-videos-title"),
                            "playlists" => t!("playlists-title"),
                            _ => t!("search-group-other"),
                        };
                        list = list.child(Self::section_heading(label, theme));
                    }
                    let cover = image_quality::cover(&self.session, item, 96, cx);
                    let meta = item_meta(item);
                    list = list.child(Self::track_row(
                        idx,
                        &self.row_bounds,
                        div()
                            .id(SharedString::from(format!("pal-item-{idx}")))
                            .px(px(14.0))
                            .py(px(8.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .border_l_2()
                            .border_color(match selected {
                                true => theme.primary,
                                false => Hsla::transparent_black(),
                            })
                            .bg(match selected {
                                true => theme.secondary,
                                false => Hsla::transparent_black(),
                            })
                            .hover(|s| return s.bg(theme.secondary_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_row(idx, cx);
                            }))
                            .child(
                                Artwork::new(cover)
                                    .size(px(30.0))
                                    .wide(px(42.0))
                                    .corner_radius(px(4.0)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(item.name.clone())
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .when(!meta.is_empty(), |this| {
                                        return this.child(
                                            Label::new(meta)
                                                .text_size(theme.text(Text::Small))
                                                .text_color(theme.muted_foreground)
                                                .truncate(),
                                        );
                                    }),
                            )
                            .when(selected, |this| {
                                return this.child(
                                    Label::new(t!("search-palette-open"))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                );
                            }),
                    ));
                }
                PaletteRow::Person(person) => {
                    if last_kind != Some("people") {
                        last_kind = Some("people");
                        list = list.child(Self::section_heading(t!("search-group-people"), theme));
                    }
                    let img = jellyfin::person_image(&self.session, person, 96);
                    list = list.child(Self::track_row(
                        idx,
                        &self.row_bounds,
                        div()
                            .id(SharedString::from(format!("pal-person-{idx}")))
                            .px(px(14.0))
                            .py(px(8.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .border_l_2()
                            .border_color(match selected {
                                true => theme.primary,
                                false => Hsla::transparent_black(),
                            })
                            .bg(match selected {
                                true => theme.secondary,
                                false => Hsla::transparent_black(),
                            })
                            .hover(|s| return s.bg(theme.secondary_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_row(idx, cx);
                            }))
                            .child(
                                Artwork::new(img)
                                    .size(px(30.0))
                                    .corner_radius(px(15.0)),
                            )
                            .child(
                                Label::new(person.name.clone())
                                    .flex_1()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate(),
                            ),
                    ));
                }
                PaletteRow::OpenGlobal(q) => {
                    list = list
                        .child(Self::section_heading(t!("search-group-actions"), theme))
                        .child(Self::track_row(
                            idx,
                            &self.row_bounds,
                            div()
                                .id("pal-open-global")
                                .px(px(14.0))
                                .py(px(10.0))
                                .flex()
                                .items_center()
                                .gap_3()
                                .cursor_pointer()
                                .border_l_2()
                                .border_color(match selected {
                                    true => theme.primary,
                                    false => Hsla::transparent_black(),
                                })
                                .bg(match selected {
                                    true => theme.secondary,
                                    false => Hsla::transparent_black(),
                                })
                                .hover(|s| return s.bg(theme.secondary_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.activate_row(idx, cx);
                                }))
                                .child(
                                    svg()
                                        .path("icons/search.svg")
                                        .size(px(15.0))
                                        .flex_none()
                                        .text_color(theme.muted_foreground),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Label::new(t!("search-all-libraries-for", query = q.as_str()))
                                            .truncate(),
                                    ),
                                )
                                .child(Kbd::new("Tab")),
                        ));
                }
                PaletteRow::History(_) => {}
            }
        }
        return list.into_any_element();
    }
}

impl Render for SearchPaletteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.input.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }

        let target = if self.closing { 0.0 } else { 1.0 };
        let p = if cx.reduce_motion() {
            self.spring.jump(target);
            target
        } else {
            self.spring
                .follow(target, Springs::RESPONSIVE, 0.005, window, cx)
        };
        if self.closing && self.spring.resting() && p <= 0.01 {
            let weak = cx.weak_entity();
            window.defer(cx, move |_, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.finish_close(cx);
                });
            });
        }

        let theme = *cx.theme();
        let scale = 0.95 + 0.05 * p;
        let show_scope_chip = self.context != SearchContext::All;
        let scope_label = self.context.label();

        let modal = div()
            .id("search-palette-modal")
            .w(px(PALETTE_WIDTH))
            .rounded(px(16.0))
            .overflow_hidden()
            .bg(theme.sidebar.opacity(0.92))
            .when(ui::blurring(cx), |this| {
                return this.backdrop_blur(px(PALETTE_BLUR)).backdrop_saturate(1.3);
            })
            .border_1()
            .border_color(theme.border.opacity(0.8))
            .shadow_lg()
            .layer_scale(scale)
            .when(p < 0.995, |this| return this.opacity(p))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(theme.border.opacity(0.6))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .size(px(16.0))
                            .flex_none()
                            .text_color(theme.muted_foreground),
                    )
                    .child(div().flex_1().min_w_0().child(self.input.clone()))
                    .when(show_scope_chip, |this| {
                        return this.child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded_full()
                                .bg(theme.secondary)
                                .border_1()
                                .border_color(theme.border.opacity(0.7))
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Label::new(t!(
                                        "search-in-scope-chip",
                                        scope = scope_label.as_ref()
                                    ))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                                )
                                .child(
                                    Button::new("pal-clear-scope")
                                        .ghost()
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .icon("icons/x.svg")
                                        .name(t!("search-clear-scope"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.widen_to_all(cx);
                                        })),
                                ),
                        );
                    }),
            )
            .child(
                div()
                    .max_h(px(PALETTE_MAX_RESULTS_H))
                    .on_children_prepainted({
                        let cell = self.scroller_bounds.clone();
                        move |bounds, _window, _cx| {
                            cell.set(bounds.into_iter().next());
                        }
                    })
                    .child(
                        Scroller::new("search-palette-scroll", &self.scrollbar)
                            .max_h(px(PALETTE_MAX_RESULTS_H))
                            .child(self.render_rows(&theme, cx)),
                    ),
            )
            .child(
                div()
                    .px(px(14.0))
                    .py(px(9.0))
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(
                                Label::new(t!("search-palette-hint-nav"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(t!("search-palette-hint-open"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(t!("search-palette-hint-tab"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        Label::new(t!("search-palette-hint-esc"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    ),
            );

        return div()
            .id("search-palette-scrim")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.55 * p))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(96.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.begin_close(false, cx);
                }),
            )
            .child(modal);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SearchTab {
    #[default]
    All,
    Movies,
    Shows,
    People,
    Episodes,
}

/// Dedicated full-page global search screen (`Destination::Search`).
pub struct SearchView {
    session: Session,
    input: Entity<Input>,
    query: String,
    active_genre: Option<String>,
    tab: SearchTab,
    results: SearchResults,
    history: Vec<String>,
    genres: Vec<String>,
    loading: bool,
    search_gen: u64,
    cards: Vec<Entity<CardView>>,
    card_width: Rc<Cell<f32>>,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    scrollbar: Entity<Scrollbar>,
    focus_handle: FocusHandle,
    needs_focus: bool,
}

impl Focusable for SearchView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl SearchView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let initial_query = take_pending_query(cx).unwrap_or_default();
        let placeholder = t!("search-page-placeholder");
        let input = cx.new(|cx| {
            let mut field = Input::new(placeholder, cx);
            if !initial_query.is_empty() {
                field.set_text(&initial_query, cx);
            }
            return field;
        });
        cx.observe(&input, Self::on_input_changed).detach();
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let history = storage::all_search_history(HISTORY_LIMIT);

        let initial_layout = cards::grid_layout(0.0, false, GRID_GAP);
        let mut this = Self {
            session: session.clone(),
            input,
            query: initial_query.clone(),
            active_genre: None,
            tab: SearchTab::All,
            results: SearchResults::default(),
            history,
            genres: Vec::new(),
            loading: false,
            search_gen: 0,
            cards: Vec::new(),
            card_width: Rc::new(Cell::new(initial_layout.card_width)),
            scroller_bounds: Rc::new(Cell::new(None)),
            scrollbar,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
        };
        this.load_genres(cx);
        if !initial_query.is_empty() {
            this.run_search(initial_query, true, cx);
        }
        return this;
    }

    fn load_genres(&mut self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::genres(&session).unwrap_or_default();
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.genres = list;
                cx.notify();
            });
        })
        .detach();
    }

    fn on_input_changed(&mut self, field: Entity<Input>, cx: &mut Context<Self>) {
        let next = field.read(cx).text().to_owned();
        if next == self.query {
            return;
        }
        self.query = next.clone();
        self.active_genre = None;
        if next.trim().is_empty() {
            self.search_gen = self.search_gen.wrapping_add(1);
            self.results = SearchResults::default();
            self.cards.clear();
            self.loading = false;
            self.history = storage::all_search_history(HISTORY_LIMIT);
            cx.notify();
            return;
        }
        self.run_search(next, false, cx);
    }

    fn run_search(&mut self, query: String, record: bool, cx: &mut Context<Self>) {
        self.search_gen = self.search_gen.wrapping_add(1);
        let generation = self.search_gen;
        self.loading = true;
        self.tab = SearchTab::All;
        let session = self.session.clone();
        let rec_q = query.clone();
        if record {
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::record_search("all", &rec_q);
                })
                .detach();
        }
        cx.spawn(async move |this, cx| {
            if !record {
                cx.background_executor().timer(DEBOUNCE_SPAN).await;
            }
            let results = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::search(&session, &query, &SearchScope::all(), PAGE_LIMIT)
                        .unwrap_or_default();
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_gen != generation {
                    return;
                }
                this.loading = false;
                this.results = results;
                this.rebuild_cards(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn run_genre(&mut self, genre: String, cx: &mut Context<Self>) {
        self.active_genre = Some(genre.clone());
        self.query.clear();
        self.input.update(cx, |field, cx| {
            field.set_text("", cx);
        });
        self.search_gen = self.search_gen.wrapping_add(1);
        let generation = self.search_gen;
        self.loading = true;
        self.tab = SearchTab::All;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let items = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::items_by_genre(&session, &genre, PAGE_LIMIT)
                        .unwrap_or_default();
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_gen != generation {
                    return;
                }
                this.loading = false;
                this.results = SearchResults {
                    items,
                    people: Vec::new(),
                };
                this.rebuild_cards(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn rebuild_cards(&mut self, cx: &mut Context<Self>) {
        let mut built = Vec::new();
        for item in &self.results.items {
            let to = destination_for_item(item);
            let width = self.card_width.clone();
            let card = cx.new(|cx| {
                return cards::card(&self.session, item, false, to, cx).with_shared_width(width);
            });
            cx.subscribe(&card, Self::on_card_event).detach();
            built.push(card);
        }
        self.cards = built;
    }

    fn on_card_event(
        this: &mut Self,
        card: Entity<CardView>,
        event: &CardEvent,
        cx: &mut Context<Self>,
    ) {
        if let CardEvent::Press = event {
            let item = card.read(cx).item().clone();
            let to = card.read(cx).destination().clone();
            let q = this.query.clone();
            if !q.trim().is_empty() {
                cx.background_executor()
                    .spawn(async move {
                        let _ = storage::record_search("all", &q);
                    })
                    .detach();
            }
            if to == Destination::Watch {
                playback::launch(PlayRequest::single(item, false), cx);
            } else {
                pick::set(to.clone(), item, cx);
                router::navigate(to, cx);
            }
        }
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.active_genre = None;
        self.results = SearchResults::default();
        self.cards.clear();
        self.loading = false;
        self.input.update(cx, |field, cx| {
            field.set_text("", cx);
        });
        self.history = storage::all_search_history(HISTORY_LIMIT);
        cx.notify();
    }

    fn delete_history_item(&mut self, query: &str, cx: &mut Context<Self>) {
        let target = query.to_owned();
        self.history.retain(|entry| return entry != query);
        cx.background_executor()
            .spawn(async move {
                let _ = storage::delete_search_entry(None, &target);
            })
            .detach();
        cx.notify();
    }

    fn clear_all_history(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        cx.background_executor()
            .spawn(async move {
                let _ = storage::clear_search_history(None);
            })
            .detach();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape"
            && (!self.query.is_empty() || self.active_genre.is_some())
        {
            self.clear_search(cx);
            cx.stop_propagation();
        }
    }

    fn empty_state(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().flex().flex_col().gap_6();
        if !self.history.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        Label::new(t!("search-recent-title"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .max_w(px(520.0))
                            .flex()
                            .flex_col()
                            .children(self.history.iter().enumerate().map(|(idx, entry)| {
                                let run_q = entry.clone();
                                let rm_q = entry.clone();
                                return div()
                                    .id(SharedString::from(format!("search-hist-{idx}")))
                                    .py(px(8.0))
                                    .border_b_1()
                                    .border_color(theme.border.opacity(0.5))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .cursor_pointer()
                                    .hover(|s| return s.bg(theme.secondary.opacity(0.35)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.query = run_q.clone();
                                        this.input.update(cx, |field, cx| {
                                            field.set_text(&run_q, cx);
                                        });
                                        this.run_search(run_q.clone(), true, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/clock.svg")
                                            .size(px(15.0))
                                            .flex_none()
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Label::new(entry.clone()).truncate()),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "search-hist-rm-{idx}"
                                        )))
                                        .ghost()
                                        .small()
                                        .icon("icons/x.svg")
                                        .name(t!("search-remove-history"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.delete_history_item(&rm_q, cx);
                                        })),
                                    );
                            })),
                    )
                    .child(
                        div().pt(px(4.0)).child(
                            Button::new("search-clear-all")
                                .ghost()
                                .small()
                                .label(t!("search-clear-all"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_all_history(cx);
                                })),
                        ),
                    ),
            );
        }

        if !self.genres.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("search-browse-genre"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(self.genres.iter().enumerate().map(|(idx, genre)| {
                                let chosen = genre.clone();
                                return Button::new(SharedString::from(format!("genre-{idx}")))
                                    .outline()
                                    .small()
                                    .rounded_full()
                                    .label(genre.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.run_genre(chosen.clone(), cx);
                                    }));
                            })),
                    ),
            );
        }
        return col.into_any_element();
    }

    fn card_grid(&self, cards: &[Entity<CardView>], layout: GridLayout) -> AnyElement {
        let rows: Vec<AnyElement> = cards
            .chunks(layout.cols)
            .map(|chunk| {
                return div()
                    .flex()
                    .gap(px(layout.col_gap))
                    .children(
                        chunk
                            .iter()
                            .cloned()
                            .map(|card| return card.into_any_element()),
                    )
                    .into_any_element();
            })
            .collect();
        return div()
            .flex()
            .flex_col()
            .gap(px(GRID_GAP - CARD_FOCUS_INSET))
            .children(rows)
            .into_any_element();
    }

    fn results_state(
        &self,
        layout: GridLayout,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let movies: Vec<Entity<CardView>> = self
            .cards
            .iter()
            .filter(|c| return c.read(cx).item().kind == ItemKind::Movie)
            .cloned()
            .collect();
        let shows: Vec<Entity<CardView>> = self
            .cards
            .iter()
            .filter(|c| return c.read(cx).item().kind == ItemKind::Series)
            .cloned()
            .collect();
        let episodes: Vec<Entity<CardView>> = self
            .cards
            .iter()
            .filter(|c| return c.read(cx).item().kind == ItemKind::Episode)
            .cloned()
            .collect();
        let total = movies.len() + shows.len() + episodes.len() + self.results.people.len();

        let weak = cx.weak_entity();
        let tabs = [
            (SearchTab::All, t!("search-tab-all", count = total)),
            (SearchTab::Movies, t!("search-tab-movies", count = movies.len())),
            (SearchTab::Shows, t!("search-tab-shows", count = shows.len())),
            (
                SearchTab::People,
                t!("search-tab-people", count = self.results.people.len()),
            ),
            (
                SearchTab::Episodes,
                t!("search-tab-episodes", count = episodes.len()),
            ),
        ];

        let top_result = self.results.items.first().cloned();
        let show_top = self.tab == SearchTab::All && top_result.is_some();
        let show_movies = matches!(self.tab, SearchTab::All | SearchTab::Movies) && !movies.is_empty();
        let show_shows = matches!(self.tab, SearchTab::All | SearchTab::Shows) && !shows.is_empty();
        let show_episodes =
            matches!(self.tab, SearchTab::All | SearchTab::Episodes) && !episodes.is_empty();
        let show_people = matches!(self.tab, SearchTab::All | SearchTab::People)
            && !self.results.people.is_empty();

        let mut content = div()
            .flex()
            .flex_col()
            .gap_6()
            .child(TabBar::segmented(
                "search-filter-tabs",
                tabs,
                self.tab,
                move |val, _, cx| {
                    let val = *val;
                    let _ = weak.update(cx, |this, cx| {
                        this.tab = val;
                        cx.notify();
                    });
                },
            ));

        if show_top && let Some(top) = top_result {
            let cover = image_quality::cover(&self.session, &top, 260, cx);
            let meta = item_meta(&top);
            let eyebrow = match top.kind {
                ItemKind::Series => t!("search-top-result-show"),
                ItemKind::Movie => t!("search-top-result-movie"),
                ItemKind::Episode => t!("search-top-result-episode"),
                _ => t!("search-top-result"),
            };
            let play_label = match top.position {
                Some(_) => t!("action-resume"),
                None => t!("action-play"),
            };
            let play_item = top.clone();
            let top_dest = destination_for_item(&top);
            let top_click_item = top.clone();
            let top_card = div()
                .id("search-top-result")
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(theme.sidebar.opacity(0.65))
                .border_1()
                .border_color(theme.border.opacity(0.6))
                .flex()
                .items_center()
                .gap_5()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    if top_dest == Destination::Watch {
                        playback::launch(PlayRequest::single(top_click_item.clone(), false), cx);
                    } else {
                        pick::set(top_dest.clone(), top_click_item.clone(), cx);
                        router::navigate(top_dest.clone(), cx);
                    }
                })
                .child(
                    Artwork::new(cover)
                        .size(px(108.0))
                        .wide(px(160.0))
                        .corner_radius(px(10.0)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .min_w_0()
                        .child(
                            Label::new(eyebrow)
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            Label::new(top.name.clone())
                                .text_size(theme.text(Text::Title))
                                .font_weight(FontWeight::BOLD)
                                .truncate(),
                        )
                        .when(!meta.is_empty(), |this| {
                            return this.child(
                                Label::new(meta)
                                    .text_size(theme.text(Text::Label))
                                    .text_color(theme.muted_foreground),
                            );
                        })
                        .child(
                            div().pt(px(6.0)).child(
                                Button::new("search-top-play")
                                    .primary()
                                    .small()
                                    .icon("icons/play-filled.svg")
                                    .label(play_label)
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        playback::launch(
                                            PlayRequest::single(play_item.clone(), false),
                                            cx,
                                        );
                                    }),
                            ),
                        ),
                );
            content = content.child(top_card);
        }

        if show_movies {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("nav-movies"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.card_grid(&movies, layout)),
            );
        }

        if show_shows {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("nav-shows"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.card_grid(&shows, layout)),
            );
        }

        if show_episodes {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("favorites-filter-episodes"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(self.card_grid(&episodes, layout)),
            );
        }

        if show_people {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("search-group-people"))
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_5()
                            .children(self.results.people.iter().map(|person| {
                                let img = jellyfin::person_image(&self.session, person, 180);
                                let role = person.role.clone().unwrap_or_default();
                                return div()
                                    .w(px(PERSON_SIZE + 12.0))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Artwork::new(img)
                                            .size(px(PERSON_SIZE))
                                            .corner_radius(px(PERSON_SIZE / 2.0)),
                                    )
                                    .child(
                                        Label::new(person.name.clone())
                                            .text_size(theme.text(Text::Small))
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate(),
                                    )
                                    .when(!role.is_empty(), |this| {
                                        return this.child(
                                            Label::new(role)
                                                .text_size(theme.text(Text::Small))
                                                .text_color(theme.muted_foreground)
                                                .truncate(),
                                        );
                                    });
                            })),
                    ),
            );
        }

        if !self.loading && total == 0 {
            content = content.child(
                div().py(px(40.0)).child(
                    Label::new(t!("search-no-results"))
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                ),
            );
        }

        return content.into_any_element();
    }
}

impl Render for SearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.input.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        let theme = *cx.theme();
        let window_width = f32::from(window.bounds().size.width);
        let narrow = window_width < NARROW_WIDTH;
        let head = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let available_width = match self.scroller_bounds.get() {
            Some(bounds) if f32::from(bounds.size.width) > 0.0 => f32::from(bounds.size.width),
            _ => (window_width - PANEL_PAD * 2.0).max(0.0),
        };
        let layout = cards::grid_layout(available_width, false, GRID_GAP);
        self.card_width.set(layout.card_width);
        let has_query = !self.query.trim().is_empty() || self.active_genre.is_some();
        let body = if has_query {
            self.results_state(layout, &theme, cx)
        } else {
            self.empty_state(&theme, cx)
        };
        let scroller_bounds = self.scroller_bounds.clone();
        let wash = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(WASH_HEIGHT))
            .child(
                Wash::new()
                    .blob(theme.primary.opacity(0.22), [0.22, 0.0], [0.55, 0.85])
                    .blob(theme.primary.opacity(0.14), [0.82, 0.05], [0.45, 0.75]),
            );

        return div()
            .id("search-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(wash)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(px(PANEL_PAD))
                    .pt(px(head))
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(self.input.clone()))
                            .when_some(self.active_genre.clone(), |this, genre| {
                                return this.child(
                                    Label::new(genre)
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.primary),
                                );
                            })
                            .when(has_query, |this| {
                                return this.child(
                                    Label::new(t!("search-esc-clears"))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                );
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .on_children_prepainted(move |bounds, _window, _cx| {
                                scroller_bounds.set(bounds.into_iter().next());
                            })
                            .child(
                                Scroller::new("search-scroll", &self.scrollbar)
                                    .size_full()
                                    .pb(px(PANEL_PAD))
                                    .child(body),
                            ),
                    ),
            );
    }
}

fn reveal_vertical_offset(
    current_y: f32,
    max_y: f32,
    vp_top: f32,
    vp_bottom: f32,
    row_top: f32,
    row_bottom: f32,
    pad: f32,
) -> Option<f32> {
    let mut target_y = current_y;
    if row_bottom + pad > vp_bottom {
        target_y = current_y + (row_bottom + pad - vp_bottom);
    } else if row_top - pad < vp_top {
        target_y = current_y - (vp_top - (row_top - pad));
    }
    target_y = target_y.clamp(0.0, max_y);
    if (target_y - current_y).abs() <= 0.5 {
        return None;
    }
    return Some(target_y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_context_scopes_strictly_to_active_screen() {
        let movies = SearchContext::from_destination(&Destination::Movies);
        assert_eq!(movies.history_key(), "movies");
        assert_eq!(movies.to_jellyfin_scope().item_types, "Movie");
        assert!(!movies.to_jellyfin_scope().include_people);

        let shows = SearchContext::from_destination(&Destination::Shows);
        assert_eq!(shows.history_key(), "shows");
        assert_eq!(shows.to_jellyfin_scope().item_types, "Series");
        assert!(!shows.to_jellyfin_scope().include_people);

        let favs = SearchContext::from_destination(&Destination::Favorites);
        assert!(favs.to_jellyfin_scope().favorites_only);
        assert!(!favs.to_jellyfin_scope().include_people);

        let recents = SearchContext::from_destination(&Destination::Recents);
        assert!(recents.to_jellyfin_scope().played_only);

        let global = SearchContext::from_destination(&Destination::Home);
        assert_eq!(global.history_key(), "all");
        assert!(global.to_jellyfin_scope().include_people);
    }

    #[test]
    fn reveal_vertical_offset_scrolls_only_when_row_is_clipped() {
        assert_eq!(
            reveal_vertical_offset(0.0, 400.0, 100.0, 300.0, 120.0, 160.0, 8.0),
            None
        );
        assert_eq!(
            reveal_vertical_offset(0.0, 400.0, 100.0, 300.0, 280.0, 330.0, 8.0),
            Some(38.0)
        );
        assert_eq!(
            reveal_vertical_offset(100.0, 400.0, 100.0, 300.0, 80.0, 120.0, 8.0),
            Some(72.0)
        );
        assert_eq!(
            reveal_vertical_offset(380.0, 400.0, 100.0, 300.0, 320.0, 390.0, 8.0),
            Some(400.0)
        );
    }
}
