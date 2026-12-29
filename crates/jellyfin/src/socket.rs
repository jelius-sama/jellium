/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::fmt;
use std::fs;
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject};
use serde::Deserialize;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::Request;
use tungstenite::http::header::{AUTHORIZATION as WS_AUTHORIZATION, HeaderValue};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Message, WebSocket, client_tls_with_config};

use crate::JellyfinError;
use crate::auth;
use crate::client::{self, NetworkConfig, Session};

const ITEMS_CHUNK_SIZE: usize = 50;
const ITEMS_TIMEOUT: Duration = Duration::from_secs(15);
const READ_POLL_TIMEOUT: Duration = Duration::from_secs(1);

/// Errors produced while opening, reading from, or writing to Jellyfin's `/socket` WebSocket.
#[derive(Debug)]
pub enum SocketError {
    InvalidUrl(&'static str),
    Io(io::Error),
    Tls(String),
    Protocol(String),
    Closed,
}

impl fmt::Display for SocketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        return match self {
            SocketError::InvalidUrl(msg) => write!(f, "invalid websocket URL: {msg}"),
            SocketError::Io(err) => write!(f, "websocket I/O error: {err}"),
            SocketError::Tls(msg) => write!(f, "websocket TLS error: {msg}"),
            SocketError::Protocol(msg) => write!(f, "websocket protocol error: {msg}"),
            SocketError::Closed => write!(f, "websocket closed by server"),
        };
    }
}

/// Outbound server events emitted by Jellyfin's `/socket` WebSocket endpoint
/// (`SessionMessageType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerEvent {
    ForceKeepAlive {
        timeout_secs: u64,
    },
    KeepAlive,
    LibraryChanged {
        items_added: Vec<String>,
        items_updated: Vec<String>,
        items_removed: Vec<String>,
    },
    UserDataChanged {
        user_id: String,
        item_ids: Vec<String>,
    },
    UserUpdated {
        user_id: String,
    },
    ServerRestarting,
    ServerShuttingDown,
    ActivityLogEntry,
    ScheduledTasksInfo,
    Sessions,
    Play,
    Playstate,
    GeneralCommand,
    PluginUninstalled {
        name: String,
    },
    TimerCreated,
    TimerCancelled,
    SyncPlayCommand,
    SyncPlayGroupUpdate,
    Other {
        message_type: String,
    },
}

/// Media item kind supported for `LibraryChanged` desktop notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedKind {
    Episode,
    Movie,
    Series,
}

/// Metadata fetched via `GET /Users/{userId}/Items?Ids=...` for newly added items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedItem {
    pub id: String,
    pub kind: AddedKind,
    pub name: String,
    pub year: Option<u32>,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub series_name: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

/// Result of one non-blocking-ish `read_event` poll.
pub enum PollEvent {
    Event(ServerEvent),
    Idle,
}

/// Builds the Jellyfin WebSocket URL for `session`:
/// `ws(s)://<server>/socket?deviceId=<device_id>`.
///
/// The access token is sent in the `Authorization: MediaBrowser ...` upgrade header instead of
/// the legacy `api_key` query parameter (which newer Jellyfin versions reject by default).
pub fn socket_url(session: &Session) -> String {
    let base = if let Some(rest) = session.server.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = session.server.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{}", session.server)
    };
    return format!("{base}/socket?deviceId={}", auth::escape(&session.device_id));
}

fn socket_request(session: &Session, url: &str) -> Result<Request, SocketError> {
    let mut request = match url.into_client_request() {
        Ok(req) => req,
        Err(err) => return Err(SocketError::Protocol(err.to_string())),
    };
    let auth_header = match HeaderValue::from_str(&client::authorization(session)) {
        Ok(value) => value,
        Err(err) => return Err(SocketError::Protocol(err.to_string())),
    };
    request.headers_mut().insert(WS_AUTHORIZATION, auth_header);
    return Ok(request);
}

/// Synchronous wrapper over a single Jellyfin `/socket` WebSocket connection.
pub struct EventSocket {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
}

