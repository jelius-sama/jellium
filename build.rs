/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=JELLIUM_DISCORD_CLIENT_ID");

    if let Some(id) = env_non_empty("JELLIUM_DISCORD_CLIENT_ID") {
        println!("cargo:rustc-env=JELLIUM_DISCORD_CLIENT_ID={id}");
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    let raw = match env::var(name) {
        Ok(val) => val,
        Err(_) => return None,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    return Some(trimmed.to_owned());
}
