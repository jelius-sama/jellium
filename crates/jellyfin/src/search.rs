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
use crate::detail::Person;
use crate::library::{self, Item};

const SEARCH_TIMEOUT: Duration = Duration::from_secs(12);
const DEFAULT_ITEM_TYPES: &str = "Movie,Series,Episode,MusicVideo,Playlist";

/// Defines what a search query is allowed to return so context-scoped palettes never leak
/// unrelated item types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchScope {
    pub item_types: &'static str,
    pub parent_id: Option<String>,
    pub favorites_only: bool,
    pub played_only: bool,
    pub include_people: bool,
}

impl SearchScope {
    pub fn all() -> Self {
        return Self {
            item_types: DEFAULT_ITEM_TYPES,
            parent_id: None,
            favorites_only: false,
            played_only: false,
            include_people: true,
        };
    }

    pub fn of_types(item_types: &'static str) -> Self {
        return Self {
            item_types,
            parent_id: None,
            favorites_only: false,
            played_only: false,
            include_people: false,
        };
    }
}

/// Combined media items and people returned by [`search`].
#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub items: Vec<Item>,
    pub people: Vec<Person>,
}

/// Queries Jellyfin items matching `term` strictly within `scope`, plus matching people when
/// `scope.include_people` is true.
pub fn search(
    session: &Session,
    term: &str,
    scope: &SearchScope,
    limit: usize,
) -> Result<SearchResults, JellyfinError> {
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return Ok(SearchResults::default());
    }
    let escaped_term = auth::escape(trimmed);
    let limit_s = limit.to_string();
    let escaped_parent = scope.parent_id.as_deref().map(auth::escape);
    let params = search_params(&escaped_term, scope, escaped_parent.as_deref(), &limit_s);
    let items = match library::query(
        session,
        format!("/Users/{}/Items", session.user_id),
        &params,
    ) {
        Ok(items) => items,
        Err(err) => return Err(err),
    };
    let people = if scope.include_people {
        search_people(session, &escaped_term, 12).unwrap_or_default()
    } else {
        Vec::new()
    };
    return Ok(SearchResults { items, people });
}

/// Queries Jellyfin people matching an already-escaped search term.
fn search_people(
    session: &Session,
    escaped_term: &str,
    limit: usize,
) -> Result<Vec<Person>, JellyfinError> {
    let client = match client::http_client(SEARCH_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!(
        "{}/Persons?searchTerm={escaped_term}&limit={limit}",
        session.server
    );
    let response = match client
        .get(url)
        .header(AUTHORIZATION, client::authorization(session))
        .send()
    {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    if !response.status().is_success() {
        return Err(JellyfinError::Status(response.status()));
    }
    let answer: PersonsAnswer = match response.json() {
        Ok(answer) => answer,
        Err(_) => return Err(JellyfinError::InvalidAnswer("people search")),
    };
    return Ok(answer
        .items
        .into_iter()
        .filter_map(WirePerson::into_person)
        .collect());
}

/// Fetches the server's sorted list of genres for the global Search empty state.
pub fn genres(session: &Session) -> Result<Vec<String>, JellyfinError> {
    let client = match client::http_client(SEARCH_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!(
        "{}/Genres?UserId={}&Recursive=true&SortBy=SortName",
        session.server,
        auth::escape(&session.user_id),
    );
    let response = match client
        .get(url)
        .header(AUTHORIZATION, client::authorization(session))
        .send()
    {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    if !response.status().is_success() {
        return Err(JellyfinError::Status(response.status()));
    }
    let answer: GenresAnswer = match response.json() {
        Ok(answer) => answer,
        Err(_) => return Err(JellyfinError::InvalidAnswer("genres")),
    };
    return Ok(answer
        .items
        .into_iter()
        .filter_map(|item| return item.name.filter(|name| return !name.trim().is_empty()))
        .collect());
}

/// Fetches movies and series belonging to a specific genre name.
pub fn items_by_genre(
    session: &Session,
    genre: &str,
    limit: usize,
) -> Result<Vec<Item>, JellyfinError> {
    let escaped = auth::escape(genre);
    let limit_s = limit.to_string();
    return library::query(
        session,
        format!("/Users/{}/Items", session.user_id),
        &[
            ("Recursive", "true"),
            ("IncludeItemTypes", "Movie,Series"),
            ("Genres", escaped.as_str()),
            ("Fields", "Genres"),
            ("SortBy", "SortName"),
            ("Limit", limit_s.as_str()),
        ],
    );
}

fn search_params<'a>(
    escaped_term: &'a str,
    scope: &'a SearchScope,
    escaped_parent: Option<&'a str>,
    limit: &'a str,
) -> Vec<(&'static str, &'a str)> {
    let mut params = vec![
        ("Recursive", "true"),
        ("SearchTerm", escaped_term),
        ("IncludeItemTypes", scope.item_types),
        ("Fields", "Genres,ChildCount"),
        ("Limit", limit),
    ];
    if let Some(parent_id) = escaped_parent {
        params.push(("ParentId", parent_id));
    }
    if scope.favorites_only {
        params.push(("Filters", "IsFavorite"));
    } else if scope.played_only {
        params.push(("Filters", "IsPlayed"));
    }
    return params;
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct PersonsAnswer {
    items: Vec<WirePerson>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WirePerson {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    image_tags: Option<WireImageTags>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireImageTags {
    primary: Option<String>,
}

impl WirePerson {
    fn into_person(self) -> Option<Person> {
        let id = match self.id.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        let name = match self.name.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        return Some(Person {
            id,
            name,
            role: self.kind.filter(|s| return !s.is_empty()),
            image_tag: self
                .image_tags
                .and_then(|tags| return tags.primary)
                .filter(|s| return !s.is_empty()),
        });
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct GenresAnswer {
    items: Vec<WireGenre>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireGenre {
    name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_search_params_filter_types_parent_and_flags() {
        let movies = SearchScope::of_types("Movie");
        let p = search_params("orbit", &movies, None, "20");
        assert!(p.contains(&("IncludeItemTypes", "Movie")));
        assert!(p.contains(&("SearchTerm", "orbit")));
        assert!(!p.iter().any(|(k, _)| return *k == "Filters"));
        assert!(!p.iter().any(|(k, _)| return *k == "ParentId"));

        let favs = SearchScope {
            item_types: "Movie,Series,Episode",
            parent_id: Some("lib-1".to_owned()),
            favorites_only: true,
            played_only: false,
            include_people: false,
        };
        let p2 = search_params("harbor", &favs, Some("lib-1"), "20");
        assert!(p2.contains(&("ParentId", "lib-1")));
        assert!(p2.contains(&("Filters", "IsFavorite")));
    }

    #[test]
    fn persons_and_genres_answers_parse() {
        let persons_raw = r#"{
            "Items": [
                { "Id": "p1", "Name": "Ines Harbor", "Type": "Person", "ImageTags": { "Primary": "img1" } },
                { "Id": "", "Name": "Blank" }
            ]
        }"#;
        let parsed: PersonsAnswer = serde_json::from_str(persons_raw).expect("parses persons");
        let people: Vec<Person> = parsed
            .items
            .into_iter()
            .filter_map(WirePerson::into_person)
            .collect();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].name, "Ines Harbor");
        assert_eq!(people[0].image_tag.as_deref(), Some("img1"));

        let genres_raw = r#"{ "Items": [ { "Name": "Drama" }, { "Name": " " } ] }"#;
        let g: GenresAnswer = serde_json::from_str(genres_raw).expect("parses genres");
        assert_eq!(g.items.len(), 2);
    }
}
