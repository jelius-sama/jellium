# AGENTS.md

## Project Overview
**Jellium** is a native, Linux-only **Jellyfin media client** written in Rust using **GPUI** (`sonorahq/gpui` fork).  
The goal is to ship a fast, visually polished native desktop client quickly—no Electron or webviews.

---

## Layout

The project is a Cargo workspace. `src/` holds only the binary's own bootstrap; everything
reusable lives in a crate under `crates/`. Shared assets sit at the repository root in
`assets/` (icon packs, theme files, the localization bundle, the brand marks and the bundled
Inter faces) and are embedded at build time, never read from disk at runtime.

```
src/            the binary: main, the root shell, actions and their keys, the asset source,
                the theme install, config constants and the Hyprland integration
crates/
  ui/           the design system, copied from Sonora's ui crate: theme, buttons, fields,
                tables, motion, the toast card, and the shaders four components draw with
  i18n/         Fluent localization: the `t!` macro, `lookup`, the locale list (English only)
  icons/        the icon packs: the registry build.rs generates from assets/icons, the active
                pack, and the path resolution call sites go through
  router/       the Destination enum, the navigation trail with back and forward, the walk's
                Direction, the `Link` trait and the `navigate` helpers views use
  jellyfin/     the server's protocol: sign-in, the token header, the session check (no GPUI)
  storage/      the sqlite database under the XDG data directory that keeps the session
  state/        GPUI entities holding app state, such as the toast stack's state (no views)
  views/        the pages and chrome: the sign-in, the splash, the home and placeholder pages,
                the sidebar, the top bar with its search pill, the toast stack, and the
                brand marks and bundled fonts
```

Dependency direction is one-way: `views` → `state`, `router`, `jellyfin`, `storage`, `ui`;
`state` → `router`; everything ui-side → `ui`, `i18n`, `icons` → `gpui`. The binary may
reach any crate; a crate never reaches back into the binary or sideways into a sibling it
does not declare. When a new need crosses one of these lines, move the code rather than
bending the edge.

`crates/ui`, `crates/i18n` and `crates/icons` came from Sonora verbatim and keep Sonora's
own file forms (its error style, its implicit returns); the license section covers them.
Everything else in the workspace follows the rules below.

---

## The Shell (src/root.rs)

The root shell owns what a page does not: which page shows, and how the walks between
pages read.

- `Screen` is the page on show: the splash, the sign-in, the home page, or a placeholder
  standing in for a page whose view is not built yet. The router's trail drives it, and
  the trail's `Direction` tells the shell which way a walk reads, so a slide enters from
  the edge the walk comes from.
- Root holds the springs the shell walks with: the sidebar's fold, the bar's two modes
  (the pill-having page and the pill-less one), and the narrow window's sheet. Each is a
  `Sprung` from `ui::motion` with a shared config; a desktop that asks for stillness
  (`cx.reduce_motion()`) jumps instead of walking.
- A page slide travels the panel's own width, computed from the margins, the fold and the
  narrow window's missing sidebar. Keep that computation in step with the real margins: a
  row landing short of the panel shows as a snap when the swap settles.
