/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, Div, Entity, EventEmitter, Global, Stateful, prelude::*,
};

/// Which kind of item a [`Destination::Detail`] route displays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailKind {
    Movie,
    Series,
}

/// Where the app can be. The map grows as the views do: the sign-in, the home page, the
/// walking lists and libraries of the sidebar, the settings, and the account the sidebar's
/// foot opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Login,
    Home,
    Search,
    Recents,
    Movies,
    Shows,
    Favorites,
    /// A server-provided media library opened from the sidebar's Media section.
    Library {
        id: String,
        name: String,
        collection_type: Option<String>,
    },
    Settings,
    Account,
    /// The page playback would open an item in, stood in for until the player exists.
    Watch,
    /// Movie or series detail screen, addressed directly so Back/Forward keep the item.
    Detail {
        id: String,
        kind: DetailKind,
    },
    /// Individual user playlist view showing its entries with Favorites-style layout.
    Playlist {
        id: String,
        name: String,
    },
}

/// Which way the trail walked to reach a page: pushing a new one on, returning to one the
/// trail holds, or replacing the one the cursor rests on in place. The shell slides the
/// pages the way the walk reads, so it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Back,
    InPlace,
}

/// What the navigation tells the shell on show.
pub enum NavigationEvent {
    /// The navigation moved to a page, and which way it walked.
    Moved {
        destination: Destination,
        direction: Direction,
    },
}

/// The pages the app has shown, newest last, with a cursor that walks back and forward
/// through them. The mechanism comes from Sonora's router; the destinations are this app's.
pub struct Navigation {
    trail: Vec<Destination>,
    at: usize,
}

impl EventEmitter<NavigationEvent> for Navigation {}

impl Navigation {
    pub fn new(start: Destination) -> Self {
        return Self {
            trail: vec![start],
            at: 0,
        };
    }

    pub fn current(&self) -> Destination {
        return self.trail[self.at].clone();
    }

    pub fn can_go_back(&self) -> bool {
        return self.at > 0;
    }

    pub fn can_go_forward(&self) -> bool {
        return self.at + 1 < self.trail.len();
    }

    pub fn go(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if self.current() == destination {
            return;
        }
        self.trail.truncate(self.at + 1);
        self.trail.push(destination.clone());
        self.at = self.trail.len() - 1;
        // Walking to a new page pushes it on, the way a walk forward reads.
        self.arrive(destination, Direction::Forward, cx);
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if !self.can_go_back() {
            return;
        }
        self.at -= 1;
        self.arrive(self.trail[self.at].clone(), Direction::Back, cx);
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if !self.can_go_forward() {
            return;
        }
        self.at += 1;
        self.arrive(self.trail[self.at].clone(), Direction::Forward, cx);
    }

    /// Replaces the current destination without leaving the old one in the history, so Back
    /// and Forward do not revisit a page that was only ever a stand-in. The sign-in flow
    /// takes it, so a sign-in the app has outgrown never sits in the trail to walk back to.
    pub fn replace(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if self.current() == destination {
            return;
        }
        self.trail[self.at] = destination.clone();
        self.arrive(destination, Direction::InPlace, cx);
    }

    /// Leaves the current destination (such as the player), removing it and any forward
    /// entries from history so Forward cannot reopen it.
    pub fn exit_discard(&mut self, cx: &mut Context<Self>) {
        if self.at > 0 {
            self.trail.truncate(self.at);
            self.at = self.trail.len() - 1;
            let destination = self.trail[self.at].clone();
            self.arrive(destination, Direction::Back, cx);
        } else {
            self.trail = vec![Destination::Home];
            self.at = 0;
            self.arrive(Destination::Home, Direction::Back, cx);
        }
    }

    fn arrive(&mut self, destination: Destination, direction: Direction, cx: &mut Context<Self>) {
        cx.emit(NavigationEvent::Moved {
            destination,
            direction,
        });
        cx.notify();
    }
}

#[derive(Clone)]
struct Router(Entity<Navigation>);

impl Global for Router {}

/// Puts the navigation in place at `start`, which the app does once at startup.
pub fn init(start: Destination, cx: &mut App) {
    let navigation = cx.new(|_| return Navigation::new(start));
    cx.set_global(Router(navigation));
}

/// The navigation every caller walks.
pub fn trail(cx: &App) -> Entity<Navigation> {
    let Router(navigation) = cx.global::<Router>();
    return navigation.clone();
}

pub fn navigate(destination: Destination, cx: &mut App) {
    trail(cx).update(cx, |navigation, cx| navigation.go(destination, cx));
}

/// Replaces the current destination so Back and Forward do not revisit it.
pub fn replace(destination: Destination, cx: &mut App) {
    trail(cx).update(cx, |navigation, cx| navigation.replace(destination, cx));
}

pub fn back(cx: &mut App) {
    trail(cx).update(cx, |navigation, cx| navigation.back(cx));
}

pub fn forward(cx: &mut App) {
    trail(cx).update(cx, |navigation, cx| navigation.forward(cx));
}

/// Leaves the current route and discards it (along with any forward history), so pressing
/// Forward cannot reopen a screen whose transient state has been destroyed.
pub fn exit_discard(cx: &mut App) {
    trail(cx).update(cx, |navigation, cx| navigation.exit_discard(cx));
}

/// Makes any stateful div a link to a destination. The role alone makes the link a node; its
/// name stays with the caller, which owns the label the link wraps. The views to come reach
/// for it first.
#[allow(dead_code)]
pub trait Link: Sized {
    fn link(self, to: Destination) -> Self;
}

impl Link for Stateful<Div> {
    fn link(self, to: Destination) -> Self {
        return self
            .role(Role::Link)
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                navigate(to.clone(), cx);
            });
    }
}
