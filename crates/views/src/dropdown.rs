/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FontWeight, Hsla, IntoElement, Pixels, Point,
    Render, SharedString, Window, div, point, prelude::*, px,
};

use jellyfin::Session;
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, Glass as _, Input, Linger, Rising as _};

/// Grace period before closing the collections submenu after the pointer leaves both the trigger
/// row and the submenu safe area, matching `crates/ui/src/menu.rs`.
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

/// One row of the dropdown: an action, a divider rule, or the collections submenu trigger.
pub enum Row {
    /// An action row: label, optional icon path, and click handler.
    Act {
        label: SharedString,
        icon: Option<&'static str>,
        run: Rc<dyn Fn(&mut App)>,
    },
    /// Horizontal separator between action groups.
    Rule,
    /// Trigger row that opens the collections submenu beside the menu.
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

/// Events emitted from the dropdown to the root shell.
pub enum DropdownEvent {
    /// An action ran or the user clicked outside the menu.
    Close,
}

impl EventEmitter<DropdownEvent> for DropdownView {}

/// Context menu rendered at the root overlay layer above page content, with an optional
/// collections submenu beside it.
pub struct DropdownView {
    at: Point<Pixels>,
    rows: Vec<Row>,
    session: Session,
    item: String,
    /// Filters existing collections and supplies the name for creating a new collection.
    filter: Entity<Input>,
    open: bool,
    hover_item: bool,
    hover_panel: bool,
    hover_gen: u64,
    submenu_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Server playlists and whether `item` is currently in each one.
    members: Vec<(jellyfin::Playlist, bool)>,
    fetched: bool,
}

impl DropdownView {
    pub fn new(
        at: Point<Pixels>,
        rows: Vec<Row>,
        session: Session,
        item: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| return Input::new("Filter or new collection", cx));
        // Re-render the dropdown whenever the filter input changes so the collection list and
        // create button stay in sync as the user types.
        cx.observe(&filter, |_this, _input, cx| {
            cx.notify();
        })
        .detach();
        return Self {
            at,
            rows,
            session,
            item,
            filter,
            open: false,
            hover_item: false,
            hover_panel: false,
            hover_gen: 0,
            submenu_bounds: Rc::new(Cell::new(None)),
            members: Vec::new(),
            fetched: false,
        };
    }

    /// Updates hover state for either the trigger row or the submenu safe area. Opens immediately
    /// on hover and closes after `SUBMENU_CLOSE_DELAY` once the pointer leaves both regions
    /// (unless the filter field contains text).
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
                return match cx.update_window(window_handle, |_, window, _| {
                    return match bounds.get() {
                        Some(rect) => rect.contains(&window.mouse_position()),
                        None => false,
                    };
                }) {
                    Ok(val) => val,
                    Err(_) => false,
                };
            });
            let _ = this.update(cx, |this, cx| {
                let has_query = !this.filter.read(cx).text().trim().is_empty();
                if this.hover_gen == generation
                    && !this.hover_item
                    && !this.hover_panel
                    && !has_query
                    && !inside
                    && this.open
                {
                    this.open = false;
                    this.submenu_bounds.set(None);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Computes the visible submenu origin beside the main panel and whether it flipped to the
    /// left side to stay inside the window.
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

    /// Adds or removes `self.item` from `playlist` and closes the menu with a toast.
    fn toggle(&mut self, playlist: &jellyfin::Playlist, held: bool, cx: &mut Context<Self>) {
        let session = self.session.clone();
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
                            true => format!("Removed from {}", playlist.name),
                            false => format!("Added to {}", playlist.name),
                        },
                        cx,
                    ),
                    Err(err) => Toasts::with_detail(
                        Kind::Failed,
                        match held {
                            true => "Failed to remove item from collection",
                            false => "Failed to add item to collection",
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

    /// Creates a new playlist named `name`, adds `self.item` to it, and closes the menu.
    fn create(&mut self, name: SharedString, cx: &mut Context<Self>) {
        let session = self.session.clone();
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
                        Toasts::show(Kind::Success, format!("Added to {}", made.name), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            "Failed to add item to collection",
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
        let theme = *cx.theme();
        if !self.fetched {
            self.fetched = true;
            let session = self.session.clone();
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
                                    let held =
                                        match jellyfin::playlist_entries(&session, &playlist.id) {
                                            Ok(entries) => {
                                                entries.iter().any(|entry| entry.id == held_item)
                                            }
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

        let mut widest: f32 = 0.0;
        for row in &self.rows {
            match row {
                Row::Act { label, .. } => {
                    widest = widest.max(f32::from(ui::text_width(label.clone(), window)));
                }
                Row::Collection => {
                    widest = widest.max(f32::from(ui::text_width(
                        SharedString::from("Add to collection"),
                        window,
                    )));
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
            .map(|row| {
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
                            .label("Add to collection")
                            .icon("icons/list-plus.svg")
                            .font_weight(FontWeight::NORMAL);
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
                            .font_weight(FontWeight::NORMAL);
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
            let no_matches = !query.is_empty() && filtered.is_empty();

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
                            true => "New collection".to_owned(),
                            false => format!("New collection \"{trimmed}\""),
                        })
                        .icon("icons/list-plus.svg")
                        .disabled(trimmed.is_empty())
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
                            .child("No matching collections"),
                    );
                })
                .children(filtered.into_iter().map(|(playlist, held)| {
                    return Button::new(format!("dropdown-playlist-{}", playlist.id))
                        .ghost()
                        .justify_start()
                        .label(match held {
                            true => format!("Remove from {}", playlist.name),
                            false => format!("Add to {}", playlist.name),
                        })
                        .icon(match held {
                            true => "icons/x.svg",
                            false => "icons/list-plus.svg",
                        })
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.toggle(&playlist, held, cx);
                        }));
                }))
                .popover_surface(cx)
                .occlude()
                .rising("collections-rise");

            // Transparent hover wrapper bridging the 4px gap between the main menu and the
            // submenu without occluding clicks outside the visible panel.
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
