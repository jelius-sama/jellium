/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// AGENTS.md requires an explicit `return` wherever a value is handed back, which clippy's
// `needless_return` would otherwise flag on every function. It also forbids the `?`
// operator for error propagation, which `question_mark` would keep asking for. Code copied
// from Sonora keeps its own form and leans on the same allowances.
#![allow(clippy::needless_return, clippy::question_mark)]

mod actions;
mod assets;
mod branding;
mod config;
mod hyprland;
// The i18n tree came from Sonora's i18n crate; its catalog of locales reads as unused until
// a second language ships.
#[allow(unused_imports, dead_code)]
mod i18n;
// The icons crate came from Sonora's icons crate; the pack catalog reads as unused until the
// appearance picker ships.
#[allow(dead_code)]
mod icons;
mod jellyfin;
mod router;
mod storage;
mod themes;
mod toasts;
// The ui tree came from Sonora's ui crate, whose own files address their siblings through
// the crate root. Everything public lands here once, so `crate::theme` and friends keep
// resolving the way they did at home. The `t` macro reaches for `$crate`, so the names it
// names live here too. The tree is a component catalog: parts the app has not reached yet
// read as unused, and their pub-use lines as unused imports.
#[allow(dead_code, unused_imports)]
mod ui;
mod views;

use ui::*;

pub use i18n::{FluentArgs, Value, lookup};

