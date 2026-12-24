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
use crate::library::{Item, WireItem, query_string};

const DETAIL_TIMEOUT: Duration = Duration::from_secs(15);

/// A cast member returned in an item detail response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    pub image_tag: Option<String>,
}

/// An audio or subtitle stream reported by Jellyfin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaTrack {
    pub index: i32,
    pub label: String,
    pub is_default: bool,
}

/// Extended details for a movie or series detail screen.
#[derive(Clone, Debug)]
pub struct ItemDetail {
    pub item: Item,
    pub overview: Option<String>,
    pub people: Vec<Person>,
    pub badges: Vec<String>,
    pub audio_tracks: Vec<MediaTrack>,
    pub subtitle_tracks: Vec<MediaTrack>,
    pub episode_count: u32,
}

/// A season belonging to a TV series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Season {
    pub id: String,
    pub name: String,
    pub index_number: Option<u32>,
}

/// An episode row returned for a season list.
#[derive(Clone, Debug)]
pub struct Episode {
    pub item: Item,
    pub overview: Option<String>,
}

/// Builds the primary image URL for a person (cast avatar).
pub fn person_image(session: &Session, person: &Person, edge: u32) -> Option<String> {
    let tag = match person.image_tag.as_ref() {
        Some(tag) => tag,
        None => return None,
    };
    let mut url = format!(
        "{}/Items/{}/Images/Primary?tag={}",
        session.server,
        auth::escape(&person.id),
        auth::escape(tag),
    );
    if edge > 0 {
        url.push_str(&format!("&maxWidth={edge}&maxHeight={edge}"));
    }
    return Some(url);
}

/// Fetches extended detail metadata for a movie or series.
pub fn item_detail(session: &Session, item_id: &str) -> Result<ItemDetail, JellyfinError> {
    let path = format!("/Users/{}/Items/{}", session.user_id, auth::escape(item_id));
    let wire: WireDetailItem = match get_json(session, &path, &[], "item detail") {
        Ok(wire) => wire,
        Err(err) => return Err(err),
    };
    return match parse_detail(wire) {
        Some(detail) => Ok(detail),
        None => Err(JellyfinError::InvalidAnswer("item detail")),
    };
}

/// Fetches the seasons for a series, ordered as returned by Jellyfin.
pub fn seasons(session: &Session, series_id: &str) -> Result<Vec<Season>, JellyfinError> {
    let path = format!("/Shows/{}/Seasons", auth::escape(series_id));
    let query = [("userId", session.user_id.as_str())];
    let answer: SeasonsAnswer = match get_json(session, &path, &query, "seasons") {
        Ok(answer) => answer,
        Err(err) => return Err(err),
    };
    return Ok(parse_seasons(answer));
}

/// Fetches episodes for one season of a series, including overview text.
pub fn episodes(
    session: &Session,
    series_id: &str,
    season_id: &str,
) -> Result<Vec<Episode>, JellyfinError> {
    let path = format!("/Shows/{}/Episodes", auth::escape(series_id));
    let query = [
        ("userId", session.user_id.as_str()),
        ("seasonId", season_id),
        ("fields", "Overview"),
    ];
    let answer: EpisodesAnswer = match get_json(session, &path, &query, "episodes") {
        Ok(answer) => answer,
        Err(err) => return Err(err),
    };
    return Ok(parse_episodes(answer));
}

/// Fetches the next-up episode for a series, if Jellyfin reports one.
pub fn next_up(session: &Session, series_id: &str) -> Result<Option<Item>, JellyfinError> {
    let query = [
        ("userId", session.user_id.as_str()),
        ("seriesId", series_id),
        ("limit", "1"),
    ];
    let answer: EpisodesAnswer = match get_json(session, "/Shows/NextUp", &query, "next up") {
        Ok(answer) => answer,
        Err(err) => return Err(err),
    };
    let first = answer
        .items
        .into_iter()
        .filter_map(|ep| return WireItem::into_item(ep.item))
        .next();
    return Ok(first);
}

