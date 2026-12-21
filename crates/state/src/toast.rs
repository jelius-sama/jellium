/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task};

use router::Destination;

/// How long a toast stays before it goes away on its own.
const LINGER: Duration = Duration::from_secs(4);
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

/// A button on a toast. Pressing it runs the handler, opens the destination when there is
/// one, and then dismisses the toast.
#[derive(Clone)]
pub struct ToastAction {
    pub label: SharedString,
    /// The page the button opens after the handler has run.
    pub target: Option<Destination>,
    run: Rc<dyn Fn(&mut App)>,
}

impl ToastAction {
    pub fn new(label: impl Into<SharedString>, run: impl Fn(&mut App) + 'static) -> Self {
        return Self {
            label: label.into(),
            target: None,
            run: Rc::new(run),
        };
    }

    /// Opens the destination's page after the handler has run.
    #[allow(dead_code)]
    pub fn open(mut self, target: Destination) -> Self {
        self.target = Some(target);
        return self;
    }

    pub fn run(&self, cx: &mut App) {
        (self.run)(cx);
    }
}

/// One toast on screen.
#[derive(Clone)]
pub struct Toast {
    pub id: usize,
    pub kind: Kind,
    pub message: SharedString,
    /// A quieter line of its own below the message, such as the error behind a failure.
    pub detail: Option<SharedString>,
    /// The words the message stands out with, drawn bold inside it.
    pub name: Option<SharedString>,
    /// The emphasised button, such as Undo.
    pub action: Option<ToastAction>,
    /// The quiet button beside the action, such as Cancel.
    pub cancel: Option<ToastAction>,
    /// Whether the toast stands until it is discarded rather than carrying the clock that
    /// takes it away, for a toast whose own work ends it.
    pub persist: bool,
}

impl Toast {
    /// Starts a toast that `Toasts::post` shows.
    pub fn new(kind: Kind, message: impl Into<SharedString>) -> Self {
        return Self {
            id: 0,
            kind,
            message: message.into(),
            detail: None,
            name: None,
            action: None,
            cancel: None,
            persist: false,
        };
    }

    /// Keeps the toast standing until it is discarded, without the clock that takes the
    /// others away, for a toast whose own work ends it.
    pub fn persist(mut self) -> Self {
        self.persist = true;
        return self;
    }

    /// Fills the message's bold segment.
    #[allow(dead_code)]
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        return self;
    }

    /// Adds a quieter line below the message.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        return self;
    }

    /// Adds the emphasised button, which runs `run` and dismisses the toast. The views to
    /// come reach for it first.
    #[allow(dead_code)]
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        self.action = Some(ToastAction::new(label, run));
        return self;
    }

    /// Adds the quiet button before the action, which runs `run` and dismisses the toast.
    #[allow(dead_code)]
    pub fn cancel(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        self.cancel = Some(ToastAction::new(label, run));
        return self;
    }
}

/// The toasts on screen, oldest first. Every toast carries its own clock, and a failure or
/// a warning that says the same thing as one already up restarts that one instead of
/// piling a second card on.
pub struct Toasts {
    shown: Vec<Toast>,
    next: usize,
    paused: bool,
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
                paused: false,
                clocks: HashMap::new(),
            };
        });
        cx.set_global(Installed(toasts));
    }

    /// Shows a toast with one message.
    #[allow(dead_code)]
    pub fn show(kind: Kind, message: impl Into<SharedString>, cx: &mut App) {
        Self::post(Toast::new(kind, message), cx);
    }

    /// Shows a toast with a message and a quieter line under it.
    pub fn with_detail(
        kind: Kind,
        message: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        cx: &mut App,
    ) {
        Self::post(Toast::new(kind, message).detail(detail), cx);
    }

    /// Shows a toast, whatever it carries, and hands back the id it stands under so the
    /// poster can take it away again. Every call shows a new card, so the same toast may
    /// pile up more than once.
    pub fn post(mut toast: Toast, cx: &mut App) -> usize {
        let toasts = Self::entity(cx);
        let id = toasts.update(cx, |this, cx| {
            let id = this.next;
            this.next += 1;
            toast.id = id;
            let persist = toast.persist;
            this.shown.push(toast);
            // A persisting toast stands until discarded; the others carry the clock.
            if !persist {
                this.arm(id, cx);
            }
            cx.notify();
            return id;
        });
        return id;
    }

    /// Takes toast `id` away from outside the stack, which its close button and a swipe do.
    pub fn discard(id: usize, cx: &mut App) {
        let toasts = Self::entity(cx);
        toasts.update(cx, |this, cx| this.dismiss(id, cx));
    }

    pub fn entity(cx: &mut App) -> Entity<Self> {
        Self::install(cx);
        let Installed(toasts) = cx.global::<Installed>();
        return toasts.clone();
    }

    /// Starts the clock that takes toast `id` away once its time runs out. Any earlier
    /// clock for the same toast stops, so a repeated toast gets a full stretch again. A
    /// paused stack arms no clock, and a resume arms it afresh.
    fn arm(&mut self, id: usize, cx: &mut Context<Self>) {
        self.clocks.remove(&id);
        if self.paused {
            return;
        }
        let clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINGER).await;
            let _ = this.update(cx, |this, cx| this.dismiss(id, cx));
        });
        self.clocks.insert(id, clock);
    }

    /// Stops or restarts every toast's clock, which the stack does while the pointer is over
    /// it or a toast is held. A restarted clock runs a full stretch again.
    pub fn pause(&mut self, paused: bool, cx: &mut Context<Self>) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        match paused {
            true => self.clocks.clear(),
            false => {
                let ids: Vec<usize> = self
                    .shown
                    .iter()
                    .filter(|toast| !toast.persist)
                    .map(|toast| toast.id)
                    .collect();
                for id in ids {
                    self.arm(id, cx);
                }
            }
        }
    }

    pub fn shown(&self) -> &[Toast] {
        return &self.shown;
    }

    pub fn dismiss(&mut self, id: usize, cx: &mut Context<Self>) {
        let before = self.shown.len();
        self.shown.retain(|toast| toast.id != id);
        self.clocks.remove(&id);
        if self.shown.len() != before {
            cx.notify();
        }
    }
}
