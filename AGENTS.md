# AGENTS.md

## Project Overview
**Jellium** is a native, Linux-first **Jellyfin media client** written in Rust using **GPUI** (`sonorahq/gpui` fork).  
The goal is to ship a fast, visually polished native desktop client quickly—no Electron or webviews.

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
  - `cargo check` — fast type/borrow check
  - `cargo build` — verify full linking (including Wayland/Vulkan libs)
  - `cargo clippy` — lint check
  - `cargo test --lib` or targeted unit tests — only for pure, non-GUI logic (e.g., Jellyfin API client, config parsing, Hyprland IPC math)
- **Toolchain requirement:** Requires **Rust 1.100.0+** (Edition 2024) because `gpui-macros` uses stabilized `str::trim_prefix`.

---

## Coding Conventions & Style Rules
Follow these rules strictly across the entire codebase:

1. **No `?` operator:** Do **not** use `?` for error propagation. Handle errors explicitly using `match` or `if let Err(...)` with proper typed error enums (see `src/hyprland.rs` for the pattern).
2. **Explicit `return` statements:** Even though Rust is expression-based, **always use explicit `return`** statements wherever possible (function bodies, `match` arms that return, and closures).
3. **Clean separation of concerns:** Keep configuration, platform/compositor integration, Jellyfin networking/models, and GPUI views in separate modules:
   - `src/config.rs` — constants, theme/color tokens, and config helpers
   - `src/hyprland.rs` — Hyprland IPC (opacity compensation & `.socket2.sock` live reload)
   - `src/main.rs` — application bootstrap and root view wiring
   - Add dedicated modules (e.g., `src/ui/`, `src/jellyfin/`, `src/views/`) as the project grows.
4. **Ship fast (pragmatic dependencies):** Prioritize development speed. Freely add well-maintained ecosystem crates (e.g., `reqwest`, `serde`, `serde_json`, `tokio`, `image`, `libmpv` bindings, etc.) whenever they save time instead of hand-rolling boilerplate.