fn get_json<T: for<'de> Deserialize<'de>>(
    session: &Session,
    path: &str,
    query: &[(&str, &str)],
    what: &'static str,
) -> Result<T, JellyfinError> {
    let client = match client::http_client(DETAIL_TIMEOUT) {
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
    return match response.json() {
        Ok(parsed) => Ok(parsed),
        Err(_) => Err(JellyfinError::InvalidAnswer(what)),
    };
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireDetailItem {
    #[serde(flatten)]
    base: WireItem,
    overview: Option<String>,
    people: Vec<WirePerson>,
    media_streams: Vec<WireMediaStream>,
    recursive_item_count: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WirePerson {
    id: Option<String>,
    name: Option<String>,
    role: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    primary_image_tag: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireMediaStream {
    #[serde(rename = "Type")]
    kind: Option<String>,
    index: i32,
    display_title: Option<String>,
    language: Option<String>,
    title: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    video_range: Option<String>,
    video_range_type: Option<String>,
    channels: Option<u32>,
    is_default: bool,
    is_hearing_impaired: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct SeasonsAnswer {
    items: Vec<WireSeason>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireSeason {
    id: Option<String>,
    name: Option<String>,
    index_number: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct EpisodesAnswer {
    items: Vec<WireEpisode>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireEpisode {
    #[serde(flatten)]
    item: WireItem,
    overview: Option<String>,
}

fn parse_detail(wire: WireDetailItem) -> Option<ItemDetail> {
    let item = match WireItem::into_item(wire.base) {
        Some(item) => item,
        None => return None,
    };
    let overview = wire
        .overview
        .map(|text| return text.trim().to_owned())
        .filter(|text| return !text.is_empty());
    let people: Vec<Person> = wire
        .people
        .into_iter()
        .filter(|person| {
            return matches!(person.kind.as_deref(), Some("Actor") | None);
        })
        .filter_map(|person| {
            let id = match person.id {
                Some(id) if !id.is_empty() => id,
                _ => return None,
            };
            let name = match person.name {
                Some(name) if !name.is_empty() => name,
                _ => return None,
            };
            let role = person
                .role
                .map(|r| return r.trim().to_owned())
                .filter(|r| return !r.is_empty());
            let image_tag = person
                .primary_image_tag
                .filter(|tag| return !tag.is_empty());
            return Some(Person {
                id,
                name,
                role,
                image_tag,
            });
        })
        .collect();
    let (badges, audio_tracks, subtitle_tracks) = parse_streams(&wire.media_streams);
    let episode_count = wire
        .recursive_item_count
        .filter(|count| return *count > 0)
        .map_or(0, |count| return count as u32);
    return Some(ItemDetail {
        item,
        overview,
        people,
        badges,
        audio_tracks,
        subtitle_tracks,
        episode_count,
    });
}

fn parse_streams(streams: &[WireMediaStream]) -> (Vec<String>, Vec<MediaTrack>, Vec<MediaTrack>) {
    let mut badges: Vec<String> = Vec::new();
    let mut audio_tracks: Vec<MediaTrack> = Vec::new();
    let mut subtitle_tracks: Vec<MediaTrack> = Vec::new();
    let mut saw_video = false;
    let mut saw_audio_badge = false;

    for stream in streams {
        match stream.kind.as_deref() {
            Some("Video") if !saw_video => {
                saw_video = true;
                if let Some(res) = resolution_badge(stream.width, stream.height) {
                    badges.push(res.to_owned());
                }
                if let Some(range) = hdr_badge(
                    stream.video_range_type.as_deref(),
                    stream.video_range.as_deref(),
                ) {
                    badges.push(range.to_owned());
                }
            }
            Some("Audio") => {
                if !saw_audio_badge && let Some(channels) = channels_badge(stream.channels) {
                    saw_audio_badge = true;
                    badges.push(channels.to_owned());
                }
                audio_tracks.push(MediaTrack {
                    index: stream.index,
                    label: track_label(stream),
                    is_default: stream.is_default,
                });
            }
            Some("Subtitle") => {
                subtitle_tracks.push(MediaTrack {
                    index: stream.index,
                    label: track_label(stream),
                    is_default: stream.is_default,
                });
            }
            _ => {}
        }
    }
    return (badges, audio_tracks, subtitle_tracks);
}

fn resolution_badge(width: Option<u32>, height: Option<u32>) -> Option<&'static str> {
    let w = width.unwrap_or(0);
    let h = height.unwrap_or(0);
    if w >= 3800 || h >= 2100 {
        return Some("4K");
    }
    if w >= 1900 || h >= 1000 {
        return Some("1080p");
    }
    if w >= 1200 || h >= 700 {
        return Some("720p");
    }
    if w > 0 || h > 0 {
        return Some("SD");
    }
    return None;
}

fn hdr_badge(range_type: Option<&str>, range: Option<&str>) -> Option<&'static str> {
    let candidate = match range_type.or(range) {
        Some(candidate) => candidate,
        None => return None,
    };
    if candidate.contains("DOVI") || candidate.contains("Dolby") {
        return Some("DV");
    }
    if candidate.contains("HDR10Plus") {
        return Some("HDR10+");
    }
    if candidate.contains("HDR10") {
        return Some("HDR10");
    }
    if candidate.contains("HDR") || candidate.contains("HLG") {
        return Some("HDR");
    }
    return None;
}

fn channels_badge(channels: Option<u32>) -> Option<&'static str> {
    return match channels {
        Some(8..) => Some("7.1"),
        Some(6..=7) => Some("5.1"),
        Some(2) => Some("2.0"),
        _ => None,
    };
}

fn track_label(stream: &WireMediaStream) -> String {
    if let Some(display) = stream
        .display_title
        .as_deref()
        .map(str::trim)
        .filter(|s| return !s.is_empty())
    {
        return display.to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(lang) = stream
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| return !s.is_empty())
    {
        parts.push(lang.to_uppercase());
    }
    if let Some(title) = stream
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| return !s.is_empty())
    {
        parts.push(title.to_owned());
    }
    if stream.is_hearing_impaired {
        parts.push("SDH".to_owned());
    }
    if parts.is_empty() {
        return format!("Track {}", stream.index);
    }
    return parts.join(" · ");
}

fn parse_seasons(answer: SeasonsAnswer) -> Vec<Season> {
    return answer
        .items
        .into_iter()
        .filter_map(|season| {
            let id = match season.id {
                Some(id) if !id.is_empty() => id,
                _ => return None,
            };
            let name = match season.name {
                Some(name) if !name.is_empty() => name,
                _ => return None,
            };
            let index_number = season
                .index_number
                .filter(|idx| return *idx >= 0)
                .map(|idx| return idx as u32);
            return Some(Season {
                id,
                name,
                index_number,
            });
        })
        .collect();
}

fn parse_episodes(answer: EpisodesAnswer) -> Vec<Episode> {
    return answer
        .items
        .into_iter()
        .filter_map(|ep| {
            let item = match WireItem::into_item(ep.item) {
                Some(item) => item,
                None => return None,
            };
            let overview = ep
                .overview
                .map(|text| return text.trim().to_owned())
                .filter(|text| return !text.is_empty());
            return Some(Episode { item, overview });
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_answer_parses_overview_cast_badges_and_tracks() {
        let raw = r#"{
            "Id": "mov1",
            "Name": "The Long Orbit",
            "Type": "Movie",
            "ProductionYear": 2024,
            "Overview": "A salvage crew picks up a repeating signal.",
            "Genres": ["Sci-fi", "Drama"],
            "RunTimeTicks": 90600000000,
            "People": [
                { "Id": "p1", "Name": "Maren Voss", "Role": "Captain Iri", "Type": "Actor", "PrimaryImageTag": "img1" },
                { "Id": "p2", "Name": "Dir One", "Role": "Director", "Type": "Director" }
            ],
            "MediaStreams": [
                { "Type": "Video", "Index": 0, "Width": 3840, "Height": 2160, "VideoRangeType": "HDR10" },
                { "Type": "Audio", "Index": 1, "DisplayTitle": "English · 5.1", "Channels": 6, "IsDefault": true },
                { "Type": "Subtitle", "Index": 2, "Language": "eng", "IsHearingImpaired": true }
            ]
        }"#;
        let wire: WireDetailItem = serde_json::from_str(raw).expect("sample parses");
        let detail = parse_detail(wire).expect("detail parses");
        assert_eq!(detail.item.name, "The Long Orbit");
        assert_eq!(
            detail.overview.as_deref(),
            Some("A salvage crew picks up a repeating signal.")
        );
        assert_eq!(detail.people.len(), 1);
        assert_eq!(detail.people[0].name, "Maren Voss");
        assert_eq!(detail.people[0].role.as_deref(), Some("Captain Iri"));
        assert_eq!(detail.badges, vec!["4K", "HDR10", "5.1"]);
        assert_eq!(detail.audio_tracks.len(), 1);
        assert_eq!(detail.audio_tracks[0].label, "English · 5.1");
        assert_eq!(detail.subtitle_tracks.len(), 1);
        assert_eq!(detail.subtitle_tracks[0].label, "ENG · SDH");
    }

    #[test]
    fn seasons_and_episodes_parse() {
        let seasons_raw = r#"{
            "Items": [
                { "Id": "s1", "Name": "Season 1", "IndexNumber": 1 },
                { "Id": "", "Name": "Bad" }
            ]
        }"#;
        let parsed_seasons =
            parse_seasons(serde_json::from_str(seasons_raw).expect("seasons parse"));
        assert_eq!(parsed_seasons.len(), 1);
        assert_eq!(parsed_seasons[0].name, "Season 1");
        assert_eq!(parsed_seasons[0].index_number, Some(1));

        let episodes_raw = r#"{
            "Items": [
                {
                    "Id": "e4",
                    "Name": "The Tide Table",
                    "Type": "Episode",
                    "ParentIndexNumber": 2,
                    "IndexNumber": 4,
                    "Overview": "A drowned logbook surfaces.",
                    "RunTimeTicks": 27600000000
                }
            ]
        }"#;
        let parsed_episodes =
            parse_episodes(serde_json::from_str(episodes_raw).expect("episodes parse"));
        assert_eq!(parsed_episodes.len(), 1);
        assert_eq!(parsed_episodes[0].item.name, "The Tide Table");
        assert_eq!(
            parsed_episodes[0].overview.as_deref(),
            Some("A drowned logbook surfaces.")
        );
    }
}
