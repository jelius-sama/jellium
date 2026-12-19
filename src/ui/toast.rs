/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Entity, Global, SharedString, Task, div,
    prelude::*, px, svg,
};

use crate::theme::{ActiveTheme as _, Theme};

/// How long a toast stays before it goes away on its own.
const LINGER: Duration = Duration::from_secs(4);
/// How wide a toast card is.
const TOAST_WIDTH: f32 = 380.0;
/// How big the icon on a toast card is.
const ICON_SIZE: f32 = 16.0;
/// How long the entrance of a card takes, from invisible to all there.
const ENTER: Duration = Duration::from_millis(160);

/// What a toast reports, which picks its icon and its color. The app reports only failures
/// so far; the other kinds are part of the component and wait for the features that use
/// them.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Warning,
    Failed,
}

/// One toast on screen.
#[derive(Clone)]
pub struct Toast {
    id: usize,
    kind: Kind,
    message: SharedString,
    /// A quieter line of its own below the message, such as the error behind a failure.
    detail: Option<SharedString>,
}

/// The toasts on screen, oldest first. Every toast carries its own clock, and a failure or
/// a warning that says the same thing as one already up restarts that one instead of
/// piling a second card on.
pub struct Toasts {
    shown: Vec<Toast>,
    next: usize,
    clocks: HashMap<usize, Task<()>>,
}

struct Installed(Entity<Toasts>);

impl Global for Installed {}

impl Toasts {
    /// Puts the toast stack in place, which the app does once at startup so every page can
    /// reach it whenever it needs to say something.
    pub fn install(cx: &mut App) {
        if cx.try_global::<Installed>().is_some() {
            return;
        }
        let toasts = cx.new(|_| {
            return Toasts {
                shown: Vec::new(),
                next: 0,
                clocks: HashMap::new(),
            };
        });
        cx.set_global(Installed(toasts));
    }

    /// Shows a toast with one message.
    #[allow(dead_code)]
    pub fn show(kind: Kind, message: impl Into<SharedString>, cx: &mut App) {
        Self::post(
            Toast {
                id: 0,
                kind,
                message: message.into(),
                detail: None,
            },
            cx,
        );
    }

    /// Shows a toast with a message and a quieter line under it.
    pub fn with_detail(
        kind: Kind,
        message: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        cx: &mut App,
    ) {
        Self::post(
            Toast {
                id: 0,
                kind,
                message: message.into(),
                detail: Some(detail.into()),
            },
            cx,
        );
    }

    /// Takes toast `id` away, which the close button does.
    pub fn close(id: usize, cx: &mut App) {
        let toasts = Self::entity(cx);
        toasts.update(cx, |this, cx| this.dismiss(id, cx));
    }

    fn entity(cx: &mut App) -> Entity<Self> {
        Self::install(cx);
        let Installed(toasts) = cx.global::<Installed>();
        return toasts.clone();
    }

    fn post(mut toast: Toast, cx: &mut App) {
        let toasts = Self::entity(cx);
        toasts.update(cx, |this, cx| {
            let repeated = matches!(toast.kind, Kind::Failed | Kind::Warning);
            if repeated
                && let Some(at) = this.shown.iter().position(|shown| {
                    shown.kind == toast.kind
                        && shown.message == toast.message
                        && shown.detail == toast.detail
                })
            {
                let id = this.shown[at].id;
                this.arm(id, cx);
                return;
            }
            let id = this.next;
            this.next += 1;
            toast.id = id;
            this.shown.push(toast);
            this.arm(id, cx);
            cx.notify();
        });
    }

    /// Starts the clock that takes toast `id` away once its time runs out. Any earlier
    /// clock for the same toast stops, so a repeated toast gets a full stretch again.
    fn arm(&mut self, id: usize, cx: &mut Context<Self>) {
        self.clocks.remove(&id);
        let clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINGER).await;
            let _ = this.update(cx, |this, cx| this.dismiss(id, cx));
        });
        self.clocks.insert(id, clock);
    }

    fn dismiss(&mut self, id: usize, cx: &mut Context<Self>) {
        let before = self.shown.len();
        self.shown.retain(|toast| toast.id != id);
        self.clocks.remove(&id);
        if self.shown.len() != before {
            cx.notify();
        }
    }
}

/// The stack of toasts, drawn at the bottom right of the window over the pages.
pub fn stack(cx: &App) -> AnyElement {
    let installed = match cx.try_global::<Installed>() {
        Some(Installed(toasts)) => toasts.clone(),
        None => return div().into_any_element(),
    };
    let theme = *cx.theme();
    let shown = installed.read(cx).shown.clone();
    let cards = shown
        .iter()
        .map(|toast| card(toast, &theme))
        .collect::<Vec<_>>();
    return div()
        .absolute()
        .bottom(px(16.0))
        .right(px(16.0))
        .flex()
        .flex_col()
        .items_end()
        .gap_2()
        .children(cards)
        .into_any_element();
}

/// One toast card: the icon of its kind, the message and a quieter line under it, and a
/// close button.
fn card(toast: &Toast, theme: &Theme) -> impl IntoElement {
    let (icon, tint) = match toast.kind {
        Kind::Info => ("icons/info-circle.svg", theme.foreground),
        Kind::Success => ("icons/check-circle.svg", theme.success),
        Kind::Warning => ("icons/danger-triangle.svg", theme.warning),
        Kind::Failed => ("icons/danger-triangle.svg", theme.danger),
    };
    let id = toast.id;
    return div()
        .id(("toast", id))
        .flex()
        .items_start()
        .gap_2p5()
        .w(px(TOAST_WIDTH))
        .p(px(12.0))
        .bg(theme.surface)
        .rounded(px(12.0))
        .squircle()
        .border_1()
        .border_color(theme.surface_border)
        .shadow_lg()
        .overflow_hidden()
        .with_animation(("toast-enter", id), Animation::new(ENTER), |card, delta| {
            return card.opacity(delta);
        })
        .child(
            svg()
                .path(icon)
                .size(px(ICON_SIZE))
                .flex_none()
                .text_color(tint),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.foreground)
                        .child(toast.message.clone()),
                )
                .when_some(toast.detail.clone(), |this, detail| {
                    return this.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    );
                }),
        )
        .child(
            div()
                .id(("toast-close", id))
                .p(px(2.0))
                .rounded(px(6.0))
                .squircle()
                .hover(|s| return s.bg(theme.input))
                .cursor_pointer()
                .on_click(move |_event, _window, cx| {
                    Toasts::close(id, cx);
                })
                .child(
                    svg()
                        .path("icons/close-circle.svg")
                        .size(px(14.0))
                        .text_color(theme.muted_foreground),
                ),
        );
}
