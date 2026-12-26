/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use jellyfin::{Item, Kind, MovieFilter, Session, ShowFilter, SortField, SortOrder};
use views::playback::{PlayRequest, QueueContext, QueueLibraryKind};

const PAGE_SIZE: usize = 40;
/// Rewind buffer applied whenever resuming from a server-tracked timestamp.
pub const RESUME_REWIND: Duration = Duration::from_secs(3);

/// Computes the starting playback position for `item`.
/// - When `from_start` is true: strictly `00:00`.
/// - Otherwise: `item.position` minus 3 seconds, clamped at `00:00`.
pub fn start_position(item: &Item, from_start: bool) -> Duration {
    if from_start {
        return Duration::ZERO;
    }
    return match item.position {
        Some(pos) => pos.saturating_sub(RESUME_REWIND),
        None => Duration::ZERO,
    };
}

/// Manages the ordered playback queue and lazy server fetching for one player session.
/// Destroyed as soon as the player screen is exited.
pub struct PlaybackQueue {
    items: Vec<Item>,
    index: usize,
    context: QueueContext,
    /// True once there are no more items to fetch ahead of the current queue tail.
    end_exhausted: bool,
    /// True while a lazy background fetch is in flight.
    fetching: bool,
    /// For `ShowsLibrary` / `Favorites`: index of the next show/item not yet expanded.
    next_show_index: usize,
    prev_show_index: Option<usize>,
    shows_loaded: usize,
    library_loaded: usize,
}

impl PlaybackQueue {
    pub fn new(request: &PlayRequest) -> Self {
        let (items, index, end_exhausted, next_show_index, prev_show_index, shows_loaded, library_loaded) =
            match &request.context {
                QueueContext::Single => (vec![request.initial.clone()], 0, true, 0, None, 0, 0),
                QueueContext::List { items, start_index } => {
                    if items.is_empty() {
                        (vec![request.initial.clone()], 0, true, 0, None, 0, 0)
                    } else {
                        let idx = (*start_index).min(items.len() - 1);
                        (items.clone(), idx, true, 0, None, 0, items.len())
                    }
                }
                QueueContext::LibraryPage {
                    items,
                    start_index,
                    total,
                    ..
                } => {
                    let loaded = items.len();
                    if items.is_empty() {
                        (vec![request.initial.clone()], 0, true, 0, None, 0, 0)
                    } else {
                        let idx = (*start_index).min(items.len() - 1);
                        (items.clone(), idx, loaded >= *total, 0, None, 0, loaded)
                    }
                }
                QueueContext::Series { .. } => {
                    // Populated asynchronously with all seasons & episodes of this series.
                    (vec![request.initial.clone()], 0, false, 0, None, 0, 0)
                }
                QueueContext::ShowsLibrary {
                    shows,
                    start_show_index,
                    total,
                    ..
                } => {
                    let loaded = shows.len();
                    let next_idx = start_show_index.saturating_add(1);
                    let prev_idx = start_show_index.checked_sub(1);
                    let done = next_idx >= loaded && loaded >= *total;
                    (
                        vec![request.initial.clone()],
                        0,
                        done,
                        next_idx,
                        prev_idx,
                        loaded,
                        0,
                    )
                }
                QueueContext::Favorites {
                    items,
                    start_index,
                    total,
                    ..
                } => {
                    let loaded = items.len();
                    if items.is_empty() {
                        (vec![request.initial.clone()], 0, true, 0, None, 0, 0)
                    } else {
                        let idx = (*start_index).min(items.len() - 1);
                        (items.clone(), idx, loaded >= *total, 0, None, 0, loaded)
                    }
                }
            };

        return Self {
            items,
            index,
            context: request.context.clone(),
            end_exhausted,
            fetching: false,
            next_show_index,
            prev_show_index,
            shows_loaded,
            library_loaded,
        };
    }

    pub fn items(&self) -> &[Item] {
        return &self.items;
    }

    pub fn current_index(&self) -> usize {
        return self.index;
    }

