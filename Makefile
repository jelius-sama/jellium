# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>

# Thin wrapper around Cargo that exposes JELLIUM_BUILD, JELLIUM_STATIC_SQLITE,
# and JELLIUM_STATIC_MPV alongside all other JELLIUM_* environment variables.
# Run `make help` for the complete list of targets, flags, and variables.

CARGO ?= cargo
CARGO_FLAGS ?=
RUN_ARGS ?=

PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
ICONDIR ?= $(DATADIR)/icons/hicolor/scalable/apps
APPSDIR ?= $(DATADIR)/applications
DESTDIR ?=

INSTALL ?= install
INSTALL_PROGRAM ?= $(INSTALL) -Dm0755
INSTALL_DATA ?= $(INSTALL) -Dm0644

_JELLIUM_BUILD_RAW := $(if $(strip $(JELLIUM_BUILD)),$(strip $(JELLIUM_BUILD)),Debug)
ifneq ($(words $(_JELLIUM_BUILD_RAW)),1)
  $(error Invalid JELLIUM_BUILD='$(_JELLIUM_BUILD_RAW)' (expected Debug or Release))
endif
ifeq ($(filter Debug debug DEBUG,$(_JELLIUM_BUILD_RAW)),$(_JELLIUM_BUILD_RAW))
  _JELLIUM_BUILD_CANON := Debug
  _PROFILE_FLAG :=
  _PROFILE_DIR := debug
else ifeq ($(filter Release release RELEASE,$(_JELLIUM_BUILD_RAW)),$(_JELLIUM_BUILD_RAW))
  _JELLIUM_BUILD_CANON := Release
  _PROFILE_FLAG := --release
  _PROFILE_DIR := release
else
  $(error Invalid JELLIUM_BUILD='$(_JELLIUM_BUILD_RAW)' (expected Debug or Release))
endif

_JELLIUM_STATIC_SQLITE_RAW := $(if $(strip $(JELLIUM_STATIC_SQLITE)),$(strip $(JELLIUM_STATIC_SQLITE)),OFF)
ifneq ($(words $(_JELLIUM_STATIC_SQLITE_RAW)),1)
  $(error Invalid JELLIUM_STATIC_SQLITE='$(_JELLIUM_STATIC_SQLITE_RAW)' (expected ON or OFF))
endif
ifeq ($(filter ON on On 1 true TRUE True yes YES Yes,$(_JELLIUM_STATIC_SQLITE_RAW)),$(_JELLIUM_STATIC_SQLITE_RAW))
  _SQLITE_ENV := env -u LIBSQLITE3_SYS_USE_PKG_CONFIG
else ifeq ($(filter OFF off Off 0 false FALSE False no NO No,$(_JELLIUM_STATIC_SQLITE_RAW)),$(_JELLIUM_STATIC_SQLITE_RAW))
  _SQLITE_ENV := env LIBSQLITE3_SYS_USE_PKG_CONFIG=1
else
  $(error Invalid JELLIUM_STATIC_SQLITE='$(_JELLIUM_STATIC_SQLITE_RAW)' (expected ON or OFF))
endif

_JELLIUM_STATIC_MPV_RAW := $(if $(strip $(JELLIUM_STATIC_MPV)),$(strip $(JELLIUM_STATIC_MPV)),OFF)
ifneq ($(words $(_JELLIUM_STATIC_MPV_RAW)),1)
  $(error Invalid JELLIUM_STATIC_MPV='$(_JELLIUM_STATIC_MPV_RAW)' (expected ON or OFF))
endif
_TARGET_DIR := $(if $(strip $(CARGO_TARGET_DIR)),$(strip $(CARGO_TARGET_DIR)),target)
ifeq ($(filter ON on On 1 true TRUE True yes YES Yes,$(_JELLIUM_STATIC_MPV_RAW)),$(_JELLIUM_STATIC_MPV_RAW))
  _MPV_STATIC_ENABLED := 1
  _MPV_TRIPLE := $(shell printf '%s\n' '$(CARGO_FLAGS)' | awk '{for (i=1;i<=NF;i++) if ($$i=="--target" && i<NF) {print $$(i+1); exit} else if ($$i ~ /^--target=/) {sub(/^--target=/,"",$$i); print $$i; exit}}')
  ifeq ($(strip $(_MPV_TRIPLE)),)
    _MPV_TRIPLE := $(shell rustc -vV 2>/dev/null | awk '/^host:/{print $$2}')
  endif
  ifneq ($(strip $(PKG_CONFIG_SYSROOT_DIR)),)
    _MPV_EFFECTIVE_PREFIX := $(strip $(PKG_CONFIG_SYSROOT_DIR))/opt/jellium-mpv-static/$(_PROFILE_DIR)
  else ifneq ($(strip $(JELLIUM_MPV_PREFIX)),)
    _MPV_EFFECTIVE_PREFIX := $(strip $(JELLIUM_MPV_PREFIX))
  else
    _MPV_EFFECTIVE_PREFIX := $(CURDIR)/$(_TARGET_DIR)/mpv-static/$(_MPV_TRIPLE)/$(_PROFILE_DIR)/prefix
  endif
  _MPV_ENV := JELLIUM_STATIC_MPV=ON JELLIUM_MPV_PREFIX="$(_MPV_EFFECTIVE_PREFIX)"
