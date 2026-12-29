/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

#[cfg(feature = "mpv")]
use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(feature = "mpv")]
    {
        println!("cargo:rerun-if-env-changed=JELLIUM_MPV_LIB");
        println!("cargo:rerun-if-env-changed=JELLIUM_MPV_LIB_DIR");
        println!("cargo:rerun-if-env-changed=JELLIUM_STATIC_MPV");

        let lib = env_non_empty("JELLIUM_MPV_LIB").unwrap_or_else(|| return "mpv".to_owned());
        if let Some(dir) = env_non_empty("JELLIUM_MPV_LIB_DIR") {
            println!("cargo:rustc-link-search=native={dir}");
        }
        if env_bool("JELLIUM_STATIC_MPV", false) {
            println!("cargo:rustc-link-lib=static={lib}");
        } else {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}

#[cfg(feature = "mpv")]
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

#[cfg(feature = "mpv")]
fn env_bool(name: &str, default: bool) -> bool {
    let raw = match env_non_empty(name) {
        Some(val) => val,
        None => return default,
    };
    return match raw.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => true,
        "off" | "0" | "false" | "no" => false,
        other => panic!("invalid boolean value for {name}={other:?} (expected ON or OFF)"),
    };
}
