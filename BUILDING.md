# Building Jellium

All build-time configuration in Jellium uses `JELLIUM_*` environment variables.
When a variable is unset or empty (whitespace-only), its default value is used.

Use the root [`Makefile`](Makefile) wrapper so `JELLIUM_BUILD`,
`JELLIUM_STATIC_SQLITE`, and `JELLIUM_STATIC_MPV` are translated consistently
for Cargo:

```sh
make
JELLIUM_BUILD=Release make
JELLIUM_BUILD=Release JELLIUM_STATIC_SQLITE=ON JELLIUM_STATIC_MPV=ON make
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
| `JELLIUM_STATIC_SQLITE` | `OFF` | `ON`, `OFF` (`1`/`0`, `true`/`false`, `yes`/`no`) | When `OFF` (default), exports `LIBSQLITE3_SYS_USE_PKG_CONFIG=1` to link the system `libsqlite3` via `pkg-config`. When `ON`, unsets `LIBSQLITE3_SYS_USE_PKG_CONFIG` so `rusqlite`'s bundled SQLite is linked statically. |
| `JELLIUM_STATIC_MPV` | `OFF` | `ON`, `OFF` (`1`/`0`, `true`/`false`, `yes`/`no`) | When `OFF` (default), links dynamically against the system `libmpv`. When `ON`, builds FFmpeg, `libass`, `libplacebo`, and `libmpv` statically from `third_party/` submodules via `scripts/build-mpv-static.sh` (requires `git submodule update --init --recursive --depth 1`, `meson`, `ninja`, `python3`, `make`, and optionally `nasm` on `x86_64`). Hardware decoding auto-enables `VAAPI` (`libdrm` + `libva` + `libva-drm`), `NVDEC` (`ffnvcodec` headers), and `Vulkan Video` (`vulkan >= 1.3.277` headers); `NVDEC` and `Vulkan Video` load GPU drivers at runtime via `dlopen`. System `glibc`, TLS (`gnutls`), font/shaping (`freetype2`, `fontconfig`, `fribidi`, `harfbuzz`), optional `libva`/`libdrm`, and audio backends (`alsa`/`pulse`/`pipewire`) remain dynamic. |

Standard Make variables are also accepted:

- `CARGO` (default: `cargo`) — Cargo binary to invoke.
- `CARGO_FLAGS` (default: empty) — extra flags passed through to Cargo (for example `--locked --target aarch64-unknown-linux-gnu`).
- `RUN_ARGS` (default: empty) — extra arguments passed to the binary after `--` by `make run`.
- `PREFIX` (default: `/usr/local`) — installation prefix for `make install` / `make uninstall`.
- `BINDIR` (default: `$(PREFIX)/bin`) — directory for the `jellium` binary.
- `DATADIR` (default: `$(PREFIX)/share`) — base data directory.
- `ICONDIR` (default: `$(DATADIR)/icons/hicolor/scalable/apps`) — directory for `jellium.svg`.
- `APPSDIR` (default: `$(DATADIR)/applications`) — directory for `jellium.desktop`.
- `DESTDIR` (default: empty) — staging root prepended to install/uninstall paths (useful for packaging).
- `INSTALL` (default: `install`), `INSTALL_PROGRAM` (`$(INSTALL) -Dm0755`), `INSTALL_DATA` (`$(INSTALL) -Dm0644`).

Available targets:

- `make build` (default) — compile Jellium (building the static `mpv` stack first when `JELLIUM_STATIC_MPV=ON`).
- `make mpv-static` — build only the static `FFmpeg`/`libass`/`libplacebo`/`libmpv` stack (no-op when `JELLIUM_STATIC_MPV=OFF`).
- `make run` — build and run Jellium (pass binary args via `RUN_ARGS`).
- `make check` — run `cargo check`.
- `make test` — run `cargo test`.
- `make clippy` — run `cargo clippy --all-targets`.
- `make install` — build and install the binary, icon, and `.desktop` entry.
- `make uninstall` — remove the installed binary, icon, and `.desktop` entry.
- `make clean` — run `cargo clean`.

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
| `JELLIUM_STATIC_MPV` | `OFF` | `ON`, `OFF` (`1`/`0`, `true`/`false`, `yes`/`no`). When `ON`, resolves `mpv.pc` with `pkg-config --libs --static mpv` from `JELLIUM_MPV_PREFIX`, linking archives present in that prefix statically and leaving system libraries dynamic. |
| `JELLIUM_MPV_PREFIX` | `target/mpv-static/<target>/prefix` (or `<PKG_CONFIG_SYSROOT_DIR>/opt/jellium-mpv-static` when cross-compiling) | Prefix containing the installed static `libmpv.a`, `libplacebo.a`, `libass.a`, `libav*.a`, and `.pc` files. |

## Examples

Standard release build with bundled SQLite, static `mpv`, and explicit metadata:

```sh
git submodule update --init --recursive --depth 1
JELLIUM_BUILD=Release \
JELLIUM_STATIC_SQLITE=ON \
JELLIUM_STATIC_MPV=ON \
JELLIUM_BUILD_COMMIT="$(git rev-parse --short HEAD)" \
JELLIUM_BUILD_DATE="$(date -u +%Y-%m-%d)" \
JELLIUM_BUILD_CHANNEL="Official release" \
make build
```

Release build linking the system `libsqlite3` (default):

```sh
JELLIUM_BUILD=Release \
JELLIUM_STATIC_SQLITE=OFF \
CARGO_FLAGS="--locked" \
make build
```

Per-user release install without `sudo`:

```sh
JELLIUM_BUILD=Release make install PREFIX="$HOME/.local"
```
