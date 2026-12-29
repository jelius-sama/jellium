/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use serde::Deserialize;

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, Session};

/// How long a whole library read may take, so a slow server cannot hold a page open forever.
const LIBRARY_TIMEOUT: Duration = Duration::from_secs(15);

/// What a library item is, as far as the views care: the home page names its rows by it and
/// captions its cards by it, and nothing yet needs the server's whole list of types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Series,
    Episode,
    MusicVideo,
    Playlist,
    /// Anything else the server answers with, which the views draw without a special case.
    Other,
}

/// One library item as the home page reads it: the name and kind its cards carry, the year
/// and genres its hero names beside it, the run and the stopped position its progress bars
/// measure, and the cover tag its picture is asked by.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub runtime: Option<Duration>,
    /// Where playback stopped, for an item started and not finished.
    pub position: Option<Duration>,
    /// Whether the user has played the item to its end.
    pub played: bool,
    /// Aggregate watched fraction (`0.0..=1.0`) reported by Jellyfin's `PlayedPercentage`,
    /// notably for `Series` items where individual position/runtime are absent.
    pub played_percentage: Option<f32>,
    /// Whether the user has marked the item a favorite.
    pub favorite: bool,
    /// The series an episode belongs to, and the numbers that place it in it.
    pub series: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// How many children a series carries, which for a series are its seasons.
    pub children: u32,
    /// The tag of the item's primary picture, when the server carries one.
    pub cover: Option<String>,
    /// The id of the item's entry inside a playlist, when read as a playlist's entry: Jellyfin
    /// names the entry apart from the item it holds, and removal asks by the entry.
    pub entry: Option<String>,
    /// ISO-8601 timestamp when the user last played the item, when reported by Jellyfin.
    pub last_played: Option<String>,
}

impl Item {
    /// How far into the item playback has gone, as a share of its run, or none when either
    /// the run or the stopped position is unknown.
    pub fn progress(&self) -> Option<f32> {
        let total = match self.runtime {
            Some(runtime) => runtime.as_nanos(),
            None => return None,
        };
        if total == 0 {
            return None;
        }
        let played = match self.position {
            Some(position) => position.as_nanos(),
            None => return None,
        };
        return Some((played as f64 / total as f64).clamp(0., 1.) as f32);
    }

    /// How much of the item is left to watch, or none when the run or the stopped position
    /// is unknown.
    pub fn remaining(&self) -> Option<Duration> {
        let runtime = match self.runtime {
            Some(runtime) => runtime,
            None => return None,
        };
        let position = match self.position {
            Some(position) => position,
            None => return None,
        };
        return Some(runtime.saturating_sub(position));
    }
}

/// The items playback has stopped inside of, newest first: the row the home page calls
/// Continue watching, hero and cards alike.
pub fn resume(session: &Session, limit: usize) -> Result<Vec<Item>, JellyfinError> {
    let limit = limit.to_string();
    return query_items(
        session,
        &[
            ("Recursive", "true"),
            ("IncludeItemTypes", "Movie,Episode"),
            ("Filters", "IsResumable"),
            ("SortBy", "DatePlayed"),
            ("SortOrder", "Descending"),
            ("Fields", "Genres"),
            ("Limit", limit.as_str()),
        ],
    );
}

/// Newly added episode summary returned by `GET /Users/{userId}/Items/Latest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeNotice {
    pub id: String,
    pub name: String,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub series_name: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub date_created: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireEpisodeNotice {
    id: Option<String>,
    name: Option<String>,
    series_id: Option<String>,
    season_id: Option<String>,
    series_name: Option<String>,
    parent_index_number: Option<i64>,
    index_number: Option<i64>,
    date_created: Option<String>,
}

impl WireEpisodeNotice {
    fn into_notice(self) -> Option<EpisodeNotice> {
        let id = match self.id.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        let name = match self.name.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        let series_name = match self.series_name.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        return Some(EpisodeNotice {
            id,
            name,
            series_id: self.series_id.filter(|s| return !s.is_empty()),
            season_id: self.season_id.filter(|s| return !s.is_empty()),
            series_name,
            season: self.parent_index_number.filter(|n| return *n > 0).map(|n| return n as u32),
            episode: self.index_number.filter(|n| return *n > 0).map(|n| return n as u32),
            date_created: self.date_created.filter(|s| return !s.is_empty()),
        });
    }
}

