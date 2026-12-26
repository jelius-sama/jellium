/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use reqwest::Method;
use reqwest::header::AUTHORIZATION;

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, Session};
use crate::library::{self, Item, WireItem, WireUserData};

/// How long a whole act may take, so a slow server cannot hold the interface open forever.
const ACT_TIMEOUT: Duration = Duration::from_secs(15);

/// A collection the user keeps: the playlists the server holds for them, which the card's
/// menu offers the item to.
#[derive(Clone, Debug)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// How many items the collection holds, which the menu names beside it.
    pub items: u32,
    /// Primary image tag for the playlist cover thumbnail, if the server has one.
    pub cover: Option<String>,
}

/// What an act answered back: the user's state of the item afterwards, so the views can
/// draw the mark it now wears without asking again — the filled heart, the cleared resume,
/// the watched line.
#[derive(Clone, Debug)]
pub struct ItemState {
    pub played: bool,
    /// Where playback stopped, when the server still holds one.
    pub position: Option<Duration>,
    pub favorite: bool,
}

/// The item as a collection, for the server's playlist answers, or none for an entry
/// without the id a walk would carry.
fn playlist_of(item: Item) -> Option<Playlist> {
    return Some(Playlist {
        id: item.id,
        name: item.name,
        items: item.children,
        cover: item.cover,
    });
}

/// Builds the primary cover URL for a playlist thumbnail sized to `edge` pixels.
pub fn playlist_cover(session: &Session, playlist: &Playlist, edge: u32) -> Option<String> {
    let tag = match playlist.cover.as_ref() {
        Some(tag) => tag,
        None => return None,
    };
    let mut url = format!(
        "{}/Items/{}/Images/Primary?tag={}",
        session.server,
        auth::escape(&playlist.id),
        auth::escape(tag),
    );
    if edge > 0 {
        url.push_str(&format!("&maxWidth={edge}&maxHeight={edge}"));
    }
    return Some(url);
}

/// Marks the item a favorite, or takes the mark away, by the method the server's favorite
/// route reads for each. The answer carries the mark the item wears afterwards.
pub fn favorite(session: &Session, item: &str, favorite: bool) -> Result<ItemState, JellyfinError> {
    let method = match favorite {
        true => Method::POST,
        false => Method::DELETE,
    };
    let response = match request(
        session,
        method,
        favorite_path(&session.user_id, item),
        &[],
    ) {
        Ok(response) => response,
        Err(err) => return Err(err),
    };
    return state(response);
}

/// Marks the item played to its end, or back to unwatched. The answer carries the watched
/// state afterwards, resume and all.
pub fn played(session: &Session, item: &str, played: bool) -> Result<ItemState, JellyfinError> {
    let method = match played {
        true => Method::POST,
        false => Method::DELETE,
    };
    let response = match request(session, method, played_path(&session.user_id, item), &[]) {
        Ok(response) => response,
        Err(err) => return Err(err),
    };
    return state(response);
}

/// The item as the user's reads see it, for the refetch a metadata refresh leaves behind.
pub fn item(session: &Session, item: &str) -> Result<Item, JellyfinError> {
    let client = match client::http_client(ACT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!(
            "{}/Users/{}/Items/{}",
            session.server,
            session.user_id,
            auth::escape(item)
        ))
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
    let wire: WireItem = match response.json() {
        Ok(wire) => wire,
        Err(_) => return Err(JellyfinError::InvalidAnswer("item")),
    };
    return match WireItem::into_item(wire) {
        Some(item) => Ok(item),
        None => Err(JellyfinError::InvalidAnswer("item")),
    };
}

/// How aggressively Jellyfin refreshes an item's metadata and images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RefreshMode {
    /// Scan for new and updated files.
    #[default]
    Scan,
    /// Search for missing metadata and images.
    Missing,
    /// Replace all metadata and images.
    ReplaceAll,
}

/// Asks the server to refresh the item's metadata and images using `mode`.
pub fn refresh(session: &Session, item: &str, mode: RefreshMode) -> Result<(), JellyfinError> {
    return match request(
        session,
        Method::POST,
        refresh_path(item),
        refresh_query(mode),
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(err),
    };
}

