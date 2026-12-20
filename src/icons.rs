/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::SharedString;

/// Resolves an icon name to the path the asset source serves it at. Sonora's icon packs and
/// their registry are not here; every name passes through as the flat path it spells, and an
/// icon the asset source does not carry draws as nothing.
pub fn path(icon: impl AsRef<str>) -> SharedString {
    return icon.as_ref().to_owned().into();
}
