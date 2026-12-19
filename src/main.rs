/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// AGENTS.md requires an explicit `return` wherever a value is handed back, which clippy's
// `needless_return` would otherwise flag on every function. It also forbids the `?`
// operator for error propagation, which `question_mark` would keep asking for.
#![allow(clippy::needless_return, clippy::question_mark)]

mod config;
mod hyprland;
mod jellyfin;
mod ui;
mod views;

use gpui::{
    AnyView, App, Bounds, Context, Entity, Render, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

use crate::config::{TARGET_OPACITY, WINDOW_HEIGHT, WINDOW_WIDTH, colors};
use crate::jellyfin::Session;
use crate::views::home::{HomeEvent, HomeView};
use crate::views::login::{LoginEvent, LoginView};

/// Which page the window shows. The pages hand the root their events, and the root owns
/// which one exists.
enum Screen {
    Login(Entity<LoginView>),
    Home(Entity<HomeView>),
}

/// The root of the window: it draws the blurred backdrop the pages sit on and switches
/// between them as the user signs in and out.
struct RootView {
    screen: Screen,
    opacity: f32,
}

impl RootView {
    fn new(opacity: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let login = Self::open_login(window, cx);
        let this = Self {
            screen: Screen::Login(login),
            opacity,
        };
        this.watch_opacity(cx);
        return this;
    }

    /// Builds the login page and signs the root up for its sign-ins.
    fn open_login(window: &mut Window, cx: &mut Context<Self>) -> Entity<LoginView> {
        let login = cx.new(|cx| return LoginView::new(window, cx));
        cx.subscribe_in(&login, window, Self::on_login_event)
            .detach();
        return login;
    }

    /// Builds the home page for a fresh session and signs the root up for signing out.
    fn open_home(
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<HomeView> {
        let home = cx.new(|_| return HomeView::new(session.clone()));
        cx.subscribe_in(&home, window, Self::on_home_event).detach();
        return home;
    }

    fn on_login_event(
        this: &mut Self,
        _login: &Entity<LoginView>,
        event: &LoginEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            LoginEvent::SignedIn(session) => {
                this.screen = Screen::Home(Self::open_home(session, window, cx));
                cx.notify();
            }
        }
    }

    fn on_home_event(
        this: &mut Self,
        _home: &Entity<HomeView>,
        event: &HomeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HomeEvent::SignedOut => {
                this.screen = Screen::Login(Self::open_login(window, cx));
                cx.notify();
            }
        }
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
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let screen: AnyView = match &self.screen {
            Screen::Login(login) => login.clone().into(),
            Screen::Home(home) => home.clone().into(),
        };
        return div()
            .relative()
            .flex()
            .size_full()
            .bg(config::rgb_with_opacity(colors::BASE, self.opacity))
            .justify_center()
            .items_center()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .w(px(360.0))
                            .h(px(240.0))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-40.0))
                                    .left(px(-40.0))
                                    .size(px(180.0))
                                    .rounded_full()
                                    .bg(rgb(colors::BLUE)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom(px(-40.0))
                                    .right(px(-40.0))
                                    .size(px(180.0))
                                    .rounded_full()
                                    .bg(rgb(colors::MAUVE)),
                            ),
                    ),
            )
            .child(screen);
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
        let opacity = hyprland::compensated_app_alpha(TARGET_OPACITY);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            move |window, cx| {
                return cx.new(move |cx| {
                    return RootView::new(opacity, window, cx);
                });
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
