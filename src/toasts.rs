/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Entity, Global, SharedString, Task, div,
    prelude::*, px,
};

use crate::ui::{ActiveTheme as _, Theme, Toast as ToastCard, ease_out_cubic};

/// How long a toast stays before it goes away on its own.
const LINGER: Duration = Duration::from_secs(4);
/// How wide the stack of toasts is, which each card fills.
const STACK_WIDTH: f32 = 420.0;
/// How long the entrance of a card takes, from invisible to all there.
const ENTER: Duration = Duration::from_millis(160);

/// What a toast reports, which picks its icon and its color. The app reports only failures
/// and warnings so far; the other kinds are part of the component and wait for the features
/// that use them.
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
        .w(px(STACK_WIDTH))
        .children(cards)
        .into_any_element();
}

/// One toast card: the icon of its kind, the message and a quieter line under it, which
/// fades in and answers its close button.
fn card(toast: &Toast, theme: &Theme) -> impl IntoElement {
    let (icon, tint) = match toast.kind {
        Kind::Info => ("icons/info-circle.svg", theme.status_info),
        Kind::Success => ("icons/check-circle.svg", theme.status_success),
        Kind::Warning => ("icons/danger-triangle.svg", theme.status_warning),
        Kind::Failed => ("icons/danger-triangle.svg", theme.status_error),
    };
    let id = toast.id;
    let mut card = ToastCard::new(("toast", id), toast.message.clone())
        .icon(icon)
        .tint(tint);
    if let Some(detail) = toast.detail.clone() {
        card = card.detail(detail);
    }
    return card
        .on_dismiss(move |_, _, cx| {
            Toasts::close(id, cx);
        })
        .with_animation(("toast-enter", id), Animation::new(ENTER), |card, delta| {
            return card.opacity(ease_out_cubic(delta));
        });
}
