# AGENTS.md

## Project Overview
**Jellium** is a native, Linux-only **Jellyfin media client** written in Rust using **GPUI** (`sonorahq/gpui` fork).  
The goal is to ship a fast, visually polished native desktop client quickly—no Electron or webviews.

---

## Layout

The project is a Cargo workspace. `src/` holds only the binary's own bootstrap; everything
reusable lives in a crate under `crates/`. Shared assets sit at the repository root in
`assets/` (icon packs, theme files, the localization bundle, the brand mark) and are embedded
at build time, never read from disk at runtime.

```
src/            the binary: main, the root shell, actions and their keys, the asset source,
                the theme install, config constants and the Hyprland integration
crates/
  ui/           the design system, copied from Sonora's ui crate: theme, buttons, fields,
                tables, motion, the toast card, and the shaders three components draw with
  i18n/         Fluent localization: the `t!` macro, `lookup`, the locale list (English only)
  icons/        the icon packs: the registry build.rs generates from assets/icons, the active
                pack, and the path resolution call sites go through
  router/       the Destination enum, the navigation trail with back and forward, and the
                `navigate` helpers views use
  jellyfin/     the server's protocol: sign-in, the token header, the session check (no GPUI)
  storage/      the sqlite database under the XDG data directory that keeps the session
  state/        GPUI entities holding app state, such as the toast stack's state (no views)
  views/        the pages and chrome: the sign-in, the home page, the toast stack, the
                brand mark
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
