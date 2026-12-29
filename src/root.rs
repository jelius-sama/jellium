/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use futures::StreamExt as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, AnyView, Context, Entity, Focusable as _, Hsla,
    Render, Window, div, prelude::*, px,
};

use router::Direction;
use state::{SystemEvent, SystemState};
use state::toast::{Kind, Toast, Toasts};
use ui::{Glass as _, Springs, Sprung, css_ease};
use views::sidebar::SIDEBAR_WIDTH;

use crate::config::TARGET_OPACITY;
use crate::discord::DiscordPresence;
use crate::http;
use crate::hyprland;
use crate::logging;
use crate::mpris::MprisService;
use crate::notifications::{NotificationTarget, NotificationWatcher};
use crate::themes;
use jellyfin::{JellyfinError, Session};
use router::{Destination, DetailKind, Navigation, NavigationEvent};
use ui::ActiveTheme as _;
use screens::account::{AccountEvent, AccountView};
use screens::detail::{DetailEvent, DetailView};
use screens::home::{HomeEvent, HomeView};
use screens::library::{LibraryEvent, LibraryKind, LibraryScope, LibraryView};
use screens::login::{LoginEvent, LoginView};
use screens::placeholder::PlaceholderView;
use screens::player::{PlayerEvent, PlayerView};
use screens::recents::{RecentsEvent, RecentsView};
use screens::search::{SearchContext, SearchPaletteEvent, SearchPaletteView, SearchView};
use screens::settings::{SettingsEvent, SettingsView};
use screens::splash::SplashView;
use views::chrome::toasts::ToastStack;
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH, TopBarEvent, TopBarView, search_scope};
use views::dialog::DialogOverlay;
use views::dropdown::{DropdownEvent, DropdownView};
use views::sidebar::SidebarView;

/// The gutter the design leaves between the window's edges and the panel, in pixels.
const PANEL_MARGIN: f32 = 8.0;

/// The share of black the sheet's scrim lays over the walk while the sheet stands open.
const SHEET_SCRIM: f32 = 0.4;

/// The span the startup's handover dissolves the page in over, in milliseconds: the splash
/// gives way and the page the session earned arrives under it. Long enough to be felt as a
/// dissolve rather than read as a pop.
const FADE_SPAN: Duration = Duration::from_millis(350);

/// Which page the window shows. The navigation owns which one exists; the root holds the
/// session the pages hand over and follows the trail.
enum Screen {
    Splash(Entity<SplashView>),
    Login(Entity<LoginView>),
    Home(Entity<HomeView>),
    Movies(Entity<LibraryView>),
    Shows(Entity<LibraryView>),
    Favorites(Entity<LibraryView>),
    Recents(Entity<RecentsView>),
    Search(Entity<SearchView>),
    Library(Entity<LibraryView>),
    Detail(Entity<DetailView>),
    Watch(Entity<PlayerView>),
    Settings(Entity<SettingsView>),
    Account(Entity<AccountView>),
    Placeholder(Entity<PlaceholderView>),
}

impl Screen {
    /// The page as an element, for the shell to place and a swap to carry out.
    fn view(self) -> AnyView {
        match self {
            Screen::Splash(splash) => splash.into(),
            Screen::Login(login) => login.into(),
            Screen::Home(home) => home.into(),
            Screen::Movies(movies) => movies.into(),
            Screen::Shows(shows) => shows.into(),
            Screen::Favorites(favorites) => favorites.into(),
            Screen::Recents(recents) => recents.into(),
            Screen::Search(search) => search.into(),
            Screen::Library(library) => library.into(),
            Screen::Detail(detail) => detail.into(),
            Screen::Watch(player) => player.into(),
            Screen::Settings(settings) => settings.into(),
            Screen::Account(account) => account.into(),
            Screen::Placeholder(placeholder) => placeholder.into(),
        }
    }
}

fn media_kind(collection_type: Option<&str>) -> Option<LibraryKind> {
    return match collection_type {
        Some("movies") => Some(LibraryKind::Movies),
        Some("tvshows") => Some(LibraryKind::Shows),
        Some("musicvideos") => Some(LibraryKind::MusicVideos),
        Some("playlists") => Some(LibraryKind::Playlists),
        _ => None,
    };
}

/// One run of a page swap: the page leaving, which way the walk reads between them, and the
/// spring carrying the slide.
struct Swap {
    outgoing: AnyView,
    forward: bool,
    spring: Sprung,
}

/// The root of the window: it paints the background the pages sit on and switches between
/// them as the navigation moves, which the sign-in and the home page drive.
pub struct RootView {
    screen: Screen,
    swap: Option<Swap>,
    /// The width the sidebar's fold springs between, resting at the design's width or at
    /// nothing.
    fold: Sprung,
    /// The share of the walk the bar's modes are: 0 with the body run under the bar, 1 with
    /// the body run up to the window's top, sprung between the two as the walk crosses.
    shell: Sprung,
    /// Whether the startup's handover dissolves the page in, set when the check answers.
    faded: bool,
    /// The loading toast the startup's check raises, taken away when the check answers.
    loading: Option<usize>,
    top_bar: Entity<TopBarView>,
    sidebar: Option<Entity<SidebarView>>,
    sidebar_open: bool,
    /// Whether the narrow window's sheet is open, and the spring carrying its scrim and
    /// its panel together between closed and open.
    sheet_open: bool,
    sheet: Sprung,
    /// Whether the window is narrow enough for the sidebar to ride as a sheet.
    narrow: bool,
    stack: Entity<ToastStack>,
    /// The dropdown a page opened for one of its items, drawn at the window's foot so it
    /// stands over whatever opened it.
    dropdown: Option<Entity<DropdownView>>,
    /// Active glass modal dialog rendered over the full window (sidebar, top bar, and page).
    dialog: Option<Entity<DialogOverlay>>,
    /// Scoped command-palette search overlay opened from the top-bar pill or `/`.
    search_palette: Option<Entity<SearchPaletteView>>,
    session: Option<Session>,
    discord: DiscordPresence,
    mpris: MprisService,
    notifications: NotificationWatcher,
    opacity: f32,
    refocus_screen: bool,
}

