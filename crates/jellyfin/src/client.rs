/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::AUTHORIZATION;

use crate::JellyfinError;
use crate::auth;
use crate::wire::{Authentication, PublicServerInfo, User};

/// How long a whole sign-in may take, so a dead address cannot hold the login page.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(15);

/// A signed-in Jellyfin session, as the login page hands it to the rest of the app. Every
/// later request carries `token` inside the `MediaBrowser` authorization header built by
/// [`header`]; nothing puts the token in a url.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The server address with a scheme and no trailing slash.
    pub server: String,
    /// The name the server goes by on its dashboard, when it says one.
    pub server_name: Option<String>,
    /// The Jellyfin version reported by `/System/Info/Public`, when available.
    pub server_version: Option<String>,
    pub user_id: String,
    pub username: String,
    /// The access token every signed-in request carries. The password is never kept.
    pub token: String,
    /// The id this install signed in under, which names its session on the server.
    pub device_id: String,
}

/// A blocking HTTP client for one round of requests. reqwest wants a rustls provider chosen
/// before it builds a client, so the ring provider is installed here first. The ring provider
/// is deprecated for its lack of post-quantum algorithms, but it is the one that builds
/// without a C toolchain beyond a C compiler, so it is what the client asks for.
#[allow(deprecated)]
pub(crate) fn http_client(timeout: Duration) -> Result<Client, JellyfinError> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    return Client::builder()
        .timeout(timeout)
        .build()
        .map_err(JellyfinError::Unreachable);
}

/// Signs in with a username and password at the server `server_raw` names, by reading the
/// public system info first and then `POST /Users/AuthenticateByName`. A refused password is
/// reported apart from an unreachable server, so the login page can tell the two apart.
pub fn sign_in(server_raw: &str, username: &str, password: &str) -> Result<Session, JellyfinError> {
    let server = match auth::normalize_server(server_raw) {
        Ok(server) => server,
        Err(err) => return Err(err),
    };
    let client = match http_client(SIGN_IN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let info = match server_info(&client, &server) {
        Ok(info) => info,
        Err(err) => return Err(err),
    };

    let device_id = auth::device_id();
    let authorization = auth::header(&auth::device_name(), &device_id, None);
    let response = client
        .post(format!("{server}/Users/AuthenticateByName"))
        .header(AUTHORIZATION, authorization)
        .json(&serde_json::json!({ "Username": username, "Pw": password }))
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
    let answer: Authentication = match response.json() {
        Ok(answer) => answer,
        Err(_) => return Err(JellyfinError::InvalidAnswer("sign-in")),
    };
    let user = answer.user.unwrap_or_default();
    let user_id = match user.id.filter(|id| !id.is_empty()) {
        Some(id) => id,
        None => return Err(JellyfinError::InvalidAnswer("sign-in")),
    };
    let token = match answer.access_token.filter(|token| !token.is_empty()) {
        Some(token) => token,
        None => return Err(JellyfinError::InvalidAnswer("sign-in")),
    };
    return Ok(Session {
        server_name: info.server_name.filter(|name| !name.trim().is_empty()),
        server_version: info.version.filter(|version| !version.trim().is_empty()),
        server,
        user_id,
        username: user
            .name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| username.to_owned()),
        token,
        device_id,
    });
}

/// Logs out the current session on the server (`POST /Sessions/Logout`).
pub fn sign_out(session: &Session) -> Result<(), JellyfinError> {
    let client = match http_client(SIGN_IN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .post(format!("{}/Sessions/Logout", session.server))
        .header(AUTHORIZATION, authorization(session))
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

/// Asks the server whether a kept sign-in still works, which is what the app does with the
/// session storage holds when it comes back up. A token the server no longer knows fails.
pub fn verify_session(session: &Session) -> Result<(), JellyfinError> {
    let client = match http_client(SIGN_IN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let response = client
        .get(format!("{}/Users/Me", session.server))
        .header(AUTHORIZATION, authorization(session))
        .send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return match response.json::<User>() {
        Ok(_) => Ok(()),
        Err(_) => Err(JellyfinError::InvalidAnswer("session check")),
    };
}

/// The `Authorization` header a signed-in request carries, built from the session's token.
pub(crate) fn authorization(session: &Session) -> String {
    return auth::header(&auth::device_name(), &session.device_id, Some(&session.token));
}

/// The public system info, read through a client that is already built.
fn server_info(client: &Client, server: &str) -> Result<PublicServerInfo, JellyfinError> {
    let response = client.get(format!("{server}/System/Info/Public")).send();
    let response = match response {
        Ok(response) => response,
        Err(err) => return Err(JellyfinError::Unreachable(err)),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(JellyfinError::Status(status));
    }
    return match response.json() {
        Ok(info) => Ok(info),
        Err(_) => Err(JellyfinError::InvalidAnswer("system info")),
    };
}
