/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{App, Global};

use jellyfin::Item;
use router::Destination;

/// The item a stand-in page stands in for: which page was walked to for it and the item
/// itself, set by the card or hero that asked for the walk and read by the page that stands
/// in until its own view arrives.
#[derive(Clone, Default)]
pub struct Pick(Option<(Destination, Item)>);

impl Global for Pick {}

/// Holds `item` as the item of the page `to`, replacing whichever page held one before.
pub fn set(to: Destination, item: Item, cx: &mut App) {
    cx.set_global(Pick(Some((to, item))));
}

/// The item `to` stands in for, or none when the page was walked to without one, or no
/// walk has happened at all yet.
pub fn current(to: &Destination, cx: &App) -> Option<Item> {
    let global = match cx.try_global::<Pick>() {
        Some(global) => global,
        None => return None,
    };
    return global
        .0
        .as_ref()
        .filter(|(held, _)| held == to)
        .map(|(_, item)| item.clone());
}