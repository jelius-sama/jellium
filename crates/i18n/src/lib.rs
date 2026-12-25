/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// The language table is this workspace's own adaptation and follows its return style.
mod language;

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentResource, FluentValue};
use gpui::SharedString;

pub use fluent_bundle::FluentArgs;
pub use language::{AUTO, Language, resolve};

/// A locale bundle that can be shared across threads.
type Bundle = FluentBundle<FluentResource>;

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// One bundle per locale, each parsed the first time a lookup needs it. An ordinary run only
/// ever parses the active language and the English fallback.
static BUNDLES: [OnceLock<Bundle>; Language::ALL.len()] =
    [const { OnceLock::new() }; Language::ALL.len()];
/// Keys already reported missing from English, so a key that renders every frame warns once.
/// Keys with an English fallback bypass this lock.
static UNKNOWN: Mutex<BTreeSet<Box<str>>> = Mutex::new(BTreeSet::new());

pub trait Value<'a> {
    fn value(self) -> FluentValue<'a>;
}

macro_rules! values {
    ($($type:ty),* $(,)?) => {
        $(
            impl<'a> Value<'a> for $type {
                fn value(self) -> FluentValue<'a> {
                    FluentValue::from(self)
                }
            }
        )*
    };
}

values![i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64];

impl<'a> Value<'a> for String {
    fn value(self) -> FluentValue<'a> {
        text(Cow::Owned(self))
    }
}

impl<'a> Value<'a> for &'a str {
    fn value(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self))
    }
}

impl<'a> Value<'a> for &'a String {
    fn value(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self.as_str()))
    }
}

impl<'a> Value<'a> for &'a SharedString {
    fn value(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self.as_ref()))
    }
}

/// Opens a stretch of text whose direction is its own, whatever stands around it.
const ISOLATE: char = '\u{2068}';
/// Closes the stretch [`ISOLATE`] opened, and every override left open inside it.
const ISOLATE_END: char = '\u{2069}';

/// Text filled into a message. Text that steers its own direction, as a name written with a
/// right-to-left override is, is closed off from the sentence around it, which it would turn
/// around as well when it leaves the override open.
fn text(text: Cow<'_, str>) -> FluentValue<'_> {
    let steers = |letter: char| matches!(letter, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    match text.contains(steers) {
        true => FluentValue::String(Cow::Owned(format!("{ISOLATE}{text}{ISOLATE_END}"))),
        false => FluentValue::String(text),
    }
}

#[macro_export]
macro_rules! t {
    ($key:literal) => {
        $crate::lookup($key, ::std::option::Option::None)
    };
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::FluentArgs::new();
        $(
            args.set(stringify!($name), $crate::Value::value($value));
        )+
        $crate::lookup($key, ::std::option::Option::Some(&args))
    }};
}

pub fn language() -> Language {
    Language::ALL[ACTIVE.load(Ordering::Relaxed)]
}

pub fn set(language: Language) {
    ACTIVE.store(language as usize, Ordering::Relaxed);
}

pub fn lookup(key: &str, args: Option<&FluentArgs>) -> SharedString {
    let active = language();
    if let Some(text) = format(active, key, args) {
        return text;
    }
    if active != Language::English
        && let Some(text) = format(Language::English, key, args)
    {
        return text;
    }
    warn_unknown(key);
    SharedString::from(key.to_owned())
}

pub fn translate(key: &str) -> SharedString {
    let active = language();
    if let Some(text) = format(active, key, None) {
        return text;
    }
    if active != Language::English
        && let Some(text) = format(Language::English, key, None)
    {
        return text;
    }
    SharedString::from(key.to_owned())
}

/// Logs a key that English lacks the first time it is drawn and stays quiet after.
fn warn_unknown(key: &str) {
    let Ok(mut unknown) = UNKNOWN.lock() else {
        return;
    };
    if unknown.contains(key) {
        return;
    }
    unknown.insert(key.into());
    log::warn!("i18n: {key} is missing from English");
}

fn format(language: Language, key: &str, args: Option<&FluentArgs>) -> Option<SharedString> {
    let bundle = BUNDLES
        .get(language as usize)?
        .get_or_init(|| bundle(language));
    let pattern = bundle.get_message(key)?.value()?;

    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args, &mut errors);
    for error in &errors {
        log::warn!("i18n: cannot format {key}: {error}");
    }
    // The bundles are never dropped, so a message with nothing to fill in is shared as is.
    Some(match text {
        Cow::Borrowed(text) => SharedString::new_static(text),
        Cow::Owned(text) => SharedString::from(text),
    })
}

