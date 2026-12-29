/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Global, Hsla, IntoElement, Pixels, Point, Render, ScrollHandle, SharedString, Window, div,
    prelude::*, px,
};

use i18n::t;
use jellyfin::{Episode, Item, ItemDetail, Person, Season, Session};
use router::{Destination, DetailKind};
use state::toast::{Kind, Toasts};
use ui::{
    ActiveTheme as _, Artwork, Button, CoverPalette, Label, Scrollbar, Scroller, Skeleton, TabBar,
    Text,
};

use views::cards::{self, Act};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dropdown::{self, DropdownView, Row};
use views::media_row::MediaRow;

const PANEL_PAD: f32 = 32.0;
const SECTION_GAP: f32 = 26.0;
const HERO_GAP: f32 = 28.0;
const POSTER_WIDTH: f32 = 176.0;
const POSTER_HEIGHT: f32 = 264.0;
const POSTER_RADIUS: f32 = 10.0;
const POSTER_EDGE: u32 = 420;
const EPISODE_EDGE: u32 = 400;
const PERSON_EDGE: u32 = 180;
const AVATAR_SIZE: f32 = 76.0;
const ROUND_BUTTON: f32 = 40.0;
const WASH_HEIGHT: f32 = 360.0;
const WASH_ALPHA: f32 = 0.5;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const PALETTE_EDGE: u32 = 300;

/// One-shot navigation hint telling the next `DetailView` opened for `series_id` to select
/// the right season, highlight `episode_id`, and scroll it into view.
#[derive(Clone, Debug)]
struct PendingEpisode {
    series_id: String,
    episode_id: String,
    season_id: Option<String>,
    season_number: Option<u32>,
}

impl Global for PendingEpisode {}

/// Queues a target episode for the next `DetailView` opened for `series_id`.
pub fn set_pending_episode(
    series_id: String,
    episode_id: String,
    season_id: Option<String>,
    season_number: Option<u32>,
    cx: &mut App,
) {
    cx.set_global(PendingEpisode {
        series_id,
        episode_id,
        season_id,
        season_number,
    });
}

fn take_pending_episode(series_id: &str, cx: &mut App) -> Option<PendingEpisode> {
    let matches = cx
        .try_global::<PendingEpisode>()
        .is_some_and(|pending| return pending.series_id == series_id);
    if !matches {
        return None;
    }
    return Some(cx.remove_global::<PendingEpisode>());
}

pub enum DetailEvent {
    Dropdown(Entity<DropdownView>),
}

impl EventEmitter<DetailEvent> for DetailView {}

enum Load {
    Loading,
    Failed(String),
    Ready(Box<ItemDetail>),
}

enum EpisodesLoad {
    Idle,
    Loading,
    Failed(String),
    Ready(Vec<Episode>),
}

pub struct DetailView {
    session: Session,
    item_id: String,
    kind: DetailKind,
    load: Load,
    tint: Option<CoverPalette>,
    scrollbar: Entity<Scrollbar>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    // Movie track selection
    audio_index: Option<i32>,
    subtitle_index: Option<i32>,
    // Series season/episode state
    seasons: Vec<Season>,
    selected_season: Option<String>,
    episodes: EpisodesLoad,
    episodes_gen: u64,
    next_up: Option<Item>,
    target_episode_id: Option<String>,
    target_season_id: Option<String>,
    target_season_number: Option<u32>,
    scroll_to_target: bool,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    episode_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

impl Focusable for DetailView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl DetailView {
    pub fn new(
        session: Session,
        item_id: String,
        kind: DetailKind,
        cx: &mut Context<Self>,
    ) -> Self {
        let pending = if kind == DetailKind::Series {
            take_pending_episode(&item_id, cx)
        } else {
            None
        };
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let mut this = Self {
            session,
            item_id,
            kind,
            load: Load::Loading,
            tint: None,
            scrollbar,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            audio_index: None,
            subtitle_index: None,
            seasons: Vec::new(),
            selected_season: None,
            episodes: EpisodesLoad::Idle,
            episodes_gen: 0,
            next_up: None,
            target_episode_id: pending.as_ref().map(|p| return p.episode_id.clone()),
            target_season_id: pending.as_ref().and_then(|p| return p.season_id.clone()),
            target_season_number: pending.as_ref().and_then(|p| return p.season_number),
            scroll_to_target: false,
            scroller_bounds: Rc::new(Cell::new(None)),
            episode_bounds: Rc::new(RefCell::new(HashMap::new())),
        };
        this.fetch(cx);
        return this;
    }

