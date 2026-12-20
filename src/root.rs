/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{AnyView, Context, Entity, Hsla, Render, Window, div, prelude::*};

use crate::config::TARGET_OPACITY;
use crate::hyprland;
use jellyfin::{JellyfinError, Session};
use router::{Destination, Navigation, NavigationEvent};
use ui::ActiveTheme as _;
use views::chrome::toasts::ToastStack;
use views::home::{HomeEvent, HomeView};
use views::login::{LoginEvent, LoginView};

/// Which page the window shows. The navigation owns which one exists; the root holds the
/// session the pages hand over and follows the trail.
enum Screen {
    Login(Entity<LoginView>),
    Home(Entity<HomeView>),
}

/// The root of the window: it paints the background the pages sit on and switches between
/// them as the navigation moves, which the sign-in and the home page drive.
pub struct RootView {
    screen: Screen,
    stack: Entity<ToastStack>,
    session: Option<Session>,
    opacity: f32,
}

impl RootView {
    pub fn new(opacity: f32, cx: &mut Context<Self>) -> Self {
        let stack = cx.new(ToastStack::new);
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
            // The design's face for the whole interface: the pages and the toasts under
            // this view all inherit it.
            .font_family("Inter")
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