    pub fn current(&self) -> Option<&Item> {
        return self.items.get(self.index);
    }

    pub fn next_item(&self) -> Option<&Item> {
        return self.items.get(self.index + 1);
    }

    pub fn has_prev(&self) -> bool {
        return self.index > 0 || self.prev_show_index.is_some();
    }

    pub fn has_next(&self) -> bool {
        return self.index + 1 < self.items.len() || !self.end_exhausted;
    }

    pub fn context(&self) -> &QueueContext {
        return &self.context;
    }

    pub fn is_fetching(&self) -> bool {
        return self.fetching;
    }

    pub fn set_fetching(&mut self, fetching: bool) {
        self.fetching = fetching;
    }

    /// Returns true if the player should lazily fetch more items ahead of the current index.
    pub fn needs_prefetch_ahead(&self) -> bool {
        if self.fetching || self.end_exhausted {
            return false;
        }
        let remaining = self.items.len().saturating_sub(self.index + 1);
        return remaining <= 2;
    }

    /// Moves forward one item if already loaded.
    pub fn advance(&mut self) -> Option<Item> {
        if self.index + 1 < self.items.len() {
            self.index += 1;
            return self.items.get(self.index).cloned();
        }
        return None;
    }

    /// Moves backward one item if already loaded.
    pub fn step_back(&mut self) -> Option<Item> {
        if self.index > 0 {
            self.index -= 1;
            return self.items.get(self.index).cloned();
        }
        return None;
    }

    /// Jumps directly to `idx` inside the current queue.
    pub fn jump_to(&mut self, idx: usize) -> Option<Item> {
        if idx < self.items.len() {
            self.index = idx;
            return self.items.get(self.index).cloned();
        }
        return None;
    }

    /// Replaces the placeholder item with the full ordered episode list for `Series` or the
    /// starting show of `ShowsLibrary`. Returns the newly selected starting item.
    pub fn install_series_episodes(
        &mut self,
        episodes: Vec<Item>,
        preferred_id: Option<&str>,
        start_from_first: bool,
    ) -> Option<Item> {
        if episodes.is_empty() {
            if matches!(self.context, QueueContext::Series { .. }) {
                self.end_exhausted = true;
            }
            return self.current().cloned();
        }
        let chosen = if start_from_first {
            0
        } else if let Some(target_id) = preferred_id {
            episodes
                .iter()
                .position(|item| return item.id == target_id)
                .unwrap_or(0)
        } else {
            episodes
                .iter()
                .position(|item| return !item.played)
                .unwrap_or(0)
        };
        self.items = episodes;
        self.index = chosen;
        if matches!(self.context, QueueContext::Series { .. }) {
            self.end_exhausted = true;
        }
        return self.items.get(self.index).cloned();
    }

    /// Appends lazily fetched items to the tail of the queue.
    pub fn append_items(&mut self, more: Vec<Item>, exhausted: bool) {
        self.library_loaded += more.len();
        for item in more {
            if !self.items.iter().any(|existing| return existing.id == item.id) {
                self.items.push(item);
            }
        }
        if exhausted {
            self.end_exhausted = true;
        }
    }

    /// Prepends episodes from the preceding show in `ShowsLibrary`, adjusting `index` so
    /// the currently playing item stays selected.
    pub fn prepend_items(&mut self, earlier: Vec<Item>) {
        let mut unique = Vec::new();
        for item in earlier {
            if !self.items.iter().any(|existing| return existing.id == item.id) {
                unique.push(item);
            }
        }
        if unique.is_empty() {
            return;
        }
        let added = unique.len();
        unique.append(&mut self.items);
        self.items = unique;
        self.index += added;
    }

    /// Replaces a series entry inside a `Favorites` queue with its expanded episodes.
    pub fn expand_series_at(&mut self, at: usize, episodes: Vec<Item>) -> bool {
        if at >= self.items.len() || episodes.is_empty() {
            return false;
        }
        if self.items[at].kind != Kind::Series {
            return false;
        }
        self.items.splice(at..=at, episodes);
        return true;
    }

