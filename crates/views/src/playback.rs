/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{App, Global};

use jellyfin::{FavoriteFilter, Item, MovieFilter, ShowFilter, SortField, SortOrder};
use router::Destination;

/// Which non-show library kind backs a lazy `LibraryPage` playback queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueLibraryKind {
    Movies,
    MusicVideos,
}

/// A playback request handed to `PlayerView` when navigating to `Destination::Watch`.
/// Consumed and destroyed immediately when the player opens so stale queues never linger.
#[derive(Clone, Debug)]
pub struct PlayRequest {
    pub initial: Item,
    /// When `true`, ignore server resume progress and start strictly at `00:00`.
    /// When `false`, start 3 seconds before the server resume timestamp (clamped to `00:00`).
    pub from_start: bool,
    pub context: QueueContext,
}

impl PlayRequest {
    /// Plays a single item with no queued neighbors.
    pub fn single(item: Item, from_start: bool) -> Self {
        return Self {
            initial: item,
            from_start,
            context: QueueContext::Single,
        };
    }
}

/// Context-dependent queue specification defined by the screen that initiated playback.
#[derive(Clone, Debug)]
pub enum QueueContext {
    /// Standalone playback (Recents, single movie from detail page, etc.).
    Single,
    /// Exact ordered list displayed in the caller (e.g. Home Continue Watching).
    List {
        items: Vec<Item>,
        start_index: usize,
    },
    /// Movies or MusicVideos grid (optionally scoped to a parent library), seeded with
    /// currently loaded items and lazily extended with additional pages as playback advances.
    LibraryPage {
        kind: QueueLibraryKind,
        parent_id: Option<String>,
        items: Vec<Item>,
        start_index: usize,
        filter: MovieFilter,
        sort: SortField,
        order: SortOrder,
        total: usize,
    },
    /// Individual show detail screen: loads all seasons and episodes (including Season 0
    /// when returned by the server) in season/episode order.
    Series {
        series_id: String,
        series_name: String,
        /// Start at the very first episode instead of the selected/next-up episode.
        start_from_first: bool,
    },
    /// Shows screen (optionally scoped): walks shows in display order, lazily expanding
    /// each show's seasons and episodes as needed.
    ShowsLibrary {
        parent_id: Option<String>,
        shows: Vec<Item>,
        start_show_index: usize,
        filter: ShowFilter,
        sort: SortField,
        order: SortOrder,
        total: usize,
        start_from_first: bool,
    },
    /// Favorites screen: walks loaded items in tab order, lazily loading more pages and
    /// expanding series items into their episodes when reached.
    Favorites {
        items: Vec<Item>,
        start_index: usize,
        filter: FavoriteFilter,
        sort: SortField,
        order: SortOrder,
        total: usize,
    },
}

#[derive(Clone, Default)]
struct PendingPlay(Option<PlayRequest>);

impl Global for PendingPlay {}

/// Stores `request` as the next playback session and navigates to `Destination::Watch`.
pub fn launch(request: PlayRequest, cx: &mut App) {
    cx.set_global(PendingPlay(Some(request)));
    router::navigate(Destination::Watch, cx);
}

/// Takes and clears the pending playback request, if any.
pub fn take(cx: &mut App) -> Option<PlayRequest> {
    let pending = match cx.try_global::<PendingPlay>() {
        Some(global) => global.0.clone(),
        None => return None,
    };
    cx.set_global(PendingPlay(None));
    return pending;
}

/// Clears any pending playback request without consuming it.
pub fn clear(cx: &mut App) {
    cx.set_global(PendingPlay(None));
}