else ifeq ($(filter OFF off Off 0 false FALSE False no NO No,$(_JELLIUM_STATIC_MPV_RAW)),$(_JELLIUM_STATIC_MPV_RAW))
  _MPV_STATIC_ENABLED := 0
  _MPV_ENV := JELLIUM_STATIC_MPV=OFF
else
  $(error Invalid JELLIUM_STATIC_MPV='$(_JELLIUM_STATIC_MPV_RAW)' (expected ON or OFF))
endif

_BIN_PATH := $(_TARGET_DIR)/$(_PROFILE_DIR)/jellium
_RUN_SEP := $(if $(strip $(RUN_ARGS)),-- $(RUN_ARGS),)

define _HELP_TEXT
Jellium Makefile — build, test, install, and configure Jellium
================================================================

All flags accept whitespace-trimmed values; unset or empty values fall back to
their defaults. Boolean flags accept: ON/on/On/1/true/TRUE/True/yes/YES/Yes
and OFF/off/Off/0/false/FALSE/False/no/NO/No.

TARGETS
-------
  all (default)  Alias for `build`.
  build          Compile Jellium. When JELLIUM_STATIC_MPV=ON, builds the static
                 media stack (`mpv-static`) first.
  mpv-static     Build and install the static FFmpeg, libass, libplacebo, and
                 libmpv stack from third_party/ submodules into the active
                 profile prefix (no-op when JELLIUM_STATIC_MPV=OFF). Uses a
                 stamp file (.jellium-mpv-stamp) to skip unchanged rebuilds.
  run            Build and run Jellium. Extra runtime arguments are passed
                 after `--` via RUN_ARGS.
  check          Run `cargo check` (builds `mpv-static` first when ON).
  test           Run `cargo test` (builds `mpv-static` first when ON).
  clippy         Run `cargo clippy --all-targets` (builds `mpv-static` first
                 when ON).
  install        Install the built binary, scalable SVG icon, and .desktop
                 entry. If the binary does not exist yet, invokes `make build`
                 first; running `sudo make install` after `make build` skips
                 rebuilding as root.
  uninstall      Remove the installed binary, icon, and .desktop entry.
  clean          Run `cargo clean` (honoring CARGO_FLAGS).
  help           Show this help text and exit.