/// Fetches the most recently added episodes from Jellyfin for new-episode notifications.
pub fn latest_episodes(session: &Session, limit: usize) -> Result<Vec<EpisodeNotice>, JellyfinError> {
    let client = match client::http_client(LIBRARY_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!(
        "{}/Users/{}/Items/Latest?IncludeItemTypes=Episode&Limit={limit}&Fields=DateCreated",
        session.server,
        auth::escape(&session.user_id),
    );
    let answer = match client
        .get(&url)
        .header(AUTHORIZATION, client::authorization(session))
        .send()
    {
        Ok(answer) => answer,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    if !answer.status().is_success() {
        return Err(JellyfinError::Status(answer.status()));
    }
    let items: Vec<WireEpisodeNotice> = match answer.json() {
        Ok(items) => items,
        Err(_) => return Err(JellyfinError::InvalidAnswer("latest episodes")),
    };
    return Ok(items.into_iter().filter_map(WireEpisodeNotice::into_notice).collect());
}

/// Fetches a page of played movies and episodes ordered by last played date, newest first.
pub fn played_history(
    session: &Session,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let params = played_history_params(&start_s, &limit_s);
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

fn played_history_params<'a>(start: &'a str, limit: &'a str) -> Vec<(&'static str, &'a str)> {
    return vec![
        ("Recursive", "true"),
        ("IncludeItemTypes", "Movie,Episode"),
        ("Filters", "IsPlayed"),
        ("SortBy", "DatePlayed,SortName"),
        ("SortOrder", "Descending"),
        ("Fields", "Genres"),
        ("StartIndex", start),
        ("Limit", limit),
    ];
}

/// The newest items the library carries, movies and series together, newest first: the row
/// the home page calls Recently added.
pub fn recent(session: &Session, limit: usize) -> Result<Vec<Item>, JellyfinError> {
    let limit = limit.to_string();
    return query_items(
        session,
        &[
            ("Recursive", "true"),
            ("IncludeItemTypes", "Movie,Series"),
            ("SortBy", "DateCreated"),
            ("SortOrder", "Descending"),
            ("Fields", "Genres"),
            ("Limit", limit.as_str()),
        ],
    );
}

/// The url of an item's primary picture, scaled down to `edge` on its longer side when an
/// edge is given. Jellyfin serves item pictures without a token, so the url carries nothing
/// secret and stays the same across launches, which lets every image cache keep it.
pub fn cover(session: &Session, item: &Item, edge: u32) -> Option<String> {
    let tag = match item.cover.as_ref() {
        Some(tag) => tag,
        None => return None,
    };
    let mut url = format!(
        "{}/Items/{}/Images/Primary?tag={}",
        session.server,
        auth::escape(&item.id),
        auth::escape(tag),
    );
    if edge > 0 {
        url.push_str(&format!("&maxWidth={edge}&maxHeight={edge}"));
    }
    return Some(url);
}

/// Filter tabs shown on the Movies library screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovieFilter {
    #[default]
    All,
    Unwatched,
    Favorites,
}

impl MovieFilter {
    fn params(self) -> Option<(&'static str, &'static str)> {
        return match self {
            MovieFilter::All => None,
            MovieFilter::Unwatched => Some(("Filters", "IsUnplayed")),
            MovieFilter::Favorites => Some(("Filters", "IsFavorite")),
        };
    }
}

/// Filter tabs shown on the Shows library screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowFilter {
    #[default]
    All,
    Continuing,
    Unwatched,
    Favorites,
}

impl ShowFilter {
    fn params(self) -> Option<(&'static str, &'static str)> {
        return match self {
            ShowFilter::All => None,
            ShowFilter::Continuing => Some(("SeriesStatus", "Continuing")),
            ShowFilter::Unwatched => Some(("Filters", "IsUnplayed")),
            ShowFilter::Favorites => Some(("Filters", "IsFavorite")),
        };
    }
}

