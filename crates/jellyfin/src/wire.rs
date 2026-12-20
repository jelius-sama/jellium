/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use serde::Deserialize;

/// The server's own description, as `GET /System/Info/Public` answers it. Every client may
/// read this without signing in, so the login page uses it to tell an unreachable address
/// from a refused password and to name the server.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PublicServerInfo {
    pub id: Option<String>,
    pub server_name: Option<String>,
    pub version: Option<String>,
    pub product_name: Option<String>,
}

/// What `POST /Users/AuthenticateByName` answers with for credentials the server accepts.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Authentication {
    pub user: Option<User>,
    pub access_token: Option<String>,
}

/// The account a sign-in answered with.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct User {
    pub id: Option<String>,
    pub name: Option<String>,
}
