/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cmp::Ordering;
use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use serde::Deserialize;

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, Session};

const DEVICES_TIMEOUT: Duration = Duration::from_secs(15);

/// A device registered on the Jellyfin server for the signed-in user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteDevice {
    pub id: String,
    pub name: String,
    pub app_name: String,
    pub app_version: Option<String>,
    pub last_activity: Option<String>,
    pub is_current: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireDevicePage {
    items: Vec<WireDevice>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireDevice {
    id: Option<String>,
    name: Option<String>,
    app_name: Option<String>,
    app_version: Option<String>,
    last_user_id: Option<String>,
    date_last_activity: Option<String>,
}

fn parse_devices(page: WireDevicePage, session: &Session) -> Vec<RemoteDevice> {
    let mut out = Vec::new();
    for item in page.items {
        let Some(id) = item.id.filter(|id| !id.is_empty()) else {
            continue;
        };
        let is_current = id == session.device_id;
        let same_user = item.last_user_id.as_deref() == Some(session.user_id.as_str());
        if !is_current && !same_user {
            continue;
        }
        let name = item
            .name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| return "Unknown device".to_owned());
        let app_name = item
            .app_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| return "Jellyfin client".to_owned());
        let app_version = item.app_version.filter(|v| !v.trim().is_empty());
        let last_activity = item.date_last_activity.filter(|d| !d.trim().is_empty());
        out.push(RemoteDevice {
            id,
            name,
            app_name,
            app_version,
            last_activity,
            is_current,
        });
    }
    out.sort_by(|a, b| {
        if a.is_current != b.is_current {
            return match a.is_current {
                true => Ordering::Less,
                false => Ordering::Greater,
            };
        }
        return match (&b.last_activity, &a.last_activity) {
            (Some(b_ts), Some(a_ts)) => b_ts.cmp(a_ts),
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => a.app_name.cmp(&b.app_name),
        };
    });
    return out;
}

/// Fetches devices signed into the server for the current user (`GET /Devices`).
/// Note that Jellyfin restricts this endpoint to server administrators and returns
/// `403 Forbidden` for non-admin accounts.
pub fn devices(session: &Session) -> Result<Vec<RemoteDevice>, JellyfinError> {
    let client = match client::http_client(DEVICES_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!("{}/Devices", session.server))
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
    let page: WireDevicePage = match response.json() {
        Ok(page) => page,
        Err(_) => return Err(JellyfinError::InvalidAnswer("devices")),
    };
    return Ok(parse_devices(page, session));
}

/// Revokes a signed-in device on the server (`DELETE /Devices?id=...`).
pub fn revoke_device(session: &Session, device_id: &str) -> Result<(), JellyfinError> {
    let client = match client::http_client(DEVICES_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .delete(format!(
            "{}/Devices?id={}",
            session.server,
            auth::escape(device_id)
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
    return Ok(());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session() -> Session {
        return Session {
            server: "https://media.local".to_owned(),
            server_name: Some("Home".to_owned()),
            server_version: Some("10.11".to_owned()),
            user_id: "u1".to_owned(),
            username: "jelius".to_owned(),
            token: "tok".to_owned(),
            device_id: "jellium-current".to_owned(),
        };
    }

    #[test]
    fn parses_filters_and_sorts_devices_with_current_first() {
        let raw = r#"{
            "Items": [
                {
                    "Id": "other-user-dev",
                    "Name": "Other",
                    "AppName": "Web",
                    "LastUserId": "u2",
                    "DateLastActivity": "2026-12-24T12:00:00Z"
                },
                {
                    "Id": "android-1",
                    "Name": "Pixel 8",
                    "AppName": "Jellyfin Android",
                    "LastUserId": "u1",
                    "DateLastActivity": "2026-12-21T10:00:00Z"
                },
                {
                    "Id": "jellium-current",
                    "Name": "arch-desktop",
                    "AppName": "Jellium",
                    "LastUserId": "u1",
                    "DateLastActivity": "2026-12-20T09:00:00Z"
                },
                {
                    "Id": "web-1",
                    "Name": "Firefox",
                    "AppName": "Jellyfin Web",
                    "LastUserId": "u1",
                    "DateLastActivity": "2026-12-24T11:00:00Z"
                }
            ]
        }"#;
        let page: WireDevicePage = serde_json::from_str(raw).expect("valid device payload");
        let parsed = parse_devices(page, &test_session());
        assert_eq!(parsed.len(), 3);
        assert!(parsed[0].is_current);
        assert_eq!(parsed[0].id, "jellium-current");
        assert_eq!(parsed[1].id, "web-1");
        assert_eq!(parsed[2].id, "android-1");
    }
}
