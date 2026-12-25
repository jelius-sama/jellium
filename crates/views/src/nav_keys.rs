/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{App, Global};

/// Active directional keyboard navigation scheme selected in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavMode {
    #[default]
    Default,
    Vim,
    Off,
}

/// Logical directional movement across grids, carousels, and menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
}

struct InstalledNavMode(NavMode);

impl Global for InstalledNavMode {}

/// Installs or updates the active navigation mode for the app.
pub fn set(mode: NavMode, cx: &mut App) {
    cx.set_global(InstalledNavMode(mode));
}

/// Reads the active navigation mode, defaulting to arrow keys if unset.
pub fn current(cx: &App) -> NavMode {
    return match cx.try_global::<InstalledNavMode>() {
        Some(installed) => installed.0,
        None => NavMode::Default,
    };
}

/// Maps a key name to a directional navigation move using the active [`NavMode`].
pub fn direction(key: &str, cx: &App) -> Option<NavDirection> {
    return resolve(key, current(cx));
}

/// Pure mapping between key names and navigation directions for a given [`NavMode`].
///
/// - `Default`: arrow keys only (`left`, `right`, `up`, `down`).
/// - `Vim`: `h`, `j`, `k`, `l` replace arrow keys for navigation.
/// - `Off`: directional keyboard navigation is disabled.
pub fn resolve(key: &str, mode: NavMode) -> Option<NavDirection> {
    return match (mode, key) {
        (NavMode::Default, "left") => Some(NavDirection::Left),
        (NavMode::Default, "right") => Some(NavDirection::Right),
        (NavMode::Default, "up") => Some(NavDirection::Up),
        (NavMode::Default, "down") => Some(NavDirection::Down),
        (NavMode::Vim, "h") => Some(NavDirection::Left),
        (NavMode::Vim, "l") => Some(NavDirection::Right),
        (NavMode::Vim, "k") => Some(NavDirection::Up),
        (NavMode::Vim, "j") => Some(NavDirection::Down),
        _ => None,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_accepts_only_arrow_keys() {
        assert_eq!(resolve("left", NavMode::Default), Some(NavDirection::Left));
        assert_eq!(resolve("right", NavMode::Default), Some(NavDirection::Right));
        assert_eq!(resolve("up", NavMode::Default), Some(NavDirection::Up));
        assert_eq!(resolve("down", NavMode::Default), Some(NavDirection::Down));
        assert_eq!(resolve("h", NavMode::Default), None);
        assert_eq!(resolve("j", NavMode::Default), None);
        assert_eq!(resolve("k", NavMode::Default), None);
        assert_eq!(resolve("l", NavMode::Default), None);
    }

    #[test]
    fn vim_mode_replaces_arrows_with_hjkl() {
        assert_eq!(resolve("h", NavMode::Vim), Some(NavDirection::Left));
        assert_eq!(resolve("l", NavMode::Vim), Some(NavDirection::Right));
        assert_eq!(resolve("k", NavMode::Vim), Some(NavDirection::Up));
        assert_eq!(resolve("j", NavMode::Vim), Some(NavDirection::Down));
        assert_eq!(resolve("left", NavMode::Vim), None);
        assert_eq!(resolve("right", NavMode::Vim), None);
        assert_eq!(resolve("up", NavMode::Vim), None);
        assert_eq!(resolve("down", NavMode::Vim), None);
    }

    #[test]
    fn off_mode_disables_all_directional_keys() {
        for key in ["left", "right", "up", "down", "h", "j", "k", "l"] {
            assert_eq!(resolve(key, NavMode::Off), None);
        }
    }
}
