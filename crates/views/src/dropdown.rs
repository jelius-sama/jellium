/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, MouseButton, Pixels, Point, Render, ScrollHandle, SharedString, Window, div,
    phi, point, prelude::*, px, svg,
};

use i18n::t;
use jellyfin::Session;
use state::toast::{Kind, Toasts};
use ui::{
    ActiveTheme as _, Artwork, Button, Glass as _, Glow, Input, Linger, PRESS_SCALE, Pressing as _,
    Rising as _, Scrollbar, Separator, Text, blurring, glow_fill, popover_fill,
};

use crate::nav_keys::{self, NavDirection};

const SUBMENU_CLOSE_DELAY: Duration = Duration::from_millis(160);
const ITEM_MENU_MIN_WIDTH: f32 = 196.0;
const SUBMENU_WIDTH: f32 = 220.0;
const SUBMENU_MAX_HEIGHT: f32 = 360.0;
const SUBMENU_GAP: f32 = 4.0;
const SUBMENU_TOP: f32 = -14.0;
const SUBMENU_PAD_OUTER: f32 = 8.0;
const SUBMENU_PAD_Y: f32 = 8.0;
const WINDOW_MARGIN: f32 = 8.0;
/// Vertical gap between a dedicated dropdown button and the menu anchored below it.
pub const TRIGGER_GAP: f32 = 4.0;

/// Anchors a dropdown below the bottom-left corner of a trigger button.
pub fn anchor_below(bounds: Option<Bounds<Pixels>>, fallback: Point<Pixels>) -> Point<Pixels> {
    return match bounds {
        Some(rect) => point(rect.origin.x, rect.bottom() + px(TRIGGER_GAP)),
        None => fallback,
    };
}

/// Anchors a dropdown below the bottom-right corner of a trigger button.
/// Pair with [`DropdownView::align_right`].
pub fn anchor_below_right(
    bounds: Option<Bounds<Pixels>>,
    fallback: Point<Pixels>,
) -> Point<Pixels> {
    return match bounds {
        Some(rect) => point(rect.right(), rect.bottom() + px(TRIGGER_GAP)),
        None => fallback,
    };
}

/// Wraps a dropdown trigger button so its painted bounds are recorded in `slot`.
pub fn track_trigger(
    slot: &Rc<Cell<Option<Bounds<Pixels>>>>,
    child: impl IntoElement,
) -> gpui::Div {
    let cell = slot.clone();
    return div()
        .on_children_prepainted(move |bounds, _window, _cx| {
            cell.set(bounds.into_iter().next());
        })
        .child(child);
}
const PLAYLIST_ART_SIZE: f32 = 20.0;
const PLAYLIST_ART_RADIUS: f32 = 4.0;
const PLAYLIST_ART_EDGE: u32 = 80;
const ROW_ICON_SIZE: f32 = 14.0;
const ROW_HEIGHT_EST: f32 = 30.0;
const RULE_HEIGHT_EST: f32 = 9.0;

struct MenuRowSpec {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    leading: Option<gpui::AnyElement>,
    trailing: Option<gpui::AnyElement>,
    selected: bool,
}

#[derive(Clone, Copy)]
enum HoverPart {
    Item,
    Panel,
}

#[derive(Clone)]
enum SubmenuChoice {
    Create(SharedString),
    Toggle {
        playlist: jellyfin::Playlist,
        held: bool,
    },
}

/// Quick-action icon tile rendered in a horizontal strip at the top of an item context menu.
pub struct Tile {
    pub id: &'static str,
    pub icon: &'static str,
    pub tooltip: &'static str,
    pub active: bool,
    pub run: Rc<dyn Fn(&mut App)>,
}

impl Tile {
    pub fn new(
        id: &'static str,
        icon: &'static str,
        tooltip: &'static str,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        return Self {
            id,
            icon,
            tooltip,
            active: false,
            run: Rc::new(run),
        };
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        return self;
    }
}

pub enum Row {
    Act {
        label: SharedString,
        icon: Option<&'static str>,
        run: Rc<dyn Fn(&mut App)>,
    },
    Rule,
    Collection,
}