CORE BUILD OPTIONS (Makefile + scripts/build-mpv-static.sh)
-----------------------------------------------------------
  JELLIUM_BUILD          Default: Debug
                         Allowed: Debug, Release (case-insensitive)
                         Controls the build profile for BOTH Cargo and every
                         static C/C++ dependency when JELLIUM_STATIC_MPV=ON:
                           - Debug:   Cargo debug profile (no --release);
                                      FFmpeg --enable-debug=3
                                             --disable-optimizations
                                             --disable-stripping;
                                      Meson (libass, libplacebo, mpv)
                                             --buildtype=debug (-O0 -g).
                           - Release: Cargo --release profile;
                                      FFmpeg --disable-debug (optimizations on);
                                      Meson --buildtype=release (-O3, no -g).
                         Debug and Release static prefixes are stored in
                         separate directories so switching profiles does not
                         overwrite the other cache.

  JELLIUM_STATIC_SQLITE  Default: OFF
                         Allowed: ON, OFF (boolean)
                         - OFF: exports LIBSQLITE3_SYS_USE_PKG_CONFIG=1 so
                                libsqlite3-sys links dynamically against the
                                system libsqlite3 via pkg-config.
                         - ON:  unsets LIBSQLITE3_SYS_USE_PKG_CONFIG so
                                rusqlite's bundled SQLite is compiled and
                                linked statically.

  JELLIUM_STATIC_MPV     Default: OFF
                         Allowed: ON, OFF (boolean)
                         - OFF: links dynamically against the system libmpv.
                         - ON:  builds FFmpeg (n8.1.4), libass (0.17.5),
                                libplacebo (v7.387.0), and libmpv (v0.42.0)
                                statically from third_party/ git submodules
                                using scripts/build-mpv-static.sh, then queries
                                mpv.pc with `pkg-config --libs --static mpv`,
                                linking archives inside JELLIUM_MPV_PREFIX
                                statically, linking libstdc++ dynamically (used
                                by libplacebo <charconv>), and leaving system
                                libraries dynamic.
                         Requirements for JELLIUM_STATIC_MPV=ON:
                           - Submodules: git submodule update --init
                                         --recursive --depth 1
                           - Tools: meson, ninja, pkg-config, python3, make,
                                    C/C++ compiler, and optionally nasm on
                                    x86_64 (without nasm, x86 asm is disabled
                                    in FFmpeg and libass with a warning).
                           - System dev libs (stay dynamic):
                               gnutls, freetype2, fontconfig, fribidi,
                               harfbuzz, zlib, bzip2, libdrm, libdisplay-info,
                               libva (vaapi), alsa, libpulse, libpipewire-0.3.
                         Auto-detected FFmpeg hardware decoding backends:
                           - VAAPI:        enabled when libdrm, libva, and
                                           libva-drm are found via pkg-config.
                           - NVDEC:        enabled when ffnvcodec headers are
                                           found via pkg-config (CUDA/NVDEC
                                           drivers are loaded via dlopen).
                           - Vulkan Video: enabled when vulkan >= 1.3.277
                                           headers are found via pkg-config
                                           (libvulkan is loaded via dlopen).
                         Disabled unused features in static builds:
                           - FFmpeg: avdevice, encoders, muxers, devices,
                                     programs, docs, autodetect.
                           - libass: test, compare, profile, fuzz, checkasm,
                                     libunibreak (fontconfig enabled).
                           - libplacebo: vulkan, opengl, d3d11, glslang,
                                         shaderc, lcms, dovi, libdovi, demos,
                                         tests, bench, fuzz, unwind, xxhash.
                           - mpv: cplayer, tests, build-date, man/html/pdf,
                                  libavdevice, gl, egl, plain-gl, vulkan, x11,
                                  wayland, gbm, vdpau, sixel, caca, d3d11, lua,
                                  javascript, cdda, dvbin, dvdnav, dvda, jpeg,
                                  x11-clipboard, libbluray, libarchive,
                                  vapoursynth, uchardet, rubberband, zimg,
                                  lcms2, shaderc, spirv-cross, openal, jack,
                                  oss-audio (alsa/pulse/pipewire auto, zlib on,
                                  drm/vaapi/vaapi-drm follow VAAPI detection).

