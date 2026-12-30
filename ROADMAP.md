# Roadmap

Planned work for Jellium after `v0.2.2`. Items are grouped by expected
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

- **Zero-copy hardware video rendering:** replace `libmpv`'s software render
  API (`MPV_RENDER_API_TYPE_SW`) with GPU-resident rendering and direct texture
  interop into GPUI/wgpu (via Vulkan `VkImage` / DMA-BUF or `libplacebo`).
  - *Decoding vs. rendering (easy to mix up):* video playback has two separate
    stages. **Decoding** (`hwdec` in Settings: `Auto`, `Off`, `VAAPI`, `NVDEC`,
    `Vulkan`) turns compressed video (H.264/HEVC/AV1/VP9) into raw frames and
    already runs on the GPU when available. **Rendering** scales those frames,
    converts color spaces, composites subtitles, and outputs pixels to the
    window.
  - *How Jellium works today:* Jellium always uses `MPV_RENDER_API_TYPE_SW`, so
    even with GPU decoding enabled, frames take a VRAM → RAM → VRAM round-trip
    (decoded on the GPU, copied back to CPU memory so `mpv` can render a BGRA
    buffer, then uploaded back to the GPU by GPUI/Vulkan for display).
  - *How hardware rendering would work:* `mpv` (via `libplacebo` / Vulkan)
    keeps decoded frames in VRAM, runs scaling, tone-mapping, and subtitle
    compositing on the GPU, and shares the resulting GPU texture directly with
    GPUI's `wgpu`/Vulkan renderer—eliminating the CPU copy and lowering power
    and CPU usage (especially at 4K HDR). This depends on extending
    `sonorahq/gpui` (or its `wgpu` renderer) to import external Vulkan/DMA-BUF
    textures cleanly.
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