fn bundle(language: Language) -> Bundle {
    let mut bundle = FluentBundle::new_concurrent(vec![language.tag()]);
    bundle.set_use_isolating(false);

    for (name, source) in language.sources() {
        match FluentResource::try_new((*source).to_owned()) {
            Ok(resource) => {
                if let Err(errors) = bundle.add_resource(resource) {
                    for error in errors {
                        log::error!("i18n: cannot load {}/{name}.ftl: {error}", language.id());
                    }
                }
            }
            Err((resource, errors)) => {
                for error in errors {
                    log::error!("i18n: cannot parse {}/{name}.ftl: {error}", language.id());
                }
                bundle.add_resource_overriding(resource);
            }
        }
    }
    if log::log_enabled!(log::Level::Warn) {
        let untranslated = untranslated(language, &bundle);
        if !untranslated.is_empty() {
            log::warn!(
                "i18n: {} draws {} keys in English",
                language.id(),
                untranslated.len()
            );
            log::debug!(
                "i18n: {} draws these keys in English: {}",
                language.id(),
                untranslated.join(", ")
            );
        }
    }
    bundle
}

/// Finds the keys that fall back to English in this locale.
fn untranslated(language: Language, bundle: &Bundle) -> Vec<&'static str> {
    if language == Language::English {
        return Vec::new();
    }
    ids(Language::English)
        .filter(|key| {
            bundle
                .get_message(key)
                .and_then(|message| message.value())
                .is_none()
        })
        .collect()
}

/// Every message id the FTL files of `language` define.
fn ids(language: Language) -> impl Iterator<Item = &'static str> {
    language
        .sources()
        .iter()
        .flat_map(|&(_, source)| messages(source))
}

/// Finds message ids in Fluent source. Each starts at the beginning of a line with an
/// identifier followed by `=`.
fn messages(source: &'static str) -> impl Iterator<Item = &'static str> {
    source.lines().filter_map(|line| {
        let end = line
            .find(|letter: char| {
                !(letter.is_ascii_alphanumeric() || letter == '-' || letter == '_')
            })
            .unwrap_or(line.len());
        let (id, rest) = line.split_at(end);
        let named = id.starts_with(|letter: char| letter.is_ascii_alphabetic());
        (named && rest.trim_start_matches(' ').starts_with('=')).then_some(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_component_key_resolves() {
        for key in [
            "common-clear",
            "common-copy",
            "common-cut",
            "common-more-count",
            "common-paste",
            "menu-select-all",
            "table-sorted-ascending",
            "table-sorted-descending",
            "unit-db",
            "unit-hz",
            "unit-khz",
            "unit-percent",
        ] {
            assert!(
                format(Language::English, key, None).is_some(),
                "{key} has no value"
            );
        }
    }

    #[test]
    fn a_placeholder_is_filled_in() {
        assert_eq!(t!("unit-percent", value = 12).as_ref(), "12%");
    }

    #[test]
    fn every_app_key_resolves_without_parse_errors() {
        let count = ids(Language::English).count();
        assert!(count > 0, "no English message ids found");
        for key in ids(Language::English) {
            assert!(
                format(Language::English, key, None).is_some(),
                "{key} has no value"
            );
        }
    }

    #[test]
    fn app_placeholders_and_plurals_format() {
        assert_eq!(
            t!("card-episode", season = 2, episode = 7).as_ref(),
            "S2 · E7"
        );
        assert_eq!(t!("card-seasons", count = 1).as_ref(), "1 season");
        assert_eq!(t!("card-seasons", count = 3).as_ref(), "3 seasons");
        assert_eq!(
            t!("collection-new-named", name = "Sci-Fi").as_ref(),
            "New collection \"Sci-Fi\""
        );
        assert_eq!(
            t!("home-continue-remaining", remaining = "12m 30s").as_ref(),
            "Continue watching · 12m 30s left"
        );
        assert_eq!(
            t!("top-bar-search-in", scope = "Movies").as_ref(),
            "Search in Movies"
        );
        assert_eq!(t!("movies-count", count = 1).as_ref(), "1 title");
        assert_eq!(t!("movies-count", count = 248).as_ref(), "248 titles");
        assert_eq!(t!("shows-count", count = 1).as_ref(), "1 show");
        assert_eq!(t!("shows-count", count = 64).as_ref(), "64 shows");
        assert_eq!(t!("music-videos-count", count = 1).as_ref(), "1 video");
        assert_eq!(t!("music-videos-count", count = 12).as_ref(), "12 videos");
        assert_eq!(t!("favorites-count", count = 1).as_ref(), "1 item");
        assert_eq!(t!("favorites-count", count = 18).as_ref(), "18 items");
        assert_eq!(t!("detail-episodes-count", count = 1).as_ref(), "1 episode");
        assert_eq!(
            t!("detail-episodes-count", count = 28).as_ref(),
            "28 episodes"
        );
        assert_eq!(
            t!("detail-resume-at", position = "1:19:00").as_ref(),
            "Resume from 1:19:00"
        );
        assert_eq!(
            t!("detail-resume-episode", season = 2, episode = 4).as_ref(),
            "Resume S2 · E4"
        );
        assert_eq!(
            t!(
                "recents-episode-subtitle",
                season = 2,
                episode = 4,
                title = "The Tide Table"
            )
            .as_ref(),
            "S2 · E4 · The Tide Table"
        );
        assert_eq!(
            t!("recents-movie-year", year = 2024).as_ref(),
            "Movie · 2024"
        );
        assert_eq!(
            t!("library-sort-button", field = "Date added").as_ref(),
            "Sort: Date added"
        );
    }
}
