/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::Deserialize;

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, Session};

const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(15);

/// Profile and policy summary read from `GET /Users/{userId}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    pub is_admin: bool,
    pub enable_all_folders: bool,
    pub enabled_folders: Vec<String>,
    pub has_password: bool,
    pub primary_image_tag: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireUserProfile {
    id: Option<String>,
    name: Option<String>,
    has_password: bool,
    primary_image_tag: Option<String>,
    policy: Option<WireUserPolicy>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireUserPolicy {
    is_administrator: bool,
    enable_all_folders: bool,
    enabled_folders: Vec<String>,
}

fn parse_profile(wire: WireUserProfile, fallback: &Session) -> UserProfile {
    let policy = wire.policy.unwrap_or_default();
    let id = wire
        .id
        .filter(|value| return !value.trim().is_empty())
        .unwrap_or_else(|| return fallback.user_id.clone());
    let name = wire
        .name
        .filter(|value| return !value.trim().is_empty())
        .unwrap_or_else(|| return fallback.username.clone());
    let primary_image_tag = wire
        .primary_image_tag
        .filter(|value| return !value.trim().is_empty());
    return UserProfile {
        id,
        name,
        is_admin: policy.is_administrator,
        enable_all_folders: policy.enable_all_folders,
        enabled_folders: policy.enabled_folders,
        has_password: wire.has_password,
        primary_image_tag,
    };
}

/// Fetches the signed-in user's profile and server policy (`GET /Users/{userId}`).
pub fn user_profile(session: &Session) -> Result<UserProfile, JellyfinError> {
    let client = match client::http_client(ACCOUNT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!(
            "{}/Users/{}",
            session.server,
            auth::escape(&session.user_id)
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
    let wire: WireUserProfile = match response.json() {
        Ok(wire) => wire,
        Err(_) => return Err(JellyfinError::InvalidAnswer("user profile")),
    };
    return Ok(parse_profile(wire, session));
}

/// Builds the primary avatar URL for `profile` when the server reports an image tag.
pub fn avatar_url(session: &Session, profile: &UserProfile, max_edge: u32) -> Option<String> {
    let tag = match profile.primary_image_tag.as_deref() {
        Some(tag) => tag,
        None => return None,
    };
    return Some(format!(
        "{}/Users/{}/Images/Primary?tag={}&maxWidth={max_edge}&maxHeight={max_edge}&quality=90",
        session.server,
        auth::escape(&profile.id),
        auth::escape(tag),
    ));
}

/// Updates the signed-in user's password (`POST /Users/{userId}/Password`).
pub fn change_password(
    session: &Session,
    current_pw: &str,
    new_pw: &str,
) -> Result<(), JellyfinError> {
    let client = match client::http_client(ACCOUNT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!(
            "{}/Users/{}/Password",
            session.server,
            auth::escape(&session.user_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .json(&serde_json::json!({
            "CurrentPw": current_pw,
            "NewPw": new_pw,
            "ResetPassword": false,
        }))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(JellyfinError::PasswordRejected);
    }
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return Ok(());
}

/// Uploads a primary avatar image for the signed-in user (`POST /Users/{userId}/Images/Primary`).
/// Jellyfin expects a base64-encoded body matching the image `content_type`.
pub fn upload_avatar(
    session: &Session,
    bytes: &[u8],
    content_type: &str,
) -> Result<(), JellyfinError> {
    let client = match client::http_client(ACCOUNT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let encoded = encode_base64(bytes);
    let response = client
        .post(format!(
            "{}/Users/{}/Images/Primary",
            session.server,
            auth::escape(&session.user_id)
        ))
        .header(AUTHORIZATION, client::authorization(session))
        .header(CONTENT_TYPE, content_type)
        .body(encoded)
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

/// Removes the signed-in user's primary avatar image (`DELETE /Users/{userId}/Images/Primary`).
pub fn delete_avatar(session: &Session) -> Result<(), JellyfinError> {
    let client = match client::http_client(ACCOUNT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .delete(format!(
            "{}/Users/{}/Images/Primary",
            session.server,
            auth::escape(&session.user_id)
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

/// Renames a user account on the server (`POST /Users/{userId}`).
/// Jellyfin protects this endpoint with `RequiresElevation`, so only administrator tokens
/// may rename accounts. Fetches the current `UserDto` first and updates only `Name` so
/// existing fields are preserved.
pub fn rename_user(
    session: &Session,
    user_id: &str,
    new_name: &str,
) -> Result<(), JellyfinError> {
    let client = match client::http_client(ACCOUNT_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let url = format!("{}/Users/{}", session.server, auth::escape(user_id));
    let get_resp = client
        .get(&url)
        .header(AUTHORIZATION, client::authorization(session))
        .send();
    let get_resp = match get_resp {
        Ok(resp) => resp,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let get_status = get_resp.status();
    if matches!(get_status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(JellyfinError::PasswordRejected);
    }
    if !get_status.is_success() {
        return Err(JellyfinError::Status(get_status));
    }
    let mut dto: serde_json::Value = match get_resp.json() {
        Ok(dto) => dto,
        Err(_) => return Err(JellyfinError::InvalidAnswer("user profile")),
    };
    if let Some(obj) = dto.as_object_mut() {
        obj.insert(
            "Name".to_owned(),
            serde_json::Value::String(new_name.to_owned()),
        );
    }
    let post_resp = client
        .post(&url)
        .header(AUTHORIZATION, client::authorization(session))
        .json(&dto)
        .send();
    let post_resp = match post_resp {
        Ok(resp) => resp,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let post_status = post_resp.status();
    if matches!(post_status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(JellyfinError::PasswordRejected);
    }
    if !post_status.is_success() {
        return Err(JellyfinError::Status(post_status));
    }
    return Ok(());
}

/// Standard RFC 4648 base64 encoder with `=` padding and no external crate dependency.
pub(crate) fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = match chunk.get(1) {
            Some(byte) => u32::from(*byte),
            None => 0,
        };
        let b2 = match chunk.get(2) {
            Some(byte) => u32::from(*byte),
            None => 0,
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    return out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session() -> Session {
        return Session {
            server: "https://tv.local".to_owned(),
            server_name: Some("Home".to_owned()),
            server_version: Some("10.11".to_owned()),
            user_id: "u-1".to_owned(),
            username: "kazuma".to_owned(),
            token: "tok".to_owned(),
            device_id: "dev-1".to_owned(),
        };
    }

    #[test]
    fn parses_admin_and_regular_user_profiles() {
        let admin_json = r#"{
            "Id": "u-admin",
            "Name": "kazuma",
            "HasPassword": true,
            "PrimaryImageTag": "tag123",
            "Policy": {
                "IsAdministrator": true,
                "EnableAllFolders": true,
                "EnabledFolders": []
            }
        }"#;
        let admin_wire: WireUserProfile = serde_json::from_str(admin_json).expect("valid admin");
        let admin = parse_profile(admin_wire, &test_session());
        assert_eq!(admin.id, "u-admin");
        assert!(admin.is_admin);
        assert!(admin.enable_all_folders);
        assert!(admin.has_password);
        assert_eq!(admin.primary_image_tag.as_deref(), Some("tag123"));

        let regular_json = r#"{
            "Id": "u-mika",
            "Name": "mika",
            "HasPassword": false,
            "Policy": {
                "IsAdministrator": false,
                "EnableAllFolders": false,
                "EnabledFolders": ["lib-1", "lib-2"]
            }
        }"#;
        let regular_wire: WireUserProfile =
            serde_json::from_str(regular_json).expect("valid regular user");
        let regular = parse_profile(regular_wire, &test_session());
        assert!(!regular.is_admin);
        assert!(!regular.enable_all_folders);
        assert_eq!(regular.enabled_folders, vec!["lib-1", "lib-2"]);
        assert!(regular.primary_image_tag.is_none());
    }

    #[test]
    fn builds_avatar_url_only_when_image_tag_exists() {
        let session = test_session();
        let mut profile = UserProfile {
            id: "u-1".to_owned(),
            name: "kazuma".to_owned(),
            is_admin: true,
            enable_all_folders: true,
            enabled_folders: Vec::new(),
            has_password: true,
            primary_image_tag: Some("abc 123".to_owned()),
        };
        assert_eq!(
            avatar_url(&session, &profile, 136).as_deref(),
            Some("https://tv.local/Users/u-1/Images/Primary?tag=abc%20123&maxWidth=136&maxHeight=136&quality=90")
        );
        profile.primary_image_tag = None;
        assert!(avatar_url(&session, &profile, 136).is_none());
    }

    #[test]
    fn base64_encodes_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
