/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// The files the binary carries, looked up by the path they sit at under `assets/`. A file
/// dropped into that folder joins the binary by being named here, so nothing is read from
/// the disk the app runs on.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        return Ok(match path {
            "icons/check-circle.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/icons/check-circle.svg").as_slice(),
            )),
            "icons/close-circle.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/icons/close-circle.svg").as_slice(),
            )),
            "icons/danger-triangle.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/icons/danger-triangle.svg").as_slice(),
            )),
            "icons/info-circle.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/icons/info-circle.svg").as_slice(),
            )),
            "branding/logo.svg" => Some(Cow::Borrowed(
                include_bytes!("../assets/branding/logo.svg").as_slice(),
            )),
            _ => None,
        });
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        return Ok(match path {
            "icons" => vec![
                "icons/check-circle.svg".into(),
                "icons/close-circle.svg".into(),
                "icons/danger-triangle.svg".into(),
                "icons/info-circle.svg".into(),
            ],
            "branding" => vec!["branding/logo.svg".into()],
            _ => Vec::new(),
        });
    }
}
