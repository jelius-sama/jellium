/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, IntoElement, Pixels, Point, Render, ScrollHandle, SharedString, Window, div, point,
    prelude::*, px,
};

use i18n::t;
use jellyfin::{Item, Session};
use router::{Destination, DetailKind};
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, CoverPalette, Label, Scrollbar, Scroller, Skeleton, Text};

use views::cards::{self, Act};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dropdown::DropdownView;
use views::media_row::MediaRow;
use views::pick;

const PANEL_PAD: f32 = 32.0;
const SECTION_GAP: f32 = 22.0;
const TITLE_GAP: f32 = 14.0;
const WASH_HEIGHT: f32 = 300.0;
const WASH_ALPHA: f32 = 0.5;
const PALETTE_EDGE: u32 = 300;
const THUMB_EDGE: u32 = 400;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const PAGE_SIZE: usize = 25;
const RESUME_FETCH: usize = 50;
const LOAD_MORE_MARGIN: f32 = 400.0;

pub enum RecentsEvent {
    Dropdown(Entity<DropdownView>),
}

impl EventEmitter<RecentsEvent> for RecentsView {}

enum Load {
    Loading,
    Failed(String),
    Ready,
}

pub struct RecentsView {
    session: Session,
    load: Load,
    load_gen: u64,
    items: Vec<Item>,
    played_offset: usize,
    played_total: usize,
    has_more: bool,
    loading_more: bool,
    load_more_failed: bool,
    measured_count: Cell<usize>,
    tint: Option<CoverPalette>,
    scrollbar: Entity<Scrollbar>,
    scroller_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus_handle: FocusHandle,
    needs_focus: bool,
}

