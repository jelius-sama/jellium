/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::{Duration, Instant};

use gpui::{AnyElement, AnyView, Context, Entity, Hsla, Render, Window, div, prelude::*, px};

use router::Direction;
use ui::motion::cubic_bezier;
use views::sidebar::SIDEBAR_WIDTH;

use crate::config::TARGET_OPACITY;
use crate::hyprland;
use jellyfin::{JellyfinError, Session};
use router::{Destination, Navigation, NavigationEvent};
use ui::ActiveTheme as _;
use views::chrome::toasts::ToastStack;
use views::chrome::top_bar::{TopBarEvent, TopBarView, search_scope};
use views::home::{HomeEvent, HomeView};
use views::login::{LoginEvent, LoginView};
use views::placeholder::PlaceholderView;
use views::sidebar::SidebarView;

/// The gutter the design leaves between the window's edges and the panel, in pixels.
const PANEL_MARGIN: f32 = 8.0;

/// Which page the window shows. The navigation owns which one exists; the root holds the
/// session the pages hand over and follows the trail.
enum Screen {
    Login(Entity<LoginView>),
    Home(Entity<HomeView>),
    Placeholder(Entity<PlaceholderView>),
}

impl Screen {
    /// The page as an element, for the shell to place and a swap to carry out.
    fn view(self) -> AnyView {
        match self {
            Screen::Login(login) => login.into(),
            Screen::Home(home) => home.into(),
            Screen::Placeholder(placeholder) => placeholder.into(),
        }
    }
}

/// One run of a page swap: the page leaving, which way the walk reads between them, and the
/// moment the slide started.
struct Swap {
    outgoing: AnyView,
    forward: bool,
    started: Instant,
}

/// One run of the fold: the width the sidebar wore when the fold was pressed, the width it
/// walks to, and the moment the walk started.
struct Fold {
    started: Instant,
    from: f32,
    to: f32,
}

/// The span a page slide and the fold walk take, in milliseconds: long enough to read as a
/// walk, short enough to stay out of the way.
const SLIDE_SPAN: Duration = Duration::from_millis(350);
const FOLD_SPAN: Duration = Duration::from_millis(250);

/// The curve the walks read with: a touch of lift into a long settle, so the page neither
/// slips past its place nor arrives at a standstill.
fn walk_ease(progress: f32) -> f32 {
    cubic_bezier(progress, 0.17, 0.67, 0.55, 0.47)
}

/// The root of the window: it paints the background the pages sit on and switches between
/// them as the navigation moves, which the sign-in and the home page drive.
pub struct RootView {
    screen: Screen,
    swap: Option<Swap>,
    fold: Option<Fold>,
    top_bar: Entity<TopBarView>,
    sidebar: Option<Entity<SidebarView>>,
    sidebar_open: bool,
    stack: Entity<ToastStack>,
    session: Option<Session>,
    opacity: f32,
}

impl RootView {
    pub fn new(opacity: f32, cx: &mut Context<Self>) -> Self {
        let stack = cx.new(ToastStack::new);
        let navigation = router::trail(cx);
        cx.subscribe(&navigation, Self::on_navigation).detach();
        let top_bar = Self::open_top_bar(true, cx);
        let mut this = Self {
            screen: Screen::Login(Self::open_login(cx)),
            swap: None,
            fold: None,
            top_bar,
            sidebar: None,
            sidebar_open: true,
            stack,
            session: None,
            opacity,
        };
        this.show(&navigation.read(cx).current(), Direction::InPlace, cx);
        this.watch_opacity(cx);
        this.restore_session(cx);
        return this;
    }

    /// Puts the page the navigation moved to on show, sliding the old one out the way the
    /// walk reads. A page the trail already holds stays as it is, so going back returns to
    /// the fields as they were left.
    fn show(&mut self, destination: &Destination, direction: Direction, cx: &mut Context<Self>) {
        let signed_in = self.session.is_some();
        let incoming = match destination {
            Destination::Login if matches!(self.screen, Screen::Login(_)) => None,
            Destination::Home if matches!(self.screen, Screen::Home(_)) => None,
            Destination::Login => Some(Screen::Login(Self::open_login(cx))),
            Destination::Home => Some(match &self.session {
                Some(session) => Screen::Home(Self::open_home(session, cx)),
                None => Screen::Login(Self::open_login(cx)),
            }),
            _ if signed_in => {
                // A stand-in already on show stands in for another page unless it is this
                // one's, so walking between the pages without views swaps the view while
                // walking back to the same page keeps it, the way the home page's does.
                let keep = match &self.screen {
                    Screen::Placeholder(placeholder) => {
                        placeholder.read(cx).destination() == destination
                    }
                    _ => false,
                };
                if keep {
                    None
                } else {
                    Some(Screen::Placeholder(Self::open_placeholder(destination, cx)))
                }
            }
            _ => Some(Screen::Login(Self::open_login(cx))),
        };
        let Some(incoming) = incoming else {
            return;
        };
        if cx.reduce_motion() {
            self.screen = incoming;
            cx.notify();
            return;
        }
        let outgoing = std::mem::replace(&mut self.screen, incoming);
        self.swap = Some(Swap {
            outgoing: outgoing.view(),
            // An in-place swap reads as a walk forward: the arriving page takes the place of
            // the one it replaces, the way a push reads.
            forward: direction != Direction::Back,
            started: Instant::now(),
        });
        cx.notify();
    }

