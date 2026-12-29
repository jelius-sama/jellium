/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
struct CreditsEntry {
    name: String,
    email: String,
    url: String,
    pgp: String,
    description: Vec<String>,
    avatar_url: String,
    role: String,
    aliases: Vec<String>,
    patches: u64,
}

struct CrateEntry {
    name: String,
    version: String,
    license: String,
}

fn main() {
    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };
    let repo_root = manifest_dir
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap_or_else(|_| return manifest_dir.join("..").join(".."));

    println!("cargo:rerun-if-env-changed=JELLIUM_CREDITS_FILE");
    println!("cargo:rerun-if-env-changed=JELLIUM_CARGO_LOCK_FILE");
    println!("cargo:rerun-if-env-changed=JELLIUM_BUILD_COMMIT");
    println!("cargo:rerun-if-env-changed=JELLIUM_BUILD_DATE");
    println!("cargo:rerun-if-env-changed=JELLIUM_BUILD_CHANNEL");

    let credits_path = resolve_path(&repo_root, "JELLIUM_CREDITS_FILE", "CREDITS");
    let lock_path = resolve_path(&repo_root, "JELLIUM_CARGO_LOCK_FILE", "Cargo.lock");
    let git_head = repo_root.join(".git").join("HEAD");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", credits_path.display());
    println!("cargo:rerun-if-changed={}", lock_path.display());
    if git_head.exists() {
        println!("cargo:rerun-if-changed={}", git_head.display());
    }

    let commit = env_non_empty("JELLIUM_BUILD_COMMIT")
        .or_else(|| return run_cmd(&repo_root, "git", &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_else(|| return "unknown".to_owned());
    println!("cargo:rustc-env=JELLIUM_BUILD_COMMIT={commit}");

    let channel = env_non_empty("JELLIUM_BUILD_CHANNEL")
        .unwrap_or_else(|| return "Local build".to_owned());
    println!("cargo:rustc-env=JELLIUM_BUILD_CHANNEL={channel}");

    let build_date = env_non_empty("JELLIUM_BUILD_DATE")
        .or_else(|| return run_cmd(&repo_root, "date", &["-u", "+%Y-%m-%d"]))
        .unwrap_or_else(|| return "unknown".to_owned());
    println!("cargo:rustc-env=JELLIUM_BUILD_DATE={build_date}");

    let mut contributors = parse_credits(&credits_path);
    apply_git_patch_counts(&repo_root, &mut contributors);
    let crates = parse_cargo_lock(&lock_path);

    let out_dir = match env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };
    let out_path = out_dir.join("about_data.rs");
    let code = render_about_data(&contributors, &crates);
    let _ = fs::write(out_path, code);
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

fn resolve_path(base: &Path, name: &str, default: &str) -> PathBuf {
    let value = env_non_empty(name).unwrap_or_else(|| return default.to_owned());
    let path = PathBuf::from(value);
    if path.is_absolute() {
        return path;
    }
    return base.join(path);
}

fn run_cmd(cwd: &Path, program: &str, args: &[&str]) -> Option<String> {
    let output = match Command::new(program).args(args).current_dir(cwd).output() {
        Ok(output) => output,
        Err(_) => return None,
    };
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        return None;
    }
    return Some(text);
}

fn parse_credits(path: &Path) -> Vec<CreditsEntry> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(_) => return Vec::new(),
    };
    let body = match raw.split_once("----------") {
        Some((_, after)) => after,
        None => raw.as_str(),
    };

    let mut entries = Vec::new();
    let mut current = CreditsEntry::default();

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.name.is_empty() {
                entries.push(current);
                current = CreditsEntry::default();
            }
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "N" => current.name = value.to_owned(),
            "E" => current.email = value.to_owned(),
            "W" => current.url = value.to_owned(),
            "P" => current.pgp = value.to_owned(),
            "D" => {
                if !value.is_empty() {
                    current.description.push(value.to_owned());
                }
            }
            "A" => current.avatar_url = value.to_owned(),
            "R" => current.role = value.to_owned(),
            "M" if !value.is_empty() => {
                current.aliases.push(value.to_owned());
            }
            _ => {}
        }
    }
    if !current.name.is_empty() {
        entries.push(current);
    }
    return entries;
}