impl Focusable for RecentsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl RecentsView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let mut this = Self {
            session,
            load: Load::Loading,
            load_gen: 0,
            items: Vec::new(),
            played_offset: 0,
            played_total: 0,
            has_more: false,
            loading_more: false,
            load_more_failed: false,
            measured_count: Cell::new(0),
            tint: None,
            scrollbar,
            scroller_bounds: Rc::new(Cell::new(None)),
            focus_handle: cx.focus_handle(),
            needs_focus: true,
        };
        this.reload(cx);
        return this;
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_gen = self.load_gen.wrapping_add(1);
        let generation = self.load_gen;
        self.load = Load::Loading;
        self.items.clear();
        self.played_offset = 0;
        self.played_total = 0;
        self.has_more = false;
        self.loading_more = false;
        self.load_more_failed = false;
        self.measured_count.set(0);
        self.tint = None;
        self.scrollbar
            .read(cx)
            .scroll()
            .set_offset(point(px(0.0), px(0.0)));

        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    // Jellyfin's Filters parameter uses AND across comma-separated values,
                    // so fetch resumable (started) and played items separately and merge.
                    let played = match jellyfin::played_history(&session, 0, PAGE_SIZE) {
                        Ok(page) => page,
                        Err(err) => return Err(err),
                    };
                    let resume = jellyfin::resume(&session, RESUME_FETCH).unwrap_or_default();
                    return Ok((played, resume));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load_gen != generation {
                    return;
                }
                let (played, resume) = match read {
                    Ok(value) => value,
                    Err(err) => {
                        this.load = Load::Failed(err.to_string());
                        cx.notify();
                        return;
                    }
                };
                let fetched = played.items.len();
                this.played_offset = fetched;
                this.played_total = played.total;
                this.has_more = fetched >= PAGE_SIZE && fetched < played.total;
                this.items = merge_recent_items(Vec::new(), resume, played.items);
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
        let start = self.played_offset;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::played_history(&session, start, PAGE_SIZE);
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
                            t!("recents-load-more-failed"),
                            err.to_string(),
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                };
                let fetched = page.items.len();
                this.played_offset += fetched;
                this.played_total = page.total.max(this.played_offset);
                this.has_more = fetched >= PAGE_SIZE && this.played_offset < this.played_total;
                let existing = std::mem::take(&mut this.items);
                this.items = merge_recent_items(existing, Vec::new(), page.items);
                cx.notify();
            });
        })
        .detach();
    }

    fn sample_tint(&self, cx: &mut Context<Self>) {
        let Some(url) = self
            .items
            .first()
            .and_then(|item| return jellyfin::cover(&self.session, item, PALETTE_EDGE))
        else {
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
        let play_item = item.clone();
        // Recents screen: always queue ONLY the single selected item.
        let on_play: cards::OnPlay = Rc::new(move |from_start, cx| {
            views::playback::launch(
                views::playback::PlayRequest::single(play_item.clone(), from_start),
                cx,
            );
        });
        let tiles = cards::item_tiles(item, on_act.clone());
        let rows = cards::rows_with_play(item, on_play, on_act);
        let session = self.session.clone();
        let item_id = item.id.clone();
        let dropdown = cx.new(|cx| {
            return DropdownView::new(position, rows, session, item_id, cx).with_tiles(tiles);
        });
        cx.emit(RecentsEvent::Dropdown(dropdown));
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

    fn row_for(&self, item: &Item, cx: &mut Context<Self>) -> MediaRow {
        let cover = views::image_quality::cover(&self.session, item, THUMB_EDGE, cx);
        let (title, subtitle) = match item.kind {
            jellyfin::Kind::Episode => {
                let title = item
                    .series
                    .clone()
                    .unwrap_or_else(|| return item.name.clone());
                let subtitle = match (item.season, item.episode) {
                    (Some(season), Some(episode)) => t!(
                        "recents-episode-subtitle",
                        season = season,
                        episode = episode,
                        title = &item.name
                    ),
                    _ => SharedString::from(item.name.clone()),
                };
                (title, subtitle)
            }
            _ => {
                let subtitle = match item.year {
                    Some(year) => t!("recents-movie-year", year = year),
                    None => t!("recents-movie"),
                };
                (item.name.clone(), subtitle)
            }
        };
        let trailing = if let Some(left) = item.remaining() {
            let remaining = ui::runtime(left);
            Some(t!("media-time-left", remaining = &remaining))
        } else if item.played {
            Some(t!("recents-watched"))
        } else {
            item.runtime.map(ui::runtime)
        };
        let detail_to = match item.kind {
            jellyfin::Kind::Episode => Destination::Watch,
            _ => Destination::Detail {
                id: item.id.clone(),
                kind: DetailKind::Movie,
            },
        };
        let mut row = MediaRow::new(format!("recent-{}", item.id), cover, title).subtitle(subtitle);
        if let Some(progress) = item.progress() {
            row = row.progress(progress);
        }
        if let Some(trailing) = trailing {
            row = row.trailing(trailing);
        }
        let click_item = item.clone();
        let click_to = detail_to.clone();
        row = row.on_click(move |_, cx| {
            if click_to == Destination::Watch {
                views::playback::launch(
                    views::playback::PlayRequest::single(click_item.clone(), false),
                    cx,
                );
            } else {
                pick::set(click_to.clone(), click_item.clone(), cx);
                router::navigate(click_to.clone(), cx);
            }
        });
        let play_item = item.clone();
        row = row.play_button(t!("action-play"), move |_, cx| {
            views::playback::launch(
                views::playback::PlayRequest::single(play_item.clone(), false),
                cx,
            );
        });
        let weak = cx.weak_entity();
        let menu_item = item.clone();
        row = row.on_context_menu(move |position, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_dropdown_for(&menu_item, detail_to.clone(), position, cx);
            });
        });
        return row;
    }

    fn header(&self, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .flex()
            .items_baseline()
            .gap(px(TITLE_GAP))
            .child(
                Label::new(t!("recents-title"))
                    .heading("recents-title", 1)
                    .text_size(theme.text(Text::Display))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                Label::new(t!("recents-subtitle"))
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            );
    }

    fn body(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.items.is_empty() {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .py(px(64.0))
                .child(Label::new(t!("recents-empty")).vacant())
                .into_any_element();
        }
        let today = current_utc_day();
        let groups = group_by_day(&self.items, today);
        let mut column = div().flex().flex_col().gap(px(SECTION_GAP));
        for (label, indices) in groups {
            let rows: Vec<MediaRow> = indices
                .into_iter()
                .map(|idx| return self.row_for(&self.items[idx], cx))
                .collect();
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        Label::new(label)
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(div().flex().flex_col().gap(px(6.0)).children(rows)),
            );
        }
        if self.loading_more {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children((0..2).map(|_| {
                        return Skeleton::new().w_full().h(px(96.0)).rounded(theme.radius);
                    })),
            );
        } else if self.load_more_failed {
            column = column.child(
                div()
                    .flex()
                    .justify_center()
                    .py(px(16.0))
                    .child(
                        Button::new("recents-load-more-retry")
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

    fn skeleton(&self, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Skeleton::new().w(px(120.0)).h(px(22.0)))
            .children((0..5).map(|_| {
                return Skeleton::new().w_full().h(px(96.0)).rounded(theme.radius);
            }));
    }

    fn failed(&self, err: &str, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .py(px(64.0))
            .gap_3()
            .child(Label::new(t!("recents-load-failed")).vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("recents-retry")
                    .ghost()
                    .label(t!("library-retry"))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.reload(cx);
                    })),
            );
    }
}

fn merge_recent_items(existing: Vec<Item>, resume: Vec<Item>, played: Vec<Item>) -> Vec<Item> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Item> = Vec::new();
    for item in existing.into_iter().chain(resume).chain(played) {
        if seen.insert(item.id.clone()) {
            out.push(item);
        }
    }
    out.sort_by(|a, b| return b.last_played.cmp(&a.last_played));
    return out;
}

