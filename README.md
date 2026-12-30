<div align="center">
  <img src="assets/branding/icon.svg" width="96" alt="Jellium">
</div>

# Jellium

A native Jellyfin client for Linux built with Rust,
[GPUI](https://github.com/sonorahq/gpui), and `libmpv` — drawn directly on the
GPU, built to feel like a real desktop program.

> Jellium is an independent, third-party client and is not affiliated with,
> endorsed by, or sponsored by the Jellyfin project.

## Features

- **Accounts and server admin:** sign in to multiple Jellyfin servers, label
  and switch saved sessions, manage your profile and devices, and — if your
  account has `Policy.IsAdministrator` — handle the dashboard, active streams,
  users, libraries, tasks, activity log, and API keys right from the app.
- **Library browsing and search:** Home, Movies, Shows, Favorites, Recents,
  Playlists, and scoped Media libraries with fluid card grids, watch progress
  bars, persistent filters, a context-scoped search palette (`/` or `Ctrl+K`),
  and a full Search page (`Tab`).
- **Native `libmpv` player:** full-window playback with smart queues, resume
  rewind buffer, intro/outro skipping (server segments, falling back to `mpv`
  chapters on direct play), trickplay hover previews, audio/subtitle switching,
  stats overlay, and progress reporting.
- **Responsive UI and theming:** frosted menus and glass dialogs, layouts that
  adapt down to narrow windows, Catppuccin Mocha/Latte or live XDG portal
  System theme, Reduce motion, optional Vim-style `h/j/k/l` navigation, and
  mouse-wheel momentum.
- **Desktop integration:** MPRIS2 media controls, Discord Rich Presence (with
  reachability-gated episode/movie thumbnails), real-time Jellyfin WebSocket
  notifications with clickable actions, and sharded rotating logs.
- **Zero telemetry:** it talks to your Jellyfin server and nothing else.

Screenshots and the full walkthrough live on the
[wiki](https://git.jelius.dev/jelius-sama/jellium/wiki).

## Roadmap

Planned work and upcoming milestones live in [`ROADMAP.md`](ROADMAP.md).

## Installation

Pick the route that matches your machine.

### Fedora 44 and 45 (`aarch64`)

There's a package repo called `kazuma`:

```sh
sudo dnf install https://package.jelius.dev/setup-kazuma.rpm
sudo dnf install jellium
```

That's the whole thing. Updates arrive through `dnf` like everything else.

### Fedora 44 and 45 (`amd64`) and other Linux distributions

Prebuilt tarballs live on the
[Releases](https://git.jelius.dev/jelius-sama/jellium/releases) page for
`linux/amd64`, `linux/aarch64`, `linux/ppc64le`, and `linux/riscv64`.

> The tarballs are built on **Fedora 43** against `glibc` (SQLite, `FFmpeg`,
> `libass`, `libplacebo`, and `libmpv` are bundled statically; Vulkan, EGL,
> Wayland, NVDEC, and Vulkan Video are loaded at runtime with `dlopen`).
> On `musl` systems (like Alpine), older `glibc`, or distros with different
> library SONAMEs, the tarball won't run — [build from source](#building)
> instead. It's not scary.

#### 1. Install runtime dependencies

**Fedora (`amd64` / `ppc64le` / `riscv64` tarball):**

```sh
sudo dnf install -y \
  libxcb \
  freetype \
  fontconfig \
  fribidi \
  harfbuzz \
  gnutls \
  libdrm \
  libdisplay-info \
  libva \
  alsa-lib \
  pulseaudio-libs \
  pipewire-libs \
  libxkbcommon \
  libxkbcommon-x11 \
  vulkan-loader \
  libwayland-client
```

**Ubuntu / Debian:**

```sh
sudo apt update && sudo apt install -y \
  libxcb1 \
  libfreetype6 \
  libfontconfig1 \
  libfribidi0 \
  libharfbuzz0b \
  libgnutls30t64 \
  libdrm2 \
  libdisplay-info2 \
  libva2 \
  libva-drm2 \
  libasound2t64 \
  libpulse0 \
  libpipewire-0.3-0t64 \
  libxkbcommon0 \
  libxkbcommon-x11-0 \
  libvulkan1 \
  libwayland-client0
```

**Arch Linux:**

```sh
sudo pacman -Syu --noconfirm \
  libxcb \
  freetype2 \
  fontconfig \
  fribidi \
  harfbuzz \
  gnutls \
  libdrm \
  libdisplay-info \
  libva \
  alsa-lib \
  libpulse \
  libpipewire \
  libxkbcommon \
  libxkbcommon-x11 \
  vulkan-icd-loader \
  wayland
```

**openSUSE Tumbleweed:**

```sh
sudo zypper install -y \
  libxcb1 \
  libfreetype6 \
  libfontconfig1 \
  libfribidi0 \
  libharfbuzz0 \
  libgnutls30 \
  libdrm2 \
  libdisplay-info2 \
  libva2 \
  libva-drm2 \
  libasound2 \
  libpulse0 \
  libpipewire-0_3-0 \
  libxkbcommon0 \
  libxkbcommon-x11-0 \
  libvulkan1 \
  libwayland-client0
```

**Void Linux (glibc):**

```sh
sudo xbps-install -S \
  libxcb \
  freetype \
  fontconfig \
  fribidi \
  harfbuzz \
  gnutls \
  libdrm \
  libdisplay-info \
  libva \
  alsa-lib \
  pulseaudio-libs \
  pipewire \
  libxkbcommon \
  libxkbcommon-x11 \
  vulkan-loader \
  wayland
```

**Gentoo:**

```sh
sudo emerge --ask \
  x11-libs/libxcb \
  media-libs/freetype \
  media-libs/fontconfig \
  dev-libs/fribidi \
  media-libs/harfbuzz \
  net-libs/gnutls \
  x11-libs/libdrm \
  media-libs/libdisplay-info \
  media-libs/libva \
  media-libs/alsa-lib \
  media-libs/libpulse \
  media-video/pipewire \
  x11-libs/libxkbcommon \
  media-libs/vulkan-loader \
  dev-libs/wayland
```

#### 2. Download and install the tarball

Set `VERSION` and `ARCH` (`amd64`, `aarch64`, `ppc64le`, or `riscv64`) to the
release you want:

```sh
VERSION="v0.2.3"
ARCH="amd64"

curl -fLO "https://git.jelius.dev/jelius-sama/jellium/releases/download/${VERSION}/jellium-${VERSION}-linux-${ARCH}.tar.gz"
tar -xzf "jellium-${VERSION}-linux-${ARCH}.tar.gz"

sudo install -Dm0755 "jellium-${VERSION}-linux-${ARCH}/jellium" /usr/local/bin/jellium
sudo install -d /usr/local/share/icons/hicolor/scalable/apps /usr/local/share/applications
sudo curl -fsSL \
  "https://git.jelius.dev/jelius-sama/jellium/raw/branch/main/assets/branding/icon.svg" \
  -o /usr/local/share/icons/hicolor/scalable/apps/jellium.svg
```

No `sudo` wanted? Do a per-user install instead: put the binary at
`~/.local/bin/jellium` and the icon at
`~/.local/share/icons/hicolor/scalable/apps/jellium.svg`, and make sure
`~/.local/bin` is on your `PATH`.

#### 3. Create the desktop entry

So it shows up in your launcher:

```sh
sudo tee /usr/local/share/applications/jellium.desktop > /dev/null << 'EOF'
[Desktop Entry]
Type=Application
Name=Jellium
GenericName=Jellyfin Media Client
Comment=Native Jellyfin media client built with Rust and GPUI
Exec=jellium
Icon=jellium
Terminal=false
Categories=AudioVideo;Video;Player;
Keywords=jellyfin;media;video;movies;shows;streaming;
StartupNotify=true
StartupWMClass=jellium
EOF
```

Per-user version: write the same file to
`~/.local/share/applications/jellium.desktop`.

#### 4. Refresh the desktop database (maybe)

Some setups (Hyprland with a launcher that rescans on its own, for one) pick
the entry up instantly. If Jellium doesn't appear:

```sh
sudo update-desktop-database /usr/local/share/applications
sudo gtk-update-icon-cache -f /usr/local/share/icons/hicolor
```

Per-user: `update-desktop-database ~/.local/share/applications`.

## Building

For when the tarball doesn't suit you (`musl`, older `glibc`, different
SONAMEs), or when you want to hack on it.

You need:

- **Rust 1.100 or newer.** [rustup](https://rustup.rs) is the easy way — the
  project uses edition 2024.
- **A C toolchain.** The repo's `.cargo/config.toml` links with `clang` and
  `mold`, so install those.
- **`libmpv` dev headers and runtime library** (default `JELLIUM_STATIC_MPV=OFF`):
  `mpv-libs-devel` on Fedora or `libmpv-dev` on Debian/Ubuntu. Pass
  `JELLIUM_STATIC_MPV=ON` (with `git submodule update --init --recursive --depth 1`,
  `meson`, and `ninja`) to build `FFmpeg`, `libass`, `libplacebo`, and `libmpv`
  statically instead.
- **SQLite dev headers** (default `JELLIUM_STATIC_SQLITE=OFF`): `sqlite-devel`
  on Fedora or `libsqlite3-dev` on Debian/Ubuntu. Pass
  `JELLIUM_STATIC_SQLITE=ON` to bundle SQLite statically instead.
- **GNU `make`** build system used by the project.
- **A Linux session** on Wayland or X11, with a GPU that has working Vulkan
  drivers.

```sh
git clone https://git.jelius.dev/jelius-sama/jellium
cd jellium

make run \
  JELLIUM_BUILD=Release 
```

To build and install system-wide (default `PREFIX=/usr/local`):

```sh
make build \
  JELLIUM_BUILD=Release

sudo make install \
  JELLIUM_BUILD=Release
```

Or per-user without `sudo`:

```sh
make install \
  PREFIX="$HOME/.local" \
  JELLIUM_BUILD=Release
```

First build takes a while (it's a big dependency tree). Go grab a drink.

See [`BUILDING.md`](BUILDING.md) for all `JELLIUM_*` build variables and
`Makefile` targets (`build`, `run`, `check`, `test`, `clippy`, `install`,
`uninstall`, `clean`).

The UI framework comes from the `sonorahq/gpui` fork, pinned by commit in
`Cargo.toml`.

## Contributing

Heads-up: the git server is a self-hosted Forgejo with **sign-ups disabled**.
There are no pull requests. Contributions arrive as **patches by email**, the
way the kernel does it.

1. Clone the repo and make a branch off `main`.
2. Follow the conventions in [`AGENTS.md`](AGENTS.md): kernel-style commit
   messages (`subsystem: summary`, imperative mood, around 50 characters, body
   wrapped at 72), one logical change per patch, and the coding rules listed
   there.
3. Send the series with [`git send-email`](https://git-send-email.io):

```sh
git format-patch --cover-letter origin/main
git send-email --to=personal@jelius.dev *.patch
```

Patches get reviewed by reply, and accepted work is applied by a maintainer.
See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the AI usage policy and the full
email patch guide.

## License

Jellium is free software: you can redistribute it and/or modify it under the
terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version — the full text is in [LICENSE](LICENSE).

The icons in `assets/icons` bundle the
[Solar icon set](https://github.com/480-Design/Solar-Icon-Set) (CC BY 4.0),
Lucide (ISC), Iconoir (MIT), and Remix Icon (Apache-2.0); each pack keeps its
license beside its files.

The Inter faces in `assets/fonts` are bundled under the
[SIL Open Font License](https://scripts.sil.org/OFL); their license travels
beside them.

The Catppuccin Mocha and Latte palettes in `assets/themes` are bundled under
the MIT License (`assets/themes/LICENSE`).

Project logos and names are trademarks of Jelius Basumatary <personal@jelius.dev>; see [`TRADEMARKS.md`](./TRADEMARKS.md) for usage rules in forks and derivative works.
