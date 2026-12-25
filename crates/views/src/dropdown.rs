/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyDownEvent, Pixels, Point, Render, SharedString, Window, div, point, prelude::*,
    px,
};

use i18n::t;
use jellyfin::Session;
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, Glass as _, Input, Linger, Rising as _};

use crate::nav_keys::{self, NavDirection};

const SUBMENU_CLOSE_DELAY: Duration = Duration::from_millis(160);
const SUBMENU_WIDTH: f32 = 220.0;
const SUBMENU_GAP: f32 = 4.0;
const SUBMENU_PAD_OUTER: f32 = 8.0;
const SUBMENU_PAD_Y: f32 = 8.0;
const WINDOW_MARGIN: f32 = 8.0;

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
    rows: Vec<Row>,
    session: Option<Session>,
    item: String,
    filter: Entity<Input>,
    focus_handle: FocusHandle,
    needs_focus: bool,
    selected: Option<usize>,
    submenu_selected: Option<usize>,
    open: bool,
    hover_item: bool,
    hover_panel: bool,
    hover_gen: u64,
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
        let filter = cx.new(|cx| return Input::new(t!("collection-filter-placeholder"), cx));
        cx.observe(&filter, |this, _input, cx| {
            this.submenu_selected = Some(0);
            cx.notify();
        })
        .detach();
        return Self {
            at,
            rows,
            session: Some(session),
            item,
            filter,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            selected: None,
            submenu_selected: None,
            open: false,
            hover_item: false,
            hover_panel: false,
            hover_gen: 0,
            submenu_bounds: Rc::new(Cell::new(None)),
            members: Vec::new(),
            fetched: false,
        };
    }

    /// Creates a plain dropdown menu without a collections submenu or playlist fetch.
    pub fn menu(at: Point<Pixels>, rows: Vec<Row>, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| return Input::new(t!("collection-filter-placeholder"), cx));
        return Self {
            at,
            rows,
            session: None,
            item: String::new(),
            filter,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
            selected: None,
            submenu_selected: None,
            open: false,
            hover_item: false,
            hover_panel: false,
            hover_gen: 0,
            submenu_bounds: Rc::new(Cell::new(None)),
            members: Vec::new(),
            fetched: true,
        };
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
                    // Only step back to the main menu if the filter field is empty; otherwise let
                    // Left move the text cursor inside the input.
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
    ) -> (Point<Pixels>, bool) {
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
        let top = panel_top.clamp(
            WINDOW_MARGIN,
            (height - 200.0 - WINDOW_MARGIN).max(WINDOW_MARGIN),
        );
        return (point(px(left), px(top)), flip_left);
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
        let panel_w: f32 = f32::max(230.0, widest + 56.0);
        let panel_h: f32 = 12.0
            + acts as f32 * (f32::from(theme.metrics.control) + 2.0)
            + rules as f32 * 9.0
            + (acts.saturating_sub(1) as f32) * 2.0;
        let size = window.bounds().size;
        let width: f32 = f32::from(size.width);
        let height: f32 = f32::from(size.height);
        let left = f32::from(self.at.x).clamp(
            WINDOW_MARGIN,
            (width - panel_w - WINDOW_MARGIN).max(WINDOW_MARGIN),
        );
        let top = f32::from(self.at.y).clamp(
            WINDOW_MARGIN,
            (height - panel_h - WINDOW_MARGIN).max(WINDOW_MARGIN),
        );

        let rows: Vec<gpui::AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(idx, row)| {
                let is_selected = self.selected == Some(idx);
                return match row {
                    Row::Rule => div()
                        .h(px(1.))
                        .mx(px(6.))
                        .my(px(4.))
                        .bg(Hsla::white().opacity(0.1))
                        .into_any_element(),
                    Row::Collection => {
                        let button = Button::new("dropdown-collections")
                            .ghost()
                            .justify_start()
                            .label(t!("collection-add"))
                            .icon("icons/list-plus.svg")
                            .font_weight(FontWeight::NORMAL)
                            .when(is_selected, |button| {
                                return button.fill(theme.secondary_active, theme.secondary_hover);
                            })
                            .on_click(cx.listener(|this, _event, window, cx| {
                                this.open_submenu_keyboard(window, cx);
                            }));
                        div()
                            .id("dropdown-collections-hover")
                            .flex()
                            .flex_col()
                            .on_hover(cx.listener(|this, hovered, window, cx| {
                                this.set_hover(HoverPart::Item, *hovered, window, cx);
                            }))
                            .child(button)
                            .into_any_element()
                    }
                    Row::Act { label, icon, run } => {
                        let run = run.clone();
                        let mut button = Button::new(format!("dropdown-{}", label))
                            .ghost()
                            .justify_start()
                            .label(label.clone())
                            .font_weight(FontWeight::NORMAL)
                            .when(is_selected, |button| {
                                return button.fill(theme.secondary_active, theme.secondary_hover);
                            });
                        if let Some(icon) = *icon {
                            button = button.icon(icon);
                        }
                        button
                            .on_click(cx.listener(move |_this, _event, _window, cx| {
                                (run)(cx);
                                cx.emit(DropdownEvent::Close);
                            }))
                            .into_any_element()
                    }
                };
            })
            .collect();

        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(panel_w))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .rounded(theme.radius)
            .border_1()
            .border_color(Hsla::white().opacity(0.1))
            .shadow_lg()
            .children(rows)
            .popover_surface(cx)
            .occlude()
            .rising("dropdown-rise");

        let turn = u64::from(f32::from(self.at.x).to_bits()) << 32
            | u64::from(f32::from(self.at.y).to_bits());
        let panel = Linger::new("dropdown-linger", div().relative().child(panel)).turn(turn);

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

            let (at, flip_left) = self.collections_at(left, top, panel_w, window);
            let pad_left = match flip_left {
                true => SUBMENU_PAD_OUTER,
                false => SUBMENU_GAP,
            };
            let pad_right = match flip_left {
                true => SUBMENU_GAP,
                false => SUBMENU_PAD_OUTER,
            };

            let submenu_panel = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w(px(SUBMENU_WIDTH))
                .p(px(6.))
                .rounded(theme.radius)
                .border_1()
                .border_color(Hsla::white().opacity(0.1))
                .shadow_lg()
                .child(div().p(px(4.)).child(self.filter.clone()))
                .child(
                    Button::new("dropdown-new-collection")
                        .ghost()
                        .justify_start()
                        .label(match trimmed.is_empty() {
                            true => t!("collection-new"),
                            false => t!("collection-new-named", name = trimmed.as_str()),
                        })
                        .icon("icons/list-plus.svg")
                        .disabled(trimmed.is_empty())
                        .when(create_selected, |button| {
                            return button.fill(theme.secondary_active, theme.secondary_hover);
                        })
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            let raw = this.filter.read(cx).text();
                            let trimmed = raw.trim();
                            if trimmed.is_empty() {
                                return;
                            }
                            let name = SharedString::from(trimmed.to_owned());
                            this.create(name, cx);
                        })),
                )
                .when(no_matches, |this| {
                    return this.child(
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(t!("collection-no-matches")),
                    );
                })
                .children(
                    filtered
                        .into_iter()
                        .enumerate()
                        .map(|(i, (playlist, held))| {
                            let row_selected = active_choice == Some(list_offset + i);
                            return Button::new(format!("dropdown-playlist-{}", playlist.id))
                                .ghost()
                                .justify_start()
                                .label(match held {
                                    true => t!("collection-remove-from", name = &playlist.name),
                                    false => t!("collection-add-to", name = &playlist.name),
                                })
                                .icon(match held {
                                    true => "icons/x.svg",
                                    false => "icons/list-plus.svg",
                                })
                                .when(row_selected, |button| {
                                    return button
                                        .fill(theme.secondary_active, theme.secondary_hover);
                                })
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.toggle(&playlist, held, cx);
                                }));
                        }),
                )
                .popover_surface(cx)
                .occlude()
                .rising("collections-rise");

            let safe_area = div()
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
                .child(submenu_panel);

            let bounds_cell = self.submenu_bounds.clone();
            return Linger::new(
                "collections-linger",
                div()
                    .relative()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        let combined = bounds
                            .into_iter()
                            .reduce(|one, other| return one.union(&other));
                        bounds_cell.set(combined);
                    })
                    .child(safe_area),
            )
            .turn(turn);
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
                    .on_click(cx.listener(|_this, _event, _window, cx| {
                        cx.emit(DropdownEvent::Close);
                    })),
            )
            .child(panel)
            .children(collections);
    }
}