use gpui::{
    AnyView, App, Bounds, Context, Entity, Hsla, KeyBinding, Render, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_platform::application;

use crate::actions::{NavigateBack, NavigateForward, Quit};
use crate::config::{TARGET_OPACITY, WINDOW_HEIGHT, WINDOW_WIDTH};
use crate::jellyfin::{JellyfinError, Session};
use crate::router::{Destination, Navigation, NavigationEvent};
use crate::views::home::{HomeEvent, HomeView};
use crate::views::login::{LoginEvent, LoginView};

/// Which page the window shows. The pages hand the root their events, and the root owns
/// which one exists.
enum Screen {
    Login(Entity<LoginView>),
    Home(Entity<HomeView>),
}

/// The root of the window: it paints the background the pages sit on and switches between
/// them as the navigation moves, which the sign-in and the home page drive.
struct RootView {
    screen: Screen,
    stack: Entity<toasts::ToastStack>,
    session: Option<Session>,
    opacity: f32,
}

impl RootView {
    fn new(opacity: f32, cx: &mut Context<Self>) -> Self {
        let stack = cx.new(toasts::ToastStack::new);
        let navigation = router::trail(cx);
        cx.subscribe(&navigation, Self::on_navigation).detach();
        let mut this = Self {
            screen: Screen::Login(Self::open_login(cx)),
            stack,
            session: None,
            opacity,
        };
        this.show(&navigation.read(cx).current(), cx);
        this.watch_opacity(cx);
        this.restore_session(cx);
        return this;
    }

    /// Puts the page the navigation moved to on show. A page the trail already holds stays
    /// as it is, so going back returns to the fields as they were left.
    fn show(&mut self, destination: &Destination, cx: &mut Context<Self>) {
        match destination {
            Destination::Login => {
                if !matches!(self.screen, Screen::Login(_)) {
                    self.screen = Screen::Login(Self::open_login(cx));
                }
            }
            Destination::Home => {
                if !matches!(self.screen, Screen::Home(_)) {
                    self.screen = match &self.session {
                        Some(session) => Screen::Home(Self::open_home(session, cx)),
                        None => Screen::Login(Self::open_login(cx)),
                    };
                }
            }
        }
        cx.notify();
    }

    fn on_navigation(
        this: &mut Self,
        _navigation: Entity<Navigation>,
        event: &NavigationEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            NavigationEvent::Moved(destination) => {
                this.show(destination, cx);
            }
        }
    }

    /// Builds the login page and signs the root up for its sign-ins.
    fn open_login(cx: &mut Context<Self>) -> Entity<LoginView> {
        let login = cx.new(|cx| return LoginView::new(cx));
        cx.subscribe(&login, Self::on_login_event).detach();
        return login;
    }

    /// Builds the home page for a fresh session and signs the root up for signing out.
    fn open_home(session: &Session, cx: &mut Context<Self>) -> Entity<HomeView> {
        let home = cx.new(|_| return HomeView::new(session.clone()));
        cx.subscribe(&home, Self::on_home_event).detach();
        return home;
    }

    fn on_login_event(
        this: &mut Self,
        _login: Entity<LoginView>,
        event: &LoginEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            LoginEvent::SignedIn(session) => {
                let kept = session.clone();
                cx.background_executor()
                    .spawn(async move {
                        match storage::store_session(&kept) {
                            Ok(_) => {}
                            Err(err) => eprintln!("[storage] {}", err),
                        }
                    })
                    .detach();
                this.session = Some(session.clone());
                router::navigate(Destination::Home, cx);
            }
        }
    }

    fn on_home_event(
        this: &mut Self,
        _home: Entity<HomeView>,
        event: &HomeEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            HomeEvent::SignedOut => {
                cx.background_executor()
                    .spawn(async {
                        match storage::clear_session() {
                            Ok(_) => {}
                            Err(err) => eprintln!("[storage] {}", err),
                        }
                    })
                    .detach();
                this.session = None;
                router::navigate(Destination::Login, cx);
            }
        }
    }

    /// Brings back the sign-in the app kept, if the server still knows it. While the server
    /// is asked the login page stays up; a token the server turned down is forgotten, and a
    /// server that could not be asked is left alone, so an offline start keeps the session
    /// for the next one.
    fn restore_session(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let kept = cx
                .background_executor()
                .spawn(async {
                    return storage::load_session();
                })
                .await;
            let session = match kept {
                Some(session) => session,
                None => return,
            };
            let check = session.clone();
            let verified = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::verify_session(&check);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match verified {
                    Ok(()) => {
                        this.session = Some(session.clone());
                        router::navigate(Destination::Home, cx);
                    }
                    Err(err) => {
                        if let JellyfinError::Status(status) = &err
                            && matches!(status.as_u16(), 401 | 403)
                        {
                            cx.background_executor()
                                .spawn(async {
                                    match storage::clear_session() {
                                        Ok(_) => {}
                                        Err(err) => eprintln!("[storage] {}", err),
                                    }
                                })
                                .detach();
                        }
                        match &this.screen {
                            Screen::Login(login) => {
                                login.update(cx, |login, cx| {
                                    login.prefill(&session.server, &session.username, cx);
                                });
                            }
                            Screen::Home(_) => {}
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps the window background in step with Hyprland's own window opacity, which the
    /// compositor can change at any reload of its config.
    fn watch_opacity(&self, cx: &mut Context<Self>) {
        let mut rx = hyprland::spawn_reload_watcher(TARGET_OPACITY);

        cx.spawn(async move |this, cx| {
            loop {
                let (next_rx, maybe_opacity) = cx
                    .background_executor()
                    .spawn(async move {
                        let val = rx.recv().ok();
                        return (rx, val);
                    })
                    .await;
                rx = next_rx;

                let new_opacity = match maybe_opacity {
                    Some(v) => v,
                    None => break,
                };

                let update_res = this.update(cx, |app, cx| {
                    app.opacity = new_opacity;
                    cx.notify();
                });

                if update_res.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let screen: AnyView = match &self.screen {
            Screen::Login(login) => login.clone().into(),
            Screen::Home(home) => home.clone().into(),
        };
        return div()
            .relative()
            .flex()
            .size_full()
            .bg(with_opacity(theme.background, self.opacity))
            .text_color(theme.foreground)
            .justify_center()
            .items_center()
            .child(screen)
            .child(self.stack.clone());
    }
}

/// `color` with its alpha replaced by `opacity`, which is how the window background keeps
/// to the opacity Hyprland's compensation asks for.
fn with_opacity(color: Hsla, opacity: f32) -> Hsla {
    return Hsla {
        a: opacity.clamp(0.0, 1.0),
        ..color
    };
}

/// The keys the app answers: the text fields' editing keys over the ui crate's input
/// context, and the app's own keys anywhere. The actions come from the ui crate and the
/// app's own action list; the app owns which keys reach them.
fn bindings() -> Vec<KeyBinding> {
    let input = Some(INPUT_CONTEXT);
    let anywhere: Option<&str> = None;
    let keys = vec![
        KeyBinding::new("backspace", Backspace, input),
        KeyBinding::new("ctrl-backspace", BackspaceWord, input),
        KeyBinding::new("alt-backspace", BackspaceWord, input),
        KeyBinding::new("cmd-backspace", BackspaceToStart, input),
        KeyBinding::new("delete", Delete, input),
        KeyBinding::new("ctrl-delete", DeleteWord, input),
        KeyBinding::new("cmd-delete", DeleteToEnd, input),
        KeyBinding::new("left", Left, input),
        KeyBinding::new("right", Right, input),
        KeyBinding::new("ctrl-left", WordLeft, input),
        KeyBinding::new("ctrl-right", WordRight, input),
        KeyBinding::new("alt-left", WordLeft, input),
        KeyBinding::new("alt-right", WordRight, input),
        KeyBinding::new("shift-left", SelectLeft, input),
        KeyBinding::new("shift-right", SelectRight, input),
        KeyBinding::new("shift-ctrl-left", SelectWordLeft, input),
        KeyBinding::new("shift-ctrl-right", SelectWordRight, input),
        KeyBinding::new("shift-alt-left", SelectWordLeft, input),
        KeyBinding::new("shift-alt-right", SelectWordRight, input),
        KeyBinding::new("home", Home, input),
        KeyBinding::new("end", End, input),
        KeyBinding::new("shift-home", SelectHome, input),
        KeyBinding::new("shift-end", SelectEnd, input),
        KeyBinding::new("ctrl-a", SelectAll, input),
        KeyBinding::new("ctrl-v", Paste, input),
        KeyBinding::new("ctrl-c", Copy, input),
        KeyBinding::new("ctrl-x", Cut, input),
        KeyBinding::new("space", Space, input),
        KeyBinding::new("escape", Dismiss, input),
        KeyBinding::new("ctrl-q", Quit, anywhere),
        KeyBinding::new("cmd-q", Quit, anywhere),
        KeyBinding::new("alt-left", NavigateBack, anywhere),
        KeyBinding::new("alt-right", NavigateForward, anywhere),
        KeyBinding::new("back", NavigateBack, anywhere),
        KeyBinding::new("forward", NavigateForward, anywhere),
    ];
    return keys;
}

fn main() {
    application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            cx.bind_keys(bindings());

            themes::install(cx);
            ui::motion::apply(ui::Stillness::System, ui::Pace::Base, cx);
            icons::set("solar");
            toasts::Toasts::install(cx);
            branding::install(cx);
            router::init(Destination::Login, cx);

            cx.on_action(|_: &actions::Quit, cx| {
                cx.quit();
            });
            cx.on_action(|_: &actions::NavigateBack, cx| {
                router::back(cx);
            });
            cx.on_action(|_: &actions::NavigateForward, cx| {
                router::forward(cx);
            });

            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let opacity = hyprland::compensated_app_alpha(TARGET_OPACITY);

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..Default::default()
                },
                move |_window, cx| {
                    return cx.new(move |cx| {
                        return RootView::new(opacity, cx);
                    });
                },
            )
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