/// The collections the user keeps, the card's menu offering the item to them. Playlists
/// stand among the user's items, so they are read the way the user's items are read.
pub fn playlists(session: &Session) -> Result<Vec<Playlist>, JellyfinError> {
    let items = match library::query(
        session,
        format!("/Users/{}/Items", session.user_id),
        &[("IncludeItemTypes", "Playlist"), ("SortBy", "SortName")],
    ) {
        Ok(items) => items,
        Err(err) => return Err(err),
    };
    return Ok(items.into_iter().filter_map(playlist_of).collect());
}

/// Adds the item to the collection.
pub fn add_to_playlist(
    session: &Session,
    playlist: &str,
    item: &str,
) -> Result<(), JellyfinError> {
    return match request(session, Method::POST, add_path(playlist), &[("ids", item)]) {
        Ok(_) => Ok(()),
        Err(err) => Err(err),
    };
}

/// Takes the item out of the collection, by the entry the playlist holds it under.
pub fn remove_from_playlist(
    session: &Session,
    playlist: &str,
    item: &str,
) -> Result<(), JellyfinError> {
    let entries = match playlist_entries(session, playlist) {
        Ok(entries) => entries,
        Err(err) => return Err(err),
    };
    let entry = entries
        .iter()
        .find(|entry| entry.id == item)
        .and_then(|entry| entry.entry.clone())
        .unwrap_or_else(|| item.to_owned());
    return match request(
        session,
        Method::DELETE,
        add_path(playlist),
        &[("entryIds", entry.as_str())],
    ) {
        Ok(_) => Ok(()),
        Err(err) => Err(err),
    };
}

/// Makes a new collection of the name holding nothing yet, and answers with it so the menu
/// can offer the walk straight after. The server takes the name in the body and may answer
/// the making with the collection or with silence, so the collection is looked for by name
/// afterwards either way.
pub fn create_playlist(session: &Session, name: &str) -> Result<Playlist, JellyfinError> {
    let client = match client::http_client(ACT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!("{}{}", session.server, create_path()))
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({ "Name": name, "UserId": session.user_id }))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    let made = match playlists(session) {
        Ok(playlists) => playlists,
        Err(err) => return Err(err),
    };
    return match made.into_iter().find(|playlist| playlist.name == name) {
        Some(playlist) => Ok(playlist),
        None => Err(JellyfinError::InvalidAnswer("new collection")),
    };
}

/// The items one collection holds, as the entries the playlist reads them by.
pub fn playlist_entries(session: &Session, playlist: &str) -> Result<Vec<Item>, JellyfinError> {
    return library::query(
        session,
        format!("/Playlists/{}/Items", auth::escape(playlist)),
        &[],
    );
}

/// One act on the server: the method, the path and the query it carries, answered with the
/// response the caller reads or drops.
fn request(
    session: &Session,
    method: Method,
    path: String,
    query: &[(&str, &str)],
) -> Result<reqwest::blocking::Response, JellyfinError> {
    let client = match client::http_client(ACT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let mut url = format!("{}{}", session.server, path);
    let pairs = library::query_string(query);
    if !pairs.is_empty() {
        url.push('?');
        url.push_str(&pairs);
    }
    let response = client
        .request(method, url)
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
    return Ok(response);
}

/// The user's state of the item as the act answered it back, which is what the views draw
/// the marks from afterwards.
fn state(response: reqwest::blocking::Response) -> Result<ItemState, JellyfinError> {
    let wire: WireUserData = match response.json() {
        Ok(wire) => wire,
        Err(_) => return Err(JellyfinError::InvalidAnswer("item state")),
    };
    let position = match wire.playback_position_ticks {
        0 => None,
        ticks => Some(Duration::from_nanos(ticks.saturating_mul(100))),
    };
    return Ok(ItemState {
        played: wire.played,
        position,
        favorite: wire.is_favorite,
    });
}

/// The favorite route of one user's item, which the method picks the mark from.
pub(crate) fn favorite_path(user: &str, item: &str) -> String {
    return format!("/Users/{}/FavoriteItems/{}", user, auth::escape(item));
}

/// The played route of one user's item, which the method picks the mark from.
pub(crate) fn played_path(user: &str, item: &str) -> String {
    return format!("/Users/{}/PlayedItems/{}", user, auth::escape(item));
}

/// The route of one item's metadata refresh.
pub(crate) fn refresh_path(item: &str) -> String {
    return format!("/Items/{}/Refresh", auth::escape(item));
}

/// Query parameters matching Jellyfin's three refresh metadata modes.
pub(crate) fn refresh_query(mode: RefreshMode) -> &'static [(&'static str, &'static str)] {
    return match mode {
        RefreshMode::Scan => &[
            ("metadataRefreshMode", "Default"),
            ("imageRefreshMode", "Default"),
            ("replaceAllMetadata", "false"),
            ("replaceAllImages", "false"),
        ],
        RefreshMode::Missing => &[
            ("metadataRefreshMode", "FullRefresh"),
            ("imageRefreshMode", "FullRefresh"),
            ("replaceAllMetadata", "false"),
            ("replaceAllImages", "false"),
        ],
        RefreshMode::ReplaceAll => &[
            ("metadataRefreshMode", "FullRefresh"),
            ("imageRefreshMode", "FullRefresh"),
            ("replaceAllMetadata", "true"),
            ("replaceAllImages", "true"),
        ],
    };
}

