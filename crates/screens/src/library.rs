/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, IntoElement, KeyDownEvent, MouseButton, Pixels, Point, Render, ScrollHandle,
    SharedString, Window, div, point, prelude::*, px,
};

use i18n::t;
use jellyfin::{
    FavoriteFilter, Item, JellyfinError, LibraryPage, MovieFilter, Session, ShowFilter, SortField,
    SortOrder,
};
use router::Destination;
use state::toast::{Kind, Toasts};
use storage::Settings;
use ui::{
    ActiveTheme as _, Button, CoverPalette, Label, Scrollbar, Scroller, Skeleton, TabBar, Text,
};

use views::cards::{self, Act, CARD_FOCUS_INSET, CardEvent, CardView, GridLayout};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::nav_keys::{self, NavDirection};
use views::dropdown::{DropdownView, Row};
use views::pick;

const PANEL_PAD: f32 = 32.0;
const SECTION_GAP: f32 = 22.0;
const TITLE_GAP: f32 = 14.0;
const GRID_GAP: f32 = 16.0;
const ROW_PAD: f32 = 2.0;
const WASH_HEIGHT: f32 = 300.0;
const WASH_ALPHA: f32 = 0.5;
const PALETTE_EDGE: u32 = 300;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const PAGE_SIZE: usize = 35;
const LOAD_MORE_MARGIN: f32 = 450.0;

/// Scopes a [`LibraryView`] to a specific server media library (by `ParentId`).
#[derive(Clone, Debug)]
pub struct LibraryScope {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryKind {
    Movies,
    Shows,
    Favorites,
    MusicVideos,
    Playlists,
    PlaylistDetail,
}

impl LibraryKind {
    fn wide(self) -> bool {
        return matches!(self, LibraryKind::MusicVideos | LibraryKind::Playlists);
    }

    fn root_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-root",
            LibraryKind::Shows => "shows-root",
            LibraryKind::Favorites => "favorites-root",
            LibraryKind::MusicVideos => "music-videos-root",
            LibraryKind::Playlists => "playlists-root",
            LibraryKind::PlaylistDetail => "playlist-detail-root",
        };
    }

    fn scroll_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-scroll",
            LibraryKind::Shows => "shows-scroll",
            LibraryKind::Favorites => "favorites-scroll",
            LibraryKind::MusicVideos => "music-videos-scroll",
            LibraryKind::Playlists => "playlists-scroll",
            LibraryKind::PlaylistDetail => "playlist-detail-scroll",
        };
    }

    fn title_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-title",
            LibraryKind::Shows => "shows-title",
            LibraryKind::Favorites => "favorites-title",
            LibraryKind::MusicVideos => "music-videos-title",
            LibraryKind::Playlists => "playlists-title",
            LibraryKind::PlaylistDetail => "playlist-detail-title",
        };
    }

    fn filter_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-filter",
            LibraryKind::Shows => "shows-filter",
            LibraryKind::Favorites => "favorites-filter",
            LibraryKind::MusicVideos => "music-videos-filter",
            LibraryKind::Playlists => "playlists-filter",
            LibraryKind::PlaylistDetail => "playlist-detail-filter",
        };
    }

    fn sort_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-sort",
            LibraryKind::Shows => "shows-sort",
            LibraryKind::Favorites => "favorites-sort",
            LibraryKind::MusicVideos => "music-videos-sort",
            LibraryKind::Playlists => "playlists-sort",
            LibraryKind::PlaylistDetail => "playlist-detail-sort",
        };
    }

    fn retry_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-retry",
            LibraryKind::Shows => "shows-retry",
            LibraryKind::Favorites => "favorites-retry",
            LibraryKind::MusicVideos => "music-videos-retry",
            LibraryKind::Playlists => "playlists-retry",
            LibraryKind::PlaylistDetail => "playlist-detail-retry",
        };
    }

    fn load_more_retry_id(self) -> &'static str {
        return match self {
            LibraryKind::Movies => "movies-load-more-retry",
            LibraryKind::Shows => "shows-load-more-retry",
            LibraryKind::Favorites => "favorites-load-more-retry",
            LibraryKind::MusicVideos => "music-videos-load-more-retry",
            LibraryKind::Playlists => "playlists-load-more-retry",
            LibraryKind::PlaylistDetail => "playlist-detail-load-more-retry",
        };
    }

    fn title(self) -> SharedString {
        return match self {
            LibraryKind::Movies => t!("movies-title"),
            LibraryKind::Shows => t!("shows-title"),
            LibraryKind::Favorites => t!("favorites-title"),
            LibraryKind::MusicVideos => t!("music-videos-title"),
            LibraryKind::Playlists => t!("playlists-title"),
            LibraryKind::PlaylistDetail => t!("playlists-title"),
        };
    }

    fn count_label(self, count: usize) -> SharedString {
        return match self {
            LibraryKind::Movies => t!("movies-count", count = count),
            LibraryKind::Shows => t!("shows-count", count = count),
            LibraryKind::Favorites => t!("favorites-count", count = count),
            LibraryKind::MusicVideos => t!("music-videos-count", count = count),
            LibraryKind::Playlists => t!("playlists-count", count = count),
            LibraryKind::PlaylistDetail => t!("favorites-count", count = count),
        };
    }

    fn load_failed(self) -> SharedString {
        return match self {
            LibraryKind::Movies => t!("movies-load-failed"),
            LibraryKind::Shows => t!("shows-load-failed"),
            LibraryKind::Favorites => t!("favorites-load-failed"),
            LibraryKind::MusicVideos => t!("music-videos-load-failed"),
            LibraryKind::Playlists => t!("playlists-load-failed"),
            LibraryKind::PlaylistDetail => t!("playlist-detail-load-failed"),
        };
    }

    fn load_more_failed(self) -> SharedString {
        return match self {
            LibraryKind::Movies => t!("movies-load-more-failed"),
            LibraryKind::Shows => t!("shows-load-more-failed"),
            LibraryKind::Favorites => t!("favorites-load-more-failed"),
            LibraryKind::MusicVideos => t!("music-videos-load-more-failed"),
            LibraryKind::Playlists => t!("playlists-load-more-failed"),
            LibraryKind::PlaylistDetail => t!("favorites-load-more-failed"),
        };
    }

    fn show_favorite_button(self) -> bool {
        return matches!(self, LibraryKind::Favorites | LibraryKind::PlaylistDetail);
    }

    fn filters(self) -> Vec<(LibraryFilter, SharedString)> {
        return match self {
            LibraryKind::Movies => vec![
                (LibraryFilter::All, t!("movies-filter-all")),
                (LibraryFilter::Unwatched, t!("movies-filter-unwatched")),
                (LibraryFilter::Favorites, t!("movies-filter-favorites")),
            ],
            LibraryKind::Shows => vec![
                (LibraryFilter::All, t!("shows-filter-all")),
                (LibraryFilter::Continuing, t!("shows-filter-continuing")),
                (LibraryFilter::Unwatched, t!("shows-filter-unwatched")),
                (LibraryFilter::Favorites, t!("shows-filter-favorites")),
            ],
            LibraryKind::Favorites | LibraryKind::PlaylistDetail => vec![
                (LibraryFilter::All, t!("favorites-filter-all")),
                (LibraryFilter::Movies, t!("favorites-filter-movies")),
                (LibraryFilter::Shows, t!("favorites-filter-shows")),
                (LibraryFilter::Episodes, t!("favorites-filter-episodes")),
            ],
            LibraryKind::MusicVideos => vec![
                (LibraryFilter::All, t!("music-videos-filter-all")),
                (LibraryFilter::Unwatched, t!("music-videos-filter-unwatched")),
                (LibraryFilter::Favorites, t!("music-videos-filter-favorites")),
            ],
            LibraryKind::Playlists => vec![
                (LibraryFilter::All, t!("playlists-filter-all")),
                (LibraryFilter::Favorites, t!("playlists-filter-favorites")),
            ],
        };
    }

    fn empty_label(self, filter: LibraryFilter) -> SharedString {
        return match (self, filter) {
            (LibraryKind::Movies, LibraryFilter::Unwatched) => t!("movies-empty-unwatched"),
            (LibraryKind::Movies, LibraryFilter::Favorites) => t!("movies-empty-favorites"),
            (LibraryKind::Movies, _) => t!("movies-empty"),
            (LibraryKind::Shows, LibraryFilter::Continuing) => t!("shows-empty-continuing"),
            (LibraryKind::Shows, LibraryFilter::Unwatched) => t!("shows-empty-unwatched"),
            (LibraryKind::Shows, LibraryFilter::Favorites) => t!("shows-empty-favorites"),
            (LibraryKind::Shows, _) => t!("shows-empty"),
            (LibraryKind::Favorites, LibraryFilter::Movies) => t!("favorites-empty-movies"),
            (LibraryKind::Favorites, LibraryFilter::Shows) => t!("favorites-empty-shows"),
            (LibraryKind::Favorites, LibraryFilter::Episodes) => t!("favorites-empty-episodes"),
            (LibraryKind::Favorites, _) => t!("favorites-empty"),
            (LibraryKind::MusicVideos, LibraryFilter::Unwatched) => {
                t!("music-videos-empty-unwatched")
            }
            (LibraryKind::MusicVideos, LibraryFilter::Favorites) => {
                t!("music-videos-empty-favorites")
            }
            (LibraryKind::MusicVideos, _) => t!("music-videos-empty"),
            (LibraryKind::Playlists, LibraryFilter::Favorites) => t!("playlists-empty-favorites"),
            (LibraryKind::Playlists, _) => t!("playlists-empty"),
            (LibraryKind::PlaylistDetail, _) => t!("playlist-detail-empty"),
        };
    }
}

