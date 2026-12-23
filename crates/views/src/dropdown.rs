/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, Context, Entity, EventEmitter, FontWeight, Hsla, IntoElement, Pixels, Point, Render,
    SharedString, Window, div, point, prelude::*, px,
};

use jellyfin::Session;
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, Glass as _, Input, Linger, Rising as _};

/// One row of the dropdown: an act, the rule that separates two groups of them, or the
/// entry that opens the collections.
pub enum Row {
    /// An act: the name it carries, the icon before it, and what it runs.
    Act {
        label: SharedString,
        icon: Option<&'static str>,
        run: Rc<dyn Fn(&mut App)>,
    },
    /// The rule between two groups of acts.
    Rule,
    /// The entry that opens the collections beside the menu.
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

/// What the dropdown tells the shell holding it.
pub enum DropdownEvent {
    /// The row ran or the pointer went outside it, so the dropdown closes.
    Close,
}

impl EventEmitter<DropdownEvent> for DropdownView {}

/// The menu a card's right button or the hero's more button opens: the rows laid out in a
/// frosted panel at the place the pointer stands, over a shield that takes the click away
/// and closes it, and the collections laid out beside it once the menu's collection entry
/// opens them. The panel rises in the way the design's menus rise and lingers out when the
/// shell stops drawing it. The shell draws it at the window's foot, the way it draws the
/// toast stack, so the panel stands over whatever opened it.
pub struct DropdownView {
    at: Point<Pixels>,
    rows: Vec<Row>,
    /// The session and the item the collections acts on.
    session: Session,
    item: String,
    /// The name a new collection takes, read when the row runs.
    filter: Entity<Input>,
    /// Whether the collections stand beside the menu, stood up by the pointer resting on
    /// the entry and taken away by a click away or the escape key.
    open: bool,
    /// The collections the server holds, and whether the item rests in each of them,
    /// fetched once the panel stands.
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
        let filter = cx.new(|cx| return Input::new("New collection name", cx));
        return Self {
            at,
            rows,
            session,
            item,
            filter,
            open: false,
            members: Vec::new(),
            fetched: false,
        };
    }

    /// The place the collections stand: beside the menu, clamped into the window like the
    /// menu itself.
    fn collections_at(&self, panel_w: f32, window: &Window) -> Point<Pixels> {
        let size = window.bounds().size;
        let width: f32 = f32::from(size.width);
        let height: f32 = f32::from(size.height);
        let left = f32::from(self.at.x) + panel_w;
        let left = left.clamp(8.0, (width - 220.0 - 8.0).max(8.0));
        let top = f32::from(self.at.y).clamp(8.0, (height - 200.0 - 8.0).max(8.0));
        return point(px(left), px(top));
    }

    /// Adds the item to a collection or takes it out, the way the row's state reads, and
    /// closes the menu over the notice.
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
                            true => {
                                jellyfin::remove_from_playlist(&session, &playlist.id, &item)
                            }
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
                            true => "The collection did not let the item go",
                            false => "The collection did not take the item",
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

    /// Makes a collection of the name and puts the item in it, the way the menu's entry
    /// promises.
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
                    Ok(made) => Toasts::show(
                        Kind::Success,
                        format!("Added to {}", made.name),
                        cx,
                    ),
                    Err(err) => Toasts::with_detail(
                        Kind::Failed,
                        "The collection did not take the item",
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
}

impl Render for DropdownView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        // The collections are fetched once the panel stands, the way a menu fetches what
        // the frame that opens it can know.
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
        // The panel stays inside the window: its size is known closely enough from the
        // rows' labels and the theme's controls, and a right button near an edge would
        // otherwise lay it out past the window's bounds.
        let mut widest: f32 = 0.0;
        for row in &self.rows {
            if let Row::Act { label, .. } = row {
                widest = widest.max(f32::from(ui::text_width(label.clone(), window)));
            }
        }
        let rules = self
            .rows
            .iter()
            .filter(|row| matches!(row, Row::Rule))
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
        let left = f32::from(self.at.x).clamp(8.0, (width - panel_w - 8.0).max(8.0));
        let top = f32::from(self.at.y).clamp(8.0, (height - panel_h - 8.0).max(8.0));
        let rows: Vec<gpui::AnyElement> = self
            .rows
            .iter()
            .map(|row| match row {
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
                    // The pointer resting on the entry stands the collections up, the way
                    // a menu's submenu stands, and they need no click to be asked for.
                    // TODO: take the collections away again when the pointer leaves the
                    // entry and the panel both, the way a submenu stands and falls; the
                    // race with the panel's own rows needs a display to settle on.
                    return div()
                        .id("dropdown-collections-hover")
                        .on_hover(cx.listener(|this, hovered, _window, cx| {
                            if *hovered && !this.open {
                                this.open = true;
                                cx.notify();
                            }
                        }))
                        .child(button)
                        .into_any_element();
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
                    return button
                        .on_click(cx.listener(move |_this, _event, _window, cx| {
                            (run)(cx);
                            cx.emit(DropdownEvent::Close);
                        }))
                        .into_any_element();
                }
            })
            .collect();
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w(px(230.))
            .p(px(6.))
            .rounded(theme.radius)
            .border_1()
            .border_color(Hsla::white().opacity(0.1))
            .shadow_lg()
            .children(rows)
            .popover_surface(cx)
            // The panel's own ground takes the click away from the page beneath it.
            .occlude()
            .rising("dropdown-rise");
        // A showing of the panel at another place is a new showing, so the one before it
        // lingers out where it stood.
        let turn = u64::from(f32::from(self.at.x).to_bits()) << 32
            | u64::from(f32::from(self.at.y).to_bits());
        let panel = Linger::new("dropdown-linger", div().relative().child(panel)).turn(turn);
        let collections = self.open.then(|| {
            let name = self.filter.read(cx).text();
            let at = self.collections_at(panel_w, window);
            let panel = div()
                .absolute()
                .left(at.x)
                .top(at.y)
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w(px(220.))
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
                        .label(match name.is_empty() {
                            true => "New collection".to_owned(),
                            false => format!("New collection \"{name}\""),
                        })
                        .icon("icons/list-plus.svg")
                        .disabled(name.is_empty())
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            let name = SharedString::from(this.filter.read(cx).text());
                            this.create(name, cx);
                        })),
                )
                .children(self.members.iter().map(|(playlist, held)| {
                    let playlist = playlist.clone();
                    let held = *held;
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
                // The collections' ground takes the click away from the page beneath it.
                .occlude()
                .rising("collections-rise");
            // The collections linger with the menu that opened them.
            let turn = u64::from(f32::from(self.at.x).to_bits()) << 32
                | u64::from(f32::from(self.at.y).to_bits());
            let panel =
                Linger::new("collections-linger", div().relative().child(panel)).turn(turn);
            return panel;
        });
        return div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            // The shield takes the click away from whatever stands under the dropdown and
            // closes it, the way a menu's shield does.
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