impl EventSocket {
    /// Connects to Jellyfin's `/socket` endpoint honoring Jellium's configured TLS settings
    /// (timeout, custom CA certificate, and self-signed certificate toggle).
    pub fn connect(session: &Session) -> Result<Self, SocketError> {
        let url = socket_url(session);
        let (is_tls, host, port) = match parse_ws_target(&url) {
            Some(parts) => parts,
            None => return Err(SocketError::InvalidUrl("could not parse host or port")),
        };
        let net = client::current_network_config();
        let connect_timeout = Duration::from_secs(u64::from(net.timeout_secs.max(1)));
        let addr = match (host, port).to_socket_addrs() {
            Ok(mut iter) => match iter.next() {
                Some(addr) => addr,
                None => return Err(SocketError::Io(io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    "no addresses resolved for server",
                ))),
            },
            Err(err) => return Err(SocketError::Io(err)),
        };
        let tcp = match TcpStream::connect_timeout(&addr, connect_timeout) {
            Ok(stream) => stream,
            Err(err) => return Err(SocketError::Io(err)),
        };
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(connect_timeout));
        let _ = tcp.set_write_timeout(Some(connect_timeout));

        let connector = if is_tls {
            match build_tls_config(&net) {
                Ok(cfg) => Some(Connector::Rustls(Arc::new(cfg))),
                Err(err) => return Err(err),
            }
        } else {
            Some(Connector::Plain)
        };

        let request = match socket_request(session, &url) {
            Ok(req) => req,
            Err(err) => return Err(err),
        };

        let (mut ws, _resp) = match client_tls_with_config(request, tcp, None, connector) {
            Ok(pair) => pair,
            Err(err) => return Err(SocketError::Protocol(err.to_string())),
        };
        match ws.get_mut() {
            MaybeTlsStream::Plain(stream) => {
                let _ = stream.set_read_timeout(Some(READ_POLL_TIMEOUT));
            }
            MaybeTlsStream::Rustls(stream) => {
                let _ = stream.get_mut().set_read_timeout(Some(READ_POLL_TIMEOUT));
            }
            _ => {}
        }
        return Ok(Self { ws });
    }

    /// Reads the next event, returning `PollEvent::Idle` when the 1-second poll timeout fires.
    pub fn read_event(&mut self) -> Result<PollEvent, SocketError> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(text)) => {
                    if let Some(event) = parse_server_event(text.as_str()) {
                        return Ok(PollEvent::Event(event));
                    }
                    continue;
                }
                Ok(Message::Ping(payload)) => {
                    let _ = self.ws.send(Message::Pong(payload));
                    continue;
                }
                Ok(Message::Pong(_)) | Ok(Message::Binary(_)) | Ok(Message::Frame(_)) => {
                    continue;
                }
                Ok(Message::Close(_)) => return Err(SocketError::Closed),
                Err(tungstenite::Error::Io(ref err))
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(PollEvent::Idle);
                }
                Err(tungstenite::Error::ConnectionClosed)
                | Err(tungstenite::Error::AlreadyClosed) => return Err(SocketError::Closed),
                Err(err) => return Err(SocketError::Protocol(err.to_string())),
            }
        }
    }

    /// Sends Jellyfin's application-level `KeepAlive` message.
    pub fn send_keep_alive(&mut self) -> Result<(), SocketError> {
        let msg = Message::Text(r#"{"MessageType":"KeepAlive"}"#.into());
        return match self.ws.send(msg) {
            Ok(()) => Ok(()),
            Err(err) => Err(SocketError::Protocol(err.to_string())),
        };
    }

    /// Best-effort close frame before dropping the connection.
    pub fn close(&mut self) {
        let _ = self.ws.close(None);
    }
}

fn parse_ws_target(url: &str) -> Option<(bool, &str, u16)> {
    let (is_tls, rest, default_port) = if let Some(after) = url.strip_prefix("wss://") {
        (true, after, 443)
    } else if let Some(after) = url.strip_prefix("ws://") {
        (false, after, 80)
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if authority.is_empty() {
        return None;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let (host, tail) = match after_open.split_once(']') {
            Some(pair) => pair,
            None => return None,
        };
        if host.is_empty() {
            return None;
        }
        let port = if tail.is_empty() {
            default_port
        } else if let Some(port_str) = tail.strip_prefix(':') {
            match port_str.parse::<u16>() {
                Ok(p) if p > 0 => p,
                _ => return None,
            }
        } else {
            return None;
        };
        return Some((is_tls, host, port));
    }
    if let Some((host, port_str)) = authority.split_once(':') {
        if host.is_empty() {
            return None;
        }
        let port = match port_str.parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => return None,
        };
        return Some((is_tls, host, port));
    }
    return Some((is_tls, authority, default_port));
}

