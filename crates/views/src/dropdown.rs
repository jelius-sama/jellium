/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, Context, EventEmitter, FontWeight, IntoElement, Point, Pixels, Render, SharedString,
    Window, div, prelude::*, px,
};

use ui::{ActiveTheme as _, Button};

/// One row of the dropdown: the name it carries, the icon before it, and the act it runs.
pub struct Row {
    label: SharedString,
    icon: Option<&'static str>,
    run: Rc<dyn Fn(&mut App)>,
}

impl Row {
    pub fn new(
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        return Self {
            label: label.into(),
            icon,
            run: Rc::new(run),
        };
    }
}

/// What the dropdown tells the shell holding it.
pub enum DropdownEvent {
    /// The row ran or the pointer went outside it, so the dropdown closes.
    Close,
}

impl EventEmitter<DropdownEvent> for DropdownView {}

/// The menu a card's right button or the hero's more button opens: the rows laid out in a
/// panel at the place the pointer stands, over a shield that takes the click away and closes
/// it. The shell draws it at the window's foot, the way it draws the toast stack, so the
/// panel stands over whatever opened it.
pub struct DropdownView {
    at: Point<Pixels>,
    rows: Vec<Row>,
}

impl DropdownView {
    pub fn new(at: Point<Pixels>, rows: Vec<Row>) -> Self {
        return Self { at, rows };
    }
}

impl Render for DropdownView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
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
                    .key_context("dropdown")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .on_click(cx.listener(|_this, _event, _window, cx| {
                        cx.emit(DropdownEvent::Close);
                    })),
            )
            .child(
                div()
                    .id("dropdown-panel")
                    .absolute()
                    .left(self.at.x)
                    .top(self.at.y)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w(px(230.))
                    .p(px(6.))
                    .bg(theme.popover)
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .children(self.rows.iter().map(|row| {
                        let run = row.run.clone();
                        let mut button = Button::new(format!("dropdown-{}", row.label))
                            .ghost()
                            .justify_start()
                            .label(row.label.clone())
                            .font_weight(FontWeight::NORMAL);
                        if let Some(icon) = row.icon {
                            button = button.icon(icon);
                        }
                        return button.on_click(cx.listener(move |_this, _event, _window, cx| {
                            (run)(cx);
                            cx.emit(DropdownEvent::Close);
                        }));
                    })),
            );
    }
}