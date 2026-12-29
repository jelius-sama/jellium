# Roadmap

Planned work for Jellium after `v0.2.1`. Items are grouped by expected
milestone; priorities and release numbers may shift as work lands.

> While Jellium is pre-1.0, minor versions (`0.x.0`) are used for breaking
> changes (such as SQLite schema migrations) and larger milestones, while patch
> versions (`0.2.x`) carry compatible fixes and smaller additions.

## Next minor release (`v0.3.0`)

- **Discord Rich Presence thumbnail policy settings** *(requires SQLite
  schema change)*: expose the `ThumbnailPolicy` options currently hardcoded in
  `src/discord.rs` (`require_https`, `allow_ipv4_literals`,
  `allow_ipv6_literals`, `require_public_domain`, and `require_ipv4_dns`)
  under **Settings → System & Privacy** so users with custom dual-stack or
  reverse-proxied setups can override the defaults.

## Planned (unscheduled)

- **Universal keyboard-only navigation:** consistent keyboard support across
  all screens and scroll areas (Movies, Shows, scoped libraries, scrollbars,
  and dialogs).
- **Material-style page transitions:** replace the current horizontal slide on
  top-level navigation with a Material-style scale-up transition.
- **Additional translations:** localize the app beyond English (`en-US`).
- **Offline mode and downloads:** local caching/downloads for offline playback.
- **Further UI refinements and polish:** ongoing visual and small-window
  improvements across screens.

## Post-1.0 (low priority)

- **Fork or patch `sonorahq/gpui` for scrolling:** expose `AxisSource` /
  momentum flags on `ScrollEvent`, latch scroll gestures to the originating
  container hitbox, add native trackpad kinetic fling and rubber-band
  overscroll, and revisit Linux mouse-wheel step sizing (see issue #29).