fn apply_git_patch_counts(repo_root: &Path, entries: &mut [CreditsEntry]) {
    let Some(log_out) = run_cmd(repo_root, "git", &["log", "--format=%aN%x1f%aE"]) else {
        return;
    };

    let mut by_name: HashMap<String, usize> = HashMap::new();
    for (idx, entry) in entries.iter().enumerate() {
        by_name.insert(entry.name.to_ascii_lowercase(), idx);
        for alias in &entry.aliases {
            by_name.insert(alias.to_ascii_lowercase(), idx);
        }
    }

    for line in log_out.lines() {
        let (author_name, _author_email) = match line.split_once('\x1f') {
            Some(pair) => pair,
            None => continue,
        };
        let key = author_name.trim().to_ascii_lowercase();
        if let Some(&idx) = by_name.get(&key) {
            entries[idx].patches += 1;
        }
    }
}

fn parse_cargo_lock(lock_path: &Path) -> Vec<CrateEntry> {
    let raw = match fs::read_to_string(lock_path) {
        Ok(raw) => raw,
        Err(_) => return Vec::new(),
    };

    let registry_roots = registry_src_dirs();
    let git_dirs = git_checkout_dirs();

    let mut dedup: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut name = String::new();
    let mut version = String::new();
    let mut source = String::new();
    let mut in_pkg = false;

    let flush = |dedup: &mut BTreeMap<(String, String), String>,
                 name: &mut String,
                 version: &mut String,
                 source: &mut String| {
        if !name.is_empty() && !version.is_empty() && !source.is_empty() {
            let key = (name.clone(), version.clone());
            dedup.entry(key).or_insert_with(|| {
                return lookup_crate_license(name, version, source, &registry_roots, &git_dirs);
            });
        }
        name.clear();
        version.clear();
        source.clear();
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            if in_pkg {
                flush(&mut dedup, &mut name, &mut version, &mut source);
            }
            in_pkg = true;
            continue;
        }
        if !in_pkg {
            continue;
        }
        if trimmed.starts_with('[') {
            flush(&mut dedup, &mut name, &mut version, &mut source);
            in_pkg = false;
            continue;
        }
        if let Some(val) = parse_toml_string_field(trimmed, "name") {
            name = val;
        } else if let Some(val) = parse_toml_string_field(trimmed, "version") {
            version = val;
        } else if let Some(val) = parse_toml_string_field(trimmed, "source") {
            source = val;
        }
    }
    if in_pkg {
        flush(&mut dedup, &mut name, &mut version, &mut source);
    }

    let mut out: Vec<CrateEntry> = dedup
        .into_iter()
        .map(|((name, version), license)| {
            return CrateEntry {
                name,
                version,
                license,
            };
        })
        .collect();
    out.sort_by(|a, b| {
        return a
            .name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| return a.name.cmp(&b.name))
            .then_with(|| return a.version.cmp(&b.version));
    });
    return out;
}

fn cargo_home() -> Option<PathBuf> {
    if let Ok(home) = env::var("CARGO_HOME") {
        let p = PathBuf::from(home);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(home) = env::var("HOME") {
        let p = PathBuf::from(home).join(".cargo");
        if p.is_dir() {
            return Some(p);
        }
    }
    return None;
}

fn child_dirs(parent: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.push(path);
        }
    }
    return out;
}

fn registry_src_dirs() -> Vec<PathBuf> {
    let Some(home) = cargo_home() else {
        return Vec::new();
    };
    return child_dirs(&home.join("registry").join("src"));
}

fn git_checkout_dirs() -> Vec<PathBuf> {
    let Some(home) = cargo_home() else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for repo in child_dirs(&home.join("git").join("checkouts")) {
        for rev in child_dirs(&repo) {
            dirs.push(rev);
        }
    }
    return dirs;
}