/// Filter tabs shown on the Favorites library screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FavoriteFilter {
    #[default]
    All,
    Movies,
    Shows,
    Episodes,
}

impl FavoriteFilter {
    fn item_types(self) -> &'static str {
        return match self {
            FavoriteFilter::All => "Movie,Series,Episode",
            FavoriteFilter::Movies => "Movie",
            FavoriteFilter::Shows => "Series",
            FavoriteFilter::Episodes => "Episode",
        };
    }
}

/// Sort fields supported by Jellyfin library queries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortField {
    #[default]
    DateAdded,
    Title,
    Year,
    Rating,
    Runtime,
    DatePlayed,
}

impl SortField {
    pub const ALL: [Self; 6] = [
        Self::DateAdded,
        Self::Title,
        Self::Year,
        Self::Rating,
        Self::Runtime,
        Self::DatePlayed,
    ];

    fn query_value(self) -> &'static str {
        return match self {
            SortField::DateAdded => "DateCreated,SortName",
            SortField::Title => "SortName",
            SortField::Year => "ProductionYear,SortName",
            SortField::Rating => "CommunityRating,SortName",
            SortField::Runtime => "Runtime,SortName",
            SortField::DatePlayed => "DatePlayed,SortName",
        };
    }

    pub fn default_order(self) -> SortOrder {
        return match self {
            SortField::Title => SortOrder::Ascending,
            _ => SortOrder::Descending,
        };
    }
}

/// Sort direction passed to Jellyfin library queries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Descending,
    Ascending,
}

impl SortOrder {
    fn query_value(self) -> &'static str {
        return match self {
            SortOrder::Descending => "Descending",
            SortOrder::Ascending => "Ascending",
        };
    }
}

/// One page of items returned by a paginated library query.
#[derive(Clone, Debug)]
pub struct LibraryPage {
    pub items: Vec<Item>,
    pub total: usize,
}

/// A top-level media library reported by `GET /Users/{user}/Views`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaLibrary {
    pub id: String,
    pub name: String,
    pub collection_type: Option<String>,
}