#[allow(deprecated)]
fn build_tls_config(net: &NetworkConfig) -> Result<ClientConfig, SocketError> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    if net.allow_self_signed {
        let cfg = ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyCert))
            .with_no_client_auth();
        return Ok(cfg);
    }
    let mut roots = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = roots.add(cert);
    }
    let ca_path = net.custom_ca_path.trim();
    if !ca_path.is_empty() {
        let bytes = match fs::read(ca_path) {
            Ok(bytes) => bytes,
            Err(err) => {
                return Err(SocketError::Tls(format!(
                    "failed to read custom CA file: {err}"
                )));
            }
        };
        let mut added = 0usize;
        for cert in CertificateDer::pem_slice_iter(&bytes).flatten() {
            if roots.add(cert).is_ok() {
                added += 1;
            }
        }
        if added == 0 {
            let _ = roots.add(CertificateDer::from(bytes));
        }
    }
    let cfg = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    return Ok(cfg);
}

#[derive(Debug)]
struct AcceptAnyCert;

impl ServerCertVerifier for AcceptAnyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        return Ok(ServerCertVerified::assertion());
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        return Ok(HandshakeSignatureValid::assertion());
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        return Ok(HandshakeSignatureValid::assertion());
    }

    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        return rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireSocketEnvelope {
    message_type: String,
    data: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireLibraryChanged {
    #[serde(default)]
    items_added: Vec<String>,
    #[serde(default)]
    items_updated: Vec<String>,
    #[serde(default)]
    items_removed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireUserDataChanged {
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    user_data_list: Vec<WireUserDataEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireUserDataEntry {
    #[serde(default)]
    item_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WirePluginUninstalled {
    #[serde(default)]
    name: String,
}

/// Parses one JSON text frame from Jellyfin's `/socket` endpoint into a typed [`ServerEvent`].
pub fn parse_server_event(raw: &str) -> Option<ServerEvent> {
    let envelope: WireSocketEnvelope = match serde_json::from_str(raw) {
        Ok(env) => env,
        Err(_) => return None,
    };
    let msg_type = envelope.message_type.as_str();
    let data = envelope.data;
    return Some(match msg_type {
        "ForceKeepAlive" => {
            let timeout_secs = data
                .and_then(|v| return v.as_u64())
                .filter(|s| return *s > 0)
                .unwrap_or(60);
            ServerEvent::ForceKeepAlive { timeout_secs }
        }
        "KeepAlive" => ServerEvent::KeepAlive,
        "LibraryChanged" => {
            let parsed = data
                .and_then(|v| return serde_json::from_value::<WireLibraryChanged>(v).ok())
                .unwrap_or(WireLibraryChanged {
                    items_added: Vec::new(),
                    items_updated: Vec::new(),
                    items_removed: Vec::new(),
                });
            ServerEvent::LibraryChanged {
                items_added: parsed.items_added,
                items_updated: parsed.items_updated,
                items_removed: parsed.items_removed,
            }
        }
        "UserDataChanged" => {
            let parsed = data
                .and_then(|v| return serde_json::from_value::<WireUserDataChanged>(v).ok())
                .unwrap_or(WireUserDataChanged {
                    user_id: String::new(),
                    user_data_list: Vec::new(),
                });
            let item_ids = parsed
                .user_data_list
                .into_iter()
                .map(|entry| return entry.item_id)
                .filter(|id| return !id.is_empty())
                .collect();
            ServerEvent::UserDataChanged {
                user_id: parsed.user_id,
                item_ids,
            }
        }
        "UserUpdated" => {
            let user_id = data
                .and_then(|v| {
                    return v
                        .get("Id")
                        .and_then(|id| return id.as_str())
                        .map(str::to_owned);
                })
                .unwrap_or_default();
            ServerEvent::UserUpdated { user_id }
        }
        "ServerRestarting" => ServerEvent::ServerRestarting,
        "ServerShuttingDown" => ServerEvent::ServerShuttingDown,
        "ActivityLogEntry" => ServerEvent::ActivityLogEntry,
        "ScheduledTasksInfo" => ServerEvent::ScheduledTasksInfo,
        "Sessions" => ServerEvent::Sessions,
        "Play" => ServerEvent::Play,
        "Playstate" => ServerEvent::Playstate,
        "GeneralCommand" => ServerEvent::GeneralCommand,
        "PluginUninstalled" => {
            let name = data
                .and_then(|v| return serde_json::from_value::<WirePluginUninstalled>(v).ok())
                .map(|p| return p.name)
                .filter(|s| return !s.is_empty())
                .unwrap_or_else(|| return "Unknown plugin".to_owned());
            ServerEvent::PluginUninstalled { name }
        }
        "TimerCreated" => ServerEvent::TimerCreated,
        "TimerCancelled" => ServerEvent::TimerCancelled,
        "SyncPlayCommand" => ServerEvent::SyncPlayCommand,
        "SyncPlayGroupUpdate" => ServerEvent::SyncPlayGroupUpdate,
        other => ServerEvent::Other {
            message_type: other.to_owned(),
        },
    });
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireItemsEnvelope {
    #[serde(default)]
    items: Vec<WireAddedItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireAddedItem {
    id: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    name: Option<String>,
    production_year: Option<i64>,
    series_id: Option<String>,
    season_id: Option<String>,
    series_name: Option<String>,
    parent_index_number: Option<i64>,
    index_number: Option<i64>,
}

impl WireAddedItem {
    fn into_added(self) -> Option<AddedItem> {
        let id = match self.id.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        let name = match self.name.filter(|s| return !s.is_empty()) {
            Some(v) => v,
            None => return None,
        };
        let kind = match self.kind.as_deref() {
            Some("Episode") => AddedKind::Episode,
            Some("Movie") => AddedKind::Movie,
            Some("Series") => AddedKind::Series,
            _ => return None,
        };
        return Some(AddedItem {
            id,
            kind,
            name,
            year: self
                .production_year
                .filter(|n| return *n > 0)
                .map(|n| return n as u32),
            series_id: self.series_id.filter(|s| return !s.is_empty()),
            season_id: self.season_id.filter(|s| return !s.is_empty()),
            series_name: self.series_name.filter(|s| return !s.is_empty()),
            season: self
                .parent_index_number
                .filter(|n| return *n > 0)
                .map(|n| return n as u32),
            episode: self
                .index_number
                .filter(|n| return *n > 0)
                .map(|n| return n as u32),
        });
    }
}

/// Fetches metadata for item IDs reported by `LibraryChanged.ItemsAdded`, keeping Episodes,
/// Movies, and Series.
pub fn items_by_ids(session: &Session, ids: &[String]) -> Result<Vec<AddedItem>, JellyfinError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let client = match client::http_client(ITEMS_TIMEOUT) {
        Ok(client) => client,
        Err(err) => return Err(err),
    };
    let mut out = Vec::new();
    for chunk in ids.chunks(ITEMS_CHUNK_SIZE) {
        let joined = chunk
            .iter()
            .map(|id| return auth::escape(id))
            .collect::<Vec<String>>()
            .join(",");
        let url = format!(
            "{}/Users/{}/Items?Ids={joined}&Fields=DateCreated",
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
        let envelope: WireItemsEnvelope = match answer.json() {
            Ok(env) => env,
            Err(_) => return Err(JellyfinError::InvalidAnswer("added items")),
        };
        out.extend(envelope.items.into_iter().filter_map(WireAddedItem::into_added));
    }
    return Ok(out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session(server: &str) -> Session {
        return Session {
            server: server.to_owned(),
            server_name: None,
            server_version: None,
            user_id: "u1".to_owned(),
            username: "kazuma".to_owned(),
            token: "tok/1".to_owned(),
            device_id: "dev 1".to_owned(),
        };
    }

    #[test]
    fn socket_url_maps_scheme_and_escapes_query() {
        assert_eq!(
            socket_url(&test_session("https://tv.jelius.dev")),
            "wss://tv.jelius.dev/socket?deviceId=dev%201"
        );
        assert_eq!(
            socket_url(&test_session("http://localhost:8096")),
            "ws://localhost:8096/socket?deviceId=dev%201"
        );
    }

    #[test]
    fn socket_request_sends_mediabrowser_authorization_header() {
        let session = test_session("https://tv.jelius.dev");
        let url = socket_url(&session);
        let request = socket_request(&session, &url).expect("valid websocket request");
        assert_eq!(
            request.uri().to_string(),
            "wss://tv.jelius.dev/socket?deviceId=dev%201"
        );
        assert!(!request.uri().to_string().contains("api_key"));
        let auth_header = request
            .headers()
            .get(WS_AUTHORIZATION)
            .expect("Authorization header missing")
            .to_str()
            .expect("valid ascii header");
        assert!(auth_header.starts_with("MediaBrowser "));
        assert!(auth_header.contains("DeviceId=\"dev%201\""));
        assert!(auth_header.contains("Token=\"tok%2F1\""));
    }

    #[test]
    fn parses_known_and_unknown_server_events() {
        assert_eq!(
            parse_server_event(r#"{"MessageType":"ForceKeepAlive","Data":45}"#),
            Some(ServerEvent::ForceKeepAlive { timeout_secs: 45 })
        );
        assert_eq!(
            parse_server_event(
                r#"{"MessageType":"LibraryChanged","Data":{"ItemsAdded":["a","b"],"ItemsUpdated":["c"],"ItemsRemoved":[]}}"#
            ),
            Some(ServerEvent::LibraryChanged {
                items_added: vec!["a".to_owned(), "b".to_owned()],
                items_updated: vec!["c".to_owned()],
                items_removed: Vec::new(),
            })
        );
        assert_eq!(
            parse_server_event(r#"{"MessageType":"ServerRestarting"}"#),
            Some(ServerEvent::ServerRestarting)
        );
        assert_eq!(
            parse_server_event(r#"{"MessageType":"ServerShuttingDown"}"#),
            Some(ServerEvent::ServerShuttingDown)
        );
        assert_eq!(
            parse_server_event(r#"{"MessageType":"PluginUninstalled","Data":{"Name":"Intro Skipper"}}"#),
            Some(ServerEvent::PluginUninstalled {
                name: "Intro Skipper".to_owned()
            })
        );
        assert_eq!(
            parse_server_event(
                r#"{"MessageType":"UserDataChanged","Data":{"UserId":"u1","UserDataList":[{"ItemId":"i1"}]}}"#
            ),
            Some(ServerEvent::UserDataChanged {
                user_id: "u1".to_owned(),
                item_ids: vec!["i1".to_owned()],
            })
        );
        assert_eq!(
            parse_server_event(r#"{"MessageType":"FutureEvent","Data":{}}"#),
            Some(ServerEvent::Other {
                message_type: "FutureEvent".to_owned()
            })
        );
        assert_eq!(parse_server_event("not json"), None);
    }

    #[test]
    fn parses_added_items_filtering_to_supported_kinds() {
        let raw = r#"{"Items":[
            {"Id":"e1","Type":"Episode","Name":"Storm","SeriesId":"s1","SeasonId":"sn2","SeriesName":"Harbor","ParentIndexNumber":2,"IndexNumber":4},
            {"Id":"m1","Type":"Movie","Name":"Arrival","ProductionYear":2016},
            {"Id":"sr1","Type":"Series","Name":"Andor","ProductionYear":2022},
            {"Id":"aud1","Type":"Audio","Name":"Track"}
        ]}"#;
        let env: WireItemsEnvelope = serde_json::from_str(raw).expect("valid envelope");
        let items: Vec<AddedItem> = env.items.into_iter().filter_map(WireAddedItem::into_added).collect();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, AddedKind::Episode);
        assert_eq!(items[0].series_id.as_deref(), Some("s1"));
        assert_eq!(items[0].season_id.as_deref(), Some("sn2"));
        assert_eq!(items[1].kind, AddedKind::Movie);
        assert_eq!(items[1].year, Some(2016));
        assert_eq!(items[2].kind, AddedKind::Series);
    }
}
