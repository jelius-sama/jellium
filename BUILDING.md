# Building Jellium

All build-time configuration in Jellium uses `JELLIUM_*` environment variables
(or matching Make variables). Values are whitespace-trimmed; when a variable is
unset or empty, its default is used.

Boolean flags accept:
- Enabled: `ON`, `on`, `On`, `1`, `true`, `TRUE`, `True`, `yes`, `YES`, `Yes`
- Disabled: `OFF`, `off`, `Off`, `0`, `false`, `FALSE`, `False`, `no`, `NO`, `No`

Use the root [`Makefile`](Makefile) wrapper so `JELLIUM_BUILD`,
`JELLIUM_STATIC_SQLITE`, and `JELLIUM_STATIC_MPV` are translated consistently
for Cargo and the static media build:

```sh
make
make build JELLIUM_BUILD=Release
make build JELLIUM_BUILD=Release JELLIUM_STATIC_SQLITE=ON JELLIUM_STATIC_MPV=ON
```

> Why a `Makefile`? Cargo does not support `-D...` flags, does not allow a
> `build.rs` script to switch between debug and release profiles, and does not
> allow a crate's `build.rs` to set environment variables for dependency build
> scripts such as `libsqlite3-sys`. All `build.rs` variables listed below also
> work with direct `cargo build` calls. Run `make help` for the complete inline
> reference without leaving the terminal.

## Targets

| Target | Description |
| --- | --- |
| `all` (default) | Alias for `build`. |
| `build` | Compile Jellium. Builds `mpv-static` first when `JELLIUM_STATIC_MPV=ON`. |
| `mpv-static` | Build and install the static `FFmpeg`, `libass`, `libplacebo`, and `libmpv` stack from `third_party/` submodules into the active profile prefix (no-op when `JELLIUM_STATIC_MPV=OFF`). Uses `.jellium-mpv-stamp` to skip unchanged rebuilds. |
| `run` | Build and run Jellium. Forward runtime arguments after `--` with `RUN_ARGS`. |
| `check` | Run `cargo check` (builds `mpv-static` first when `ON`). |
| `test` | Run `cargo test` (builds `mpv-static` first when `ON`). |
| `clippy` | Run `cargo clippy --all-targets` (builds `mpv-static` first when `ON`). |
| `install` | Install the binary, scalable SVG icon, and `.desktop` entry. Invokes `make build` only if the binary does not exist yet so `sudo make install` after `make build` skips rebuilding as root. |
| `uninstall` | Remove the installed binary, icon, and `.desktop` entry. |
| `clean` | Run `cargo clean` (honoring `CARGO_FLAGS`). |
| `help` | Print the complete self-contained build flag and target reference. |

## Build Options

### Core wrapper options (`Makefile` + `scripts/build-mpv-static.sh`)