    /// Updates internal pagination cursors for `ShowsLibrary`.
    pub fn record_shows_page(&mut self, more_shows: Vec<Item>, total: usize) {
        if let QueueContext::ShowsLibrary {
            shows,
            total: ctx_total,
            ..
        } = &mut self.context
        {
            *ctx_total = total;
            for show in more_shows {
                if !shows.iter().any(|s| return s.id == show.id) {
                    shows.push(show);
                }
            }
            self.shows_loaded = shows.len();
            if self.next_show_index >= self.shows_loaded && self.shows_loaded >= total {
                self.end_exhausted = true;
            }
        }
    }

    pub fn consume_next_show(&mut self) -> Option<Item> {
        if let QueueContext::ShowsLibrary { shows, .. } = &self.context
            && let Some(show) = shows.get(self.next_show_index).cloned()
        {
            self.next_show_index += 1;
            return Some(show);
        }
        return None;
    }

    pub fn consume_prev_show(&mut self) -> Option<Item> {
        let idx = self.prev_show_index?;
        let show = match &self.context {
            QueueContext::ShowsLibrary { shows, .. } => shows.get(idx).cloned(),
            _ => None,
        };
        self.prev_show_index = idx.checked_sub(1);
        return show;
    }

    pub fn needs_more_shows(&self) -> bool {
        return match &self.context {
            QueueContext::ShowsLibrary { shows, total, .. } => {
                self.next_show_index >= shows.len() && shows.len() < *total
            }
            _ => false,
        };
    }

    pub fn show_context_exhausted_check(&mut self) {
        if let QueueContext::ShowsLibrary { shows, total, .. } = &self.context
            && self.next_show_index >= shows.len()
            && shows.len() >= *total
        {
            self.end_exhausted = true;
        }
    }

    pub fn label(&self) -> Option<String> {
        return match &self.context {
            QueueContext::Series { series_name, .. } => Some(series_name.clone()),
            _ => None,
        };
    }

    pub fn library_fetch_spec(
        &self,
    ) -> Option<(QueueLibraryKind, Option<String>, MovieFilter, SortField, SortOrder, usize)> {
        return match &self.context {
            QueueContext::LibraryPage {
                kind,
                parent_id,
                filter,
                sort,
                order,
                ..
            } => Some((*kind, parent_id.clone(), *filter, *sort, *order, self.library_loaded)),
            _ => None,
        };
    }

    pub fn shows_fetch_spec(
        &self,
    ) -> Option<(Option<String>, ShowFilter, SortField, SortOrder, usize)> {
        return match &self.context {
            QueueContext::ShowsLibrary {
                parent_id,
                filter,
                sort,
                order,
                ..
            } => Some((parent_id.clone(), *filter, *sort, *order, self.shows_loaded)),
            _ => None,
        };
    }

    pub fn favorites_fetch_spec(&self) -> Option<(jellyfin::FavoriteFilter, SortField, SortOrder, usize)> {
        return match &self.context {
            QueueContext::Favorites {
                filter,
                sort,
                order,
                ..
            } => Some((*filter, *sort, *order, self.library_loaded)),
            _ => None,
        };
    }
}

/// Fetches all seasons and episodes (including Season 0 if the server returns it) for a
/// series, sorted in season/episode order.
pub fn fetch_all_series_episodes(session: &Session, series_id: &str) -> Vec<Item> {
    let seasons = match jellyfin::seasons(session, series_id) {
        Ok(seasons) => seasons,
        Err(_) => return Vec::new(),
    };
    let mut all = Vec::new();
    for season in seasons {
        let eps = match jellyfin::episodes(session, series_id, &season.id) {
            Ok(eps) => eps,
            Err(_) => continue,
        };
        for ep in eps {
            all.push(ep.item);
        }
    }
    return all;
}

