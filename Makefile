# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>

# Thin wrapper around Cargo that exposes JELLIUM_BUILD, JELLIUM_STATIC_SQLITE,
# and JELLIUM_STATIC_MPV alongside all other JELLIUM_* environment variables
# read by build.rs scripts. See BUILDING.md for the full list of options.

CARGO ?= cargo
CARGO_FLAGS ?=

_JELLIUM_BUILD_RAW := $(if $(strip $(JELLIUM_BUILD)),$(strip $(JELLIUM_BUILD)),Debug)
ifneq ($(words $(_JELLIUM_BUILD_RAW)),1)
  $(error Invalid JELLIUM_BUILD='$(_JELLIUM_BUILD_RAW)' (expected Debug or Release))
endif
ifeq ($(filter Debug debug DEBUG,$(_JELLIUM_BUILD_RAW)),$(_JELLIUM_BUILD_RAW))
  _PROFILE_FLAG :=
else ifeq ($(filter Release release RELEASE,$(_JELLIUM_BUILD_RAW)),$(_JELLIUM_BUILD_RAW))
  _PROFILE_FLAG := --release
else
  $(error Invalid JELLIUM_BUILD='$(_JELLIUM_BUILD_RAW)' (expected Debug or Release))
endif

_JELLIUM_STATIC_SQLITE_RAW := $(if $(strip $(JELLIUM_STATIC_SQLITE)),$(strip $(JELLIUM_STATIC_SQLITE)),ON)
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
ifeq ($(filter ON on On 1 true TRUE True yes YES Yes,$(_JELLIUM_STATIC_MPV_RAW)),$(_JELLIUM_STATIC_MPV_RAW))
  $(error JELLIUM_STATIC_MPV=ON is not supported yet)
else ifneq ($(filter OFF off Off 0 false FALSE False no NO No,$(_JELLIUM_STATIC_MPV_RAW)),$(_JELLIUM_STATIC_MPV_RAW))
  $(error Invalid JELLIUM_STATIC_MPV='$(_JELLIUM_STATIC_MPV_RAW)' (expected ON or OFF))
endif

.PHONY: all build check test clean

all: build

build:
	$(_SQLITE_ENV) $(CARGO) build $(_PROFILE_FLAG) $(CARGO_FLAGS)

check:
	$(_SQLITE_ENV) $(CARGO) check $(_PROFILE_FLAG) $(CARGO_FLAGS)

test:
	$(_SQLITE_ENV) $(CARGO) test $(_PROFILE_FLAG) $(CARGO_FLAGS)

clean:
	$(CARGO) clean $(CARGO_FLAGS)