STATIC MPV SCRIPT & LINKING OPTIONS (scripts/build-mpv-static.sh, mpv/build.rs)
-------------------------------------------------------------------------------
  JELLIUM_MPV_LIB             Default: mpv
                              Library name passed to cargo:rustc-link-lib
                              (and checked as lib<name>.a when static).

  JELLIUM_MPV_PREFIX          Default (native):
                                $$(CURDIR)/target/mpv-static/<triple>/<profile>/prefix
                              Default (cross, when PKG_CONFIG_SYSROOT_DIR set):
                                $$(PKG_CONFIG_SYSROOT_DIR)/opt/jellium-mpv-static/<profile>
                              On-disk prefix containing lib/libmpv.a,
                              lib/libplacebo.a, lib/libass.a, lib/libav*.a,
                              and lib/pkgconfig/*.pc.

  JELLIUM_MPV_INSTALL_PREFIX  Default (cross only): /opt/jellium-mpv-static/<profile>
                              Sysroot-relative --prefix passed to FFmpeg/Meson
                              when PKG_CONFIG_SYSROOT_DIR is set; installed
                              with DESTDIR=$$(PKG_CONFIG_SYSROOT_DIR) so pkgconf
                              resolves -I/-L paths without double-prefixing.

  JELLIUM_MPV_TRIPLE          Default: extracted from --target in CARGO_FLAGS,
                              otherwise host triple from `rustc -vV`.
                              Supported: x86_64-*, aarch64-*, powerpc64le-*,
                              riscv64gc-*, riscv64-*.

  JELLIUM_MPV_WORK_DIR        Default: <CARGO_TARGET_DIR>/mpv-static/<triple>/<profile>
                              Directory holding out-of-tree ffmpeg-build,
                              libass-build, libplacebo-build, mpv-build, and
                              generated meson-cross.ini.

  JELLIUM_MPV_JOBS            Default: online CPU count (getconf/nproc, else 4)
                              Parallel job count passed to make -j and ninja -j.

BUILD METADATA OPTIONS (crates/screens/build.rs)
------------------------------------------------
  JELLIUM_BUILD_COMMIT        Default: `git rev-parse --short HEAD` (or unknown)
                              Commit hash displayed on Settings > About.
  JELLIUM_BUILD_DATE          Default: `date -u +%Y-%m-%d` (or unknown)
                              Build date displayed on Settings > About.
  JELLIUM_BUILD_CHANNEL       Default: Local build
                              Channel label displayed on Settings > About.
  JELLIUM_CREDITS_FILE        Default: CREDITS
                              Path to the contributors file (relative paths
                              resolve from the repository root).
  JELLIUM_CARGO_LOCK_FILE     Default: Cargo.lock
                              Path to Cargo.lock parsed for the Third-party
                              libraries license dialog (relative to repo root).

ROOT CRATE OPTION (build.rs + src/discord.rs)
---------------------------------------------
  JELLIUM_DISCORD_CLIENT_ID   Default: 1585956317107851387
                              Discord Rich Presence application ID baked in at
                              compile time (can also be overridden at runtime
                              via the same environment variable).

ICON REGISTRY OPTIONS (crates/icons/build.rs)
---------------------------------------------
  JELLIUM_ICONS_DIR           Default: assets/icons
                              Directory containing icon pack folders (relative
                              paths resolve from the repository root).
  JELLIUM_ICON_BASE_PACK      Default: lucide
                              Icon pack sorted first as the fallback base pack.
  JELLIUM_ICON_KIND           Default: svg
                              File extension matched when scanning icon packs.

STANDARD MAKE, CARGO, AND INSTALL VARIABLES
-------------------------------------------
  CARGO                       Default: cargo
                              Cargo executable to invoke.
  CARGO_FLAGS                 Default: (empty)
                              Extra arguments forwarded to Cargo (e.g.
                              --locked --target aarch64-unknown-linux-gnu).
  CARGO_TARGET_DIR            Default: target
                              Cargo output directory; also used as the base
                              for static mpv build and default prefix paths.
  RUN_ARGS                    Default: (empty)
                              Arguments forwarded after `--` by `make run`.
  PREFIX                      Default: /usr/local
                              Base installation prefix for install/uninstall.
  BINDIR                      Default: $$(PREFIX)/bin
                              Destination directory for the jellium binary.
  DATADIR                     Default: $$(PREFIX)/share
                              Base shared data directory.
  ICONDIR                     Default: $$(DATADIR)/icons/hicolor/scalable/apps
                              Destination directory for jellium.svg.
  APPSDIR                     Default: $$(DATADIR)/applications
                              Destination directory for jellium.desktop.
  DESTDIR                     Default: (empty)
                              Staging root prepended to install/uninstall paths
                              (useful for RPM/DEB/distro packaging).
  INSTALL                     Default: install
  INSTALL_PROGRAM             Default: $$(INSTALL) -Dm0755
  INSTALL_DATA                Default: $$(INSTALL) -Dm0644

CROSS-COMPILATION & PKG-CONFIG VARIABLES
----------------------------------------
  PKG_CONFIG_SYSROOT_DIR      When set, enables cross-compile mode in
                              scripts/build-mpv-static.sh, generates
                              meson-cross.ini, and installs static libs via
                              DESTDIR=$$(PKG_CONFIG_SYSROOT_DIR).
  PKG_CONFIG_LIBDIR           Base pkg-config search path; static prefix
                              lib/pkgconfig is prepended automatically.
  PKG_CONFIG_PATH             Additional pkg-config search path (used when
                              PKG_CONFIG_LIBDIR is unset).
  CC, CXX, CFLAGS, CXXFLAGS,  Compiler/binutils overrides for FFmpeg and Meson.
  AR, RANLIB, NM, STRIP       Target-suffixed variants matching Cargo conventions
                              are checked first: CC_<triple>, CXX_<triple>,
                              CFLAGS_<triple>, CXXFLAGS_<triple>, AR_<triple>
                              (with hyphens replaced by underscores, e.g.
                              CC_aarch64_unknown_linux_gnu). When AR_<triple>
                              ends in -ar, RANLIB/NM/STRIP default to the same
                              prefix.

EXAMPLES
--------
  # Debug build (system SQLite and system libmpv)
  make

  # Debug build including debug-mode static FFmpeg/libass/libplacebo/libmpv
  make build JELLIUM_BUILD=Debug JELLIUM_STATIC_MPV=ON

  # Run with runtime arguments
  make run JELLIUM_BUILD=Release RUN_ARGS="--help"

  # Fully portable release build (static SQLite + static mpv + metadata)
  git submodule update --init --recursive --depth 1
  make build \\
    JELLIUM_BUILD=Release \\
    JELLIUM_STATIC_SQLITE=ON \\
    JELLIUM_STATIC_MPV=ON \\
    JELLIUM_BUILD_COMMIT="$$(git rev-parse --short HEAD)" \\
    JELLIUM_BUILD_DATE="$$(date -u +%Y-%m-%d)" \\
    JELLIUM_BUILD_CHANNEL="Official release" \\
    CARGO_FLAGS="--locked"

  # System-wide install (avoids rebuilding as root)
  make build JELLIUM_BUILD=Release
  sudo make install JELLIUM_BUILD=Release

  # Per-user install without sudo
  make install JELLIUM_BUILD=Release PREFIX="$$HOME/.local"

  # Staged package install
  make install JELLIUM_BUILD=Release PREFIX=/usr DESTDIR=/tmp/pkgroot
endef
export _HELP_TEXT

.PHONY: all mpv-static build run check test clippy install uninstall clean help

all: build

mpv-static:
ifeq ($(_MPV_STATIC_ENABLED),1)
	JELLIUM_BUILD="$(_JELLIUM_BUILD_CANON)" \
	JELLIUM_MPV_TRIPLE="$(_MPV_TRIPLE)" \
	JELLIUM_MPV_PREFIX="$(_MPV_EFFECTIVE_PREFIX)" \
	./scripts/build-mpv-static.sh
endif

build: mpv-static
	$(_SQLITE_ENV) $(_MPV_ENV) $(CARGO) build $(_PROFILE_FLAG) $(CARGO_FLAGS)

run: mpv-static
	$(_SQLITE_ENV) $(_MPV_ENV) $(CARGO) run $(_PROFILE_FLAG) $(CARGO_FLAGS) $(_RUN_SEP)

check: mpv-static
	$(_SQLITE_ENV) $(_MPV_ENV) $(CARGO) check $(_PROFILE_FLAG) $(CARGO_FLAGS)

test: mpv-static
	$(_SQLITE_ENV) $(_MPV_ENV) $(CARGO) test $(_PROFILE_FLAG) $(CARGO_FLAGS)

clippy: mpv-static
	$(_SQLITE_ENV) $(_MPV_ENV) $(CARGO) clippy $(_PROFILE_FLAG) $(CARGO_FLAGS) --all-targets

install:
	@test -x "$(_BIN_PATH)" || $(MAKE) build
	$(INSTALL_PROGRAM) "$(_BIN_PATH)" "$(DESTDIR)$(BINDIR)/jellium"
	$(INSTALL_DATA) "assets/branding/icon.svg" "$(DESTDIR)$(ICONDIR)/jellium.svg"
	$(INSTALL) -d "$(DESTDIR)$(APPSDIR)"
	printf '%s\n' \
		'[Desktop Entry]' \
		'Type=Application' \
		'Name=Jellium' \
		'GenericName=Jellyfin Media Client' \
		'Comment=Native Jellyfin media client built with Rust and GPUI' \
		'Exec=jellium' \
		'Icon=jellium' \
		'Terminal=false' \
		'Categories=AudioVideo;Video;Player;' \
		'Keywords=jellyfin;media;video;movies;shows;streaming;' \
		'StartupNotify=true' \
		'StartupWMClass=jellium' \
		> "$(DESTDIR)$(APPSDIR)/jellium.desktop"
	chmod 0644 "$(DESTDIR)$(APPSDIR)/jellium.desktop"

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/jellium"
	rm -f "$(DESTDIR)$(ICONDIR)/jellium.svg"
	rm -f "$(DESTDIR)$(APPSDIR)/jellium.desktop"

clean:
	$(CARGO) clean $(CARGO_FLAGS)

help:
	@printf '%s\n' "$$_HELP_TEXT" | sed 's/\\\\/\\/g'
