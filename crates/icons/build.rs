/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// Generates the icon registry from `assets/icons`: one entry per icon in every pack, with
// the bytes embedded straight from the assets folder, plus the sorted list of names every
// pack may be asked to draw.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const BASE: &str = "lucide";
const KIND: &str = "svg";

fn main() {
    println!("cargo:rerun-if-env-changed=JELLIUM_ICONS_DIR");
    println!("cargo:rerun-if-env-changed=JELLIUM_ICON_BASE_PACK");
    println!("cargo:rerun-if-env-changed=JELLIUM_ICON_KIND");

    let base_pack = env_or_default("JELLIUM_ICON_BASE_PACK", BASE);
    let kind = env_or_default("JELLIUM_ICON_KIND", KIND);
    let assets = resolve_path(workspace(), "JELLIUM_ICONS_DIR", "assets/icons");
    // A new icon file does not change any path the script already named, so the whole
    // folder is named besides them and the registry regenerates when the assets gain one.
    println!("cargo:rerun-if-changed={}", assets.display());

    let mut packs: Vec<(String, Vec<PathBuf>)> = folders(&assets, &kind);
    packs.sort_by_key(|(id, _)| return (id != &base_pack, id.clone()));

    let mut icons = String::new();
    let mut declared = String::new();
    let mut names = Vec::new();
    let mut start = 0;

    for (id, files) in &packs {
        let mut sorted = files.clone();
        // The registry looks an icon up by name with a binary search, so a pack's entries
        // stand in name order: a path carries its extension, and `play.svg` stands after
        // `play-filled.svg` by bytes while `play` stands before it by name.
        sorted.sort_by(|a, b| return a.file_stem().cmp(&b.file_stem()));
        for file in &sorted {
            let name = file
                .file_stem()
                .and_then(|stem| return stem.to_str())
                .expect("an icon file names itself in utf-8")
                .to_owned();
            let path = format!("icons/{id}/{name}.{kind}");
            // The icon is staged into the output directory, since an include path inside the
            // generated file resolves from there and an absolute one would not travel between
            // checkouts that share a target directory.
            let staged = staged(file, id, &name, &kind);
            writeln!(
                icons,
                "    Icon {{ name: {name:?}, path: {path:?}, bytes: include_bytes!(concat!(env!(\"OUT_DIR\"), {staged:?})) }},"
            )
            .expect("a string never fails");
            println!("cargo:rerun-if-changed={}", file.display());
            names.push(name);
        }

        let end = start + sorted.len();
        writeln!(
            declared,
            "    Pack {{ id: {id:?}, start: {start}, end: {end} }},"
        )
        .expect("a string never fails");
        start = end;
    }

    names.sort();
    names.dedup();
    let names: String = names
        .iter()
        .map(|name| format!("    {name:?},\n"))
        .collect();

    let source = format!(
        "pub(crate) static ICONS: &[Icon] = &[\n{icons}];\n\n\
         pub(crate) static PACKS: &[Pack] = &[\n{declared}];\n\n\
         pub static NAMES: &[&str] = &[\n{names}];\n"
    );

    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets the output")).join("packs.rs");
    fs::write(&out, source).expect("cannot write the icon registry");
    println!("cargo:rerun-if-changed=build.rs");
}

/// Returns the trimmed value of `name` when set and non-empty, otherwise `default`.
fn env_or_default(name: &str, default: &str) -> String {
    let raw = match env::var(name) {
        Ok(val) => val,
        Err(_) => return default.to_owned(),
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default.to_owned();
    }
    return trimmed.to_owned();
}

/// Resolves a path from `name` (falling back to `default`), interpreting relative paths
/// against `base`.
fn resolve_path(base: PathBuf, name: &str, default: &str) -> PathBuf {
    let value = env_or_default(name, default);
    let path = PathBuf::from(value);
    if path.is_absolute() {
        return path;
    }
    return base.join(path);
}

/// The folders directly inside the icons root, each with the icon files it holds. Loose
/// files, such as the license and this folder's readme, are left out.
fn folders(assets: &PathBuf, kind: &str) -> Vec<(String, Vec<PathBuf>)> {
    let read = match fs::read_dir(assets) {
        Ok(read) => read,
        Err(err) => {
            panic!("cannot read {}: {err}", assets.display());
        }
    };
    let mut packs = Vec::new();
    for entry in read {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => panic!("cannot read an entry of {}: {err}", assets.display()),
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let id = match path.file_name().and_then(|name| return name.to_str()) {
            Some(id) => id.to_owned(),
            None => continue,
        };
        let mut files = Vec::new();
        let inner = match fs::read_dir(&path) {
            Ok(inner) => inner,
            Err(err) => panic!("cannot read {}: {err}", path.display()),
        };
        for file in inner {
            let file = match file {
                Ok(file) => file,
                Err(err) => panic!("cannot read an entry of {}: {err}", path.display()),
            };
            let path = file.path();
            let is_icon = path.extension().is_some_and(|ext| return ext == kind);
            if is_icon {
                files.push(path);
            }
        }
        packs.push((id, files));
    }
    return packs;
}

/// The workspace root, reached through the crate's own manifest directory.
fn workspace() -> PathBuf {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo names the crate"));
    return manifest.join("..").join("..");
}

/// Copies `file` into the output directory under its pack and name, and answers the path
/// that reads it back from there, relative to the output directory the generated file
/// prefixes itself.
fn staged(file: &PathBuf, pack: &str, name: &str, kind: &str) -> String {
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets the output"));
    let folder = out.join("icons").join(pack);
    if let Err(err) = fs::create_dir_all(&folder) {
        panic!("cannot make {}: {err}", folder.display());
    }
    let copy = folder.join(format!("{name}.{kind}"));
    if let Err(err) = fs::copy(file, &copy) {
        panic!("cannot stage {}: {err}", file.display());
    }
    return format!("/icons/{pack}/{name}.{kind}");
}