impl RootView {
    pub fn new(opacity: f32, cx: &mut Context<Self>) -> Self {
        let settings = storage::load_settings();
        let discord = DiscordPresence::spawn(settings.rich_presence_enabled);
        let mpris = MprisService::new(settings.mpris_enabled, cx);
        let (notifications, mut notification_clicks) =
            NotificationWatcher::spawn(settings.notifications_enabled);
        if let Some(system) = SystemState::entity(cx) {
            cx.subscribe(&system, Self::on_system_event).detach();
        }
        let stack = cx.new(ToastStack::new);
        let navigation = router::trail(cx);
        cx.subscribe(&navigation, Self::on_navigation).detach();
        let top_bar = Self::open_top_bar(true, cx);
        let this = Self {
            screen: Screen::Splash(Self::open_splash(cx)),
            faded: false,
            loading: None,
            swap: None,
            fold: Sprung::at(SIDEBAR_WIDTH),
            shell: Sprung::at(0.),
            top_bar,
            sidebar: None,
            sidebar_open: true,
            sheet_open: false,
            sheet: Sprung::at(0.),
            narrow: false,
            stack,
            dropdown: None,
            dialog: None,
            search_palette: None,
            session: None,
            discord,
            mpris,
            notifications,
            opacity,
            refocus_screen: false,
        };
        // The trail opens on the sign-in, but putting its page on show at birth would walk
        // the splash out over a frame: the splash wears until the startup's check answers,
        // and the fade carries the page the session earned from there.
        this.watch_opacity(cx);
        this.restore_session(cx);
        cx.spawn(async move |this, cx| {
            while let Some(target) = notification_clicks.next().await {
                let _ = this.update(cx, |this, cx| {
                    if this.session.is_none() {
                        return;
                    }
                    match target {
                        NotificationTarget::Episode {
                            series_id,
                            episode_id,
                            season_id,
                            season_number,
                        } => {
                            screens::detail::set_pending_episode(
                                series_id.clone(),
                                episode_id.clone(),
                                season_id.clone(),
                                season_number,
                                cx,
                            );
                            if let Screen::Detail(detail) = &this.screen
                                && detail.read(cx).item_id() == series_id
                            {
                                detail.update(cx, |view, cx| {
                                    view.focus_episode(episode_id, season_id, season_number, cx);
                                });
                            } else {
                                router::navigate(
                                    Destination::Detail {
                                        id: series_id,
                                        kind: DetailKind::Series,
                                    },
                                    cx,
                                );
                            }
                        }
                        NotificationTarget::Movie { movie_id } => {
                            router::navigate(
                                Destination::Detail {
                                    id: movie_id,
                                    kind: DetailKind::Movie,
                                },
                                cx,
                            );
                        }
                        NotificationTarget::Series { series_id } => {
                            router::navigate(
                                Destination::Detail {
                                    id: series_id,
                                    kind: DetailKind::Series,
                                },
                                cx,
                            );
                        }
                        NotificationTarget::RaiseWindow => {}
                    }
                    if let Some(handle) = cx.windows().first().copied() {
                        let _ = handle.update(cx, |_, window, _| {
                            window.activate_window();
                        });
                    }
                });
            }
        })
        .detach();
        // Escape closes the dropdown the page opened, wherever the pointer stands, the way
        // the ui menus close on it.
        let weak = cx.weak_entity();
        gpui::App::observe_keystrokes(&mut *cx, move |event, _window, cx| {
            let key = event.keystroke.key.as_str();
            let mods = event.keystroke.modifiers;
            if key == "escape" {
                let _ = weak.update(cx, |this, cx| {
                    if this.dropdown.is_some() {
                        this.dropdown = None;
                        this.refocus_screen = true;
                        cx.notify();
                    } else if let Some(dialog) = this.dialog.take() {
                        let dismiss = dialog.read(cx).dismiss_action();
                        dismiss(cx);
                        this.refocus_screen = true;
                        cx.notify();
                    } else if let Some(palette) = this.search_palette.clone() {
                        palette.update(cx, |p, cx| p.begin_close(false, cx));
                    }
                });
                return;
            }
            if (key == "/" && !mods.control && !mods.alt && !mods.platform)
                || (key == "k" && mods.control && !mods.alt)
            {
                let _ = weak.update(cx, |this, cx| {
                    if this.dialog.is_some() || this.search_palette.is_some() || this.session.is_none() {
                        return;
                    }
                    let current = router::trail(cx).read(cx).current();
                    if search_scope(&current).is_some() {
                        this.open_search_palette(cx);
                    }
                });
            }
        })
        .detach();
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
            Destination::Movies if matches!(self.screen, Screen::Movies(_)) => None,
            Destination::Shows if matches!(self.screen, Screen::Shows(_)) => None,
            Destination::Favorites if matches!(self.screen, Screen::Favorites(_)) => None,
            Destination::Recents if matches!(self.screen, Screen::Recents(_)) => None,
            Destination::Search if matches!(self.screen, Screen::Search(_)) => None,
            Destination::Settings if matches!(self.screen, Screen::Settings(_)) => None,
            Destination::Account if matches!(self.screen, Screen::Account(_)) => None,
            Destination::Login => Some(Screen::Login(Self::open_login(signed_in, cx))),
            Destination::Home => Some(match &self.session {
                Some(session) => Screen::Home(Self::open_home(session, cx)),
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Movies => Some(match &self.session {
                Some(session) => {
                    Screen::Movies(Self::open_library(LibraryKind::Movies, session, cx))
                }
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Shows => Some(match &self.session {
                Some(session) => {
                    Screen::Shows(Self::open_library(LibraryKind::Shows, session, cx))
                }
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Favorites => Some(match &self.session {
                Some(session) => {
                    Screen::Favorites(Self::open_library(LibraryKind::Favorites, session, cx))
                }
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Recents => Some(match &self.session {
                Some(session) => Screen::Recents(Self::open_recents(session, cx)),
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Search => Some(match &self.session {
                Some(session) => Screen::Search(Self::open_search(session, cx)),
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Library {
                id,
                name,
                collection_type,
            } => match (&self.session, media_kind(collection_type.as_deref())) {
                (Some(session), Some(kind)) => {
                    let keep = match &self.screen {
                        Screen::Library(library) => library.read(cx).scope_id() == Some(id.as_str()),
                        _ => false,
                    };
                    if keep {
                        None
                    } else {
                        let scope = LibraryScope {
                            id: id.clone(),
                            name: name.clone(),
                        };
                        Some(Screen::Library(Self::open_scoped_library(
                            kind, scope, session, cx,
                        )))
                    }
                }
                (Some(_), None) => {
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
                (None, _) => Some(Screen::Login(Self::open_login(false, cx))),
            },
            Destination::Detail { id, kind } => match &self.session {
                Some(session) => {
                    let keep = match &self.screen {
                        Screen::Detail(detail) => detail.read(cx).item_id() == id.as_str(),
                        _ => false,
                    };
                    if keep {
                        None
                    } else {
                        Some(Screen::Detail(Self::open_detail(
                            session,
                            id.clone(),
                            *kind,
                            cx,
                        )))
                    }
                }
                None => Some(Screen::Login(Self::open_login(false, cx))),
            },
            Destination::Playlist { id, name } => match &self.session {
                Some(session) => {
                    let keep = match &self.screen {
                        Screen::Library(library) => {
                            let lib = library.read(cx);
                            lib.kind() == LibraryKind::PlaylistDetail
                                && lib.scope_id() == Some(id.as_str())
                        }
                        _ => false,
                    };
                    if keep {
                        None
                    } else {
                        let scope = LibraryScope {
                            id: id.clone(),
                            name: name.clone(),
                        };
                        Some(Screen::Library(Self::open_scoped_library(
                            LibraryKind::PlaylistDetail,
                            scope,
                            session,
                            cx,
                        )))
                    }
                }
                None => Some(Screen::Login(Self::open_login(false, cx))),
            },
            Destination::Watch => match &self.session {
                Some(session) => {
                    let request = views::playback::take(cx).or_else(|| {
                        return views::pick::current(&Destination::Watch, cx).map(|item| {
                            return views::playback::PlayRequest::single(item, false);
                        });
                    });
                    match request {
                        Some(req) => Some(Screen::Watch(Self::open_player(session, req, cx))),
                        None => {
                            // Never leave the player open without a fresh playback context.
                            router::exit_discard(cx);
                            return;
                        }
                    }
                }
                None => Some(Screen::Login(Self::open_login(false, cx))),
            },
            Destination::Settings => Some(match &self.session {
                Some(session) => Screen::Settings(Self::open_settings(session, cx)),
                None => Screen::Login(Self::open_login(false, cx)),
            }),
            Destination::Account => Some(match &self.session {
                Some(session) => Screen::Account(Self::open_account(session, cx)),
                None => Screen::Login(Self::open_login(false, cx)),
            }),
        };
        let Some(incoming) = incoming else {
            return;
        };
        // Dropping the outgoing Watch screen destroys its PlayerView, queue, and mpv handle.
        if matches!(self.screen, Screen::Watch(_)) && !matches!(incoming, Screen::Watch(_)) {
            views::playback::clear(cx);
            self.screen = incoming;
            self.swap = None;
            cx.notify();
            return;
        }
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
            spring: Sprung::at(0.),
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
                // The walk leaves the sheet behind, the way a drawer closes once its
                // destination is chosen.
                this.sheet_open = false;
                // And the dropdown with it, since the page that opened it is no longer the
                // page on show.
                this.dropdown = None;
                this.show(destination, *direction, cx);
            }
        }
    }

    /// Builds the splash the startup wears while its check runs.
    fn open_splash(cx: &mut Context<Self>) -> Entity<SplashView> {
        let splash = cx.new(|_| return SplashView::new());
        return splash;
    }

    /// Builds the login page and signs the root up for its sign-ins and saved-session events.
    fn open_login(can_go_back: bool, cx: &mut Context<Self>) -> Entity<LoginView> {
        let login = cx.new(|cx| return LoginView::with_back(can_go_back, cx));
        cx.subscribe(&login, Self::on_login_event).detach();
        return login;
    }

    /// Builds the home page for a fresh session and signs the root up for its dropdowns.
    fn open_home(session: &Session, cx: &mut Context<Self>) -> Entity<HomeView> {
        let home = cx.new(|cx| return HomeView::new(session.clone(), cx));
        cx.subscribe(&home, Self::on_home_event).detach();
        return home;
    }

    /// Builds a library grid screen (Movies, Shows, or Favorites) and subscribes to its dropdown events.
    fn open_library(
        kind: LibraryKind,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Entity<LibraryView> {
        let library = cx.new(|cx| return LibraryView::new(kind, session.clone(), cx));
        cx.subscribe(&library, Self::on_library_event).detach();
        return library;
    }

    /// Builds a library grid screen scoped to a specific server media library.
    fn open_scoped_library(
        kind: LibraryKind,
        scope: LibraryScope,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Entity<LibraryView> {
        let library = cx.new(|cx| return LibraryView::new_scoped(kind, scope, session.clone(), cx));
        cx.subscribe(&library, Self::on_library_event).detach();
        return library;
    }

    /// Builds the recents screen and subscribes to its dropdown events.
    fn open_recents(session: &Session, cx: &mut Context<Self>) -> Entity<RecentsView> {
        let recents = cx.new(|cx| return RecentsView::new(session.clone(), cx));
        cx.subscribe(&recents, Self::on_recents_event).detach();
        return recents;
    }

    /// Builds the dedicated global search screen.
    fn open_search(session: &Session, cx: &mut Context<Self>) -> Entity<SearchView> {
        return cx.new(|cx| return SearchView::new(session.clone(), cx));
    }

    fn open_search_palette(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let current = router::trail(cx).read(cx).current();
        let context = SearchContext::from_destination(&current);
        let palette = cx.new(|cx| return SearchPaletteView::new(session, context, cx));
        cx.subscribe(&palette, Self::on_search_palette_event).detach();
        self.dropdown = None;
        self.search_palette = Some(palette);
        cx.notify();
    }

    fn on_search_palette_event(
        this: &mut Self,
        _palette: Entity<SearchPaletteView>,
        event: &SearchPaletteEvent,
        cx: &mut Context<Self>,
    ) {
        this.search_palette = None;
        this.refocus_screen = true;
        match event {
            SearchPaletteEvent::Close => {}
            SearchPaletteEvent::OpenGlobalSearch(query) => {
                screens::search::set_pending_query(query.clone(), cx);
                router::navigate(Destination::Search, cx);
            }
        }
        cx.notify();
    }

    /// Builds a movie or show detail screen and subscribes to its dropdown events.
    fn open_detail(
        session: &Session,
        id: String,
        kind: DetailKind,
        cx: &mut Context<Self>,
    ) -> Entity<DetailView> {
        let detail = cx.new(|cx| return DetailView::new(session.clone(), id, kind, cx));
        cx.subscribe(&detail, Self::on_detail_event).detach();
        return detail;
    }

    /// Builds the full-window player screen and subscribes to its exit event.
    fn open_player(
        session: &Session,
        request: views::playback::PlayRequest,
        cx: &mut Context<Self>,
    ) -> Entity<PlayerView> {
        let player = cx.new(|cx| return PlayerView::new(session.clone(), request, cx));
        cx.subscribe(&player, Self::on_player_event).detach();
        return player;
    }

    fn on_player_event(
        _this: &mut Self,
        _player: Entity<PlayerView>,
        event: &PlayerEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            PlayerEvent::Exit => {
                SystemState::clear_now_playing(cx);
                views::playback::clear(cx);
                router::exit_discard(cx);
            }
        }
    }

    fn on_system_event(
        this: &mut Self,
        _system: Entity<SystemState>,
        event: &SystemEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            SystemEvent::SettingsChanged => {
                let settings = storage::load_settings();
                logging::set_level(settings.log_level);
                logging::trigger_cleanup_check();
                this.mpris.set_enabled(settings.mpris_enabled, cx);
                this.discord.set_enabled(settings.rich_presence_enabled);
                this.notifications.set_enabled(settings.notifications_enabled);
                let net_cfg = crate::network_config(&settings);
                jellyfin::configure_network(net_cfg.clone());
                http::reconfigure(&net_cfg, settings.cache_max_mb);
            }
            SystemEvent::NowPlaying(np) => {
                this.mpris.update(np.clone());
                this.discord.update(np.clone());
            }
        }
    }

    /// Builds the settings screen and subscribes to its dropdown events.
    fn open_settings(session: &Session, cx: &mut Context<Self>) -> Entity<SettingsView> {
        let settings = cx.new(|cx| return SettingsView::new(session.clone(), cx));
        cx.subscribe(&settings, Self::on_settings_event).detach();
        return settings;
    }

    /// Builds the account page and signs the root up for session actions.
    fn open_account(session: &Session, cx: &mut Context<Self>) -> Entity<AccountView> {
        let account = cx.new(|cx| return AccountView::new(session.clone(), cx));
        cx.subscribe(&account, Self::on_account_event).detach();
        return account;
    }

    /// Builds the sidebar the shell walks the pages from, for a fresh session.
    fn open_sidebar(session: &Session, cx: &mut Context<Self>) -> Entity<SidebarView> {
        let sidebar = cx.new(|cx| return SidebarView::new(session.clone(), cx));
        return sidebar;
    }

    /// Whether the walk's sidebar is shown: the folded rail on the wide window, the open
    /// sheet on the narrow one.
    fn shown(&self) -> bool {
        if self.narrow {
            self.sheet_open
        } else {
            self.sidebar_open
        }
    }

    /// Builds the bar the window walks with, holding the pill shown if the page on show
    /// carries one, and signs the root up for its asks.
    fn open_top_bar(shown: bool, cx: &mut Context<Self>) -> Entity<TopBarView> {
        let pill = search_scope(&router::trail(cx).read(cx).current()).is_some();
        let top_bar = cx.new(|_| return TopBarView::new(shown, pill));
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
        if session.is_none() {
            self.dialog = None;
        }
        self.notifications.set_session(session.clone());
        self.session = session.clone();
        self.sidebar = self
            .session
            .as_ref()
            .map(|session| Self::open_sidebar(session, cx));
        if let Some(session) = session {
            let check = session.clone();
            cx.spawn(async move |this, cx| {
                let profile = cx
                    .background_executor()
                    .spawn(async move {
                        return jellyfin::user_profile(&check);
                    })
                    .await;
                if let Ok(profile) = profile {
                    let _ = this.update(cx, |this, cx| {
                        let still_same = this.session.as_ref().is_some_and(|active| {
                            return active.server == session.server
                                && active.user_id == session.user_id;
                        });
                        if still_same && let Some(sidebar) = &this.sidebar {
                            let avatar = jellyfin::avatar_url(&session, &profile, 64);
                            sidebar.update(cx, |sidebar, cx| {
                                sidebar.set_admin(profile.is_admin, cx);
                                sidebar.set_avatar_url(avatar, cx);
                            });
                        }
                    });
                }
            })
            .detach();
        }
    }

    /// The page on show, or the run of a swap mid-slide: the leaving and the arriving page
    /// side by side in a row the shell slides, the outgoing one dimming as the incoming one
    /// takes the place. `width` is the panel's own, which the slide travels.
    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>, width: f32) -> AnyElement {
        let arriving = |screen: &Screen| -> AnyView {
            return match screen {
                Screen::Splash(splash) => splash.clone().into(),
                Screen::Login(login) => login.clone().into(),
                Screen::Home(home) => home.clone().into(),
                Screen::Movies(movies) => movies.clone().into(),
                Screen::Shows(shows) => shows.clone().into(),
                Screen::Favorites(favorites) => favorites.clone().into(),
                Screen::Recents(recents) => recents.clone().into(),
                Screen::Search(search) => search.clone().into(),
                Screen::Library(library) => library.clone().into(),
                Screen::Detail(detail) => detail.clone().into(),
                Screen::Watch(player) => player.clone().into(),
                Screen::Settings(settings) => settings.clone().into(),
                Screen::Account(account) => account.clone().into(),
                Screen::Placeholder(placeholder) => placeholder.clone().into(),
            };
        };
        let Some(swap) = self.swap.as_mut() else {
            return arriving(&self.screen).into_any_element();
        };
        let progress = swap.spring.follow(1., Springs::FLIGHT, 0.001, window, cx);
        let forward = swap.forward;
        let outgoing = swap.outgoing.clone();
        // TODO: replace the slide with the new Android activity transition — the arriving
        // page starting a little scaled down and scaling up as it animates in, the leaving
        // one scaling down with it — instead of sliding edge to edge.
        // TODO(perf): Swap lays out and renders both full pages (including Wash shaders and
        // cover artwork) with opacity on every spring frame; consider caching the outgoing
        // page or simplifying transitions to eliminate navigation stutter. Also note dev
        // builds leave image/fast_image_resize/resvg unoptimized (only gpui uses opt-level = 3).
        if swap.spring.resting() && progress >= 1. {
            // The slide has landed: the leaving page goes and the arriving one stands alone.
            self.swap = None;
            cx.notify();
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
                self.screen = Screen::Login(Self::open_login(self.session.is_some(), cx));
            }
            Destination::Home => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Home(Self::open_home(session, cx));
                }
            }
            Destination::Movies => {
                if let Some(session) = &self.session {
                    self.screen =
                        Screen::Movies(Self::open_library(LibraryKind::Movies, session, cx));
                }
            }
            Destination::Shows => {
                if let Some(session) = &self.session {
                    self.screen =
                        Screen::Shows(Self::open_library(LibraryKind::Shows, session, cx));
                }
            }
            Destination::Favorites => {
                if let Some(session) = &self.session {
                    self.screen =
                        Screen::Favorites(Self::open_library(LibraryKind::Favorites, session, cx));
                }
            }
            Destination::Recents => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Recents(Self::open_recents(session, cx));
                }
            }
            Destination::Search => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Search(Self::open_search(session, cx));
                }
            }
            Destination::Library {
                id,
                name,
                collection_type,
            } => {
                if let Some(session) = &self.session {
                    self.screen = match media_kind(collection_type.as_deref()) {
                        Some(kind) => {
                            let scope = LibraryScope { id, name };
                            Screen::Library(Self::open_scoped_library(kind, scope, session, cx))
                        }
                        None => Screen::Placeholder(Self::open_placeholder(
                            &Destination::Library {
                                id,
                                name,
                                collection_type,
                            },
                            cx,
                        )),
                    };
                }
            }
            Destination::Detail { id, kind } => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Detail(Self::open_detail(session, id, kind, cx));
                }
            }
            Destination::Playlist { id, name } => {
                if let Some(session) = &self.session {
                    let scope = LibraryScope { id, name };
                    self.screen = Screen::Library(Self::open_scoped_library(
                        LibraryKind::PlaylistDetail,
                        scope,
                        session,
                        cx,
                    ));
                }
            }
            Destination::Settings => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Settings(Self::open_settings(session, cx));
                }
            }
            Destination::Account => {
                if let Some(session) = &self.session {
                    self.screen = Screen::Account(Self::open_account(session, cx));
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
        login: Entity<LoginView>,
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
            LoginEvent::SwitchSession(stored) => {
                let stored = stored.clone();
                // Returning to the already-active session does not need a network check.
                if let Some(current) = &this.session
                    && stored.matches(current)
                {
                    router::replace(Destination::Home, cx);
                    return;
                }
                let check = stored.session.clone();
                let login_weak = login.downgrade();
                cx.spawn(async move |this, cx| {
                    let verified = cx
                        .background_executor()
                        .spawn(async move {
                            return jellyfin::verify_session(&check);
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| match verified {
                        Ok(()) => {
                            let id = stored.id;
                            cx.background_executor()
                                .spawn(async move {
                                    match storage::set_active_session(id) {
                                        Ok(_) => {}
                                        Err(err) => eprintln!("[storage] {}", err),
                                    }
                                })
                                .detach();
                            this.set_session(Some(stored.session), cx);
                            router::replace(Destination::Home, cx);
                        }
                        Err(err) => {
                            let expired = matches!(
                                &err,
                                JellyfinError::Status(status)
                                    if matches!(status.as_u16(), 401 | 403)
                            );
                            if expired {
                                Toasts::show(
                                    Kind::Warning,
                                    "Your session expired. Sign in again to update it.",
                                    cx,
                                );
                            } else {
                                Toasts::with_detail(
                                    Kind::Failed,
                                    "Could not switch session",
                                    err.to_string(),
                                    cx,
                                );
                            }
                            let _ = login_weak.update(cx, |login, cx| {
                                login.finish_switch(cx);
                                if expired {
                                    login.prefill(
                                        &stored.session.server,
                                        &stored.session.username,
                                        cx,
                                    );
                                }
                            });
                        }
                    });
                })
                .detach();
            }
            LoginEvent::Deleted(id) => {
                // If the deleted session matches the currently active one, clear it in memory.
                if let Some(current) = &this.session {
                    let still_active = storage::load_active_session()
                        .map(|active| return active.id != *id && active.matches(current))
                        .unwrap_or(false);
                    if !still_active {
                        this.set_session(None, cx);
                    }
                }
            }
            LoginEvent::Back => {
                if this.session.is_some() {
                    router::back(cx);
                }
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
                // The fold opens the sheet on the narrow window and folds the rail on the
                // wide one; the bar wears the state it now shows, so it is rebuilt.
                if this.narrow {
                    this.sheet_open = !this.sheet_open;
                } else {
                    this.sidebar_open = !this.sidebar_open;
                }
                this.top_bar = Self::open_top_bar(this.shown(), cx);
                cx.notify();
            }
            TopBarEvent::Refresh => {
                this.refresh(cx);
            }
            TopBarEvent::OpenSearch => {
                this.open_search_palette(cx);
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
            HomeEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
        }
    }

    fn on_library_event(
        this: &mut Self,
        _library: Entity<LibraryView>,
        event: &LibraryEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            LibraryEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
        }
    }

    fn on_recents_event(
        this: &mut Self,
        _recents: Entity<RecentsView>,
        event: &RecentsEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            RecentsEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
        }
    }