fn should_load_more(offset: f32, hidden: f32) -> bool {
    return hidden <= 0.0 || (hidden - offset) <= LOAD_MORE_MARGIN;
}

fn current_utc_day() -> i64 {
    let secs = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(_) => 0,
    };
    return secs.div_euclid(86_400);
}

/// Converts a Gregorian calendar date to days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146_097 + doe as i64 - 719_468;
}

fn parse_day(iso: &str) -> Option<(String, i64)> {
    let date = match iso.get(..10) {
        Some(date) => date,
        None => return None,
    };
    let mut parts = date.split('-');
    let year: i64 = match parts.next().and_then(|s| return s.parse().ok()) {
        Some(year) => year,
        None => return None,
    };
    let month: u32 = match parts.next().and_then(|s| return s.parse().ok()) {
        Some(month) => month,
        None => return None,
    };
    let day: u32 = match parts.next().and_then(|s| return s.parse().ok()) {
        Some(day) => day,
        None => return None,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    return Some((date.to_owned(), days_from_civil(year, month, day)));
}

fn day_label(iso: Option<&str>, today: i64) -> SharedString {
    let Some(iso) = iso else {
        return t!("recents-earlier");
    };
    let Some((date, day)) = parse_day(iso) else {
        return t!("recents-earlier");
    };
    if day == today {
        return t!("recents-today");
    }
    if day == today - 1 {
        return t!("recents-yesterday");
    }
    return SharedString::from(date);
}

fn group_by_day(items: &[Item], today: i64) -> Vec<(SharedString, Vec<usize>)> {
    let mut groups: Vec<(SharedString, Vec<usize>)> = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let label = day_label(item.last_played.as_deref(), today);
        if let Some((last_label, indices)) = groups.last_mut()
            && *last_label == label
        {
            indices.push(idx);
        } else {
            groups.push((label, vec![idx]));
        }
    }
    return groups;
}

impl Render for RecentsView {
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
            Load::Loading => self.skeleton(&theme).into_any_element(),
            Load::Failed(err) => self.failed(err, &theme, cx).into_any_element(),
            Load::Ready => self.body(&theme, cx),
        };
        let scroller_bounds = self.scroller_bounds.clone();
        if matches!(self.load, Load::Ready) {
            self.measured_count.set(self.items.len());
        }
        return div()
            .id("recents-root")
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
                        Scroller::new("recents-scroll", &self.scrollbar)
                            .size_full()
                            .px(px(PANEL_PAD))
                            .pt(px(head))
                            .pb(px(PANEL_PAD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(SECTION_GAP))
                                    .child(self.header(&theme))
                                    .child(body),
                            ),
                    ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str, last_played: Option<&str>) -> Item {
        return Item {
            id: id.into(),
            name: id.into(),
            kind: jellyfin::Kind::Movie,
            year: Some(2024),
            genres: vec![],
            runtime: None,
            position: None,
            played: true,
            played_percentage: None,
            favorite: false,
            series: None,
            season: None,
            episode: None,
            children: 0,
            cover: None,
            entry: None,
            last_played: last_played.map(str::to_owned),
        };
    }

    #[test]
    fn groups_items_by_day_labels() {
        let today = days_from_civil(2026, 12, 24);
        let items = vec![
            sample_item("a", Some("2026-12-24T18:00:00Z")),
            sample_item("b", Some("2026-12-24T09:00:00Z")),
            sample_item("c", Some("2026-12-23T22:00:00Z")),
            sample_item("d", Some("2026-12-20T12:00:00Z")),
            sample_item("e", None),
        ];
        let groups = group_by_day(&items, today);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].0.as_ref(), "Today");
        assert_eq!(groups[0].1, vec![0, 1]);
        assert_eq!(groups[1].0.as_ref(), "Yesterday");
        assert_eq!(groups[1].1, vec![2]);
        assert_eq!(groups[2].0.as_ref(), "2026-12-20");
        assert_eq!(groups[3].0.as_ref(), "Earlier");
    }

    #[test]
    fn merges_and_sorts_recents_without_duplicates() {
        let merged = merge_recent_items(
            vec![],
            vec![
                sample_item("r1", Some("2026-12-24T19:00:00Z")),
                sample_item("dup", Some("2026-12-24T10:00:00Z")),
            ],
            vec![
                sample_item("p1", Some("2026-12-24T15:00:00Z")),
                sample_item("dup", Some("2026-12-24T10:00:00Z")),
            ],
        );
        let ids: Vec<&str> = merged.iter().map(|i| return i.id.as_str()).collect();
        assert_eq!(ids, vec!["r1", "p1", "dup"]);
    }
}
