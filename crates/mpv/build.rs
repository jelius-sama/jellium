/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

#[cfg(feature = "mpv")]
use std::env;
#[cfg(feature = "mpv")]
use std::path::{Path, PathBuf};
#[cfg(feature = "mpv")]
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(feature = "mpv")]
    {
        println!("cargo:rerun-if-env-changed=JELLIUM_MPV_LIB");
        println!("cargo:rerun-if-env-changed=JELLIUM_STATIC_MPV");
        println!("cargo:rerun-if-env-changed=JELLIUM_MPV_PREFIX");
        println!("cargo:rerun-if-env-changed=PKG_CONFIG_SYSROOT_DIR");
        println!("cargo:rerun-if-env-changed=PKG_CONFIG_LIBDIR");
        println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");

        let lib = env_non_empty("JELLIUM_MPV_LIB").unwrap_or_else(|| return "mpv".to_owned());
        if env_bool("JELLIUM_STATIC_MPV", false) {
            emit_static_mpv_links(&lib);
        } else {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}

#[cfg(feature = "mpv")]
fn emit_static_mpv_links(lib: &str) {
    let prefix = match env_non_empty("JELLIUM_MPV_PREFIX") {
        Some(path) => PathBuf::from(path),
        None => default_mpv_prefix(),
    };
    let libdir = resolve_libdir(&prefix);
    let archive = libdir.join(format!("lib{lib}.a"));
    if !archive.is_file() {
        panic!(
            "static libmpv archive not found at {}. Build it with `JELLIUM_STATIC_MPV=ON make`.",
            archive.display()
        );
    }
    println!("cargo:rerun-if-changed={}", archive.display());
    let libdir_str = libdir.to_string_lossy().into_owned();
    println!("cargo:rustc-link-search=native={libdir_str}");

    let raw_flags = query_static_pkgconfig(&prefix, &libdir);
    let mut emitted_search = vec![libdir_str];
    for directive in parse_link_flags(&raw_flags, &libdir) {
        match directive {
            LinkDirective::Search(dir) => {
                if !emitted_search.contains(&dir) {
                    println!("cargo:rustc-link-search=native={dir}");
                    emitted_search.push(dir);
                }
            }
            LinkDirective::StaticLib(name) => {
                println!("cargo:rustc-link-lib=static={name}");
            }
            LinkDirective::DynamicLib(name) => {
                println!("cargo:rustc-link-lib={name}");
            }
        }
    }
    // libplacebo's static archive uses C++ <charconv> (std::to_chars / std::from_chars)
    // without declaring -lstdc++ in libplacebo.pc.
    println!("cargo:rustc-link-lib=stdc++");
}

#[cfg(feature = "mpv")]
fn default_mpv_prefix() -> PathBuf {
    let profile = env_non_empty("PROFILE").unwrap_or_else(|| return "debug".to_owned());
    let target = env_non_empty("TARGET").unwrap_or_else(|| return "unknown".to_owned());
    let target_dir = env_non_empty("CARGO_TARGET_DIR").unwrap_or_else(|| {
        let manifest = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| return ".".to_owned());
        return PathBuf::from(manifest)
            .join("../../target")
            .to_string_lossy()
            .into_owned();
    });
    return PathBuf::from(target_dir)
        .join("mpv-static")
        .join(target)
        .join(profile)
        .join("prefix");
}

#[cfg(feature = "mpv")]
fn resolve_libdir(prefix: &Path) -> PathBuf {
    let lib = prefix.join("lib");
    if lib.join("pkgconfig/mpv.pc").is_file() || lib.is_dir() {
        return lib;
    }
    let lib64 = prefix.join("lib64");
    if lib64.is_dir() {
        return lib64;
    }
    return lib;
}

#[cfg(feature = "mpv")]
fn query_static_pkgconfig(prefix: &Path, libdir: &Path) -> String {
    let pc_dir = libdir.join("pkgconfig");
    let mut cmd = Command::new("pkg-config");
    cmd.args(["--libs", "--static", "mpv"]);
    let base_libdir = env_non_empty("PKG_CONFIG_LIBDIR").unwrap_or_default();
    if !base_libdir.is_empty() {
        cmd.env("PKG_CONFIG_LIBDIR", format!("{}:{base_libdir}", pc_dir.display()));
        cmd.env_remove("PKG_CONFIG_PATH");
    } else {
        let base_path = env_non_empty("PKG_CONFIG_PATH").unwrap_or_default();
        if base_path.is_empty() {
            cmd.env("PKG_CONFIG_PATH", pc_dir.as_os_str());
        } else {
            cmd.env("PKG_CONFIG_PATH", format!("{}:{base_path}", pc_dir.display()));
        }
    }
    let output = match cmd.output() {
        Ok(output) => output,
        Err(err) => panic!("failed to run pkg-config for static mpv: {err}"),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!("pkg-config --libs --static mpv failed: {stderr}");
    }
    let raw = String::from_utf8_lossy(&output.stdout).into_owned();
    // When cross-compiling with PKG_CONFIG_SYSROOT_DIR, pkgconf prepends the
    // sysroot to absolute paths inside our target/ prefix too; strip that back.
    if let Some(sysroot) = env_non_empty("PKG_CONFIG_SYSROOT_DIR") {
        let sysroot = sysroot.trim_end_matches('/');
        let prefix_str = prefix.to_string_lossy();
        let bad = format!("{sysroot}{prefix_str}");
        return raw.replace(&bad, prefix_str.as_ref());
    }
    return raw;
}

#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(any(feature = "mpv", test)), allow(dead_code))]
enum LinkDirective {
    Search(String),
    StaticLib(String),
    DynamicLib(String),
}

#[cfg(any(feature = "mpv", test))]
fn parse_link_flags(raw: &str, static_libdir: &Path) -> Vec<LinkDirective> {
    let mut out = Vec::new();
    for token in raw.split_whitespace() {
        if let Some(dir) = token.strip_prefix("-L") {
            if !dir.is_empty() {
                out.push(LinkDirective::Search(dir.to_owned()));
            }
            continue;
        }
        if let Some(name) = token.strip_prefix("-l") {
            if name.is_empty() {
                continue;
            }
            let local_archive = static_libdir.join(format!("lib{name}.a"));
            if local_archive.is_file() {
                out.push(LinkDirective::StaticLib(name.to_owned()));
            } else {
                out.push(LinkDirective::DynamicLib(name.to_owned()));
            }
            continue;
        }
        if token == "-pthread" {
            out.push(LinkDirective::DynamicLib("pthread".to_owned()));
            continue;
        }
        if token.ends_with(".a") {
            let archive = Path::new(token);
            if let (Some(parent), Some(stem)) = (archive.parent(), archive.file_stem()) {
                let name = stem
                    .to_string_lossy()
                    .strip_prefix("lib")
                    .map(str::to_owned)
                    .unwrap_or_else(|| return stem.to_string_lossy().into_owned());
                if !parent.as_os_str().is_empty() {
                    out.push(LinkDirective::Search(parent.to_string_lossy().into_owned()));
                }
                out.push(LinkDirective::StaticLib(name));
            }
        }
    }
    return out;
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
