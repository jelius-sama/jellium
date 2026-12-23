/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, Context, EventEmitter, FontWeight, Hsla, IntoElement, Pixels, Point, Render,
    SharedString, Window, div, prelude::*, px,
};

use ui::{ActiveTheme as _, Button, Glass as _, Linger, Rising as _};

/// One row of the dropdown: an act, or the rule that separates two groups of them.
pub enum Row {
    /// An act: the name it carries, the icon before it, and what it runs.
    Act {
        label: SharedString,
        icon: Option<&'static str>,
        run: Rc<dyn Fn(&mut App)>,
    },
    /// The rule between two groups of acts.
    Rule,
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
/// frosted panel at the place the pointer stands, over a shield that takes the click away and
/// closes it. The panel rises in the way the design's menus rise and lingers out when the
/// shell stops drawing it. The shell draws it at the window's foot, the way it draws the
/// toast stack, so the panel stands over whatever opened it.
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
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
            .rising("dropdown-rise");
        // A showing of the panel at another place is a new showing, so the one before it
        // lingers out where it stood.
        let turn = u64::from(f32::from(self.at.x).to_bits()) << 32
            | u64::from(f32::from(self.at.y).to_bits());
        let panel = Linger::new("dropdown-linger", div().relative().child(panel)).turn(turn);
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
            .child(panel);
    }
}