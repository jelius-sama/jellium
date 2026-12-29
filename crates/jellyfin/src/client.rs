/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::fs;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::AUTHORIZATION;

use crate::JellyfinError;
use crate::auth;
use crate::wire::{Authentication, PublicServerInfo, User};

/// How long a whole sign-in may take, so a dead address cannot hold the login page.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(15);

/// Runtime HTTP client settings applied to both Jellyfin API calls and artwork requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkConfig {
    pub timeout_secs: u32,
    pub retry_count: u32,
    pub allow_self_signed: bool,
    pub custom_ca_path: String,
    pub http_proxy_url: Option<String>,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        return Self {
            timeout_secs: 15,
            retry_count: 2,
            allow_self_signed: false,
            custom_ca_path: String::new(),
            http_proxy_url: None,
        };
    }
}

struct SharedNetwork {
    config: NetworkConfig,
    client: Client,
}

fn network_slot() -> &'static RwLock<SharedNetwork> {
    static SHARED: OnceLock<RwLock<SharedNetwork>> = OnceLock::new();
    return SHARED.get_or_init(|| {
        let config = NetworkConfig::default();
        let client = build_client(&config, None).unwrap_or_else(|_| return Client::new());
        return RwLock::new(SharedNetwork { config, client });
    });
}

/// Builds a blocking `reqwest` client configured with timeout, TLS certificate options,
/// optional custom CA certificate (PEM or DER), and optional HTTP proxy.
#[allow(deprecated)]
pub fn build_client(
    config: &NetworkConfig,
    user_agent: Option<&str>,
) -> Result<Client, reqwest::Error> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();
    let mut builder =
        Client::builder().timeout(Duration::from_secs(u64::from(config.timeout_secs.max(1))));
    if let Some(agent) = user_agent {
        builder = builder.user_agent(agent);
    }
    if config.allow_self_signed {
        builder = builder.danger_accept_invalid_certs(true);
    }
    let ca_path = config.custom_ca_path.trim();
    if !ca_path.is_empty()
        && let Ok(bytes) = fs::read(ca_path)
    {
        let cert = reqwest::Certificate::from_pem(&bytes)
            .or_else(|_| return reqwest::Certificate::from_der(&bytes));
        if let Ok(cert) = cert {
            builder = builder.add_root_certificate(cert);
        }
    }
    if let Some(proxy_url) = config
        .http_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| return !s.is_empty())
        && let Ok(proxy) = reqwest::Proxy::all(proxy_url)
    {
        builder = builder.proxy(proxy);
    }
    return builder.build();
}

/// Rebuilds the shared Jellyfin API client immediately when Network settings change.
pub fn configure_network(config: NetworkConfig) {
    let client = match build_client(&config, None) {
        Ok(client) => client,
        Err(_) => return,
    };
    if let Ok(mut guard) = network_slot().write() {
        guard.config = config;
        guard.client = client;
    }
}

/// Returns a copy of the currently configured network settings.
pub(crate) fn current_network_config() -> NetworkConfig {
    return match network_slot().read() {
        Ok(guard) => guard.config.clone(),
        Err(_) => NetworkConfig::default(),
    };
}

/// Returns the configured retry count for transient network failures.
pub fn retry_count() -> u32 {
    return match network_slot().read() {
        Ok(guard) => guard.config.retry_count,
        Err(_) => 2,
    };
}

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

/// Shared blocking HTTP client so API calls reuse pooled TCP/TLS connections across
/// page navigations and pick up live Network setting changes.
pub(crate) fn http_client(_timeout: Duration) -> Result<Client, JellyfinError> {
    return match network_slot().read() {
        Ok(guard) => Ok(guard.client.clone()),
        Err(_) => Ok(Client::new()),
    };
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

/// Asks the server whether a kept sign-in still works, retrying transient failures up to the
/// configured Network retry count. A token the server no longer knows fails immediately.
pub fn verify_session(session: &Session) -> Result<(), JellyfinError> {
    let client = match http_client(SIGN_IN_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let attempts = retry_count().saturating_add(1);
    let mut last_err: Option<JellyfinError> = None;
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(250 * u64::from(attempt)));
        }
        let response = match client
            .get(format!("{}/Users/Me", session.server))
            .header(AUTHORIZATION, authorization(session))
            .send()
        {
            Ok(response) => response,
            Err(err) => {
                last_err = Some(JellyfinError::Unreachable(err));
                continue;
            }
        };
        let status = response.status();
        if status.is_server_error() && attempt + 1 < attempts {
            last_err = Some(JellyfinError::Status(status));
            continue;
        }
        if !status.is_success() {
            return Err(JellyfinError::Status(status));
        }
        return match response.json::<User>() {
            Ok(_) => Ok(()),
            Err(_) => Err(JellyfinError::InvalidAnswer("session check")),
        };
    }
    return Err(last_err.unwrap_or(JellyfinError::InvalidAnswer("session check")));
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