| Variable | Default | Allowed values | Description |
| --- | --- | --- | --- |
| `JELLIUM_BUILD` | `Debug` | `Debug`, `Release` (case-insensitive) | Controls the build profile for **both** Cargo and every static C/C++ dependency when `JELLIUM_STATIC_MPV=ON`. `Debug`: Cargo debug profile (no `--release`), FFmpeg `--enable-debug=3 --disable-optimizations --disable-stripping`, Meson (`libass`, `libplacebo`, `mpv`) `--buildtype=debug` (`-O0 -g`). `Release`: Cargo `--release`, FFmpeg `--disable-debug` (optimizations on), Meson `--buildtype=release` (`-O3`, no debug symbols). Debug and Release static prefixes live in separate directories so switching profiles preserves both caches. |
| `JELLIUM_STATIC_SQLITE` | `OFF` | `ON`, `OFF` (boolean) | When `OFF`, exports `LIBSQLITE3_SYS_USE_PKG_CONFIG=1` to link the system `libsqlite3` dynamically via `pkg-config`. When `ON`, unsets `LIBSQLITE3_SYS_USE_PKG_CONFIG` so `rusqlite`'s bundled SQLite is compiled and linked statically. |
| `JELLIUM_STATIC_MPV` | `OFF` | `ON`, `OFF` (boolean) | When `OFF`, links dynamically against the system `libmpv`. When `ON`, builds `FFmpeg` (`n8.1.4`), `libass` (`0.17.5`), `libplacebo` (`v7.387.0`), and `libmpv` (`v0.42.0`) statically from `third_party/` git submodules via `scripts/build-mpv-static.sh`, resolves `mpv.pc` with `pkg-config --libs --static mpv`, links archives inside `JELLIUM_MPV_PREFIX` statically, links `libstdc++` dynamically (required by `libplacebo`'s C++ `<charconv>`), and leaves system libraries dynamic. |

#### Static `mpv` requirements (`JELLIUM_STATIC_MPV=ON`)

- **Submodules:** `git submodule update --init --recursive --depth 1` (`libplacebo` includes nested `3rdparty/*` submodules).
- **Build tools:** `meson`, `ninja`, `pkg-config`, `python3`, `make`, a C/C++ compiler, and optionally `nasm` on `x86_64` (if `nasm` is missing, x86 assembly is disabled in FFmpeg and `libass` with a warning).
- **System development libraries (remain dynamic):** `gnutls`, `freetype2`, `fontconfig`, `fribidi`, `harfbuzz`, `zlib`, `bzip2`, `libdrm`, `libdisplay-info`, `libva` (`vaapi`), `alsa`, `libpulse`, `libpipewire-0.3`.
- **Auto-detected FFmpeg hardware decoding backends:**
  - `VAAPI`: enabled when `libdrm`, `libva`, and `libva-drm` are found via `pkg-config`.
  - `NVDEC`: enabled when `ffnvcodec` headers are found via `pkg-config` (`--enable-ffnvcodec --enable-nvdec`; CUDA/NVDEC drivers load via `dlopen` at runtime).
  - `Vulkan Video`: enabled when `vulkan >= 1.3.277` headers are found via `pkg-config` (`--enable-vulkan`; `libvulkan` loads via `dlopen` at runtime).
- **Disabled unused features in static builds:**
  - `FFmpeg`: `avdevice`, `encoders`, `muxers`, `devices`, `programs`, `doc`, `autodetect`.
  - `libass`: `test`, `compare`, `profile`, `fuzz`, `checkasm`, `libunibreak` (`fontconfig` enabled).
  - `libplacebo`: `vulkan`, `opengl`, `d3d11`, `glslang`, `shaderc`, `lcms`, `dovi`, `libdovi`, `demos`, `tests`, `bench`, `fuzz`, `unwind`, `xxhash`.
  - `mpv`: `cplayer`, `tests`, `build-date`, `manpage-build`, `html-build`, `pdf-build`, `libavdevice`, `gl`, `egl`, `plain-gl`, `vulkan`, `x11`, `wayland`, `gbm`, `vdpau`, `sixel`, `caca`, `d3d11`, `lua`, `javascript`, `cdda`, `dvbin`, `dvdnav`, `dvda`, `jpeg`, `x11-clipboard`, `libbluray`, `libarchive`, `vapoursynth`, `uchardet`, `rubberband`, `zimg`, `lcms2`, `shaderc`, `spirv-cross`, `openal`, `jack`, `oss-audio` (`alsa`/`pulse`/`pipewire` set to `auto`, `zlib` enabled, `drm`/`vaapi`/`vaapi-drm` follow VAAPI detection).

### Static `mpv` script and linking options (`scripts/build-mpv-static.sh`, `crates/mpv/build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_MPV_LIB` | `mpv` | Library name passed to `cargo:rustc-link-lib` (and checked as `lib<name>.a` when static). |
| `JELLIUM_MPV_PREFIX` | Native: `<repo>/<CARGO_TARGET_DIR>/mpv-static/<triple>/<profile>/prefix`<br>Cross: `<PKG_CONFIG_SYSROOT_DIR>/opt/jellium-mpv-static/<profile>` | On-disk prefix containing `lib/libmpv.a`, `lib/libplacebo.a`, `lib/libass.a`, `lib/libav*.a`, and `lib/pkgconfig/*.pc`. |
| `JELLIUM_MPV_INSTALL_PREFIX` | `/opt/jellium-mpv-static/<profile>` (cross only) | Sysroot-relative `--prefix` passed to FFmpeg and Meson when `PKG_CONFIG_SYSROOT_DIR` is set; installed with `DESTDIR=<PKG_CONFIG_SYSROOT_DIR>` so `pkgconf` resolves `-I`/`-L` paths without double-prefixing. |
| `JELLIUM_MPV_TRIPLE` | `--target` from `CARGO_FLAGS`, else host triple from `rustc -vV` | Target triple to build for. Supported: `x86_64-*`, `aarch64-*`, `powerpc64le-*`, `riscv64gc-*`, `riscv64-*`. |
| `JELLIUM_MPV_WORK_DIR` | `<CARGO_TARGET_DIR>/mpv-static/<triple>/<profile>` | Directory holding out-of-tree `ffmpeg-build`, `libass-build`, `libplacebo-build`, `mpv-build`, and generated `meson-cross.ini`. |
| `JELLIUM_MPV_JOBS` | Online CPU count (`getconf`/`nproc`, else `4`) | Parallel job count passed to `make -j` and `ninja -j`. |

### Build metadata (`crates/screens/build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_BUILD_COMMIT` | `git rev-parse --short HEAD` (or `unknown`) | Commit hash shown on **Settings → About**. |
| `JELLIUM_BUILD_DATE` | `date -u +%Y-%m-%d` (or `unknown`) | Build date shown on **Settings → About**. |
| `JELLIUM_BUILD_CHANNEL` | `Local build` | Build channel label shown on **Settings → About**. |
| `JELLIUM_CREDITS_FILE` | `CREDITS` | Path to the contributors file (relative paths resolve from the repo root). |
| `JELLIUM_CARGO_LOCK_FILE` | `Cargo.lock` | Path to `Cargo.lock` parsed for the Third-party libraries license dialog (relative paths resolve from the repo root). |

### Root crate (`build.rs` and `src/discord.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_DISCORD_CLIENT_ID` | `1585956317107851387` | Discord Rich Presence application ID baked in at compile time (can still be overridden at runtime via the same env var). |

### Icon registry (`crates/icons/build.rs`)

| Variable | Default | Description |
| --- | --- | --- |
| `JELLIUM_ICONS_DIR` | `assets/icons` | Directory containing icon pack folders (relative paths resolve from the repo root). |
| `JELLIUM_ICON_BASE_PACK` | `lucide` | Icon pack sorted first as the fallback base pack. |
| `JELLIUM_ICON_KIND` | `svg` | File extension matched when scanning icon pack directories. |

### Standard Make, Cargo, and install variables

| Variable | Default | Description |
| --- | --- | --- |
| `CARGO` | `cargo` | Cargo executable to invoke. |
| `CARGO_FLAGS` | *(empty)* | Extra arguments forwarded to Cargo (e.g. `--locked --target aarch64-unknown-linux-gnu`). |
| `CARGO_TARGET_DIR` | `target` | Cargo output directory; also used as the base for static `mpv` build and default prefix paths. |
| `RUN_ARGS` | *(empty)* | Runtime arguments forwarded after `--` by `make run`. |
| `PREFIX` | `/usr/local` | Base installation prefix for `install` and `uninstall`. |
| `BINDIR` | `$(PREFIX)/bin` | Destination directory for the `jellium` binary. |
| `DATADIR` | `$(PREFIX)/share` | Base shared data directory. |
| `ICONDIR` | `$(DATADIR)/icons/hicolor/scalable/apps` | Destination directory for `jellium.svg`. |
| `APPSDIR` | `$(DATADIR)/applications` | Destination directory for `jellium.desktop`. |
| `DESTDIR` | *(empty)* | Staging root prepended to install and uninstall paths (useful for RPM/DEB/distro packaging). |
| `INSTALL` | `install` | Install command used by `make install`. |
| `INSTALL_PROGRAM` | `$(INSTALL) -Dm0755` | Command used to install the `jellium` binary. |
| `INSTALL_DATA` | `$(INSTALL) -Dm0644` | Command used to install icon data files. |

### Cross-compilation and `pkg-config` variables

| Variable | Description |
| --- | --- |
| `PKG_CONFIG_SYSROOT_DIR` | When set, enables cross-compile mode in `scripts/build-mpv-static.sh`, generates `meson-cross.ini`, and installs static libraries via `DESTDIR=$(PKG_CONFIG_SYSROOT_DIR)`. |
| `PKG_CONFIG_LIBDIR` | Base `pkg-config` search path; the static prefix's `lib/pkgconfig` directory is prepended automatically. |
| `PKG_CONFIG_PATH` | Additional `pkg-config` search path (used when `PKG_CONFIG_LIBDIR` is unset). |
| `CC`, `CXX`, `CFLAGS`, `CXXFLAGS`, `AR`, `RANLIB`, `NM`, `STRIP` | Compiler and binutils overrides for FFmpeg and Meson. Target-suffixed variants matching Cargo conventions are checked first (`CC_<triple>`, `CXX_<triple>`, `CFLAGS_<triple>`, `CXXFLAGS_<triple>`, `AR_<triple>` with hyphens replaced by underscores, e.g. `CC_aarch64_unknown_linux_gnu`). When `AR_<triple>` ends in `-ar`, `RANLIB`, `NM`, and `STRIP` default to the same prefix. |

## Examples

Debug build (system SQLite and system `libmpv`):

```sh
make
```

Debug build including debug-mode static `FFmpeg`/`libass`/`libplacebo`/`libmpv`:

```sh
make build JELLIUM_BUILD=Debug JELLIUM_STATIC_MPV=ON
```

Run with runtime arguments:

```sh
make run JELLIUM_BUILD=Release RUN_ARGS="--help"
```

Fully portable release build with static SQLite, static `mpv`, and explicit metadata:

```sh
git submodule update --init --recursive --depth 1
make build \
  JELLIUM_BUILD=Release \
  JELLIUM_STATIC_SQLITE=ON \
  JELLIUM_STATIC_MPV=ON \
  JELLIUM_BUILD_COMMIT="$(git rev-parse --short HEAD)" \
  JELLIUM_BUILD_DATE="$(date -u +%Y-%m-%d)" \
  JELLIUM_BUILD_CHANNEL="Official release" \
  CARGO_FLAGS="--locked"
```

Release build linking the system `libsqlite3` and `libmpv` (defaults):

```sh
make build JELLIUM_BUILD=Release CARGO_FLAGS="--locked"
```

System-wide install (avoids rebuilding as root):

```sh
make build JELLIUM_BUILD=Release
sudo make install JELLIUM_BUILD=Release
```

Per-user release install without `sudo`:

```sh
make install JELLIUM_BUILD=Release PREFIX="$HOME/.local"
```

Staged package install:

```sh
make install JELLIUM_BUILD=Release PREFIX=/usr DESTDIR=/tmp/pkgroot
```