/// The route that adds items to one collection.
pub(crate) fn add_path(playlist: &str) -> String {
    return format!("/Playlists/{}/Items", auth::escape(playlist));
}

/// Permanently deletes a playlist (or collection item) on the server via `DELETE /Items/{id}`.
pub fn delete_playlist(session: &Session, playlist_id: &str) -> Result<(), JellyfinError> {
    return match request(session, Method::DELETE, delete_item_path(playlist_id), &[]) {
        Ok(_) => Ok(()),
        Err(err) => Err(err),
    };
}

/// The route that makes a new collection, the name riding in the body.
pub(crate) fn create_path() -> &'static str {
    return "/Playlists";
}

/// The route that deletes an item or playlist by ID.
pub(crate) fn delete_item_path(item_id: &str) -> String {
    return format!("/Items/{}", auth::escape(item_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_routes_carry_the_ids_the_server_reads() {
        assert_eq!(
            favorite_path("u1", "it1"),
            "/Users/u1/FavoriteItems/it1"
        );
        assert_eq!(played_path("u1", "it1"), "/Users/u1/PlayedItems/it1");
        assert_eq!(refresh_path("it1"), "/Items/it1/Refresh");
        assert_eq!(add_path("pl1"), "/Playlists/pl1/Items");
        assert_eq!(delete_item_path("pl 1"), "/Items/pl%201");
    }

    #[test]
    fn the_new_collection_route_carries_nothing_but_its_place() {
        assert_eq!(create_path(), "/Playlists");
    }

    #[test]
    fn refresh_query_matches_all_three_jellyfin_modes() {
        assert_eq!(
            refresh_query(RefreshMode::Scan),
            &[
                ("metadataRefreshMode", "Default"),
                ("imageRefreshMode", "Default"),
                ("replaceAllMetadata", "false"),
                ("replaceAllImages", "false"),
            ]
        );
        assert_eq!(
            refresh_query(RefreshMode::Missing),
            &[
                ("metadataRefreshMode", "FullRefresh"),
                ("imageRefreshMode", "FullRefresh"),
                ("replaceAllMetadata", "false"),
                ("replaceAllImages", "false"),
            ]
        );
        assert_eq!(
            refresh_query(RefreshMode::ReplaceAll),
            &[
                ("metadataRefreshMode", "FullRefresh"),
                ("imageRefreshMode", "FullRefresh"),
                ("replaceAllMetadata", "true"),
                ("replaceAllImages", "true"),
            ]
        );
    }

    #[test]
    fn the_answer_of_an_act_carries_the_state_it_leaves() {
        let wire: WireUserData = serde_json::from_str(
            r#"{"Played": true, "PlaybackPositionTicks": 1000000, "IsFavorite": true}"#,
        )
        .expect("the answer parses");
        assert!(wire.played, "the item is played");
        assert!(wire.is_favorite, "and favorite");
        assert_eq!(wire.playback_position_ticks, 1000000);
    }

    #[test]
    fn a_collection_carries_its_id_name_and_count() {
        let item = Item {
            id: "pl1".into(),
            name: "Evenings".into(),
            kind: crate::Kind::Other,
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
            children: 7,
            cover: None,
            entry: None,
            last_played: None,
        };
        let playlist = playlist_of(item).expect("a collection stands");
        assert_eq!(playlist.id, "pl1");
        assert_eq!(playlist.name, "Evenings");
        assert_eq!(playlist.items, 7);
    }
}