    pub fn item_id(&self) -> &str {
        return &self.item_id;
    }

    /// Selects the target season (if loaded), highlights `episode_id`, and scrolls it into
    /// view once its bounds are measured. Used when a notification is clicked while this show
    /// is already open.
    pub fn focus_episode(
        &mut self,
        episode_id: String,
        season_id: Option<String>,
        season_number: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.target_episode_id = Some(episode_id.clone());
        self.target_season_id = season_id;
        self.target_season_number = season_number;
        if let Some(target_season) = self.target_season_match() {
            if self.selected_season.as_deref() == Some(target_season.as_str()) {
                if let EpisodesLoad::Ready(list) = &self.episodes
                    && list.iter().any(|ep| return ep.item.id == episode_id)
                {
                    self.scroll_to_target = true;
                }
            } else {
                self.select_season(target_season, cx);
            }
        } else if let EpisodesLoad::Ready(list) = &self.episodes
            && list.iter().any(|ep| return ep.item.id == episode_id)
        {
            self.scroll_to_target = true;
        }
        cx.notify();
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        self.tint = None;
        self.seasons.clear();
        self.selected_season = None;
        self.episodes = EpisodesLoad::Idle;
        self.next_up = None;
        let session = self.session.clone();
        let item_id = self.item_id.clone();
        let kind = self.kind;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let detail = match jellyfin::item_detail(&session, &item_id) {
                        Ok(detail) => detail,
                        Err(err) => return Err(err),
                    };
                    if kind == DetailKind::Series {
                        let seasons = jellyfin::seasons(&session, &item_id).unwrap_or_default();
                        let next_up = jellyfin::next_up(&session, &item_id).unwrap_or_default();
                        return Ok((detail, seasons, next_up));
                    }
                    return Ok((detail, Vec::new(), None));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (detail, seasons, next_up) = match read {
                    Ok(value) => value,
                    Err(err) => {
                        this.load = Load::Failed(err.to_string());
                        cx.notify();
                        return;
                    }
                };
                this.audio_index = detail
                    .audio_tracks
                    .iter()
                    .find(|track| return track.is_default)
                    .or_else(|| return detail.audio_tracks.first())
                    .map(|track| return track.index);
                this.subtitle_index = detail
                    .subtitle_tracks
                    .iter()
                    .find(|track| return track.is_default)
                    .map(|track| return track.index);
                this.seasons = seasons;
                this.next_up = next_up;
                this.load = Load::Ready(Box::new(detail));
                this.sample_tint(cx);
                if this.kind == DetailKind::Series && !this.seasons.is_empty() {
                    let pick_id = this.initial_season_id();
                    if let Some(season_id) = pick_id {
                        this.select_season(season_id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn target_season_match(&self) -> Option<String> {
        if let Some(target_id) = &self.target_season_id
            && self.seasons.iter().any(|season| return &season.id == target_id)
        {
            return Some(target_id.clone());
        }
        if let Some(target_num) = self.target_season_number
            && let Some(matched) = self
                .seasons
                .iter()
                .find(|season| return season.index_number == Some(target_num))
        {
            return Some(matched.id.clone());
        }
        return None;
    }

    fn initial_season_id(&self) -> Option<String> {
        if let Some(target) = self.target_season_match() {
            return Some(target);
        }
        if let Some(next_season) = self.next_up.as_ref().and_then(|item| return item.season)
            && let Some(matched) = self
                .seasons
                .iter()
                .find(|season| return season.index_number == Some(next_season))
        {
            return Some(matched.id.clone());
        }
        return self.seasons.first().map(|season| return season.id.clone());
    }

    fn select_season(&mut self, season_id: String, cx: &mut Context<Self>) {
        if self.selected_season.as_deref() == Some(season_id.as_str())
            && !matches!(self.episodes, EpisodesLoad::Idle)
        {
            return;
        }
        self.selected_season = Some(season_id.clone());
        self.episodes = EpisodesLoad::Loading;
        self.episode_bounds.borrow_mut().clear();
        self.scroll_to_target = false;
        self.episodes_gen = self.episodes_gen.wrapping_add(1);
        let generation = self.episodes_gen;
        let session = self.session.clone();
        let series_id = self.item_id.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::episodes(&session, &series_id, &season_id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.episodes_gen != generation {
                    return;
                }
                this.episodes = match read {
                    Ok(list) => {
                        if let Some(target_id) = &this.target_episode_id
                            && list.iter().any(|ep| return &ep.item.id == target_id)
                        {
                            this.scroll_to_target = true;
                        }
                        EpisodesLoad::Ready(list)
                    }
                    Err(err) => EpisodesLoad::Failed(err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn sample_tint(&self, cx: &mut Context<Self>) {
        let Load::Ready(detail) = &self.load else {
            return;
        };
        let Some(url) = jellyfin::cover(&self.session, &detail.item, PALETTE_EDGE) else {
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
                [0.45, 0.70],
            );
            blobs += 1;
        }
        if let Some(secondary) = palette.secondary {
            wash = wash.blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..secondary
                },
                [0.65, 0.05],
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

    fn play_request_for(&self, item: &Item, from_start: bool) -> views::playback::PlayRequest {
        if self.kind == DetailKind::Series {
            let series_name = match &self.load {
                Load::Ready(detail) => detail.item.name.clone(),
                _ => item.series.clone().unwrap_or_default(),
            };
            let start_from_first = from_start && item.kind == jellyfin::Kind::Series;
            return views::playback::PlayRequest {
                initial: item.clone(),
                from_start,
                context: views::playback::QueueContext::Series {
                    series_id: self.item_id.clone(),
                    series_name,
                    start_from_first,
                },
            };
        }
        // Single movie from movie detail screen -> no other items queued.
        return views::playback::PlayRequest::single(item.clone(), from_start);
    }

    fn open_dropdown_for(
        &self,
        item: &Item,
        _to: Destination,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let on_act = Rc::new(move |act: Act, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| {
                this.act(act, cx);
            });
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
            return DropdownView::new(position, rows, session, item_id, cx).with_tiles(tiles);
        });
        cx.emit(DetailEvent::Dropdown(dropdown));
    }

    fn open_audio_menu(&self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Load::Ready(detail) = &self.load else {
            return;
        };
        let mut rows = Vec::new();
        for track in &detail.audio_tracks {
            let weak = cx.weak_entity();
            let index = track.index;
            let icon = match self.audio_index == Some(index) {
                true => Some("icons/check.svg"),
                false => None,
            };
            rows.push(Row::act(track.label.clone(), icon, move |cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.audio_index = Some(index);
                    cx.notify();
                });
            }));
        }
        let dropdown = cx.new(|cx| return DropdownView::menu(position, rows, cx));
        cx.emit(DetailEvent::Dropdown(dropdown));
    }

    fn open_subtitle_menu(&self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Load::Ready(detail) = &self.load else {
            return;
        };
        let mut rows = Vec::new();
        let weak_off = cx.weak_entity();
        rows.push(Row::act(
            t!("detail-subtitles-off"),
            match self.subtitle_index.is_none() {
                true => Some("icons/check.svg"),
                false => None,
            },
            move |cx: &mut App| {
                let _ = weak_off.update(cx, |this, cx| {
                    this.subtitle_index = None;
                    cx.notify();
                });
            },
        ));
        for track in &detail.subtitle_tracks {
            let weak = cx.weak_entity();
            let index = track.index;
            let icon = match self.subtitle_index == Some(index) {
                true => Some("icons/check.svg"),
                false => None,
            };
            rows.push(Row::act(track.label.clone(), icon, move |cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.subtitle_index = Some(index);
                    cx.notify();
                });
            }));
        }
        let dropdown = cx.new(|cx| return DropdownView::menu(position, rows, cx));
        cx.emit(DetailEvent::Dropdown(dropdown));
    }

