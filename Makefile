# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>

# Thin wrapper around Cargo that exposes JELLIUM_BUILD, JELLIUM_STATIC_SQLITE,
# and JELLIUM_STATIC_MPV alongside all other JELLIUM_* environment variables
# read by build.rs scripts. See BUILDING.md for the full list of options.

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
  _PROFILE_FLAG :=
  _PROFILE_DIR := debug
else ifeq ($(filter Release release RELEASE,$(_JELLIUM_BUILD_RAW)),$(_JELLIUM_BUILD_RAW))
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
    _MPV_EFFECTIVE_PREFIX := $(strip $(PKG_CONFIG_SYSROOT_DIR))/opt/jellium-mpv-static
  else ifneq ($(strip $(JELLIUM_MPV_PREFIX)),)
    _MPV_EFFECTIVE_PREFIX := $(strip $(JELLIUM_MPV_PREFIX))
  else
    _MPV_EFFECTIVE_PREFIX := $(CURDIR)/$(_TARGET_DIR)/mpv-static/$(_MPV_TRIPLE)/prefix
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

.PHONY: all mpv-static build run check test clippy install uninstall clean

all: build

mpv-static:
ifeq ($(_MPV_STATIC_ENABLED),1)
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