/// Fetches the user's top-level media libraries from the Jellyfin server.
pub fn media_libraries(session: &Session) -> Result<Vec<MediaLibrary>, JellyfinError> {
    let client = match client::http_client(LIBRARY_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!("{}/Users/{}/Views", session.server, session.user_id);
    let response = client
        .get(url)
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    let answer: ViewsAnswer = match response.json() {
        Ok(answer) => answer,
        Err(_) => return Err(JellyfinError::InvalidAnswer("media libraries")),
    };
    return Ok(parse_media_libraries(answer));
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ViewsAnswer {
    items: Vec<WireLibraryView>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireLibraryView {
    id: Option<String>,
    name: Option<String>,
    collection_type: Option<String>,
}

fn parse_media_libraries(answer: ViewsAnswer) -> Vec<MediaLibrary> {
    return answer
        .items
        .into_iter()
        .filter_map(|view| {
            let id = match view.id {
                Some(id) if !id.is_empty() => id,
                _ => return None,
            };
            let name = match view.name {
                Some(name) if !name.is_empty() => name,
                _ => return None,
            };
            let collection_type = view
                .collection_type
                .filter(|kind| return !kind.is_empty());
            return Some(MediaLibrary {
                id,
                name,
                collection_type,
            });
        })
        .collect();
}

/// Fetches a page of movies matching `filter`, ordered by `sort` and `order`.
pub fn movies(
    session: &Session,
    filter: MovieFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    return movies_in(session, None, filter, sort, order, start, limit);
}

/// Fetches a page of movies scoped to `parent_id` when provided.
pub fn movies_in(
    session: &Session,
    parent_id: Option<&str>,
    filter: MovieFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let escaped_parent = parent_id.map(auth::escape);
    let params = library_params(
        "Movie",
        escaped_parent.as_deref(),
        filter.params(),
        sort,
        order,
        &start_s,
        &limit_s,
    );
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

/// Fetches a page of series (shows) matching `filter`, ordered by `sort` and `order`.
pub fn shows(
    session: &Session,
    filter: ShowFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    return shows_in(session, None, filter, sort, order, start, limit);
}

/// Fetches a page of series (shows) scoped to `parent_id` when provided.
pub fn shows_in(
    session: &Session,
    parent_id: Option<&str>,
    filter: ShowFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let escaped_parent = parent_id.map(auth::escape);
    let params = library_params(
        "Series",
        escaped_parent.as_deref(),
        filter.params(),
        sort,
        order,
        &start_s,
        &limit_s,
    );
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

/// Fetches a page of music videos matching `filter`, scoped to `parent_id` when provided.
pub fn music_videos_in(
    session: &Session,
    parent_id: Option<&str>,
    filter: MovieFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let escaped_parent = parent_id.map(auth::escape);
    let params = library_params(
        "MusicVideo",
        escaped_parent.as_deref(),
        filter.params(),
        sort,
        order,
        &start_s,
        &limit_s,
    );
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

/// Fetches a page of user playlists matching `filter`, scoped to `parent_id` when provided.
pub fn playlists_in(
    session: &Session,
    parent_id: Option<&str>,
    filter: MovieFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let escaped_parent = parent_id.map(auth::escape);
    let mut params = library_params(
        "Playlist",
        escaped_parent.as_deref(),
        filter.params(),
        sort,
        order,
        &start_s,
        &limit_s,
    );
    // Playlists list child counts reliably when requested with ChildCount.
    params.push(("Fields", "ChildCount"));
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

/// Fetches a page of items inside a single playlist, matching `filter`, `sort`, and `order`.
pub fn playlist_entries_page(
    session: &Session,
    playlist_id: &str,
    filter: FavoriteFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let user_id = session.user_id.as_str();
    let mut params = vec![
        ("UserId", user_id),
        ("Fields", "Genres"),
        ("SortBy", sort.query_value()),
        ("SortOrder", order.query_value()),
        ("StartIndex", start_s.as_str()),
        ("Limit", limit_s.as_str()),
    ];
    if filter != FavoriteFilter::All {
        params.push(("IncludeItemTypes", filter.item_types()));
    }
    return query_page(
        session,
        format!("/Playlists/{}/Items", auth::escape(playlist_id)),
        &params,
    );
}

/// Fetches a page of favorite items matching `filter`, ordered by `sort` and `order`.
pub fn favorites(
    session: &Session,
    filter: FavoriteFilter,
    sort: SortField,
    order: SortOrder,
    start: usize,
    limit: usize,
) -> Result<LibraryPage, JellyfinError> {
    let start_s = start.to_string();
    let limit_s = limit.to_string();
    let params = library_params(
        filter.item_types(),
        None,
        Some(("Filters", "IsFavorite")),
        sort,
        order,
        &start_s,
        &limit_s,
    );
    return query_page(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    );
}

fn library_params<'a>(
    item_type: &'static str,
    parent_id: Option<&'a str>,
    filter: Option<(&'static str, &'static str)>,
    sort: SortField,
    order: SortOrder,
    start: &'a str,
    limit: &'a str,
) -> Vec<(&'static str, &'a str)> {
    let mut params = vec![
        ("Recursive", "true"),
        ("IncludeItemTypes", item_type),
        ("Fields", "Genres"),
        ("SortBy", sort.query_value()),
        ("SortOrder", order.query_value()),
        ("StartIndex", start),
        ("Limit", limit),
    ];
    if let Some(parent_id) = parent_id {
        params.push(("ParentId", parent_id));
    }
    if let Some(pair) = filter {
        params.push(pair);
    }
    return params;
}

/// One round of queries against `path`, answered as the items the query asked for.
pub(crate) fn query(
    session: &Session,
    path: String,
    query: &[(&str, &str)],
) -> Result<Vec<Item>, JellyfinError> {
    return match query_page(session, path, query) {
        Ok(page) => Ok(page.items),
        Err(err) => Err(err),
    };
}

/// Runs a query against `path` and returns both parsed items and total record count.
fn query_page(
    session: &Session,
    path: String,
    query: &[(&str, &str)],
) -> Result<LibraryPage, JellyfinError> {
    let client = match client::http_client(LIBRARY_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let mut url = format!("{}{}", session.server, path);
    let pairs = query_string(query);
    if !pairs.is_empty() {
        url.push('?');
        url.push_str(&pairs);
    }
    let response = client
        .get(url)
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    let answer: ItemsAnswer = match response.json() {
        Ok(answer) => answer,
        Err(_) => return Err(JellyfinError::InvalidAnswer("library items")),
    };
    let items: Vec<Item> = answer
        .items
        .into_iter()
        .filter_map(WireItem::into_item)
        .collect();
    let total = answer.total_record_count.max(items.len());
    return Ok(LibraryPage { items, total });
}

/// A query string out of the pairs, the way reqwest's blocking builder takes none.
pub(crate) fn query_string(query: &[(&str, &str)]) -> String {
    return query
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&");
}

/// The user's items under `query`, the reads the home page and the stands make of them.
fn query_items(session: &Session, query: &[(&str, &str)]) -> Result<Vec<Item>, JellyfinError> {
    return crate::library::query(
        session,
        format!("/Users/{}/Items", session.user_id),
        query,
    );
}

/// What `GET /Users/{user}/Items` answers with for a query the server accepts.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ItemsAnswer {
    items: Vec<WireItem>,
    total_record_count: usize,
}

/// One entry of an Items answer, held as the server words it before [`Item`] is made of it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct WireItem {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    production_year: Option<i32>,
    run_time_ticks: Option<u64>,
    genres: Option<Vec<String>>,
    series_name: Option<String>,
    parent_index_number: Option<i32>,
    index_number: Option<i32>,
    child_count: Option<i32>,
    image_tags: Option<WireImageTags>,
    user_data: Option<WireUserData>,
    playlist_item_id: Option<String>,
}

/// The pictures an item carries by tag, of which only the primary is read so far.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireImageTags {
    primary: Option<String>,
}

/// What the signed-in user has done with an item: whether it is played and where playback
/// stopped inside it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct WireUserData {
    pub(crate) played: bool,
    pub(crate) playback_position_ticks: u64,
    pub(crate) played_percentage: Option<f64>,
    pub(crate) is_favorite: bool,
    pub(crate) last_played_date: Option<String>,
}

impl WireItem {
    /// The item as the views read it, or none when the server left out the name or the id a
    /// card cannot stand without.
    pub(crate) fn into_item(item: Self) -> Option<Item> {
        let id = match item.id {
            Some(id) => id,
            None => return None,
        };
        let name = match item.name {
            Some(name) => name,
            None => return None,
        };
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let ticks = item
            .user_data
            .as_ref()
            .filter(|data| data.playback_position_ticks > 0)
            .map(|data| from_ticks(data.playback_position_ticks));
        let played = item.user_data.as_ref().is_some_and(|data| data.played);
        let played_percentage = item
            .user_data
            .as_ref()
            .and_then(|data| return data.played_percentage)
            .filter(|pct| return pct.is_finite())
            .map(|pct| return (pct / 100.0).clamp(0.0, 1.0) as f32);
        let favorite = item
            .user_data
            .as_ref()
            .is_some_and(|data| data.is_favorite);
        return Some(Item {
            kind: match item.kind.as_deref() {
                Some("Movie") => Kind::Movie,
                Some("Series") => Kind::Series,
                Some("Episode") => Kind::Episode,
                Some("MusicVideo") => Kind::MusicVideo,
                Some("Playlist") => Kind::Playlist,
                _ => Kind::Other,
            },
            year: item.production_year.filter(|year| *year > 0).map(|year| year as u32),
            genres: item
                .genres
                .unwrap_or_default()
                .into_iter()
                .filter(|genre| !genre.trim().is_empty())
                .collect(),
            runtime: item.run_time_ticks.map(from_ticks),
            position: ticks,
            played,
            played_percentage,
            favorite,
            series: item.series_name.filter(|name| !name.is_empty()),
            season: item
                .parent_index_number
                .filter(|season| *season > 0)
                .map(|season| season as u32),
            episode: item
                .index_number
                .filter(|episode| *episode > 0)
                .map(|episode| episode as u32),
            children: item.child_count.filter(|count| *count > 0).map_or(0, |count| count as u32),
            cover: item.image_tags.and_then(|tags| tags.primary),
            entry: item
                .playlist_item_id
                .filter(|entry| !entry.is_empty()),
            last_played: item
                .user_data
                .and_then(|data| return data.last_played_date)
                .filter(|date| return !date.is_empty()),
            id,
            name,
        });
    }
}

/// Jellyfin counts time in ten-millionth of a second ticks, so a count becomes a duration
/// by taking its hundredth in nanoseconds.
fn from_ticks(ticks: u64) -> Duration {
    return Duration::from_nanos(ticks.saturating_mul(100));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Items answer as the server words it: a stopped episode and a series with its
    /// seasons counted.
    const ANSWER: &str = r#"{
        "Items": [
            {
                "Id": "ep1",
                "Name": "The Tide Table",
                "Type": "Episode",
                "SeriesName": "Harbor Lights",
                "ParentIndexNumber": 2,
                "IndexNumber": 4,
                "RunTimeTicks": 27600000000,
                "Genres": ["Drama", ""],
                "ImageTags": { "Primary": "t1" },
                "UserData": { "Played": false, "PlaybackPositionTicks": 17172000000, "IsFavorite": true }
            },
            {
                "Id": "se1",
                "Name": "Harbor Lights",
                "Type": "Series",
                "ProductionYear": 2024,
                "ChildCount": 3
            },
            { "Id": "", "Name": "nameless" },
            { "Id": "noName" }
        ],
        "TotalRecordCount": 4
    }"#;

    #[test]
    fn an_answer_becomes_the_items_the_views_read() {
        let answer: ItemsAnswer = serde_json::from_str(ANSWER).expect("the sample parses");
        assert_eq!(answer.total_record_count, 4);
        let items: Vec<Item> = answer.items.into_iter().filter_map(WireItem::into_item).collect();
        assert_eq!(items.len(), 2, "the nameless entries are dropped");

        let episode = &items[0];
        assert_eq!(episode.kind, Kind::Episode);
        assert_eq!(episode.series.as_deref(), Some("Harbor Lights"));
        assert_eq!((episode.season, episode.episode), (Some(2), Some(4)));
        assert_eq!(episode.genres, vec!["Drama".to_string()]);
        assert_eq!(episode.cover.as_deref(), Some("t1"));
        assert!(!episode.played);
        assert!(episode.favorite);
        assert_eq!(episode.runtime, Some(Duration::from_secs(2760)));
        assert_eq!(
            episode.position,
            Some(Duration::from_nanos(1_717_200_000_000))
        );
        assert_eq!(
            episode.remaining(),
            Some(Duration::from_nanos(1_042_800_000_000))
        );

        let series = &items[1];
        assert_eq!(series.kind, Kind::Series);
        assert_eq!(series.year, Some(2024));
        assert_eq!(series.children, 3);
        assert_eq!(series.cover, None);
        assert_eq!(series.progress(), None);
    }

    #[test]
    fn progress_is_the_share_played_and_clamped() {
        let item = Item {
            id: "a".into(),
            name: "A".into(),
            kind: Kind::Movie,
            year: None,
            genres: vec![],
            runtime: Some(Duration::from_secs(100)),
            position: Some(Duration::from_secs(25)),
            played: false,
            played_percentage: None,
            favorite: false,
            series: None,
            season: None,
            episode: None,
            children: 0,
            cover: None,
            entry: None,
            last_played: None,
        };
        assert_eq!(item.progress(), Some(0.25));

        let past = Item {
            position: Some(Duration::from_secs(150)),
            ..item.clone()
        };
        assert_eq!(past.progress(), Some(1.));
        assert_eq!(past.remaining(), Some(Duration::ZERO));
    }

    #[test]
    fn movies_query_carries_filter_sort_and_paging() {
        let all = library_params(
            "Movie",
            None,
            MovieFilter::All.params(),
            SortField::DateAdded,
            SortOrder::Descending,
            "0",
            "35",
        );
        assert!(all.contains(&("IncludeItemTypes", "Movie")));
        assert!(all.contains(&("SortBy", "DateCreated,SortName")));
        assert!(all.contains(&("SortOrder", "Descending")));
        assert!(all.contains(&("StartIndex", "0")));
        assert!(all.contains(&("Limit", "35")));
        assert!(!all.iter().any(|(key, _)| return *key == "Filters"));
        assert!(!all.iter().any(|(key, _)| return *key == "ParentId"));

        let unwatched = library_params(
            "Movie",
            Some("lib-movies"),
            MovieFilter::Unwatched.params(),
            SortField::Title,
            SortOrder::Ascending,
            "35",
            "35",
        );
        assert!(unwatched.contains(&("ParentId", "lib-movies")));
        assert!(unwatched.contains(&("Filters", "IsUnplayed")));
        assert!(unwatched.contains(&("SortBy", "SortName")));
        assert!(unwatched.contains(&("SortOrder", "Ascending")));
        assert!(unwatched.contains(&("StartIndex", "35")));

        let favorites = library_params(
            "Movie",
            None,
            MovieFilter::Favorites.params(),
            SortField::Year,
            SortOrder::Descending,
            "70",
            "35",
        );
        assert!(favorites.contains(&("Filters", "IsFavorite")));
        assert!(favorites.contains(&("SortBy", "ProductionYear,SortName")));
    }

    #[test]
    fn shows_query_carries_filter_sort_and_paging() {
        let continuing = library_params(
            "Series",
            Some("lib-anime"),
            ShowFilter::Continuing.params(),
            SortField::DateAdded,
            SortOrder::Descending,
            "0",
            "35",
        );
        assert!(continuing.contains(&("IncludeItemTypes", "Series")));
        assert!(continuing.contains(&("ParentId", "lib-anime")));
        assert!(continuing.contains(&("SeriesStatus", "Continuing")));
        assert!(!continuing.iter().any(|(key, _)| return *key == "Filters"));

        let unwatched = library_params(
            "Series",
            None,
            ShowFilter::Unwatched.params(),
            SortField::Title,
            SortOrder::Ascending,
            "35",
            "35",
        );
        assert!(unwatched.contains(&("Filters", "IsUnplayed")));
        assert!(!unwatched.iter().any(|(key, _)| return *key == "SeriesStatus"));

        let favorites = library_params(
            "Series",
            None,
            ShowFilter::Favorites.params(),
            SortField::Year,
            SortOrder::Descending,
            "70",
            "35",
        );
        assert!(favorites.contains(&("Filters", "IsFavorite")));
    }

    #[test]
    fn favorites_query_carries_type_filter_sort_and_paging() {
        let all = library_params(
            FavoriteFilter::All.item_types(),
            None,
            Some(("Filters", "IsFavorite")),
            SortField::DateAdded,
            SortOrder::Descending,
            "0",
            "35",
        );
        assert!(all.contains(&("IncludeItemTypes", "Movie,Series,Episode")));
        assert!(all.contains(&("Filters", "IsFavorite")));

        let movies = library_params(
            FavoriteFilter::Movies.item_types(),
            None,
            Some(("Filters", "IsFavorite")),
            SortField::Title,
            SortOrder::Ascending,
            "0",
            "35",
        );
        assert!(movies.contains(&("IncludeItemTypes", "Movie")));

        let shows = library_params(
            FavoriteFilter::Shows.item_types(),
            None,
            Some(("Filters", "IsFavorite")),
            SortField::Year,
            SortOrder::Descending,
            "0",
            "35",
        );
        assert!(shows.contains(&("IncludeItemTypes", "Series")));

        let episodes = library_params(
            FavoriteFilter::Episodes.item_types(),
            None,
            Some(("Filters", "IsFavorite")),
            SortField::DatePlayed,
            SortOrder::Descending,
            "35",
            "35",
        );
        assert!(episodes.contains(&("IncludeItemTypes", "Episode")));
        assert!(episodes.contains(&("StartIndex", "35")));
    }

    #[test]
    fn views_answer_becomes_media_libraries() {
        let raw = r#"{
            "Items": [
                { "Id": "lib1", "Name": "Anime Series", "CollectionType": "tvshows" },
                { "Id": "lib2", "Name": "AMVs", "CollectionType": "musicvideos" },
                { "Id": "lib3", "Name": "Misc" },
                { "Id": "", "Name": "Ignored" }
            ]
        }"#;
        let answer: ViewsAnswer = serde_json::from_str(raw).expect("sample parses");
        let libs = parse_media_libraries(answer);
        assert_eq!(libs.len(), 3);
        assert_eq!(libs[0].id, "lib1");
        assert_eq!(libs[0].name, "Anime Series");
        assert_eq!(libs[0].collection_type.as_deref(), Some("tvshows"));
        assert_eq!(libs[1].collection_type.as_deref(), Some("musicvideos"));
        assert_eq!(libs[2].collection_type, None);
    }

    #[test]
    fn played_history_query_carries_played_sort_and_paging() {
        let params = played_history_params("25", "25");
        assert!(params.contains(&("IncludeItemTypes", "Movie,Episode")));
        assert!(params.contains(&("Filters", "IsPlayed")));
        assert!(params.contains(&("SortBy", "DatePlayed,SortName")));
        assert!(params.contains(&("SortOrder", "Descending")));
        assert!(params.contains(&("StartIndex", "25")));
        assert!(params.contains(&("Limit", "25")));
    }

    #[test]
    fn music_videos_query_carries_type_parent_filter_sort_and_paging() {
        let params = library_params(
            "MusicVideo",
            Some("lib-amvs"),
            MovieFilter::Unwatched.params(),
            SortField::DateAdded,
            SortOrder::Descending,
            "0",
            "35",
        );
        assert!(params.contains(&("IncludeItemTypes", "MusicVideo")));
        assert!(params.contains(&("ParentId", "lib-amvs")));
        assert!(params.contains(&("Filters", "IsUnplayed")));
        assert!(params.contains(&("SortBy", "DateCreated,SortName")));
        assert!(params.contains(&("SortOrder", "Descending")));
    }

    #[test]
    fn a_cover_url_carries_the_tag_and_the_edge() {
        let session = Session {
            server: "https://jf.example.org".into(),
            server_name: None,
            server_version: None,
            user_id: "u1".into(),
            username: "jelius".into(),
            token: "t".into(),
            device_id: "d".into(),
        };
        let item = Item {
            id: "a b".into(),
            name: "A".into(),
            kind: Kind::Movie,
            year: None,
            genres: vec![],
            runtime: None,
            position: None,
            played: false,
            played_percentage: None,
            favorite: false,
            series: None,
            season: None,
            episode: None,
            children: 0,
            cover: Some("t 1".into()),
            entry: None,
            last_played: None,
        };
        assert_eq!(
            cover(&session, &item, 320).as_deref(),
            Some("https://jf.example.org/Items/a%20b/Images/Primary?tag=t%201&maxWidth=320&maxHeight=320"),
        );
        assert_eq!(
            cover(&session, &item, 0).as_deref(),
            Some("https://jf.example.org/Items/a%20b/Images/Primary?tag=t%201"),
        );
        let bare = Item {
            cover: None,
            entry: None,
            ..item.clone()
        };
        assert_eq!(cover(&session, &bare, 320), None);
    }

    #[test]
    fn latest_episodes_answer_parses_into_notices() {
        let raw = r#"[
            {
                "Id": "ep-9",
                "Name": "Signal Fire",
                "SeriesId": "series-1",
                "SeasonId": "season-2",
                "SeriesName": "Harbor Lights",
                "ParentIndexNumber": 2,
                "IndexNumber": 9,
                "DateCreated": "2026-12-25T08:00:00.0000000Z"
            },
            {
                "Id": "bad",
                "Name": "Orphan"
            }
        ]"#;
        let parsed: Vec<WireEpisodeNotice> = serde_json::from_str(raw).expect("parses array");
        let notices: Vec<EpisodeNotice> = parsed.into_iter().filter_map(WireEpisodeNotice::into_notice).collect();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].id, "ep-9");
        assert_eq!(notices[0].series_id.as_deref(), Some("series-1"));
        assert_eq!(notices[0].season_id.as_deref(), Some("season-2"));
        assert_eq!(notices[0].series_name, "Harbor Lights");
        assert_eq!((notices[0].season, notices[0].episode), (Some(2), Some(9)));
        assert_eq!(
            notices[0].date_created.as_deref(),
            Some("2026-12-25T08:00:00.0000000Z")
        );
    }
}