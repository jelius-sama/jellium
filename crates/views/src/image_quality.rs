/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{App, Global};

use jellyfin::{Item, Session};

/// Active artwork quality preset selected in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtQuality {
    Original,
    #[default]
    High,
    Medium,
    Low,
}

struct InstalledQuality(ArtQuality);

impl Global for InstalledQuality {}

/// Installs or updates the active artwork quality preset.
pub fn set(quality: ArtQuality, cx: &mut App) {
    cx.set_global(InstalledQuality(quality));
}

/// Reads the active artwork quality preset, defaulting to [`ArtQuality::High`].
pub fn current(cx: &App) -> ArtQuality {
    return match cx.try_global::<InstalledQuality>() {
        Some(installed) => installed.0,
        None => ArtQuality::High,
    };
}

/// Scales a base image edge size according to the given [`ArtQuality`].
/// Returns `0` for [`ArtQuality::Original`] so Jellyfin serves the full source image.
pub fn scale_edge(base_edge: u32, quality: ArtQuality) -> u32 {
    if base_edge == 0 {
        return 0;
    }
    return match quality {
        ArtQuality::Original => 0,
        ArtQuality::High => base_edge,
        ArtQuality::Medium => ((base_edge as f32 * 0.6).round() as u32).max(120).min(base_edge),
        ArtQuality::Low => ((base_edge as f32 * 0.35).round() as u32).max(96).min(base_edge),
    };
}

/// Scales a base image edge size using the active artwork quality preset in `cx`.
pub fn edge(base_edge: u32, cx: &App) -> u32 {
    return scale_edge(base_edge, current(cx));
}

/// Builds a Jellyfin cover URL sized according to the active artwork quality setting.
pub fn cover(session: &Session, item: &Item, base_edge: u32, cx: &App) -> Option<String> {
    return jellyfin::cover(session, item, edge(base_edge, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_artwork_edges_by_quality_preset() {
        assert_eq!(scale_edge(640, ArtQuality::Original), 0);
        assert_eq!(scale_edge(640, ArtQuality::High), 640);
        assert_eq!(scale_edge(640, ArtQuality::Medium), 384);
        assert_eq!(scale_edge(640, ArtQuality::Low), 224);
        assert_eq!(scale_edge(320, ArtQuality::Medium), 192);
        assert_eq!(scale_edge(320, ArtQuality::Low), 112);
        assert_eq!(scale_edge(0, ArtQuality::Low), 0);
    }
}