    fn on_detail_event(
        this: &mut Self,
        _detail: Entity<DetailView>,
        event: &DetailEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DetailEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
        }
    }

    fn on_settings_event(
        this: &mut Self,
        _settings: Entity<SettingsView>,
        event: &SettingsEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            SettingsEvent::Dialog(overlay) => {
                this.dialog = overlay.clone();
                cx.notify();
            }
            SettingsEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
            SettingsEvent::AppearanceChanged {
                theme,
                reduce_motion,
            } => {
                themes::apply_motion(*reduce_motion, cx);
                themes::apply(*theme, cx);
                cx.notify();
            }
        }
    }

    fn on_dropdown_event(
        this: &mut Self,
        _dropdown: Entity<DropdownView>,
        _event: &DropdownEvent,
        cx: &mut Context<Self>,
    ) {
        match _event {
            DropdownEvent::Close => {
                this.dropdown = None;
                this.refocus_screen = true;
                cx.notify();
            }
        }
    }

    fn on_account_event(
        this: &mut Self,
        _account: Entity<AccountView>,
        event: &AccountEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AccountEvent::SignedOut => {
                let leaving = this.session.clone();
                cx.background_executor()
                    .spawn(async move {
                        if let Some(session) = leaving {
                            let _ = jellyfin::sign_out(&session);
                        }
                        match storage::clear_session() {
                            Ok(_) => {}
                            Err(err) => eprintln!("[storage] {}", err),
                        }
                    })
                    .detach();
                this.set_session(None, cx);
                router::replace(Destination::Login, cx);
            }
            AccountEvent::SwitchServer => {
                router::navigate(Destination::Login, cx);
            }
            AccountEvent::SwitchSession(stored) => {
                let stored = stored.as_ref().clone();
                let check = stored.session.clone();
                cx.spawn(async move |this, cx| {
                    let verified = cx
                        .background_executor()
                        .spawn(async move {
                            return jellyfin::verify_session(&check);
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| match verified {
                        Ok(()) => {
                            let id = stored.id;
                            cx.background_executor()
                                .spawn(async move {
                                    match storage::set_active_session(id) {
                                        Ok(_) => {}
                                        Err(err) => eprintln!("[storage] {}", err),
                                    }
                                })
                                .detach();
                            this.set_session(Some(stored.session), cx);
                            router::replace(Destination::Home, cx);
                        }
                        Err(err) => {
                            Toasts::with_detail(
                                Kind::Failed,
                                "Could not switch session",
                                err.to_string(),
                                cx,
                            );
                        }
                    });
                })
                .detach();
            }
            AccountEvent::ProfileLoaded {
                is_admin,
                avatar_url,
            } => {
                if let Some(sidebar) = &this.sidebar {
                    let is_admin = *is_admin;
                    let avatar_url = avatar_url.clone();
                    sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_admin(is_admin, cx);
                        sidebar.set_avatar_url(avatar_url, cx);
                    });
                }
            }
            AccountEvent::UsernameUpdated(username) => {
                if let Some(session) = &mut this.session {
                    session.username = username.clone();
                }
                if let Some(sidebar) = &this.sidebar {
                    let username = username.clone();
                    sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_username(username, cx);
                    });
                }
            }
            AccountEvent::SessionUpdated(stored) => {
                let stored = stored.as_ref().clone();
                if stored.is_active {
                    this.set_session(Some(stored.session), cx);
                }
            }
            AccountEvent::Dialog(overlay) => {
                this.dialog = overlay.clone();
                cx.notify();
            }
            AccountEvent::Dropdown(dropdown) => {
                this.dropdown = Some(dropdown.clone());
                cx.subscribe(dropdown, Self::on_dropdown_event).detach();
                cx.notify();
            }
        }
    }

    /// Brings back the active sign-in the app kept, if the server still knows it. While the
    /// server is asked the splash stays up; a token the server turned down is forgotten
    /// (keeping other saved sessions intact), and a server that could not be asked is left
    /// alone, so an offline start keeps the session for the next one.
    fn restore_session(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let kept = cx
                .background_executor()
                .spawn(async {
                    if let Some(raw_id) = storage::load_meta("launch_session_id")
                        && let Ok(id) = raw_id.trim().parse::<i64>()
                        && let Some(chosen) = storage::load_sessions()
                            .into_iter()
                            .find(|item| return item.id == id)
                    {
                        let _ = storage::set_active_session(chosen.id);
                        return Some(chosen);
                    }
                    return storage::load_active_session();
                })
                .await;
            let stored = match kept {
                Some(stored) => stored,
                None => {
                    let _ = this.update(cx, |this, cx| this.finish_restore(None, None, cx));
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.loading = Some(Toasts::post(
                    Toast::new(Kind::Info, "Checking your session").persist(),
                    cx,
                ));
            });
            let check = stored.session.clone();
            let verified = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::verify_session(&check);
                })
                .await;
            let _ = this.update(cx, |this, cx| match verified {
                Ok(()) => this.finish_restore(Some(stored.session), None, cx),
                Err(err) => {
                    if let JellyfinError::Status(status) = &err
                        && matches!(status.as_u16(), 401 | 403)
                    {
                        let id = stored.id;
                        cx.background_executor()
                            .spawn(async move {
                                match storage::delete_session(id) {
                                    Ok(_) => {}
                                    Err(err) => eprintln!("[storage] {}", err),
                                }
                            })
                            .detach();
                        Toasts::show(
                            Kind::Warning,
                            "Your session expired. Sign in again to update it.",
                            cx,
                        );
                    }
                    this.finish_restore(None, Some(stored.session), cx);
                }
            });
        })
        .detach();
    }

    /// Ends the startup's check: the loading toast, if one ran, goes with the splash, and
    /// the page the session earned comes in under a fade rather than a walk — a walk there
    /// would read as a navigation rather than a startup. The trail follows the session, so
    /// Back never leads to a sign-in the app has outgrown.
    fn finish_restore(
        &mut self,
        accepted: Option<Session>,
        kept: Option<Session>,
        cx: &mut Context<Self>,
    ) {
        if let Some(loading) = self.loading.take() {
            Toasts::discard(loading, cx);
        }
        if !cx.reduce_motion() {
            self.faded = true;
        }
        match accepted {
            Some(session) => {
                self.screen = Screen::Home(Self::open_home(&session, cx));
                self.set_session(Some(session), cx);
                router::replace(Destination::Home, cx);
            }
            None => {
                let login = Self::open_login(false, cx);
                if let Some(kept) = &kept {
                    login.update(cx, |login, cx| {
                        login.prefill(&kept.server, &kept.username, cx);
                    });
                }
                self.screen = Screen::Login(login);
            }
        }
        cx.notify();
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
        // restore focus once the dropdown is gone
        if self.refocus_screen && self.dropdown.is_none() {
            self.refocus_screen = false;
            match &self.screen {
                Screen::Home(home) => {
                    let handle = home.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Movies(movies) => {
                    let handle = movies.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Shows(shows) => {
                    let handle = shows.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Favorites(favorites) => {
                    let handle = favorites.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Recents(recents) => {
                    let handle = recents.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Library(library) => {
                    let handle = library.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Detail(detail) => {
                    let handle = detail.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Settings(settings) => {
                    let handle = settings.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                Screen::Watch(player) => {
                    let handle = player.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        window.focus(&handle, cx);
                    });
                }
                _ => {}
            }
        }

        let theme = *cx.theme();
        let destination = router::trail(cx).read(cx).current();
        // The sign-in, splash, and video player wear the whole window; the rest walk in the shell.
        let full = matches!(
            self.screen,
            Screen::Login(_) | Screen::Splash(_) | Screen::Watch(_)
        );
        // A slide travels the width the page itself wears: the whole window on the sign-in,
        // and the panel's own where the margins and the sidebar's fold leave it less, the
        // gutter at the panel's left easing out with the fold itself.
        let width = f32::from(window.bounds().size.width);
        // Below the narrow threshold the sidebar rides as a sheet over the walk instead of
        // the walk's own column, and the bar wears the sheet's state, so crossing the
        // threshold rebuilds it.
        let narrow = width < NARROW_WIDTH;
        if narrow != self.narrow {
            self.narrow = narrow;
            self.top_bar = Self::open_top_bar(self.shown(), cx);
            cx.notify();
        }
        // The fold springs the sidebar's width between the design's and nothing, the way
        // the walks spring, and a desktop that asks for stillness gets the fold at once.
        // The narrow window has no rail to fold, so its width rests at nothing.
        let target = if self.narrow || !self.sidebar_open {
            0.
        } else {
            SIDEBAR_WIDTH
        };
        let fold_width = if cx.reduce_motion() {
            self.fold.jump(target);
            target
        } else {
            self.fold
                .follow(target, Springs::RESPONSIVE, 0.5, window, cx)
        };
        // The sheet rides the narrow window's overlay: one spring walks its scrim and its
        // panel together between closed and open, and a desktop that asks for stillness
        // gets the sheet at once.
        let sheet_target = if self.narrow && self.sheet_open {
            1.
        } else {
            0.
        };
        let sheet = if cx.reduce_motion() {
            self.sheet.jump(sheet_target);
            sheet_target
        } else {
            self.sheet
                .follow(sheet_target, Springs::FLIGHT, 0.001, window, cx)
        };
        let panel_width = if full {
            width
        } else if self.narrow {
            // The narrow window runs the page edge-to-edge with no outer gutter, so the
            // slide travels the full window width.
            width
        } else {
            width - PANEL_MARGIN - fold_width - PANEL_MARGIN * (1. - fold_width / SIDEBAR_WIDTH)
        };
        let page = self.page(window, cx, panel_width);
        // The startup's handover dissolves the page in as the splash gives way, on gpui's
        // own animation clock so the dissolve is felt rather than guessed at; the walks
        // between pages slide, and this fade is only for that handover.
        let page = if self.faded {
            page.with_animation(
                "startup-fade",
                Animation::new(FADE_SPAN).with_easing(css_ease),
                |page, delta| {
                    return div()
                        // The wrapper wears the whole of its host, or the page's own
                        // full size would resolve against a box shrunk to its content.
                        .size_full()
                        .opacity(delta.clamp(0., 1.))
                        .child(page)
                        .into_any_element();
                },
            )
            .into_any_element()
        } else {
            page
        };
        return match full {
            // The sign-in and the splash wear the whole window, the way the design lays
            // the sign-in out.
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
                .child(ui::lingers())
                .child(self.stack.clone()),
            // The rest walk in a shell: the bar over the body on the pages that carry a
            // search pill, the sidebar on the window's mantle, and the page in an inset
            // panel of the base color. The pages without a pill float the bar over the
            // sidebar and run the panel up to the window's top, and a folded sidebar
            // leaves the panel the gutter's worth at its left edge.
            false => {
                // The walk between the bar's modes eases on the wide window alone: a
                // spring walks the room the column leaves for the bar, and with it the
                // panel's top gutter and the sidebar's head, so neither the page nor the
                // sidebar cuts between the modes. The narrow window shows no pill at all,
                // so its bar floats over the walk everywhere and the distinction between
                // the modes belongs to the wide window alone.
                let floating = self.narrow || search_scope(&destination).is_none();
                let target = f32::from(floating);
                let shell = if self.narrow || cx.reduce_motion() {
                    self.shell.jump(target);
                    target
                } else {
                    self.shell
                        .follow(target, Springs::RESPONSIVE, 0.001, window, cx)
                };
                // The sidebar rides in a wrapper the fold's width wears and clips, so the
                // fold narrows the walk away with the curve rather than cutting it. On the
                // narrow window the sidebar rides in the sheet instead of the column.
                let sidebar = self.sidebar.as_ref().cloned();
                let column = if self.narrow { None } else { sidebar.clone() };
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .bg(theme.sidebar)
                    .text_color(theme.foreground)
                    .font_family("Inter")
                    // The room the column leaves for the bar while the body sits below it.
                    .child(div().h(px(BAR_HEIGHT * (1. - shell))))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when_some(column, |this, sidebar| {
                                // The wrapper is a flex row so the sidebar stretches to
                                // the height the fold's width wears, and with it the
                                // settings and the account at its foot to the bottom; its
                                // head leaves the bar room as the walk leaves the modes.
                                return this.child(
                                    div()
                                        .flex()
                                        .w(px(fold_width))
                                        .pt(px(BAR_HEIGHT * shell))
                                        .overflow_hidden()
                                        .child(sidebar),
                                );
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .mt(if self.narrow {
                                        px(0.)
                                    } else {
                                        px(PANEL_MARGIN * shell)
                                    })
                                    .ml(if self.narrow {
                                        px(0.)
                                    } else {
                                        px(PANEL_MARGIN * (1. - fold_width / SIDEBAR_WIDTH))
                                    })
                                    .mr(if self.narrow {
                                        px(0.)
                                    } else {
                                        px(PANEL_MARGIN)
                                    })
                                    .mb(if self.narrow {
                                        px(0.)
                                    } else {
                                        px(PANEL_MARGIN)
                                    })
                                    .rounded(if self.narrow {
                                        px(0.)
                                    } else {
                                        theme.radius
                                    })
                                    .bg(theme.background)
                                    .overflow_hidden()
                                    .child(page),
                            ),
                    )
                    // The bar rides the window's top in both modes, so it never jumps
                    // between them; in narrow mode it uses a frosted glass surface with
                    // occlusion so scrolled content blurs cleanly behind it without
                    // receiving clicks through disabled buttons.
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .when(self.narrow, |this| {
                                let bar = this
                                    .h(px(BAR_HEIGHT))
                                    .border_b_1()
                                    .border_color(theme.border.opacity(0.4))
                                    .occlude();
                                return match ui::blurring(cx) {
                                    true => bar.bar_surface(cx),
                                    false => bar.bg(theme.sidebar),
                                };
                            })
                            .child(self.top_bar.clone()),
                    )
                    // The sheet stands over the walk on the narrow window: its scrim
                    // fades and its panel slides in with one spring, pressed away by the
                    // scrim or by the walk itself.
                    .when(sheet > 0., |this| {
                        return this
                            .child(
                                div()
                                    .id("sheet-scrim")
                                    .role(gpui::accesskit::Role::Button)
                                    .aria_label("Close the sheet")
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .bg(Hsla::black().opacity(SHEET_SCRIM * sheet))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.sheet_open = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("sheet-panel")
                                    .role(gpui::accesskit::Role::Dialog)
                                    .aria_label("Navigation")
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(px((sheet - 1.) * SIDEBAR_WIDTH))
                                    .w(px(SIDEBAR_WIDTH))
                                    .bg(theme.background)
                                    .rounded_r(theme.radius)
                                    .overflow_hidden()
                                    // A flex row so the sidebar stretches to the panel's
                                    // height, and with it the settings and the account at
                                    // its foot to the bottom.
                                    .flex()
                                    .when_some(sidebar.clone(), |this, sidebar| {
                                        return this.child(sidebar);
                                    }),
                            );
                    })
                    .when_some(self.dialog.clone(), |this, dialog| {
                        return this.child(dialog);
                    })
                    // The dropdown a page opened stands over the walk and any open dialog,
                    // the way the toast stack does.
                    .when_some(self.dropdown.clone(), |this, dropdown| {
                        return this.child(dropdown);
                    })
                    .when_some(self.search_palette.clone(), |this, palette| {
                        return this.child(palette);
                    })
                    .child(ui::lingers())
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