fn pref_keys(kind: LibraryKind) -> Option<(&'static str, &'static str, &'static str)> {
    return match kind {
        LibraryKind::Movies => Some((
            "default_movies_sort",
            "default_movies_filter",
            "default_movies_order",
        )),
        LibraryKind::Shows => Some((
            "default_shows_sort",
            "default_shows_filter",
            "default_shows_order",
        )),
        LibraryKind::Favorites => Some((
            "default_favorites_sort",
            "default_favorites_filter",
            "default_favorites_order",
        )),
        LibraryKind::MusicVideos => Some((
            "default_music_videos_sort",
            "default_music_videos_filter",
            "default_music_videos_order",
        )),
        LibraryKind::Playlists => Some((
            "default_playlists_sort",
            "default_playlists_filter",
            "default_playlists_order",
        )),
        LibraryKind::PlaylistDetail => None,
    };
}

fn sort_to_key(sort: SortField) -> &'static str {
    return match sort {
        SortField::DateAdded => "date_added",
        SortField::Title => "title",
        SortField::Year => "year",
        SortField::Rating => "rating",
        SortField::Runtime => "runtime",
        SortField::DatePlayed => "date_played",
    };
}

fn parse_sort(raw: &str) -> SortField {
    return match raw {
        "title" => SortField::Title,
        "year" => SortField::Year,
        "rating" => SortField::Rating,
        "runtime" => SortField::Runtime,
        "date_played" => SortField::DatePlayed,
        _ => SortField::DateAdded,
    };
}

fn order_to_key(order: SortOrder) -> &'static str {
    return match order {
        SortOrder::Ascending => "asc",
        SortOrder::Descending => "desc",
    };
}

fn parse_order(raw: &str, sort: SortField) -> SortOrder {
    return match raw {
        "asc" => SortOrder::Ascending,
        "desc" => SortOrder::Descending,
        _ => sort.default_order(),
    };
}

fn filter_to_key(filter: LibraryFilter) -> &'static str {
    return match filter {
        LibraryFilter::All => "all",
        LibraryFilter::Continuing => "continuing",
        LibraryFilter::Unwatched => "unwatched",
        LibraryFilter::Favorites => "favorites",
        LibraryFilter::Movies => "movies",
        LibraryFilter::Shows => "shows",
        LibraryFilter::Episodes => "episodes",
    };
}

