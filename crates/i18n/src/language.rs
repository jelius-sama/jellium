/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use unic_langid::{LanguageIdentifier, langid};

/// The mark a preference for the system locale goes by, before a language is named. Only
/// English ships so far, so every question about the locale answers English; the system
/// detection comes back with the second locale.
pub const AUTO: &str = "auto";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Language {
    English,
}

impl Language {
    pub const ALL: [Self; 1] = [Self::English];

    pub fn id(self) -> &'static str {
        return "en-US";
    }

    pub fn label(self) -> &'static str {
        return "English";
    }

    pub fn from_id(id: &str) -> Option<Self> {
        return Self::ALL.into_iter().find(|language| language.id() == id);
    }

    pub fn detect() -> Self {
        return Self::English;
    }

    pub(crate) fn tag(self) -> LanguageIdentifier {
        return langid!("en-US");
    }

    pub(crate) fn sources(self) -> &'static [(&'static str, &'static str)] {
        return match self.id() {
            "en-US" => &[
                ("ui", include_str!("../../../assets/i18n/en-US/ui.ftl")),
                ("app", include_str!("../../../assets/i18n/en-US/app.ftl")),
            ],
            _ => &[],
        };
    }
}

pub fn resolve(id: &str) -> Language {
    return Language::from_id(id).unwrap_or_else(Language::detect);
}