/// Fetches the next page for a `LibraryPage` queue context.
pub fn fetch_library_page(
    session: &Session,
    kind: QueueLibraryKind,
    parent_id: Option<&str>,
    filter: MovieFilter,
    sort: SortField,
    order: SortOrder,
    start_index: usize,
) -> Option<(Vec<Item>, usize)> {
    let page = match kind {
        QueueLibraryKind::Movies => {
            jellyfin::movies_in(session, parent_id, filter, sort, order, start_index, PAGE_SIZE)
        }
        QueueLibraryKind::MusicVideos => {
            jellyfin::music_videos_in(session, parent_id, filter, sort, order, start_index, PAGE_SIZE)
        }
    };
    return match page {
        Ok(page) => Some((page.items, page.total)),
        Err(_) => None,
    };
}

/// Fetches the next page of shows for a `ShowsLibrary` queue context.
pub fn fetch_shows_page(
    session: &Session,
    parent_id: Option<&str>,
    filter: ShowFilter,
    sort: SortField,
    order: SortOrder,
    start_index: usize,
) -> Option<(Vec<Item>, usize)> {
    return match jellyfin::shows_in(session, parent_id, filter, sort, order, start_index, PAGE_SIZE) {
        Ok(page) => Some((page.items, page.total)),
        Err(_) => None,
    };
}

/// Fetches the next page of favorites for a `Favorites` queue context.
pub fn fetch_favorites_page(
    session: &Session,
    filter: jellyfin::FavoriteFilter,
    sort: SortField,
    order: SortOrder,
    start_index: usize,
) -> Option<(Vec<Item>, usize)> {
    return match jellyfin::favorites(session, filter, sort, order, start_index, PAGE_SIZE) {
        Ok(page) => Some((page.items, page.total)),
        Err(_) => None,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_item(id: &str, kind: Kind, pos_secs: Option<u64>, played: bool) -> Item {
        return Item {
            id: id.to_owned(),
            name: format!("Item {id}"),
            kind,
            year: Some(2026),
            genres: vec![],
            runtime: Some(Duration::from_secs(1200)),
            position: pos_secs.map(Duration::from_secs),
            played,
            played_percentage: None,
            favorite: false,
            series: None,
            season: None,
            episode: None,
            cover: None,
            entry: None,
            children: 0,
            last_played: None,
        };
    }

    #[test]
    fn start_position_rewinds_three_seconds_and_clamps_to_zero() {
        let ep = fake_item("e1", Kind::Episode, Some(120), false);
        assert_eq!(start_position(&ep, false), Duration::from_secs(117));
        assert_eq!(start_position(&ep, true), Duration::ZERO);

        let early = fake_item("e2", Kind::Episode, Some(2), false);
        assert_eq!(start_position(&early, false), Duration::ZERO);

        let fresh = fake_item("e3", Kind::Movie, None, false);
        assert_eq!(start_position(&fresh, false), Duration::ZERO);
    }

    #[test]
    fn list_queue_navigates_both_directions_from_middle() {
        let a = fake_item("a", Kind::Episode, None, true);
        let b = fake_item("b", Kind::Episode, Some(30), false);
        let c = fake_item("c", Kind::Episode, None, false);
        let req = PlayRequest {
            initial: b.clone(),
            from_start: false,
            context: QueueContext::List {
                items: vec![a.clone(), b.clone(), c.clone()],
                start_index: 1,
            },
        };
        let mut q = PlaybackQueue::new(&req);
        assert_eq!(q.current().unwrap().id, "b");
        assert!(q.has_prev());
        assert!(q.has_next());
        assert_eq!(q.step_back().unwrap().id, "a");
        assert!(!q.has_prev());
        assert_eq!(q.advance().unwrap().id, "b");
        assert_eq!(q.advance().unwrap().id, "c");
        assert!(!q.has_next());
    }

    #[test]
    fn single_queue_has_no_neighbors() {
        let movie = fake_item("m1", Kind::Movie, Some(500), false);
        let q = PlaybackQueue::new(&PlayRequest::single(movie, false));
        assert!(!q.has_prev());
        assert!(!q.has_next());
        assert_eq!(q.items().len(), 1);
    }
}
