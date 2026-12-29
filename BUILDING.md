# Building Jellium

All build-time configuration in Jellium uses `JELLIUM_*` environment variables.
When a variable is unset or empty (whitespace-only), its default value is used.

Use the root [`Makefile`](Makefile) wrapper so `JELLIUM_BUILD` and
`JELLIUM_STATIC_SQLITE` are translated consistently for Cargo:

```sh
make
JELLIUM_BUILD=Release make
JELLIUM_BUILD=Release JELLIUM_STATIC_SQLITE=OFF make
```

> Why a `Makefile`? Cargo does not support `-D...` flags, does not allow a
> `build.rs` script to switch between debug and release profiles, and does not
> allow a crate's `build.rs` to set environment variables for dependency build
> scripts such as `libsqlite3-sys`. All other `JELLIUM_*` variables are read
> directly by `build.rs` scripts and also work with direct `cargo build` calls.

## Build Options

### Wrapper options (`Makefile`)

| Variable | Default | Allowed values | Description |
| --- | --- | --- | --- |
| `JELLIUM_BUILD` | `Debug` | `Debug`, `Release` (case-insensitive) | Selects Cargo's build profile (`Release` passes `--release`). |
| `JELLIUM_STATIC_SQLITE` | `ON` | `ON`, `OFF` (`1`/`0`, `true`/`false`, `yes`/`no`) | When `ON`, unsets `LIBSQLITE3_SYS_USE_PKG_CONFIG` so `rusqlite`'s bundled SQLite is linked statically. When `OFF`, exports `LIBSQLITE3_SYS_USE_PKG_CONFIG=1` to link the system `libsqlite3` via `pkg-config`. |

Standard Make variables are also accepted:

- `CARGO` (default: `cargo`) — Cargo binary to invoke.
- `CARGO_FLAGS` (default: empty) — extra flags passed through to Cargo (for example `--locked --target aarch64-unknown-linux-gnu`).

Available targets: `make build` (default), `make check`, `make test`, `make clean`.

### Build metadata (`crates/screens/build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_BUILD_COMMIT` | `git rev-parse --short HEAD` (or `unknown`) | Commit hash shown on the About screen. |
| `JELLIUM_BUILD_DATE` | `date -u +%Y-%m-%d` (or `unknown`) | Build date shown on the About screen. |
| `JELLIUM_BUILD_CHANNEL` | `Local build` | Build channel label shown on the About screen. |
| `JELLIUM_CREDITS_FILE` | `CREDITS` | Path to the contributors file (relative paths resolve from the repo root). |
| `JELLIUM_CARGO_LOCK_FILE` | `Cargo.lock` | Path to the lockfile parsed for third-party crate licenses (relative paths resolve from the repo root). |

### Root crate (`build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_DISCORD_CLIENT_ID` | `1585956317107851387` | Discord Rich Presence application ID baked in at compile time (can still be overridden at runtime with the same env var). |

### Icon registry (`crates/icons/build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_ICONS_DIR` | `assets/icons` | Directory containing icon pack folders (relative paths resolve from the repo root). |
| `JELLIUM_ICON_BASE_PACK` | `lucide` | Icon pack sorted first as the fallback base pack. |
| `JELLIUM_ICON_KIND` | `svg` | File extension matched when scanning icon pack directories. |

### `libmpv` linking (`crates/mpv/build.rs`)

Applies when `mpv`'s `mpv` Cargo feature is enabled (enabled by default).

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_MPV_LIB` | `mpv` | Library name passed to `cargo:rustc-link-lib`. |
| `JELLIUM_MPV_LIB_DIR` | *(unset)* | Optional directory passed to `cargo:rustc-link-search=native=...`. |
| `JELLIUM_STATIC_MPV` | `OFF` | `ON`, `OFF` (`1`/`0`, `true`/`false`, `yes`/`no`). When `ON`, links `static=<JELLIUM_MPV_LIB>` instead of a dynamic library. |

## Examples

Standard release build with bundled SQLite and explicit metadata:

```sh
JELLIUM_BUILD=Release \
JELLIUM_STATIC_SQLITE=ON \
JELLIUM_BUILD_COMMIT="$(git rev-parse --short HEAD)" \
JELLIUM_BUILD_DATE="$(date -u +%Y-%m-%d)" \
JELLIUM_BUILD_CHANNEL="Official release" \
make build
```

Release build linking the system `libsqlite3` (for example in distro packaging):

```sh
JELLIUM_BUILD=Release \
JELLIUM_STATIC_SQLITE=OFF \
CARGO_FLAGS="--locked" \
make build
```

Custom `libmpv` location with static `libmpv.a`:

```sh
JELLIUM_BUILD=Release \
JELLIUM_STATIC_MPV=ON \
JELLIUM_MPV_LIB_DIR="/opt/mpv-static/lib" \
make build
```

*(When linking `libmpv.a` statically, its own transitive static/dynamic dependencies still need to be supplied to the linker via `RUSTFLAGS`.)*

Direct Cargo invocation without `Makefile`:

```sh
JELLIUM_BUILD_CHANNEL="Custom build" cargo build --release
```
