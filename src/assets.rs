/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::borrow::Cow;

use gpui::{App, AssetSource, Result, SharedString};

/// The embedded assets exposed to GPUI: the icon packs through the icons registry, and the
/// brand mark besides them.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = crate::icons::asset(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        return Ok(match path {
            "branding/logo.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/branding/logo.svg").as_slice(),
            )),
            "branding/icon.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/branding/icon.svg").as_slice(),
            )),
            _ => None,
        });
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        return crate::icons::Assets.list(path);
    }
}

/// Fonts are not embedded yet; the system fonts serve through font-kit.
impl Assets {
    #[allow(dead_code)]
    pub fn load_fonts(&self, _cx: &App) -> Result<()> {
        return Ok(());
    }
}