    fn state_of(&self, id: &str, read: impl Fn(&Item) -> bool) -> Option<bool> {
        if let Load::Ready(detail) = &self.load
            && detail.item.id == id
        {
            return Some(read(&detail.item));
        }
        if let EpisodesLoad::Ready(list) = &self.episodes
            && let Some(ep) = list.iter().find(|ep| return ep.item.id == id)
        {
            return Some(read(&ep.item));
        }
        return None;
    }

    fn apply_state(&mut self, id: &str, apply: &dyn Fn(&mut Item), cx: &mut Context<Self>) {
        if let Load::Ready(detail) = &mut self.load
            && detail.item.id == id
        {
            apply(&mut detail.item);
        }
        if let Some(next) = &mut self.next_up
            && next.id == id
        {
            apply(next);
        }
        if let EpisodesLoad::Ready(list) = &mut self.episodes {
            for ep in list {
                if ep.item.id == id {
                    apply(&mut ep.item);
                }
            }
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
                let is_root = id == self.item_id;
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
                                if is_root {
                                    this.fetch(cx);
                                } else {
                                    this.apply_state(
                                        &id,
                                        &|into| {
                                            *into = item.clone();
                                        },
                                        cx,
                                    );
                                }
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

    fn meta_line(&self, detail: &ItemDetail) -> String {
        let item = &detail.item;
        let mut parts: Vec<String> = Vec::new();
        match self.kind {
            DetailKind::Movie => {
                if let Some(year) = item.year {
                    parts.push(year.to_string());
                }
                if let Some(runtime) = item.runtime {
                    parts.push(ui::runtime(runtime).to_string());
                }
            }
            DetailKind::Series => {
                if item.children > 0 {
                    parts.push(t!("card-seasons", count = item.children).to_string());
                }
                if detail.episode_count > 0 {
                    parts.push(
                        t!("detail-episodes-count", count = detail.episode_count).to_string(),
                    );
                }
            }
        }
        if !item.genres.is_empty() {
            parts.push(item.genres.join(", "));
        }
        return parts.join(" · ");
    }

    fn primary_action(&self, detail: &ItemDetail) -> (SharedString, Option<Item>) {
        return match self.kind {
            DetailKind::Movie => {
                let label = match detail.item.position {
                    Some(pos) => {
                        let clock = ui::clock(pos);
                        t!("detail-resume-at", position = &clock)
                    }
                    None => t!("detail-play"),
                };
                (label, Some(detail.item.clone()))
            }
            DetailKind::Series => match &self.next_up {
                Some(ep) => {
                    let label = match (ep.season, ep.episode) {
                        (Some(season), Some(episode)) if ep.position.is_some() => {
                            t!("detail-resume-episode", season = season, episode = episode)
                        }
                        (Some(season), Some(episode)) => {
                            t!("detail-play-episode", season = season, episode = episode)
                        }
                        _ => t!("detail-play"),
                    };
                    (label, Some(ep.clone()))
                }
                None => (t!("detail-play"), None),
            },
        };
    }

    fn round(id: &'static str, icon: &'static str, name: SharedString, active: bool, theme: &ui::Theme) -> Button {
        return Button::new(id)
            .ghost()
            .h(px(ROUND_BUTTON))
            .w(px(ROUND_BUTTON))
            .rounded(px(ROUND_BUTTON / 2.0))
            .fill(theme.secondary.opacity(0.6), theme.secondary_hover)
            .icon(icon)
            .tint(match active {
                true => theme.primary,
                false => theme.foreground,
            })
            .name(name);
    }

    fn badge(label: String, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(theme.border)
            .text_size(theme.text(Text::Small))
            .text_color(theme.muted_foreground)
            .child(label);
    }

    fn hero(&self, detail: &ItemDetail, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let item = &detail.item;
        let cover = views::image_quality::cover(&self.session, item, POSTER_EDGE, cx);
        let meta = self.meta_line(detail);
        let (play_label, play_target) = self.primary_action(detail);
        let resumable_movie = self.kind == DetailKind::Movie && item.position.is_some();
        let play_item = play_target.clone();
        let fav_id = item.id.clone();
        let watched_id = item.id.clone();
        let menu_item = item.clone();
        let menu_to = match self.kind {
            DetailKind::Movie => Destination::Watch,
            DetailKind::Series => Destination::Detail {
                id: item.id.clone(),
                kind: DetailKind::Series,
            },
        };

        return div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(HERO_GAP))
            .child(
                div()
                    .flex_none()
                    .w(px(POSTER_WIDTH))
                    .h(px(POSTER_HEIGHT))
                    .rounded(px(POSTER_RADIUS))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(
                        Artwork::new(cover)
                            .size(px(POSTER_WIDTH))
                            .wide(px(POSTER_HEIGHT))
                            .corner_radius(px(POSTER_RADIUS)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(280.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pb(px(6.0))
                    .child(
                        Label::new(item.name.clone())
                            .heading("detail-title", 1)
                            .text_size(theme.text(Text::Display))
                            .font_weight(FontWeight::BOLD),
                    )
                    .when(!meta.is_empty() || !detail.badges.is_empty(), |this| {
                        return this.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .when(!meta.is_empty(), |this| {
                                    return this.child(
                                        Label::new(meta)
                                            .text_size(theme.text(Text::Label))
                                            .text_color(theme.muted_foreground),
                                    );
                                })
                                .children(
                                    detail
                                        .badges
                                        .iter()
                                        .cloned()
                                        .map(|badge| return Self::badge(badge, theme)),
                                ),
                        );
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .pt(px(4.0))
                            .child(
                                Button::new("detail-play")
                                    .primary()
                                    .label(play_label)
                                    .icon("icons/play-filled.svg")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(target) = play_item.clone() {
                                            let req = this.play_request_for(&target, false);
                                            views::playback::launch(req, cx);
                                        }
                                    })),
                            )
                            .when(resumable_movie, |this| {
                                let start_item = item.clone();
                                return this.child(
                                    Button::new("detail-play-start")
                                        .secondary()
                                        .label(t!("detail-play-from-start"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let req = this.play_request_for(&start_item, true);
                                            views::playback::launch(req, cx);
                                        })),
                                );
                            })
                            .child(
                                Self::round(
                                    "detail-favorite",
                                    match item.favorite {
                                        true => "icons/heart-filled.svg",
                                        false => "icons/heart.svg",
                                    },
                                    match item.favorite {
                                        true => t!("action-remove-favorite"),
                                        false => t!("action-add-favorite"),
                                    },
                                    item.favorite,
                                    theme,
                                )
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.act(Act::Favorite(fav_id.clone()), cx);
                                })),
                            )
                            .child(
                                Self::round(
                                    "detail-watched",
                                    "icons/check.svg",
                                    match item.played {
                                        true => t!("action-mark-unwatched"),
                                        false => t!("action-mark-watched"),
                                    },
                                    item.played,
                                    theme,
                                )
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.act(Act::Watched(watched_id.clone()), cx);
                                })),
                            )
                            .child({
                                let trigger: Rc<Cell<Option<Bounds<Pixels>>>> =
                                    Rc::new(Cell::new(None));
                                let read = trigger.clone();
                                dropdown::track_trigger(
                                    &trigger,
                                    Self::round(
                                        "detail-menu",
                                        "icons/ellipsis.svg",
                                        t!("home-more-actions"),
                                        false,
                                        theme,
                                    )
                                    .on_click(cx.listener(move |this, _event, window, cx| {
                                        let at = dropdown::anchor_below(
                                            read.get(),
                                            window.mouse_position(),
                                        );
                                        this.open_dropdown_for(
                                            &menu_item,
                                            menu_to.clone(),
                                            at,
                                            cx,
                                        );
                                    })),
                                )
                            }),
                    ),
            );
    }

    fn movie_body(
        &self,
        detail: &ItemDetail,
        theme: &ui::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let audio_label = detail
            .audio_tracks
            .iter()
            .find(|track| return Some(track.index) == self.audio_index)
            .map(|track| return SharedString::from(track.label.clone()))
            .unwrap_or_default();
        let subtitle_label = detail
            .subtitle_tracks
            .iter()
            .find(|track| return Some(track.index) == self.subtitle_index)
            .map(|track| return SharedString::from(track.label.clone()))
            .unwrap_or_else(|| return t!("detail-subtitles-off"));
        let has_tracks = !detail.audio_tracks.is_empty() || !detail.subtitle_tracks.is_empty();
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .when_some(detail.overview.clone(), |this, overview| {
                return this.child(
                    div()
                        .max_w(px(680.0))
                        .text_size(theme.text(Text::Body))
                        .text_color(theme.foreground.opacity(0.9))
                        .child(overview),
                );
            })
            .when(has_tracks, |this| {
                return this.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(20.0))
                        .when(!detail.audio_tracks.is_empty(), |this| {
                            return this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        Label::new(t!("detail-audio"))
                                            .text_size(theme.text(Text::Label))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child({
                                        let trigger: Rc<Cell<Option<Bounds<Pixels>>>> =
                                            Rc::new(Cell::new(None));
                                        let read = trigger.clone();
                                        dropdown::track_trigger(
                                            &trigger,
                                            Button::new("detail-audio")
                                                .outline()
                                                .label(audio_label)
                                                .trailing("icons/chevron-down.svg")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        let at = dropdown::anchor_below(
                                                            read.get(),
                                                            window.mouse_position(),
                                                        );
                                                        this.open_audio_menu(at, cx);
                                                    },
                                                )),
                                        )
                                    }),
                            );
                        })
                        .when(!detail.subtitle_tracks.is_empty(), |this| {
                            return this.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        Label::new(t!("detail-subtitles"))
                                            .text_size(theme.text(Text::Label))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child({
                                        let trigger: Rc<Cell<Option<Bounds<Pixels>>>> =
                                            Rc::new(Cell::new(None));
                                        let read = trigger.clone();
                                        dropdown::track_trigger(
                                            &trigger,
                                            Button::new("detail-subtitles")
                                                .outline()
                                                .label(subtitle_label)
                                                .trailing("icons/chevron-down.svg")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        let at = dropdown::anchor_below(
                                                            read.get(),
                                                            window.mouse_position(),
                                                        );
                                                        this.open_subtitle_menu(at, cx);
                                                    },
                                                )),
                                        )
                                    }),
                            );
                        }),
                );
            })
            .when(!detail.people.is_empty(), |this| {
                return this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(
                            Label::new(t!("detail-cast"))
                                .heading("detail-cast", 2)
                                .text_size(theme.text(Text::Title))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            div().overflow_hidden().child(
                                ui::RailScroll::open("detail-cast-rail", window, cx)
                                    .surface(
                                        div().flex().gap(px(20.0)).pb(px(6.0)),
                                        "detail-cast-row",
                                        px(0.0),
                                    )
                                    .children(
                                        detail
                                            .people
                                            .iter()
                                            .take(24)
                                            .map(|person| return self.cast_card(person, theme)),
                                    ),
                            ),
                        ),
                );
            });
    }

    fn cast_card(&self, person: &Person, theme: &ui::Theme) -> impl IntoElement {
        let image = jellyfin::person_image(&self.session, person, PERSON_EDGE);
        return div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .w(px(AVATAR_SIZE + 16.0))
            .flex_none()
            .child(
                div()
                    .size(px(AVATAR_SIZE))
                    .rounded(px(AVATAR_SIZE / 2.0))
                    .overflow_hidden()
                    .bg(theme.secondary)
                    .child(
                        Artwork::new(image)
                            .size(px(AVATAR_SIZE))
                            .wide(px(AVATAR_SIZE))
                            .corner_radius(px(AVATAR_SIZE / 2.0)),
                    ),
            )
            .child(
                Label::new(person.name.clone())
                    .text_size(theme.text(Text::Label))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when_some(person.role.clone(), |this, role| {
                return this.child(
                    Label::new(role)
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground)
                        .truncate(),
                );
            });
    }

    fn series_body(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        if self.seasons.is_empty() {
            return div()
                .py(px(32.0))
                .child(Label::new(t!("detail-seasons-empty")).vacant())
                .into_any_element();
        }
        let options: Vec<(usize, SharedString)> = self
            .seasons
            .iter()
            .enumerate()
            .map(|(idx, season)| return (idx, SharedString::from(season.name.clone())))
            .collect();
        let chosen = self
            .selected_season
            .as_deref()
            .and_then(|id| {
                return self.seasons.iter().position(|season| return season.id == id);
            })
            .unwrap_or(0);
        let weak = cx.weak_entity();
        let season_ids: Vec<String> = self
            .seasons
            .iter()
            .map(|season| return season.id.clone())
            .collect();
        let episode_count = match &self.episodes {
            EpisodesLoad::Ready(list) => Some(t!("detail-episodes-count", count = list.len())),
            _ => None,
        };
        let list_body = match &self.episodes {
            EpisodesLoad::Idle | EpisodesLoad::Loading => div()
                .flex()
                .flex_col()
                .gap_3()
                .children((0..4).map(|_| {
                    return Skeleton::new().w_full().h(px(96.0)).rounded(theme.radius);
                }))
                .into_any_element(),
            EpisodesLoad::Failed(err) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .py(px(32.0))
                .child(Label::new(t!("detail-episodes-failed")).vacant())
                .child(
                    Label::new(err.clone())
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element(),
            EpisodesLoad::Ready(list) if list.is_empty() => div()
                .py(px(32.0))
                .child(Label::new(t!("detail-episodes-empty")).vacant())
                .into_any_element(),
            EpisodesLoad::Ready(list) => {
                let highlighted_id = self
                    .target_episode_id
                    .as_deref()
                    .or_else(|| return self.next_up.as_ref().map(|item| return item.id.as_str()));
                let episode_ids: Vec<String> =
                    list.iter().map(|ep| return ep.item.id.clone()).collect();
                let episode_bounds = self.episode_bounds.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        let mut map = episode_bounds.borrow_mut();
                        map.clear();
                        for (id, rect) in episode_ids.iter().zip(bounds) {
                            map.insert(id.clone(), rect);
                        }
                    })
                    .children(list.iter().map(|ep| {
                        let item = &ep.item;
                        let cover = views::image_quality::cover(&self.session, item, EPISODE_EDGE, cx);
                        let mut row = MediaRow::new(
                            format!("detail-ep-{}", item.id),
                            cover,
                            item.name.clone(),
                        )
                        .highlighted(highlighted_id == Some(item.id.as_str()));
                        if let Some(num) = item.episode {
                            row = row.leading_index(num);
                        }
                        if let Some(overview) = &ep.overview {
                            row = row.subtitle(overview.clone());
                        }
                        if let Some(progress) = item.progress() {
                            row = row.progress(progress);
                        }
                        let trailing = if let Some(left) = item.remaining() {
                            let remaining = ui::runtime(left);
                            Some(t!("media-time-left", remaining = &remaining))
                        } else if item.played {
                            Some(t!("detail-watched"))
                        } else {
                            item.runtime.map(ui::runtime)
                        };
                        if let Some(trailing) = trailing {
                            row = row.trailing(trailing);
                        }
                        let play_item = item.clone();
                        let weak_click = weak.clone();
                        row = row.on_click(move |_, cx| {
                            let req = weak_click
                                .update(cx, |this, _| {
                                    return this.play_request_for(&play_item, false);
                                })
                                .unwrap_or_else(|_| {
                                    return views::playback::PlayRequest::single(
                                        play_item.clone(),
                                        false,
                                    );
                                });
                            views::playback::launch(req, cx);
                        });
                        let weak_row = weak.clone();
                        let menu_item = item.clone();
                        row = row.on_context_menu(move |position, _, cx| {
                            let _ = weak_row.update(cx, |this, cx| {
                                this.open_dropdown_for(
                                    &menu_item,
                                    Destination::Watch,
                                    position,
                                    cx,
                                );
                            });
                        });
                        return row;
                    }))
                    .into_any_element()
            }
        };
        return div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(TabBar::segmented(
                        "detail-seasons",
                        options,
                        chosen,
                        move |idx, _, cx| {
                            if let Some(season_id) = season_ids.get(*idx).cloned() {
                                let _ = weak.update(cx, |this, cx| {
                                    this.select_season(season_id, cx);
                                });
                            }
                        },
                    ))
                    .when_some(episode_count, |this, count| {
                        return this.child(
                            Label::new(count)
                                .text_size(theme.text(Text::Label))
                                .text_color(theme.muted_foreground),
                        );
                    }),
            )
            .child(list_body)
            .into_any_element();
    }

    fn skeleton(&self) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(HERO_GAP))
                    .child(
                        Skeleton::new()
                            .w(px(POSTER_WIDTH))
                            .h(px(POSTER_HEIGHT))
                            .rounded(px(POSTER_RADIUS)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(Skeleton::new().w(px(360.0)).h(px(38.0)))
                            .child(Skeleton::new().w(px(240.0)).h(px(16.0)))
                            .child(Skeleton::new().w(px(220.0)).h(px(ROUND_BUTTON))),
                    ),
            )
            .child(Skeleton::new().w(px(560.0)).h(px(64.0)));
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
            .child(Label::new(t!("detail-load-failed")).vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("detail-retry")
                    .ghost()
                    .label(t!("library-retry"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.fetch(cx);
                    })),
            );
    }
}

