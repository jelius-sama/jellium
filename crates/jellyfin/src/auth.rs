/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::env;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::JellyfinError;

/// The unreserved characters of RFC 3986, the only ones a url carries as they are. A value
/// of the `Authorization` header is url-decoded by the server, so it is percent-encoded the
/// way `encodeURIComponent` would.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// What Jellyfin's dashboard lists this client's sessions under.
const CLIENT: &str = "Jellium";

/// A fresh device id, made once per sign-in. Jellyfin keeps one token per device id, so a
/// sign-in made again gets a token of its own instead of revoking the last one.
pub fn device_id() -> String {
    return format!("jellium-{:016x}", fastrand::u64(..));
}

/// The name this machine goes by on the server's devices page, or the client name when the
/// host has none.
pub fn device_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    match name.trim().is_empty() {
        true => return CLIENT.to_owned(),
        false => return name,
    }
}

/// The `Authorization` header Jellyfin reads a client and its token from, in its `MediaBrowser`
/// scheme. The server url-decodes every value, so each one is percent-encoded, which also
/// keeps a quote or a comma in the device name from ending a value early. Before a sign-in
/// there is no token, and the header only says who is asking.
pub fn header(device: &str, device_id: &str, token: Option<&str>) -> String {
    let mut header = format!(
        "MediaBrowser Client=\"{CLIENT}\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
        escape(device),
        escape(device_id),
        escape(env!("CARGO_PKG_VERSION")),
    );
    if let Some(token) = token {
        header.push_str(&format!(", Token=\"{}\"", escape(token)));
    }
    return header;
}

/// Percent-encodes one `Authorization` value, or any other value a url carries.
pub(crate) fn escape(value: &str) -> String {
    return utf8_percent_encode(value, UNRESERVED).to_string();
}

/// The server address as typed, with a scheme and without a trailing slash. The scheme is
/// taken explicitly: an address typed with one keeps it, and a bare host takes the https the
/// sign-in field shows, rather than a scheme the app guesses at behind the user's back.
pub fn normalize_server(raw: &str) -> Result<String, JellyfinError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(JellyfinError::EmptyAddress);
    }
    match trimmed.contains("://") {
        true => return Ok(trimmed.to_owned()),
        false => return Ok(format!("https://{trimmed}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_names_the_client_and_carries_the_token() {
        let header = header("desk top", "jellium-1", Some("abc123"));
        assert_eq!(
            header,
            format!(
                "MediaBrowser Client=\"Jellium\", Device=\"desk%20top\", \
                 DeviceId=\"jellium-1\", Version=\"{}\", Token=\"abc123\"",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn header_before_sign_in_has_no_token() {
        assert!(!header("pc", "jellium-1", None).contains("Token="));
    }

    #[test]
    fn header_escapes_quotes_and_commas_in_the_device_name() {
        assert!(header("a\"b,c", "id", None).contains("Device=\"a%22b%2Cc\""));
    }

    #[test]
    fn server_gets_a_scheme_and_loses_its_trailing_slash() {
        assert_eq!(
            normalize_server(" media.local:8096/ ").unwrap(),
            "https://media.local:8096"
        );
        assert_eq!(
            normalize_server("https://jf.example.org/jellyfin/").unwrap(),
            "https://jf.example.org/jellyfin"
        );
    }

    #[test]
    fn server_rejects_an_empty_address() {
        assert!(normalize_server("   ").is_err());
    }
}