    fn on_navigation(
        this: &mut Self,
        _navigation: Entity<Navigation>,
        event: &NavigationEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            NavigationEvent::Moved {
                destination,
                direction,
            } => {
                this.show(destination, *direction, cx);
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

    /// Builds the sidebar the shell walks the pages from, for a fresh session.
    fn open_sidebar(session: &Session, cx: &mut Context<Self>) -> Entity<SidebarView> {
        let sidebar = cx.new(|_| return SidebarView::new(session.clone()));
        return sidebar;
    }

    /// Builds the bar the window walks with, and signs the root up for its asks.
    fn open_top_bar(sidebar_open: bool, cx: &mut Context<Self>) -> Entity<TopBarView> {
        let top_bar = cx.new(|_| return TopBarView::new(sidebar_open));
        cx.subscribe(&top_bar, Self::on_top_bar_event).detach();
        return top_bar;
    }

    /// Builds the stand-in for a page whose view is not built yet.
    fn open_placeholder(
        destination: &Destination,
        cx: &mut Context<Self>,
    ) -> Entity<PlaceholderView> {
        let placeholder = cx.new(|_| return PlaceholderView::new(destination));
        return placeholder;
    }

    /// Takes the session the pages run under, and with it the sidebar that walks for it.
    fn set_session(&mut self, session: Option<Session>, cx: &mut Context<Self>) {
        self.session = session;
        self.sidebar = self
            .session
            .as_ref()
            .map(|session| Self::open_sidebar(session, cx));
    }

    /// The width the sidebar wears right now, mid-fold or at rest.
    fn fold_width(&self) -> f32 {
        match &self.fold {
            Some(fold) => {
                let progress = walk_ease(
                    (fold.started.elapsed().as_secs_f32() / FOLD_SPAN.as_secs_f32()).clamp(0., 1.),
                );
                fold.from + (fold.to - fold.from) * progress
            }
            None => {
                if self.sidebar_open {
                    SIDEBAR_WIDTH
                } else {
                    0.
                }
            }
        }
    }

    /// The page on show, or the run of a swap mid-slide: the leaving and the arriving page
    /// side by side in a row the shell slides, the outgoing one dimming as the incoming one
    /// takes the place. `width` is the panel's own, which the slide travels.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>, width: f32) -> AnyElement {
        let arriving = |screen: &Screen| -> AnyView {
            return match screen {
                Screen::Login(login) => login.clone().into(),
                Screen::Home(home) => home.clone().into(),
                Screen::Placeholder(placeholder) => placeholder.clone().into(),
            };
        };
        let (outgoing, forward, started) = match &self.swap {
            Some(swap) => (swap.outgoing.clone(), swap.forward, swap.started),
            None => return arriving(&self.screen).into_any_element(),
        };
        // TODO: replace the slide with the new Android activity transition — the arriving
        // page starting a little scaled down and scaling up as it animates in, the leaving
        // one scaling down with it — instead of sliding edge to edge.
        let elapsed = started.elapsed();
        let progress = walk_ease((elapsed.as_secs_f32() / SLIDE_SPAN.as_secs_f32()).clamp(0., 1.));
        if elapsed >= SLIDE_SPAN {
            // The slide has landed: the leaving page goes and the arriving one stands alone.
            self.swap = None;
            cx.notify();
        } else {
            window.request_animation_frame();
        }
        let slide = width * progress;
        let leaving = div()
            .w(px(width))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .opacity(1. - 0.2 * progress)
            .child(outgoing)
            .into_any_element();
        let arriving_page = div()
            .w(px(width))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .child(arriving(&self.screen))
            .into_any_element();
        return div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .h_full()
                    .ml(px(if forward { -slide } else { slide - width }))
                    // The outgoing page rides first on a push and second on a back, so the
                    // row leaves whichever edge the walk comes from.
                    .children(match forward {
                        true => vec![leaving, arriving_page],
                        false => vec![arriving_page, leaving],
                    }),
            )
            .into_any_element();
    }