fn parse_filter(kind: LibraryKind, raw: &str) -> LibraryFilter {
    return match (kind, raw) {
        (LibraryKind::Movies | LibraryKind::MusicVideos, "unwatched") => LibraryFilter::Unwatched,
        (LibraryKind::Movies | LibraryKind::MusicVideos | LibraryKind::Playlists, "favorites") => {
            LibraryFilter::Favorites
        }
        (LibraryKind::Shows, "continuing") => LibraryFilter::Continuing,
        (LibraryKind::Shows, "unwatched") => LibraryFilter::Unwatched,
        (LibraryKind::Shows, "favorites") => LibraryFilter::Favorites,
        (LibraryKind::Favorites | LibraryKind::PlaylistDetail, "movies") => LibraryFilter::Movies,
        (LibraryKind::Favorites | LibraryKind::PlaylistDetail, "shows") => LibraryFilter::Shows,
        (LibraryKind::Favorites | LibraryKind::PlaylistDetail, "episodes") => {
            LibraryFilter::Episodes
        }
        _ => LibraryFilter::All,
    };
}

fn load_prefs(kind: LibraryKind, settings: &Settings) -> (SortField, SortOrder, LibraryFilter) {
    let (sort_raw, filter_raw, order_raw) = match kind {
        LibraryKind::Movies => (
            settings.default_movies_sort.as_str(),
            settings.default_movies_filter.as_str(),
            settings.default_movies_order.as_str(),
        ),
        LibraryKind::Shows => (
            settings.default_shows_sort.as_str(),
            settings.default_shows_filter.as_str(),
            settings.default_shows_order.as_str(),
        ),
        LibraryKind::Favorites => (
            settings.default_favorites_sort.as_str(),
            settings.default_favorites_filter.as_str(),
            settings.default_favorites_order.as_str(),
        ),
        LibraryKind::MusicVideos => (
            settings.default_music_videos_sort.as_str(),
            settings.default_music_videos_filter.as_str(),
            settings.default_music_videos_order.as_str(),
        ),
        LibraryKind::Playlists => (
            settings.default_playlists_sort.as_str(),
            settings.default_playlists_filter.as_str(),
            settings.default_playlists_order.as_str(),
        ),
        LibraryKind::PlaylistDetail => return (SortField::DateAdded, SortOrder::Descending, LibraryFilter::All),
    };
    let sort = parse_sort(sort_raw);
    let order = parse_order(order_raw, sort);
    let filter = parse_filter(kind, filter_raw);
    return (sort, order, filter);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LibraryFilter {
    #[default]
    All,
    Continuing,
    Unwatched,
    Favorites,
    Movies,
    Shows,
    Episodes,
}

struct PageQuery<'a> {
    kind: LibraryKind,
    parent_id: Option<&'a str>,
    filter: LibraryFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
}