- Startup wears the splash until the kept session, if one is kept, is checked against the
  server: a persisting loading toast stands up while the check runs and is discarded when
  it answers. The page the session earned arrives under a dissolve (`FADE_SPAN`, the
  `css_ease` curve, on gpui's animation clock), not a walk, and the trail is replaced so
  Back never leads to a sign-in the app has outgrown.
- Below `NARROW_WIDTH` the window is narrow: the sidebar rides as a sheet over the walk
  (scrim and sliding panel, opened by the bar's fold entry, taken away by the scrim or by
  the walk), and search rides as a button beside the refresh instead of the pill. The
  bar's two modes belong to the wide window alone.
- The bar's refresh entry rebuilds the page on show.

## Motion

- Walks, folds and sheets spring: a `Sprung` from `ui::motion` followed toward its target
  each frame, `Springs::FLIGHT` for the travels and `Springs::RESPONSIVE` for the smaller
  shifts. Reduce motion jumps to the end.
- A dissolve over a view — the startup's handover, an entrance — rides gpui's animation
  element (`AnimationExt::with_animation`), which steps only when it steps and renders its
  end state at once under reduce motion. Easings live in `ui::motion` (`css_ease` and its
  kin); spans are module consts in the view that owns them.
- A spring driven inside an entity's own render does not always re-run across the shell's
  frames; shell-level motion belongs in the root's draw, or on the animation element.
- The new Android activity transition — the arriving page scaling up as it animates in —
  is parked as a TODO in the root's page slide.

## Branding and Fonts

- `branding::install(cx)` runs once at startup and rasterizes the brand icon and the
  wordmark from `assets/branding` with usvg; every view draws them through `branding`.
- usvg draws svg text only from the fonts it is handed: the rasterizer loads the desktop's
  fonts and the bundled Inter faces (`assets/fonts`, OFL, license beside them), so a mark
  carrying text draws in the face the design chose on any desktop.
- A `RenderImage` frame is BGRA, not RGBA: hand the rasterizer's pixels through
  `gpui::swap_rgba_pa_to_bgra` before an `img`, or the colors arrive swapped.
- `BAR_HEIGHT` and `NARROW_WIDTH` are published by `views::chrome::top_bar`; the shell and
  the bar both read them, so the window's modes never disagree about the threshold.

## Pitfalls that have bitten before

- A wrapper drawn around an entity view must stretch — a flex row or a full size — or the
  view's own full size and bottom-anchored foot collapse against a box shrunk to its
  content. The startup fade, the sidebar's fold wrapper and the sheet's panel each broke
  that chain once.
- `window.bounds()` hands `Pixels`; arithmetic with plain floats wants `f32::from` first.
- A toast that stands for work still running is posted persisting; `Toasts::post` hands
  back its id so the work that raised it discards it when it answers. The others carry a
  clock that takes them away.

---

## Reference Codebase (Sonora)
A local clone of **Sonora** (a production GPUI music client built on the same `sonorahq/gpui` fork) is kept in a sibling directory of this repository, referred to below as `../sonora`.

Before making non-trivial architectural or UI decisions:
1. Read `../sonora/AGENTS.md` for detailed conventions on working with GPUI, state management, and rendering.
2. Inspect Sonora's internal `ui` crate (`../sonora/crates/ui`) for reference on theming, custom components, layout patterns, and `sonorahq/gpui` extensions (`backdrop_blur`, `squircle`, `layer_scale`, etc.).
3. Adapt patterns to fit Jellium's architecture and coding style below rather than blindly copying Sonora code.

---

## Environment & Testing Rules (CRITICAL)
- **DO NOT execute the GUI binary** (`cargo run` or running `./target/debug/jellium`). This project is developed and verified in headless environments with **no display server**. Attempting to launch the window will fail or hang.
- **Verify changes via compilation and headless tests only:**
  - `cargo check --workspace` — fast type/borrow check of every crate
  - `cargo build --workspace` — verify full linking (including Wayland/Vulkan libs)
  - `cargo clippy --workspace --all-targets` — lint check, expected clean
  - `cargo test --workspace` — the unit tests each crate carries, plus `crates/ui`'s
    accessibility suite; targeted runs use `-p <crate>` (e.g. `-p jellyfin` for the API
    client, `-p storage` for the database) — only pure, non-GUI logic is tested headless
- **Toolchain requirement:** Requires **Rust 1.100.0+** (Edition 2024) because `gpui-macros` uses stabilized `str::trim_prefix`.

---

## Coding Conventions & Style Rules
Follow these rules strictly across the entire codebase:

1. **No `?` operator:** Do **not** use `?` for error propagation. Handle errors explicitly using `match` or `if let Err(...)` with proper typed error enums (see `src/hyprland.rs` for the pattern).
2. **Explicit `return` statements:** Even though Rust is expression-based, **always use explicit `return`** statements wherever possible (function bodies, `match` arms that return, and closures).
3. **Clean separation of concerns:** Every crate owns one job, per the layout above; a new
   capability lands in the crate whose job it is, and a crate's Cargo.toml declares exactly
   what it reaches:
   - `crates/jellyfin` — the server protocol, with typed errors and no GPUI
   - `crates/state` — GPUI entities holding app state, with no views of their own
   - `crates/views` — the pages and chrome that draw and emit events
   - `src/` — the binary's bootstrap and platform integration: `main.rs` starts the app,
     `root.rs` is the window's shell, `actions.rs` names what the app does and binds the
     keys, `assets.rs` embeds the assets, `themes.rs` installs the theme, `config.rs`
     carries the constants, `hyprland.rs` talks to the compositor
   - A new view goes in `crates/views`, its state in `crates/state`, and the two meet
     through events the root shell subscribes to.
4. **Ship fast (pragmatic dependencies):** Prioritize development speed. Freely add well-maintained ecosystem crates (e.g., `reqwest`, `serde`, `serde_json`, `tokio`, `image`, `libmpv` bindings, etc.) whenever they save time instead of hand-rolling boilerplate. Version them in the root `[workspace.dependencies]`, and let crates name them with `.workspace = true`.