    /// Rebuilds the page on show, the way the bar's refresh entry asks.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let destination = router::trail(cx).read(cx).current();
        match destination {
            Destination::Login => {
                self.screen = Screen::Login(Self::open_login(cx));
            }
            Destination::Home => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Home(Self::open_home(session, cx));
                }
            }
            _ if self.session.is_some() => {
                self.screen = Screen::Placeholder(Self::open_placeholder(&destination, cx));
            }
            _ => {}
        }
        cx.notify();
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
                this.set_session(Some(session.clone()), cx);
                router::replace(Destination::Home, cx);
            }
        }
    }

    fn on_top_bar_event(
        this: &mut Self,
        _top_bar: Entity<TopBarView>,
        event: &TopBarEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TopBarEvent::ToggleSidebar => {
                let open = !this.sidebar_open;
                // The fold walks the width from wherever the sidebar wears now to the
                // other end, at once on a desktop that asks for stillness; the bar wears
                // the fold's own mark, so it is rebuilt with the state it now shows.
                this.fold = if cx.reduce_motion() {
                    None
                } else {
                    let from = this.fold_width();
                    Some(Fold {
                        started: Instant::now(),
                        from,
                        to: if open { SIDEBAR_WIDTH } else { 0. },
                    })
                };
                this.sidebar_open = open;
                this.top_bar = Self::open_top_bar(this.sidebar_open, cx);
                cx.notify();
            }
            TopBarEvent::Refresh => {
                this.refresh(cx);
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
                this.set_session(None, cx);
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
                        this.set_session(Some(session.clone()), cx);
                        router::replace(Destination::Home, cx);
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
                            Screen::Home(_) | Screen::Placeholder(_) => {}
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let destination = router::trail(cx).read(cx).current();
        let login = matches!(self.screen, Screen::Login(_));
        // A slide travels the width the page itself wears: the whole window on the sign-in,
        // and the panel's own where the margins and the sidebar's fold leave it less, the
        // gutter at the panel's left easing out with the fold itself.
        let width = f32::from(window.bounds().size.width);
        let fold_width = self.fold_width();
        let panel_width = if login {
            width
        } else {
            width
                - PANEL_MARGIN
                - fold_width
                - PANEL_MARGIN * (1. - fold_width / SIDEBAR_WIDTH)
        };
        // The fold walks its own span; while it runs the shell keeps drawing it.
        if let Some(fold) = &self.fold {
            if fold.started.elapsed() >= FOLD_SPAN {
                self.fold = None;
                cx.notify();
            } else {
                window.request_animation_frame();
            }
        }
        let page = self.page(window, cx, panel_width);
        return match login {
            // The sign-in wears the whole window, the way the design lays it out.
            true => div()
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
                .child(page)
                .child(self.stack.clone()),
            // The rest walk in a shell: the bar over the body on the pages that carry a
            // search pill, the sidebar on the window's mantle, and the page in an inset
            // panel of the base color. The pages without a pill float the bar over the
            // sidebar and run the panel up to the window's top, and a folded sidebar
            // leaves the panel the gutter's worth at its left edge.
            false => {
                let floating = search_scope(&destination).is_none();
                // The sidebar rides in a wrapper the fold's width wears and clips, so the
                // fold narrows the walk away with the curve rather than cutting it.
                let sidebar = self.sidebar.as_ref().cloned();
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .bg(with_opacity(theme.sidebar, self.opacity))
                    .text_color(theme.foreground)
                    .font_family("Inter")
                    .when(!floating, |this| this.child(self.top_bar.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when_some(sidebar, |this, sidebar| {
                                return this.child(
                                    div()
                                        .w(px(fold_width))
                                        .overflow_hidden()
                                        .child(sidebar),
                                );
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .mt(if floating {
                                        px(PANEL_MARGIN)
                                    } else {
                                        px(0.)
                                    })
                                    .ml(px(PANEL_MARGIN * (1. - fold_width / SIDEBAR_WIDTH)))
                                    .mr(px(PANEL_MARGIN))
                                    .mb(px(PANEL_MARGIN))
                                    .rounded(theme.radius)
                                    .bg(theme.background)
                                    .overflow_hidden()
                                    .child(page),
                            ),
                    )
                    .when(floating, |this| {
                        return this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .child(self.top_bar.clone()),
                        );
                    })
                    .child(self.stack.clone())
            }
        };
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