impl Row {
    pub fn act(
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        return Self::Act {
            label: label.into(),
            icon,
            run: Rc::new(run),
        };
    }

    pub fn rule() -> Self {
        return Self::Rule;
    }
}

pub enum DropdownEvent {
    Close,
}

impl EventEmitter<DropdownEvent> for DropdownView {}

pub struct DropdownView {
    at: Point<Pixels>,
    align_right: bool,
    tiles: Vec<Tile>,
    rows: Vec<Row>,
    session: Option<Session>,
    item: String,
    filter: Entity<Input>,
    submenu_scroll: Entity<Scrollbar>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    selected: Option<usize>,
    submenu_selected: Option<usize>,
    open: bool,
    hover_item: bool,
    hover_panel: bool,
    hover_gen: u64,
    collection_row_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    submenu_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    members: Vec<(jellyfin::Playlist, bool)>,
    fetched: bool,
}

impl Focusable for DropdownView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl DropdownView {
    pub fn new(
        at: Point<Pixels>,
        rows: Vec<Row>,
        session: Session,
        item: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            return Input::new(t!("collection-filter-placeholder"), cx)
                .compact()
                .tucked();
        });
        cx.observe(&filter, |this, _input, cx| {
            this.submenu_selected = Some(0);
            this.submenu_scroll
                .read(cx)
                .scroll()
                .set_offset(point(px(0.), px(0.)));
            cx.notify();
        })
        .detach();
        let me = cx.entity_id();
        let submenu_scroll = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        return Self {
            at,
            align_right: false,
            tiles: Vec::new(),
            rows,
            session: Some(session),
            item,
            filter,
            submenu_scroll,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            selected: None,
            submenu_selected: None,
            open: false,
            hover_item: false,
            hover_panel: false,
            hover_gen: 0,
            collection_row_bounds: Rc::new(Cell::new(None)),
            submenu_bounds: Rc::new(Cell::new(None)),
            members: Vec::new(),
            fetched: false,
        };
    }

    /// Creates a plain dropdown menu without a collections submenu or playlist fetch.
    pub fn menu(at: Point<Pixels>, rows: Vec<Row>, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| {
            return Input::new(t!("collection-filter-placeholder"), cx)
                .compact()
                .tucked();
        });
        let me = cx.entity_id();
        let submenu_scroll = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        return Self {
            at,
            align_right: false,
            tiles: Vec::new(),
            rows,
            session: None,
            item: String::new(),
            filter,
            submenu_scroll,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            selected: None,
            submenu_selected: None,
            open: false,
            hover_item: false,
            hover_panel: false,
            hover_gen: 0,
            collection_row_bounds: Rc::new(Cell::new(None)),
            submenu_bounds: Rc::new(Cell::new(None)),
            members: Vec::new(),
            fetched: true,
        };
    }

    /// Attaches quick-action icon tiles across the top of the menu panel.
    pub fn with_tiles(mut self, tiles: Vec<Tile>) -> Self {
        self.tiles = tiles;
        return self;
    }

    /// Aligns the menu's right edge with `at.x` instead of its left edge.
    pub fn align_right(mut self) -> Self {
        self.align_right = true;
        return self;
    }

    /// Highlights the first interactive row when the menu is opened from the keyboard.
    pub fn select_first(&mut self) {
        self.selected = self
            .rows
            .iter()
            .position(|row| return !matches!(row, Row::Rule));
    }

    fn interactive_indices(&self) -> Vec<usize> {
        return self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| {
                return match row {
                    Row::Rule => None,
                    _ => Some(idx),
                };
            })
            .collect();
    }

    fn step_main(&mut self, delta: isize, cx: &mut Context<Self>) {
        let indices = self.interactive_indices();
        if indices.is_empty() {
            return;
        }
        let next_pos = match self
            .selected
            .and_then(|sel| return indices.iter().position(|&idx| return idx == sel))
        {
            Some(pos) => (pos as isize + delta).rem_euclid(indices.len() as isize) as usize,
            None if delta > 0 => 0,
            None => indices.len() - 1,
        };
        let next_idx = indices[next_pos];
        self.selected = Some(next_idx);
        if !matches!(self.rows.get(next_idx), Some(Row::Collection)) && self.open {
            self.open = false;
            self.submenu_bounds.set(None);
        }
        cx.notify();
    }

    fn submenu_choices(
        &self,
        cx: &App,
    ) -> (String, Vec<(jellyfin::Playlist, bool)>, Vec<SubmenuChoice>) {
        let raw = self.filter.read(cx).text();
        let trimmed = raw.trim().to_owned();
        let query = trimmed.to_lowercase();
        let filtered: Vec<(jellyfin::Playlist, bool)> = self
            .members
            .iter()
            .filter(|(playlist, _)| {
                return query.is_empty() || playlist.name.to_lowercase().contains(&query);
            })
            .cloned()
            .collect();
        let mut choices = Vec::new();
        if !trimmed.is_empty() {
            choices.push(SubmenuChoice::Create(SharedString::from(trimmed.clone())));
        }
        for (playlist, held) in &filtered {
            choices.push(SubmenuChoice::Toggle {
                playlist: playlist.clone(),
                held: *held,
            });
        }
        return (trimmed, filtered, choices);
    }

    fn open_submenu_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        let (_, _, choices) = self.submenu_choices(cx);
        self.submenu_selected = match choices.is_empty() {
            true => None,
            false => Some(0),
        };
        let input_focus = self.filter.read(cx).focus_handle(cx);
        window.defer(cx, move |window, cx| {
            window.focus(&input_focus, cx);
        });
        cx.notify();
    }

    fn on_capture_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform || mods.function {
            return;
        }
        let key = event.keystroke.key.as_str();
        let filter_focused = self.open && self.filter.read(cx).focus_handle(cx).is_focused(window);

        if filter_focused {
            match key {
                "down" | "up" => {
                    let (_, _, choices) = self.submenu_choices(cx);
                    if !choices.is_empty() {
                        let step: isize = match key == "down" {
                            true => 1,
                            false => -1,
                        };
                        let next = match self.submenu_selected {
                            Some(pos) => {
                                let clamped = pos.min(choices.len() - 1);
                                (clamped as isize + step).rem_euclid(choices.len() as isize)
                                    as usize
                            }
                            None if step > 0 => 0,
                            None => choices.len() - 1,
                        };
                        self.submenu_selected = Some(next);
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                "enter" => {
                    let (_, _, choices) = self.submenu_choices(cx);
                    if !choices.is_empty() {
                        let idx = self.submenu_selected.unwrap_or(0).min(choices.len() - 1);
                        match &choices[idx] {
                            SubmenuChoice::Create(name) => self.create(name.clone(), cx),
                            SubmenuChoice::Toggle { playlist, held } => {
                                self.toggle(playlist, *held, cx);
                            }
                        }
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    if self.filter.read(cx).text().is_empty() {
                        self.open = false;
                        self.submenu_selected = None;
                        self.submenu_bounds.set(None);
                        window.focus(&self.focus_handle, cx);
                        cx.notify();
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    return;
                }
                _ => return,
            }
        }

        if let Some(dir) = nav_keys::direction(key, cx) {
            match dir {
                NavDirection::Down => {
                    self.step_main(1, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                NavDirection::Up => {
                    self.step_main(-1, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                NavDirection::Right => {
                    if let Some(idx) = self.selected
                        && matches!(self.rows.get(idx), Some(Row::Collection))
                    {
                        self.open_submenu_keyboard(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }
                NavDirection::Left => {}
            }
            return;
        }

        if key == "enter" {
            let Some(idx) = self.selected else {
                return;
            };
            match self.rows.get(idx) {
                Some(Row::Act { run, .. }) => {
                    let run = run.clone();
                    (run)(cx);
                    cx.emit(DropdownEvent::Close);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                Some(Row::Collection) => {
                    self.open_submenu_keyboard(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }

    fn set_hover(
        &mut self,
        part: HoverPart,
        hovered: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let slot = match part {
            HoverPart::Item => &mut self.hover_item,
            HoverPart::Panel => &mut self.hover_panel,
        };
        if *slot == hovered {
            return;
        }
        *slot = hovered;
        self.hover_gen = self.hover_gen.wrapping_add(1);
        let generation = self.hover_gen;

        if self.hover_item || self.hover_panel {
            if !self.open {
                self.open = true;
                cx.notify();
            }
            return;
        }

        if !self.open {
            return;
        }

        let window_handle = window.window_handle();
        let bounds = self.submenu_bounds.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SUBMENU_CLOSE_DELAY).await;
            let inside = cx.update(|cx| {
                return cx
                    .update_window(window_handle, |_, window, _| {
                        return match bounds.get() {
                            Some(rect) => rect.contains(&window.mouse_position()),
                            None => false,
                        };
                    })
                    .unwrap_or_default();
            });
            let _ = this.update(cx, |this, cx| {
                let has_query = !this.filter.read(cx).text().trim().is_empty();
                let filter_focused = cx
                    .update_window(window_handle, |_, window, cx| {
                        return this.filter.read(cx).focus_handle(cx).is_focused(window);
                    })
                    .unwrap_or_default();
                if this.hover_gen == generation
                    && !this.hover_item
                    && !this.hover_panel
                    && !has_query
                    && !filter_focused
                    && !inside
                    && this.open
                {
                    this.open = false;
                    this.submenu_selected = None;
                    this.submenu_bounds.set(None);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn collections_at(
        &self,
        panel_left: f32,
        panel_top: f32,
        panel_w: f32,
        window: &Window,
    ) -> (Point<Pixels>, bool, f32) {
        let size = window.bounds().size;
        let width: f32 = f32::from(size.width);
        let height: f32 = f32::from(size.height);
        let fits_right =
            panel_left + panel_w + SUBMENU_GAP + SUBMENU_WIDTH + WINDOW_MARGIN <= width;
        let fits_left = panel_left - SUBMENU_GAP - SUBMENU_WIDTH >= WINDOW_MARGIN;
        let flip_left = !fits_right && fits_left;
        let left = match flip_left {
            true => (panel_left - SUBMENU_GAP - SUBMENU_WIDTH).max(WINDOW_MARGIN),
            false => (panel_left + panel_w + SUBMENU_GAP).clamp(
                WINDOW_MARGIN,
                (width - SUBMENU_WIDTH - WINDOW_MARGIN).max(WINDOW_MARGIN),
            ),
        };
        let row_top = match self.collection_row_bounds.get() {
            Some(bounds) => f32::from(bounds.origin.y) + SUBMENU_TOP,
            None => panel_top,
        };
        let max_h = SUBMENU_MAX_HEIGHT.min((height - WINDOW_MARGIN * 2.0).max(120.0));
        let top = row_top.clamp(WINDOW_MARGIN, (height - max_h.min(220.0) - WINDOW_MARGIN).max(WINDOW_MARGIN));
        let clamped_max_h = max_h.min((height - top - WINDOW_MARGIN).max(120.0));
        return (point(px(left), px(top)), flip_left, clamped_max_h);
    }

    fn toggle(&mut self, playlist: &jellyfin::Playlist, held: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let item = self.item.clone();
        let playlist = playlist.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn({
                    let session = session.clone();
                    let playlist = playlist.clone();
                    async move {
                        return match held {
                            true => jellyfin::remove_from_playlist(&session, &playlist.id, &item),
                            false => jellyfin::add_to_playlist(&session, &playlist.id, &item),
                        };
                    }
                })
                .await;
            let _ = this.update(cx, |_this, cx| {
                match answer {
                    Ok(_) => Toasts::show(
                        Kind::Success,
                        match held {
                            true => t!("toast-collection-removed", name = &playlist.name),
                            false => t!("toast-collection-added", name = &playlist.name),
                        },
                        cx,
                    ),
                    Err(err) => Toasts::with_detail(
                        Kind::Failed,
                        match held {
                            true => t!("toast-collection-remove-failed"),
                            false => t!("toast-collection-add-failed"),
                        },
                        err.to_string(),
                        cx,
                    ),
                }
                cx.emit(DropdownEvent::Close);
                cx.notify();
            });
        })
        .detach();
    }

    fn create(&mut self, name: SharedString, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let item = self.item.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn({
                    let session = session.clone();
                    async move {
                        let made = match jellyfin::create_playlist(&session, &name) {
                            Ok(made) => made,
                            Err(err) => return Err(err),
                        };
                        return match jellyfin::add_to_playlist(&session, &made.id, &item) {
                            Ok(_) => Ok(made),
                            Err(err) => Err(err),
                        };
                    }
                })
                .await;
            let _ = this.update(cx, |_this, cx| {
                match answer {
                    Ok(made) => {
                        Toasts::show(
                            Kind::Success,
                            t!("toast-collection-added", name = &made.name),
                            cx,
                        );
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("toast-collection-add-failed"),
                            err.to_string(),
                            cx,
                        );
                    }
                }
                cx.emit(DropdownEvent::Close);
                cx.notify();
            });
        })
        .detach();
    }

    fn menu_row(
        spec: MenuRowSpec,
        theme: ui::Theme,
        tucked: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::Stateful<gpui::Div>, Entity<Glow>) {
        let glow = Glow::keyed(&spec.id, window, cx);
        let level = glow.update(cx, |glow, cx| return glow.level(false, window, cx));
        let rest = spec.selected.then_some(theme.secondary_active);
        let fill = glow_fill(rest, theme.secondary_hover, level);

        let row = div()
            .id(spec.id)
            .relative()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .py_1()
            .rounded(tucked)
            .cursor_pointer()
            .when(spec.selected, |this| {
                return this.bg(theme.secondary_active);
            })
            .when_some(fill, |this, fill| return this.bg(fill))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .when_some(spec.leading, |this, leading| {
                        return this.child(leading);
                    })
                    .when_some(spec.icon, |this, icon| {
                        return this.child(
                            svg()
                                .path(icons::path(icon))
                                .size(px(ROW_ICON_SIZE))
                                .flex_none()
                                .text_color(theme.popover_foreground),
                        );
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(spec.label),
                    ),
            )
            .when_some(spec.trailing, |this, trailing| {
                return this.child(trailing);
            });
        return (row, glow);
    }
}

impl Render for DropdownView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_focus {
            self.needs_focus = false;
            let handle = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }

        let theme = *cx.theme();
        let frosting = blurring(cx);
        let fill = popover_fill(cx);
        let tucked = ui::tucked(theme.radius, window);

        if !self.fetched {
            self.fetched = true;
            if let Some(session) = self.session.clone() {
                let item = self.item.clone();
                cx.spawn(async move |this, cx| {
                    let answer = cx
                        .background_executor()
                        .spawn({
                            let session = session.clone();
                            async move {
                                let mut members = Vec::new();
                                let held_item = item.clone();
                                if let Ok(playlists) = jellyfin::playlists(&session) {
                                    for playlist in playlists {
                                        let held = match jellyfin::playlist_entries(
                                            &session,
                                            &playlist.id,
                                        ) {
                                            Ok(entries) => entries
                                                .iter()
                                                .any(|entry| return entry.id == held_item),
                                            Err(_) => false,
                                        };
                                        members.push((playlist, held));
                                    }
                                }
                                return members;
                            }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.members = answer;
                        cx.notify();
                    });
                })
                .detach();
            }
        }

        let mut widest: f32 = 0.0;
        for row in &self.rows {
            match row {
                Row::Act { label, .. } => {
                    widest = widest.max(f32::from(ui::text_width(label.clone(), window)));
                }
                Row::Collection => {
                    widest = widest.max(f32::from(ui::text_width(t!("collection-add"), window)));
                }
                Row::Rule => {}
            }
        }
        let rules = self
            .rows
            .iter()
            .filter(|row| return matches!(row, Row::Rule))
            .count();
        let acts = self.rows.len() - rules;
        let has_tiles = !self.tiles.is_empty();
        let tiles_h = match has_tiles {
            true => f32::from(theme.metrics.control) + 12.0,
            false => 0.0,
        };
        let panel_w: f32 = f32::max(ITEM_MENU_MIN_WIDTH, widest + 72.0);
        let panel_h: f32 = 10.0
            + tiles_h
            + acts as f32 * (ROW_HEIGHT_EST + 2.0)
            + rules as f32 * RULE_HEIGHT_EST;
        let size = window.bounds().size;
        let width: f32 = f32::from(size.width);
        let height: f32 = f32::from(size.height);
        let raw_left = match self.align_right {
            true => f32::from(self.at.x) - panel_w,
            false => f32::from(self.at.x),
        };
        let left = raw_left.clamp(
            WINDOW_MARGIN,
            (width - panel_w - WINDOW_MARGIN).max(WINDOW_MARGIN),
        );
        let top = f32::from(self.at.y).clamp(
            WINDOW_MARGIN,
            (height - panel_h - WINDOW_MARGIN).max(WINDOW_MARGIN),
        );

        let tile_strip = has_tiles.then(|| {
            let buttons: Vec<gpui::AnyElement> = self
                .tiles
                .iter()
                .map(|tile| {
                    let run = tile.run.clone();
                    let active = tile.active;
                    return Button::new(tile.id)
                        .ghost()
                        .flex_1()
                        .min_w_0()
                        .rounded(tucked)
                        .tooltip_above(tile.tooltip)
                        .toggled(active)
                        .when(active, |button| {
                            return button.fill(theme.secondary_active, theme.secondary_hover);
                        })
                        .tint(match active {
                            true => theme.primary,
                            false => theme.popover_foreground,
                        })
                        .icon(tile.icon)
                        .on_click(cx.listener(move |_this, _event, _window, cx| {
                            (run)(cx);
                            cx.emit(DropdownEvent::Close);
                        }))
                        .into_any_element();
                })
                .collect();
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().flex().flex_row().w_full().gap_1().children(buttons))
                .when(!self.rows.is_empty(), |this| {
                    return this.child(Separator::horizontal().mx_2().my_1());
                });
        });

        let mut rows: Vec<gpui::AnyElement> = Vec::with_capacity(self.rows.len());
        for (idx, row) in self.rows.iter().enumerate() {
            let is_selected = self.selected == Some(idx);
            let row_id = ElementId::Name(SharedString::from(format!("dropdown-row-{idx}")));
            match row {
                Row::Rule => {
                    rows.push(Separator::horizontal().mx_2().my_1().into_any_element());
                }
                Row::Collection => {
                    let chevron = svg()
                        .path(icons::path("icons/chevron-right.svg"))
                        .size(px(ROW_ICON_SIZE))
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        .into_any_element();
                    let (item, glow) = Self::menu_row(
                        MenuRowSpec {
                            id: row_id.clone(),
                            label: t!("collection-add"),
                            icon: Some("icons/list-plus.svg"),
                            leading: None,
                            trailing: Some(chevron),
                            selected: is_selected || self.open,
                        },
                        theme,
                        tucked,
                        window,
                        cx,
                    );
                    let item = item
                        .on_hover(cx.listener(move |this, hovered, window, cx| {
                            glow.update(cx, |glow, cx| {
                                glow.hover(*hovered);
                                cx.notify();
                            });
                            this.set_hover(HoverPart::Item, *hovered, window, cx);
                        }))
                        .on_click(cx.listener(|this, _event, window, cx| {
                            this.open_submenu_keyboard(window, cx);
                        }))
                        .pressing(&row_id, PRESS_SCALE, window, cx);
                    let row_bounds = self.collection_row_bounds.clone();
                    rows.push(
                        div()
                            .on_children_prepainted(move |bounds, _window, _cx| {
                                row_bounds.set(bounds.into_iter().next());
                            })
                            .child(item)
                            .into_any_element(),
                    );
                }
                Row::Act { label, icon, run } => {
                    let run = run.clone();
                    let (item, glow) = Self::menu_row(
                        MenuRowSpec {
                            id: row_id.clone(),
                            label: label.clone(),
                            icon: *icon,
                            leading: None,
                            trailing: None,
                            selected: is_selected,
                        },
                        theme,
                        tucked,
                        window,
                        cx,
                    );
                    let item = item
                        .on_hover(move |hovered, _window, cx| {
                            glow.update(cx, |glow, cx| {
                                glow.hover(*hovered);
                                cx.notify();
                            });
                        })
                        .on_click(cx.listener(move |_this, _event, _window, cx| {
                            (run)(cx);
                            cx.emit(DropdownEvent::Close);
                        }))
                        .pressing(&row_id, PRESS_SCALE, window, cx);
                    rows.push(item.into_any_element());
                }
            }
        }

        let panel_looks = div()
            .flex()
            .flex_col()
            .text_size(theme.text(Text::Body))
            .line_height(phi())
            .gap(px(2.))
            .p_1()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(fill)
            .shadow_md()
            .text_color(theme.popover_foreground)
            .children(tile_strip)
            .children(rows)
            .occlude()
            .rising("dropdown-rise");

        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .when(frosting, |this| {
                return this.frost_under(theme.radius, "dropdown-frost");
            })
            .child(panel_looks);

        let turn = u64::from(f32::from(self.at.x).to_bits()) << 32
            | u64::from(f32::from(self.at.y).to_bits());
        let panel = Linger::new("dropdown-linger", panel).turn(turn);

        let collections = self.open.then(|| {
            let (trimmed, filtered, choices) = self.submenu_choices(cx);
            let no_matches = !trimmed.is_empty() && filtered.is_empty();
            let active_choice = self
                .submenu_selected
                .filter(|_| return !choices.is_empty())
                .map(|pos| return pos.min(choices.len() - 1));
            let create_selected = !trimmed.is_empty() && active_choice == Some(0);
            let list_offset: usize = match trimmed.is_empty() {
                true => 0,
                false => 1,
            };

            let (at, flip_left, max_h) = self.collections_at(left, top, panel_w, window);
            let pad_left = match flip_left {
                true => SUBMENU_PAD_OUTER,
                false => SUBMENU_GAP,
            };
            let pad_right = match flip_left {
                true => SUBMENU_GAP,
                false => SUBMENU_PAD_OUTER,
            };

            let create_id = ElementId::Name(SharedString::from("dropdown-new-collection"));
            let (create_row, create_glow) = Self::menu_row(
                MenuRowSpec {
                    id: create_id.clone(),
                    label: match trimmed.is_empty() {
                        true => t!("collection-new"),
                        false => t!("collection-new-named", name = trimmed.as_str()),
                    },
                    icon: Some("icons/plus.svg"),
                    leading: None,
                    trailing: None,
                    selected: create_selected,
                },
                theme,
                tucked,
                window,
                cx,
            );
            let create_row = create_row
                .on_hover(move |hovered, _window, cx| {
                    create_glow.update(cx, |glow, cx| {
                        glow.hover(*hovered);
                        cx.notify();
                    });
                })
                .on_click(cx.listener(|this, _event, window, cx| {
                    let raw = this.filter.read(cx).text();
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        let input_focus = this.filter.read(cx).focus_handle(cx);
                        window.focus(&input_focus, cx);
                        return;
                    }
                    let name = SharedString::from(trimmed.to_owned());
                    this.create(name, cx);
                }))
                .pressing(&create_id, PRESS_SCALE, window, cx);

            let mut playlist_rows: Vec<gpui::AnyElement> = Vec::with_capacity(filtered.len());
            for (i, (playlist, held)) in filtered.into_iter().enumerate() {
                let row_selected = active_choice == Some(list_offset + i);
                let row_id = ElementId::Name(SharedString::from(format!(
                    "dropdown-playlist-{}",
                    playlist.id
                )));
                let cover = self
                    .session
                    .as_ref()
                    .and_then(|session| {
                        return jellyfin::playlist_cover(session, &playlist, PLAYLIST_ART_EDGE);
                    });
                let leading = Artwork::new(cover)
                    .size(px(PLAYLIST_ART_SIZE))
                    .corner_radius(px(PLAYLIST_ART_RADIUS))
                    .fallback("icons/list-music.svg")
                    .flex_none()
                    .into_any_element();
                let trailing = held.then(|| {
                    return svg()
                        .path(icons::path("icons/check.svg"))
                        .size(px(ROW_ICON_SIZE))
                        .flex_none()
                        .text_color(theme.primary)
                        .into_any_element();
                });
                let (item, glow) = Self::menu_row(
                    MenuRowSpec {
                        id: row_id.clone(),
                        label: SharedString::from(playlist.name.clone()),
                        icon: None,
                        leading: Some(leading),
                        trailing,
                        selected: row_selected,
                    },
                    theme,
                    tucked,
                    window,
                    cx,
                );
                let item = item
                    .on_hover(move |hovered, _window, cx| {
                        glow.update(cx, |glow, cx| {
                            glow.hover(*hovered);
                            cx.notify();
                        });
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.toggle(&playlist, held, cx);
                    }))
                    .pressing(&row_id, PRESS_SCALE, window, cx);
                playlist_rows.push(item.into_any_element());
            }

            let list_body = if no_matches {
                div()
                    .px_3()
                    .py_2()
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground)
                    .child(t!("collection-no-matches"))
                    .into_any_element()
            } else {
                self.submenu_scroll.read(cx).sync();
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("dropdown-playlists-scroll")
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .w_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(self.submenu_scroll.read(cx).scroll())
                            .children(playlist_rows),
                    )
                    .child(self.submenu_scroll.clone())
                    .into_any_element()
            };

            let submenu_looks = div()
                .flex()
                .flex_col()
                .text_size(theme.text(Text::Body))
                .line_height(phi())
                .gap_1()
                .w(px(SUBMENU_WIDTH))
                .max_h(px(max_h))
                .p_1()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .bg(fill)
                .shadow_md()
                .text_color(theme.popover_foreground)
                .child(div().w_full().child(self.filter.clone()))
                .child(create_row)
                .child(Separator::horizontal().mx_2().my_1())
                .child(list_body)
                .occlude()
                .rising("collections-rise");

            let submenu_box = div()
                .relative()
                .w(px(SUBMENU_WIDTH))
                .when(frosting, |this| {
                    return this.frost_under(theme.radius, "collections-frost");
                })
                .child(submenu_looks);

            let bounds_cell = self.submenu_bounds.clone();
            return div()
                .id("dropdown-collections-safe-area")
                .absolute()
                .left(at.x - px(pad_left))
                .top(at.y - px(SUBMENU_PAD_Y))
                .pl(px(pad_left))
                .pr(px(pad_right))
                .pt(px(SUBMENU_PAD_Y))
                .pb(px(SUBMENU_PAD_Y))
                .on_hover(cx.listener(|this, hovered, window, cx| {
                    this.set_hover(HoverPart::Panel, *hovered, window, cx);
                }))
                .child(
                    div()
                        .on_children_prepainted(move |bounds, _window, _cx| {
                            let combined = bounds
                                .into_iter()
                                .reduce(|one, other| return one.union(&other));
                            bounds_cell.set(combined);
                        })
                        .child(Linger::new("collections-linger", submenu_box).turn(turn)),
                );
        });

        return div()
            .id("dropdown-root")
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_capture_key_down))
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .child(
                div()
                    .id("dropdown-shield")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .occlude()
                    .on_click(cx.listener(|_this, _event, _window, cx| {
                        cx.emit(DropdownEvent::Close);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|_this, _event, _window, cx| {
                            cx.stop_propagation();
                            cx.emit(DropdownEvent::Close);
                        }),
                    ),
            )
            .child(panel)
            .children(collections);
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    #[test]
    fn anchor_helpers_place_menu_below_button_edges() {
        let bounds = Bounds::new(point(px(120.0), px(40.0)), size(px(80.0), px(30.0)));
        let fallback = point(px(155.0), px(52.0));

        assert_eq!(
            anchor_below(Some(bounds), fallback),
            point(px(120.0), px(74.0))
        );
        assert_eq!(
            anchor_below_right(Some(bounds), fallback),
            point(px(200.0), px(74.0))
        );
        assert_eq!(anchor_below(None, fallback), fallback);
        assert_eq!(anchor_below_right(None, fallback), fallback);
    }
}