impl Render for DetailView {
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
        let narrow = f32::from(window.bounds().size.width) < NARROW_WIDTH;
        let head = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let wash_radius = match narrow {
            true => px(0.),
            false => theme.radius,
        };
        let body = match &self.load {
            Load::Loading => self.skeleton().into_any_element(),
            Load::Failed(err) => self.failed(err, cx).into_any_element(),
            Load::Ready(detail) => div()
                .flex()
                .flex_col()
                .gap(px(SECTION_GAP))
                .child(self.hero(detail, &theme, cx))
                .child(match self.kind {
                    DetailKind::Movie => self.movie_body(detail, &theme, window, cx).into_any_element(),
                    DetailKind::Series => self.series_body(&theme, cx).into_any_element(),
                })
                .into_any_element(),
        };
        if self.scroll_to_target
            && let Some(target_id) = self.target_episode_id.clone()
        {
            let scroller_bounds = self.scroller_bounds.clone();
            let episode_bounds = self.episode_bounds.clone();
            let scrollbar = self.scrollbar.clone();
            let entity = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                let (Some(vp), Some(row)) = (
                    scroller_bounds.get(),
                    episode_bounds.borrow().get(&target_id).copied(),
                ) else {
                    return;
                };
                let current_y = f32::from(scrollbar.read(cx).offset()).max(0.0);
                let max_y = f32::from(scrollbar.read(cx).hidden()).max(0.0);
                let target_y = episode_scroll_offset(
                    current_y,
                    f32::from(vp.origin.y),
                    f32::from(vp.size.height),
                    f32::from(row.origin.y),
                    f32::from(row.size.height),
                    max_y,
                );
                let _ = entity.update(cx, |this, _| {
                    this.scroll_to_target = false;
                });
                if (target_y - current_y).abs() > 1.0 {
                    if cx.reduce_motion() {
                        scrollbar.update(cx, |bar, _| {
                            bar.place(px(-target_y));
                        });
                    } else {
                        scrollbar.update(cx, |bar, _| {
                            bar.aim(px(-target_y), window);
                        });
                    }
                }
            });
        }
        let scroller_bounds = self.scroller_bounds.clone();
        return div()
            .id("detail-root")
            .track_focus(&self.focus_handle)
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
                        Scroller::new("detail-scroll", &self.scrollbar)
                            .size_full()
                            .px(px(PANEL_PAD))
                            .pt(px(head))
                            .pb(px(PANEL_PAD))
                            .child(body),
                    ),
            );
    }
}

/// Computes the vertical scroll offset placing an episode row near the upper-middle of the
/// viewport, clamped cleanly to `[0.0, max_y]`.
fn episode_scroll_offset(
    current_y: f32,
    scroller_top: f32,
    scroller_h: f32,
    row_top: f32,
    row_h: f32,
    max_y: f32,
) -> f32 {
    let desired_top = scroller_top + ((scroller_h - row_h) * 0.35).max(PANEL_PAD);
    let delta = row_top - desired_top;
    return (current_y + delta).clamp(0.0, max_y.max(0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_scroll_offset_centers_and_clamps_to_bounds() {
        let target = episode_scroll_offset(0.0, 100.0, 600.0, 900.0, 100.0, 1200.0);
        // desired_top = 100 + 500 * 0.35 = 275; delta = 625
        assert!((target - 625.0).abs() < 1e-3);
        assert_eq!(
            episode_scroll_offset(0.0, 100.0, 600.0, 150.0, 100.0, 1200.0),
            0.0
        );
        assert_eq!(
            episode_scroll_offset(500.0, 100.0, 600.0, 1400.0, 100.0, 900.0),
            900.0
        );
    }
}