fn lookup_crate_license(
    name: &str,
    version: &str,
    source: &str,
    registry_roots: &[PathBuf],
    git_dirs: &[PathBuf],
) -> String {
    if source.starts_with("registry+") {
        let folder = format!("{name}-{version}");
        for root in registry_roots {
            let manifest = root.join(&folder).join("Cargo.toml");
            if let Some(license) = read_manifest_license(&manifest) {
                return license;
            }
        }
    } else if source.starts_with("git+") {
        for rev in git_dirs {
            let candidates = [
                rev.join("Cargo.toml"),
                rev.join("crates").join(name).join("Cargo.toml"),
            ];
            for candidate in &candidates {
                if let Some(manifest_name) = read_manifest_field(candidate, "name") {
                    if manifest_name != name {
                        continue;
                    }
                    if let Some(license) = read_manifest_license(candidate) {
                        return license;
                    }
                    // Workspace-inherited license from checkout root.
                    if let Some(license) = read_manifest_license(&rev.join("Cargo.toml")) {
                        return license;
                    }
                }
            }
        }
    }
    return "See crate".to_owned();
}

fn read_manifest_license(path: &Path) -> Option<String> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(_) => return None,
    };
    let mut in_section = false;
    let mut license_file: Option<String> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[package]" || trimmed == "[workspace.package]";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(val) = parse_toml_string_field(trimmed, "license") {
            let clean = val.trim();
            if !clean.is_empty() {
                return Some(clean.to_owned());
            }
        }
        if license_file.is_none()
            && let Some(val) = parse_toml_string_field(trimmed, "license-file")
            && !val.trim().is_empty()
        {
            license_file = Some(val.trim().to_owned());
        }
    }
    if let Some(file) = license_file {
        return Some(format!("Custom ({file})"));
    }
    return None;
}

fn read_manifest_field(path: &Path, field: &str) -> Option<String> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(_) => return None,
    };
    let mut in_pkg = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[package]";
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some(val) = parse_toml_string_field(trimmed, field) {
            return Some(val);
        }
    }
    return None;
}

fn parse_toml_string_field(line: &str, key: &str) -> Option<String> {
    let (lhs, rhs) = match line.split_once('=') {
        Some(pair) => pair,
        None => return None,
    };
    if lhs.trim() != key {
        return None;
    }
    let val = rhs.trim();
    if let Some(inner) = val.strip_prefix('"').and_then(|s| return s.strip_suffix('"')) {
        return Some(inner.replace("\\\"", "\"").replace("\\\\", "\\"));
    }
    if let Some(inner) = val
        .strip_prefix('\'')
        .and_then(|s| return s.strip_suffix('\''))
    {
        return Some(inner.to_owned());
    }
    return None;
}

fn render_about_data(contributors: &[CreditsEntry], crates: &[CrateEntry]) -> String {
    let mut out = String::new();
    out.push_str("// Generated by crates/screens/build.rs. Do not edit.\n\n");
    out.push_str(
        "#[derive(Clone, Copy, Debug)]\n\
         pub struct ContributorInfo {\n\
             pub name: &'static str,\n\
             pub email: &'static str,\n\
             pub url: Option<&'static str>,\n\
             pub role: Option<&'static str>,\n\
             pub description: &'static str,\n\
             pub avatar_url: Option<&'static str>,\n\
             pub patches: u64,\n\
         }\n\n",
    );
    out.push_str("pub const CONTRIBUTORS: &[ContributorInfo] = &[\n");
    for entry in contributors {
        let desc = entry.description.join(" ");
        let url_expr = opt_str_lit(&entry.url);
        let role_expr = opt_str_lit(&entry.role);
        let avatar_expr = opt_str_lit(&entry.avatar_url);
        let _ = writeln!(
            out,
            "    ContributorInfo {{ name: {:?}, email: {:?}, url: {url_expr}, role: {role_expr}, description: {:?}, avatar_url: {avatar_expr}, patches: {} }},",
            entry.name, entry.email, desc, entry.patches
        );
    }
    out.push_str("];\n\n");

    out.push_str(
        "#[derive(Clone, Copy, Debug)]\n\
         pub struct ThirdPartyCrate {\n\
             pub name: &'static str,\n\
             pub version: &'static str,\n\
             pub license: &'static str,\n\
         }\n\n",
    );
    out.push_str("pub const THIRD_PARTY_CRATES: &[ThirdPartyCrate] = &[\n");
    for item in crates {
        let _ = writeln!(
            out,
            "    ThirdPartyCrate {{ name: {:?}, version: {:?}, license: {:?} }},",
            item.name, item.version, item.license
        );
    }
    out.push_str("];\n");
    return out;
}

fn opt_str_lit(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "None".to_owned();
    }
    return format!("Some({trimmed:?})");
}