fn fetch_page(session: &Session, query: PageQuery<'_>) -> Result<LibraryPage, JellyfinError> {
    return match query.kind {
        LibraryKind::Movies => {
            let movie_filter = match query.filter {
                LibraryFilter::Unwatched => MovieFilter::Unwatched,
                LibraryFilter::Favorites => MovieFilter::Favorites,
                _ => MovieFilter::All,
            };
            jellyfin::movies_in(
                session,
                query.parent_id,
                movie_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
        LibraryKind::Shows => {
            let show_filter = match query.filter {
                LibraryFilter::Continuing => ShowFilter::Continuing,
                LibraryFilter::Unwatched => ShowFilter::Unwatched,
                LibraryFilter::Favorites => ShowFilter::Favorites,
                _ => ShowFilter::All,
            };
            jellyfin::shows_in(
                session,
                query.parent_id,
                show_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
        LibraryKind::Favorites => {
            let favorite_filter = match query.filter {
                LibraryFilter::Movies => FavoriteFilter::Movies,
                LibraryFilter::Shows => FavoriteFilter::Shows,
                LibraryFilter::Episodes => FavoriteFilter::Episodes,
                _ => FavoriteFilter::All,
            };
            jellyfin::favorites(
                session,
                favorite_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
        LibraryKind::MusicVideos => {
            let video_filter = match query.filter {
                LibraryFilter::Unwatched => MovieFilter::Unwatched,
                LibraryFilter::Favorites => MovieFilter::Favorites,
                _ => MovieFilter::All,
            };
            jellyfin::music_videos_in(
                session,
                query.parent_id,
                video_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
        LibraryKind::Playlists => {
            let playlist_filter = match query.filter {
                LibraryFilter::Favorites => MovieFilter::Favorites,
                _ => MovieFilter::All,
            };
            jellyfin::playlists_in(
                session,
                query.parent_id,
                playlist_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
        LibraryKind::PlaylistDetail => {
            let Some(playlist_id) = query.parent_id else {
                return Err(JellyfinError::EmptyAddress);
            };
            let entry_filter = match query.filter {
                LibraryFilter::Movies => FavoriteFilter::Movies,
                LibraryFilter::Shows => FavoriteFilter::Shows,
                LibraryFilter::Episodes => FavoriteFilter::Episodes,
                _ => FavoriteFilter::All,
            };
            jellyfin::playlist_entries_page(
                session,
                playlist_id,
                entry_filter,
                query.sort,
                query.order,
                query.start,
                query.limit,
            )
        }
    };
}

pub enum LibraryEvent {
    Dropdown(Entity<DropdownView>),
}

impl EventEmitter<LibraryEvent> for LibraryView {}

enum Load {
    Loading,
    Failed(String),
    Ready,
}

pub struct LibraryView {
    kind: LibraryKind,
    scope: Option<LibraryScope>,
    session: Session,
    filter: LibraryFilter,
    sort: SortField,
    order: SortOrder,
    load: Load,
    load_gen: u64,
    items: Vec<Item>,
    cards: Vec<Entity<CardView>>,
    total: usize,
    has_more: bool,
    loading_more: bool,
    load_more_failed: bool,
    measured_count: Cell<usize>,
    tint: Option<CoverPalette>,
    scrollbar: Entity<Scrollbar>,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    row_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    card_width: Rc<Cell<f32>>,
    last_layout: Cell<GridLayout>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    focused: Option<usize>,
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl LibraryView {
    pub fn new(kind: LibraryKind, session: Session, cx: &mut Context<Self>) -> Self {
        return Self::build(kind, None, session, cx);
    }

    pub fn new_scoped(
        kind: LibraryKind,
        scope: LibraryScope,
        session: Session,
        cx: &mut Context<Self>,
    ) -> Self {
        return Self::build(kind, Some(scope), session, cx);
    }

    pub fn scope_id(&self) -> Option<&str> {
        return self.scope.as_ref().map(|scope| return scope.id.as_str());
    }

    pub fn kind(&self) -> LibraryKind {
        return self.kind;
    }

    fn build(
        kind: LibraryKind,
        scope: Option<LibraryScope>,
        session: Session,
        cx: &mut Context<Self>,
    ) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let prefs = storage::load_settings();
        let (sort, order, filter) = load_prefs(kind, &prefs);
        let initial_layout = cards::grid_layout(0.0, kind.wide(), GRID_GAP);
        let card_width = Rc::new(Cell::new(initial_layout.card_width));
        let mut this = Self {
            kind,
            scope,
            session,
            filter,
            sort,
            order,
            load: Load::Loading,
            load_gen: 0,
            items: Vec::new(),
            cards: Vec::new(),
            total: 0,
            has_more: false,
            loading_more: false,
            load_more_failed: false,
            measured_count: Cell::new(0),
            tint: None,
            scrollbar,
            scroller_bounds: Rc::new(Cell::new(None)),
            row_bounds: Rc::new(RefCell::new(Vec::new())),
            card_width,
            last_layout: Cell::new(initial_layout),
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            focused: None,
        };
        this.reload(cx);
        return this;
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_gen = self.load_gen.wrapping_add(1);
        let generation = self.load_gen;
        self.load = Load::Loading;
        self.items.clear();
        self.cards.clear();
        self.total = 0;
        self.has_more = false;
        self.loading_more = false;
        self.load_more_failed = false;
        self.measured_count.set(0);
        self.tint = None;
        self.focused = None;
        self.row_bounds.borrow_mut().clear();
        self.scrollbar
            .read(cx)
            .scroll()
            .set_offset(point(px(0.0), px(0.0)));

        let kind = self.kind;
        let parent_id = self.scope.as_ref().map(|scope| return scope.id.clone());
        let session = self.session.clone();
        let filter = self.filter;
        let sort = self.sort;
        let order = self.order;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    return fetch_page(
                        &session,
                        PageQuery {
                            kind,
                            parent_id: parent_id.as_deref(),
                            filter,
                            sort,
                            order,
                            start: 0,
                            limit: PAGE_SIZE,
                        },
                    );
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load_gen != generation {
                    return;
                }
                let page = match read {
                    Ok(page) => page,
                    Err(err) => {
                        this.load = Load::Failed(err.to_string());
                        cx.notify();
                        return;
                    }
                };
                let count = page.items.len();
                this.total = page.total;
                this.has_more = count >= PAGE_SIZE && count < page.total;
                let kind = this.kind;
                let session = &this.session;
                let card_width = this.card_width.clone();
                this.cards = page
                    .items
                    .iter()
                    .map(|item| return Self::open_card(kind, session, item, &card_width, cx))
                    .collect();
                this.items = page.items;
                this.load = Load::Ready;
                this.sample_tint(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if !self.has_more || self.loading_more {
            return;
        }
        self.loading_more = true;
        self.load_more_failed = false;
        let generation = self.load_gen;
        let start = self.items.len();
        let kind = self.kind;
        let parent_id = self.scope.as_ref().map(|scope| return scope.id.clone());
        let session = self.session.clone();
        let filter = self.filter;
        let sort = self.sort;
        let order = self.order;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    return fetch_page(
                        &session,
                        PageQuery {
                            kind,
                            parent_id: parent_id.as_deref(),
                            filter,
                            sort,
                            order,
                            start,
                            limit: PAGE_SIZE,
                        },
                    );
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load_gen != generation {
                    return;
                }
                this.loading_more = false;
                let page = match read {
                    Ok(page) => page,
                    Err(err) => {
                        this.load_more_failed = true;
                        Toasts::with_detail(
                            Kind::Failed,
                            this.kind.load_more_failed(),
                            err.to_string(),
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                };
                let fetched = page.items.len();
                this.total = page.total.max(this.items.len());
                let seen: HashSet<String> =
                    this.items.iter().map(|item| return item.id.clone()).collect();
                let mut added = Vec::new();
                for item in page.items {
                    if !seen.contains(&item.id) {
                        added.push(item);
                    }
                }
                let kind = this.kind;
                let session = &this.session;
                let card_width = this.card_width.clone();
                for item in &added {
                    this.cards
                        .push(Self::open_card(kind, session, item, &card_width, cx));
                }
                this.items.extend(added);
                this.total = this.total.max(this.items.len());
                this.has_more = fetched >= PAGE_SIZE && this.items.len() < this.total;
                cx.notify();
            });
        })
        .detach();
    }

    fn open_card(
        kind: LibraryKind,
        session: &Session,
        item: &Item,
        card_width: &Rc<Cell<f32>>,
        cx: &mut Context<Self>,
    ) -> Entity<CardView> {
        let to = match item.kind {
            jellyfin::Kind::Episode | jellyfin::Kind::MusicVideo => Destination::Watch,
            jellyfin::Kind::Playlist => Destination::Playlist {
                id: item.id.clone(),
                name: item.name.clone(),
            },
            jellyfin::Kind::Series => Destination::Detail {
                id: item.id.clone(),
                kind: router::DetailKind::Series,
            },
            _ => Destination::Detail {
                id: item.id.clone(),
                kind: router::DetailKind::Movie,
            },
        };
        let wide = kind.wide();
        let width = card_width.clone();
        let card = cx.new(|cx| {
            let card = cards::card(session, item, wide, to, cx).with_shared_width(width);
            return match kind.show_favorite_button() {
                true => card.with_favorite_button(),
                false => card,
            };
        });
        cx.subscribe(&card, Self::on_card_event).detach();
        return card;
    }

    fn set_filter(&mut self, filter: LibraryFilter, cx: &mut Context<Self>) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        if let Some((_, filter_key, _)) = pref_keys(self.kind) {
            let value = filter_to_key(filter);
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::set_setting(filter_key, value);
                })
                .detach();
        }
        self.reload(cx);
    }

    fn set_sort(&mut self, sort: SortField, cx: &mut Context<Self>) {
        if self.sort == sort {
            return;
        }
        self.sort = sort;
        self.order = sort.default_order();
        if let Some((sort_key, _, order_key)) = pref_keys(self.kind) {
            let sort_val = sort_to_key(sort);
            let order_val = order_to_key(self.order);
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::set_setting(sort_key, sort_val);
                    let _ = storage::set_setting(order_key, order_val);
                })
                .detach();
        }
        self.reload(cx);
    }

    fn set_order(&mut self, order: SortOrder, cx: &mut Context<Self>) {
        if self.order == order {
            return;
        }
        self.order = order;
        if let Some((_, _, order_key)) = pref_keys(self.kind) {
            let order_val = order_to_key(order);
            cx.background_executor()
                .spawn(async move {
                    let _ = storage::set_setting(order_key, order_val);
                })
                .detach();
        }
        self.reload(cx);
    }

    fn sort_label(sort: SortField) -> SharedString {
        return match sort {
            SortField::DateAdded => t!("library-sort-date-added"),
            SortField::Title => t!("library-sort-title"),
            SortField::Year => t!("library-sort-year"),
            SortField::Rating => t!("library-sort-rating"),
            SortField::Runtime => t!("library-sort-runtime"),
            SortField::DatePlayed => t!("library-sort-date-played"),
        };
    }

    fn order_label(sort: SortField, order: SortOrder) -> SharedString {
        return match (sort, order) {
            (SortField::Title, SortOrder::Ascending) => t!("library-sort-title-asc"),
            (SortField::Title, SortOrder::Descending) => t!("library-sort-title-desc"),
            (SortField::Rating, SortOrder::Descending) => t!("library-sort-highest"),
            (SortField::Rating, SortOrder::Ascending) => t!("library-sort-lowest"),
            (SortField::Runtime, SortOrder::Descending) => t!("library-sort-longest"),
            (SortField::Runtime, SortOrder::Ascending) => t!("library-sort-shortest"),
            (_, SortOrder::Descending) => t!("library-sort-descending"),
            (_, SortOrder::Ascending) => t!("library-sort-ascending"),
        };
    }

    fn open_sort_menu(&self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        for field in SortField::ALL {
            let weak = cx.weak_entity();
            let icon = match self.sort == field {
                true => Some("icons/check.svg"),
                false => None,
            };
            rows.push(Row::act(Self::sort_label(field), icon, move |cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_sort(field, cx);
                });
            }));
        }
        rows.push(Row::rule());
        for order in [SortOrder::Descending, SortOrder::Ascending] {
            let weak = cx.weak_entity();
            let icon = match self.order == order {
                true => Some("icons/check.svg"),
                false => None,
            };
            rows.push(Row::act(
                Self::order_label(self.sort, order),
                icon,
                move |cx: &mut App| {
                    let _ = weak.update(cx, |this, cx| {
                        this.set_order(order, cx);
                    });
                },
            ));
        }
        let dropdown = cx.new(|cx| return DropdownView::menu(position, rows, cx).align_right());
        cx.emit(LibraryEvent::Dropdown(dropdown));
    }

    fn play_request_for(&self, item: &Item, from_start: bool) -> views::playback::PlayRequest {
        let start_index = self
            .items
            .iter()
            .position(|it| return it.id == item.id)
            .unwrap_or(0);
        let parent_id = self.scope.as_ref().map(|s| return s.id.clone());
        let context = match self.kind {
            LibraryKind::Movies => views::playback::QueueContext::LibraryPage {
                kind: views::playback::QueueLibraryKind::Movies,
                parent_id,
                items: self.items.clone(),
                start_index,
                filter: match self.filter {
                    LibraryFilter::Unwatched => MovieFilter::Unwatched,
                    LibraryFilter::Favorites => MovieFilter::Favorites,
                    _ => MovieFilter::All,
                },
                sort: self.sort,
                order: self.order,
                total: self.total,
            },
            LibraryKind::MusicVideos => views::playback::QueueContext::LibraryPage {
                kind: views::playback::QueueLibraryKind::MusicVideos,
                parent_id,
                items: self.items.clone(),
                start_index,
                filter: match self.filter {
                    LibraryFilter::Unwatched => MovieFilter::Unwatched,
                    LibraryFilter::Favorites => MovieFilter::Favorites,
                    _ => MovieFilter::All,
                },
                sort: self.sort,
                order: self.order,
                total: self.total,
            },
            LibraryKind::Shows => views::playback::QueueContext::ShowsLibrary {
                parent_id,
                shows: self.items.clone(),
                start_show_index: start_index,
                filter: match self.filter {
                    LibraryFilter::Continuing => ShowFilter::Continuing,
                    LibraryFilter::Unwatched => ShowFilter::Unwatched,
                    LibraryFilter::Favorites => ShowFilter::Favorites,
                    _ => ShowFilter::All,
                },
                sort: self.sort,
                order: self.order,
                total: self.total,
                start_from_first: from_start,
            },
            LibraryKind::Favorites => views::playback::QueueContext::Favorites {
                items: self.items.clone(),
                start_index,
                filter: match self.filter {
                    LibraryFilter::Movies => FavoriteFilter::Movies,
                    LibraryFilter::Shows => FavoriteFilter::Shows,
                    LibraryFilter::Episodes => FavoriteFilter::Episodes,
                    _ => FavoriteFilter::All,
                },
                sort: self.sort,
                order: self.order,
                total: self.total,
            },
            LibraryKind::PlaylistDetail | LibraryKind::Playlists => {
                views::playback::QueueContext::List {
                    items: self.items.clone(),
                    start_index,
                }
            }
        };
        return views::playback::PlayRequest {
            initial: item.clone(),
            from_start,
            context,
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
        let (tiles, rows) = if self.kind == LibraryKind::Playlists {
            let open_dest = Destination::Playlist {
                id: item.id.clone(),
                name: item.name.clone(),
            };
            let play_id = item.id.clone();
            let play_session = self.session.clone();
            let fav_id = item.id.clone();
            let weak_fav = cx.weak_entity();
            let delete_id = item.id.clone();
            let weak_del = cx.weak_entity();
            let rows = cards::playlist_rows(
                item,
                move |cx| {
                    router::navigate(open_dest.clone(), cx);
                },
                move |cx| {
                    let session = play_session.clone();
                    let pid = play_id.clone();
                    cx.spawn(async move |cx| {
                        let entries = cx
                            .background_executor()
                            .spawn(async move {
                                return jellyfin::playlist_entries(&session, &pid);
                            })
                            .await;
                        cx.update(|cx| match entries {
                            Ok(list) if !list.is_empty() => {
                                let initial = list[0].clone();
                                views::playback::launch(
                                    views::playback::PlayRequest {
                                        initial,
                                        from_start: false,
                                        context: views::playback::QueueContext::List {
                                            items: list,
                                            start_index: 0,
                                        },
                                    },
                                    cx,
                                );
                            }
                            Ok(_) => {
                                Toasts::show(Kind::Failed, t!("playlist-detail-empty"), cx);
                            }
                            Err(err) => {
                                Toasts::with_detail(
                                    Kind::Failed,
                                    t!("playlist-detail-load-failed"),
                                    err.to_string(),
                                    cx,
                                );
                            }
                        });
                    })
                    .detach();
                },
                move |cx| {
                    let _ = weak_fav.update(cx, |this, cx| {
                        this.act(Act::Favorite(fav_id.clone()), cx);
                    });
                },
                move |cx| {
                    let _ = weak_del.update(cx, |this, cx| {
                        this.delete_playlist_item(&delete_id, cx);
                    });
                },
            );
            (Vec::new(), rows)
        } else {
            let tiles = cards::item_tiles(item, on_act.clone());
            let mut rows = cards::rows_with_play(item, on_play, on_act);
            if self.kind == LibraryKind::PlaylistDetail {
                let remove_id = item.id.clone();
                let weak_rm = cx.weak_entity();
                rows.push(Row::rule());
                rows.push(Row::act(
                    t!("action-remove-from-playlist"),
                    Some("icons/trash-2.svg"),
                    move |cx: &mut App| {
                        let _ = weak_rm.update(cx, |this, cx| {
                            this.remove_playlist_entry(&remove_id, cx);
                        });
                    },
                ));
            }
            (tiles, rows)
        };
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
        cx.emit(LibraryEvent::Dropdown(dropdown));
    }

    fn set_card_focused(&self, idx: usize, focused: bool, cx: &mut Context<Self>) {
        if let Some(card) = self.cards.get(idx) {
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

    fn set_focus(&mut self, next: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.focused
            && self.focused != next
        {
            self.set_card_focused(prev, false, cx);
        }
        self.focused = next;
        if let Some(idx) = next {
            self.set_card_focused(idx, true, cx);
            self.scroll_focused_into_view(idx, window, cx);
        }
        cx.notify();
    }

    fn scroll_focused_into_view(&self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cols = self.last_layout.get().cols.max(1);
        let row_idx = idx / cols;
        let Some(row_rect) = self.row_bounds.borrow().get(row_idx).copied() else {
            return;
        };
        let Some(scroller_rect) = self.scroller_bounds.get() else {
            return;
        };
        let scroller_top = f32::from(scroller_rect.origin.y);
        let scroller_bottom = f32::from(scroller_rect.bottom());
        let row_top = f32::from(row_rect.origin.y);
        let row_bottom = f32::from(row_rect.bottom());
        let current_y = f32::from(self.scrollbar.read(cx).offset()).max(0.0);
        let max_y = f32::from(self.scrollbar.read(cx).hidden()).max(0.0);
        let mut target_y = current_y;
        if row_bottom + PANEL_PAD > scroller_bottom {
            target_y = current_y + (row_bottom + PANEL_PAD - scroller_bottom);
        } else if row_top - PANEL_PAD < scroller_top {
            target_y = current_y - (scroller_top - (row_top - PANEL_PAD));
        }
        target_y = target_y.clamp(0.0, max_y);
        if (target_y - current_y).abs() > 1.0 {
            if cx.reduce_motion() {
                self.scrollbar
                    .read(cx)
                    .scroll()
                    .set_offset(point(px(0.0), px(-target_y)));
            } else {
                self.scrollbar.update(cx, |bar, _| {
                    bar.aim(px(-target_y), window);
                });
            }
        }
    }

    fn focused_anchor(&self, idx: usize) -> Point<Pixels> {
        let layout = self.last_layout.get();
        let cols = layout.cols.max(1);
        let row_idx = idx / cols;
        let col_idx = idx % cols;
        if let Some(row_rect) = self.row_bounds.borrow().get(row_idx).copied() {
            let x = row_rect.origin.x
                + px(col_idx as f32 * (layout.outer_width + layout.col_gap) + 16.0);
            let y = row_rect.origin.y + px(16.0);
            return point(x, y);
        }
        return point(px(PANEL_PAD), px(PANEL_PAD));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.load, Load::Ready) || self.cards.is_empty() {
            return;
        }
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();

        if key == "menu" || key == "contextmenu" || (key == "f10" && mods.shift) {
            let Some(idx) = self.focused else {
                return;
            };
            let Some(card) = self.cards.get(idx) else {
                return;
            };
            let item = card.read(cx).item().clone();
            let to = card.read(cx).destination().clone();
            let anchor = self.focused_anchor(idx);
            self.open_dropdown_for(&item, to, anchor, true, cx);
            cx.stop_propagation();
            return;
        }

        if mods.control || mods.alt || mods.platform || mods.function {
            return;
        }

        let len = self.cards.len();
        let cols = self.last_layout.get().cols.max(1);
        if let Some(dir) = nav_keys::direction(key, cx) {
            let next = match dir {
                NavDirection::Left => match self.focused {
                    Some(idx) => idx.saturating_sub(1),
                    None => 0,
                },
                NavDirection::Right => match self.focused {
                    Some(idx) => (idx + 1).min(len - 1),
                    None => 0,
                },
                NavDirection::Down => match self.focused {
                    Some(idx) => (idx + cols).min(len - 1),
                    None => 0,
                },
                NavDirection::Up => match self.focused {
                    Some(idx) => idx.saturating_sub(cols),
                    None => 0,
                },
            };
            self.set_focus(Some(next), window, cx);
            cx.stop_propagation();
            return;
        }

        match key {
            "enter" => {
                let Some(idx) = self.focused else {
                    return;
                };
                let Some(card) = self.cards.get(idx) else {
                    return;
                };
                let item = card.read(cx).item().clone();
                let to = card.read(cx).destination().clone();
                self.press(&item, &to, cx);
                cx.stop_propagation();
            }
            "escape" if self.focused.is_some() => {
                self.clear_focus(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn press(&self, item: &Item, to: &Destination, cx: &mut Context<Self>) {
        if *to == Destination::Watch {
            let req = self.play_request_for(item, false);
            views::playback::launch(req, cx);
            return;
        }
        pick::set(to.clone(), item.clone(), cx);
        router::navigate(to.clone(), cx);
    }

    fn state_of(&self, id: &str, read: impl Fn(&Item) -> bool) -> Option<bool> {
        return self
            .items
            .iter()
            .find(|item| return item.id == id)
            .map(read);
    }

    fn apply_state(&mut self, id: &str, apply: &dyn Fn(&mut Item), cx: &mut Context<Self>) {
        for item in &mut self.items {
            if item.id == id {
                apply(item);
            }
        }
        for card in &self.cards {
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

    fn drop_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pos) = self.items.iter().position(|item| return item.id == id) else {
            return;
        };
        self.items.remove(pos);
        self.cards.remove(pos);
        self.total = self.total.saturating_sub(1);
        if let Some(focused) = self.focused {
            if self.cards.is_empty() {
                self.focused = None;
            } else if focused >= pos {
                let next = focused.min(self.cards.len() - 1);
                self.focused = Some(next);
                self.set_card_focused(next, true, cx);
            }
        }
        if pos == 0 {
            self.sample_tint(cx);
        }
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
                                if !favorite
                                    && (this.kind == LibraryKind::Favorites
                                        || this.filter == LibraryFilter::Favorites)
                                {
                                    this.drop_item(&id, cx);
                                }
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
                                if played && this.filter == LibraryFilter::Unwatched {
                                    this.drop_item(&id, cx);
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

    fn delete_playlist_item(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let id = playlist_id.to_owned();
        let drop_id = id.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::delete_playlist(&session, &id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(()) => {
                        this.drop_item(&drop_id, cx);
                        Toasts::show(Kind::Success, t!("toast-playlist-deleted"), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("toast-playlist-delete-failed"),
                            err.to_string(),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_playlist_entry(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let Some(scope) = &self.scope else {
            return;
        };
        let session = self.session.clone();
        let playlist_id = scope.id.clone();
        let target_id = item_id.to_owned();
        let drop_id = target_id.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::remove_from_playlist(&session, &playlist_id, &target_id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(()) => {
                        this.drop_item(&drop_id, cx);
                        Toasts::show(Kind::Success, t!("toast-playlist-removed"), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("toast-playlist-remove-failed"),
                            err.to_string(),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_card_event(
        this: &mut Self,
        card: Entity<CardView>,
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
                let item = card.read(cx).item().clone();
                let to = card.read(cx).destination().clone();
                this.open_dropdown_for(&item, to, *position, false, cx);
            }
            CardEvent::ToggleFavorite => {
                let id = card.read(cx).item().id.clone();
                this.act(Act::Favorite(id), cx);
            }
        }
    }

    fn sample_tint(&self, cx: &mut Context<Self>) {
        let url = self
            .items
            .first()
            .and_then(|item| return jellyfin::cover(&self.session, item, PALETTE_EDGE));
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
                [0.55, 0.0],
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

    fn header(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let weak_filter = cx.weak_entity();
        let filter_options = self.kind.filters();
        let sort_label = Self::sort_label(self.sort);
        let title_count = match self.load {
            Load::Ready => Some(self.kind.count_label(self.total)),
            _ => None,
        };
        let title = match &self.scope {
            Some(scope) => SharedString::from(scope.name.clone()),
            None => self.kind.title(),
        };
        return div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(TITLE_GAP))
                    .child(
                        Label::new(title)
                            .heading(self.kind.title_id(), 1)
                            .text_size(theme.text(Text::Display))
                            .font_weight(FontWeight::BOLD),
                    )
                    .when_some(title_count, |this, count| {
                        return this.child(
                            Label::new(count)
                                .text_size(theme.text(Text::Label))
                                .text_color(theme.muted_foreground),
                        );
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(TabBar::segmented(
                        self.kind.filter_id(),
                        filter_options,
                        self.filter,
                        move |filter, _, cx| {
                            let filter = *filter;
                            let _ = weak_filter.update(cx, |this, cx| {
                                this.set_filter(filter, cx);
                            });
                        },
                    ))
                    .child({
                        let trigger = Rc::new(Cell::new(None));
                        let read = trigger.clone();
                        views::dropdown::track_trigger(
                            &trigger,
                            Button::new(self.kind.sort_id())
                                .outline()
                                .small()
                                .label(t!("library-sort-button", field = &sort_label))
                                .trailing("icons/chevron-down.svg")
                                .on_click(cx.listener(move |this, _event, window, cx| {
                                    let at = views::dropdown::anchor_below_right(
                                        read.get(),
                                        window.mouse_position(),
                                    );
                                    this.open_sort_menu(at, cx);
                                })),
                        )
                    }),
            );
    }

    fn skeleton_grid(&self, layout: GridLayout) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(GRID_GAP))
            .children((0..2).map(move |_| {
                return div()
                    .flex()
                    .gap(px(layout.col_gap))
                    .px(px(ROW_PAD))
                    .children((0..layout.cols).map(|_| {
                        return div()
                            .p(px(CARD_FOCUS_INSET))
                            .flex_none()
                            .child(
                                Skeleton::new()
                                    .w(px(layout.card_width))
                                    .h(px(layout.card_height))
                                    .rounded(px(8.0)),
                            );
                    }));
            }));
    }

    fn loading_more_row(&self, layout: GridLayout) -> impl IntoElement {
        return div()
            .flex()
            .gap(px(layout.col_gap))
            .px(px(ROW_PAD))
            .children((0..layout.cols).map(|_| {
                return div()
                    .p(px(CARD_FOCUS_INSET))
                    .flex_none()
                    .child(
                        Skeleton::new()
                            .w(px(layout.card_width))
                            .h(px(layout.card_height))
                            .rounded(px(8.0)),
                    );
            }));
    }

    fn failed(&self, err: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .py(px(64.0))
            .gap_3()
            .child(Label::new(self.kind.load_failed()).vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new(self.kind.retry_id())
                    .ghost()
                    .label(t!("library-retry"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.reload(cx);
                    })),
            );
    }

    fn empty_label(&self) -> SharedString {
        return self.kind.empty_label(self.filter);
    }

    fn grid(&self, layout: GridLayout, cx: &mut Context<Self>) -> AnyElement {
        if self.cards.is_empty() {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .py(px(64.0))
                .child(Label::new(self.empty_label()).vacant())
                .into_any_element();
        }
        let row_bounds = self.row_bounds.clone();
        let rows: Vec<AnyElement> = self
            .cards
            .chunks(layout.cols)
            .map(|chunk| {
                return div()
                    .flex()
                    .gap(px(layout.col_gap))
                    .px(px(ROW_PAD))
                    .children(
                        chunk
                            .iter()
                            .cloned()
                            .map(|card| return card.into_any_element()),
                    )
                    .into_any_element();
            })
            .collect();
        let mut column = div().flex().flex_col().gap(px(GRID_GAP)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(GRID_GAP - CARD_FOCUS_INSET))
                .on_children_prepainted(move |bounds, _window, _cx| {
                    *row_bounds.borrow_mut() = bounds;
                })
                .children(rows),
        );
        if self.loading_more {
            column = column.child(self.loading_more_row(layout));
        } else if self.load_more_failed {
            column = column.child(
                div()
                    .flex()
                    .justify_center()
                    .py(px(16.0))
                    .child(
                        Button::new(self.kind.load_more_retry_id())
                            .ghost()
                            .label(t!("library-retry"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.load_more(cx);
                            })),
                    ),
            );
        }
        return column.into_any_element();
    }
}

/// Returns true when the scroll offset is close enough to the bottom to fetch the next page.
fn should_load_more(offset: f32, hidden: f32) -> bool {
    return hidden <= 0.0 || (hidden - offset) <= LOAD_MORE_MARGIN;
}

impl Render for LibraryView {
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

        let theme = *cx.theme();
        let window_width = f32::from(window.bounds().size.width);
        let narrow = window_width < NARROW_WIDTH;
        let head = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let wash_radius = match narrow {
            true => px(0.),
            false => theme.radius,
        };
        let panel_width = match self.scroller_bounds.get() {
            Some(bounds) if f32::from(bounds.size.width) > 0.0 => f32::from(bounds.size.width),
            _ => window_width,
        };
        let available_width = (panel_width - PANEL_PAD * 2.0 - ROW_PAD * 2.0).max(0.0);
        let layout = cards::grid_layout(available_width, self.kind.wide(), GRID_GAP);
        self.card_width.set(layout.card_width);
        self.last_layout.set(layout);

        // Trigger infinite scroll once the current page has been laid out and measured.
        if matches!(self.load, Load::Ready)
            && self.has_more
            && !self.loading_more
            && !self.load_more_failed
            && self.scroller_bounds.get().is_some()
            && self.measured_count.get() == self.items.len()
        {
            let bar = self.scrollbar.read(cx);
            let offset = f32::from(bar.offset()).max(0.0);
            let hidden = f32::from(bar.hidden()).max(0.0);
            if should_load_more(offset, hidden) {
                self.load_more(cx);
            }
        }

        let body = match &self.load {
            Load::Loading => self.skeleton_grid(layout).into_any_element(),
            Load::Failed(err) => self.failed(err, cx).into_any_element(),
            Load::Ready => self.grid(layout, cx),
        };
        let scroller_bounds = self.scroller_bounds.clone();
        if matches!(self.load, Load::Ready) {
            self.measured_count.set(self.items.len());
        }
        return div()
            .id(self.kind.root_id())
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
                        Scroller::new(self.kind.scroll_id(), &self.scrollbar)
                            .size_full()
                            .px(px(PANEL_PAD))
                            .pt(px(head))
                            .pb(px(PANEL_PAD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(SECTION_GAP))
                                    .child(self.header(&theme, cx))
                                    .child(body),
                            ),
                    ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_load_more_triggers_when_unfilled_or_near_bottom() {
        assert!(should_load_more(0.0, 0.0));
        assert!(should_load_more(600.0, 900.0));
        assert!(!should_load_more(100.0, 1200.0));
    }

    #[test]
    fn library_prefs_round_trip_and_isolate_kinds() {
        let settings = Settings {
            default_movies_sort: "title".to_owned(),
            default_movies_filter: "unwatched".to_owned(),
            default_movies_order: "desc".to_owned(),
            default_shows_sort: "year".to_owned(),
            default_shows_filter: "continuing".to_owned(),
            default_favorites_sort: "rating".to_owned(),
            default_favorites_filter: "episodes".to_owned(),
            default_music_videos_sort: "runtime".to_owned(),
            default_music_videos_filter: "favorites".to_owned(),
            ..Settings::default()
        };

        assert_eq!(
            load_prefs(LibraryKind::Movies, &settings),
            (SortField::Title, SortOrder::Descending, LibraryFilter::Unwatched)
        );
        assert_eq!(
            load_prefs(LibraryKind::Shows, &settings),
            (SortField::Year, SortOrder::Descending, LibraryFilter::Continuing)
        );
        assert_eq!(
            load_prefs(LibraryKind::Favorites, &settings),
            (SortField::Rating, SortOrder::Descending, LibraryFilter::Episodes)
        );
        assert_eq!(
            load_prefs(LibraryKind::MusicVideos, &settings),
            (SortField::Runtime, SortOrder::Descending, LibraryFilter::Favorites)
        );
        assert_eq!(
            pref_keys(LibraryKind::Movies),
            Some(("default_movies_sort", "default_movies_filter", "default_movies_order"))
        );
        assert_eq!(
            pref_keys(LibraryKind::Favorites),
            Some(("default_favorites_sort", "default_favorites_filter", "default_favorites_order"))
        );
        assert_eq!(
            pref_keys(LibraryKind::Playlists),
            Some(("default_playlists_sort", "default_playlists_filter", "default_playlists_order"))
        );
        assert_eq!(pref_keys(LibraryKind::PlaylistDetail), None);
        assert_eq!(parse_filter(LibraryKind::Movies, "episodes"), LibraryFilter::All);
    }
}
