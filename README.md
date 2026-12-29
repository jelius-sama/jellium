<div align="center">
  <img src="assets/branding/icon.svg" width="96" alt="Jellium">
</div>

# Jellium

A native, Linux-only Jellyfin media client built with Rust and
[GPUI](https://github.com/sonorahq/gpui) — no Electron, no webviews, one window
drawn by the GPU, built to feel like a desktop application and not a website in
a wrapper.

## Features

- **Accounts, profile, and admin tools:** sign in to one or more Jellyfin
  servers with username and password, label and edit saved sessions (with
  connection test and an "Open this account on launch" toggle), switch or
  remove saved accounts with glass confirmation dialogs, update your profile
  photo and password, inspect library access, and manage signed-in devices
  with filters and bulk sign-out. Server administrators (gated on the
  server's `Policy.IsAdministrator` flag) also get a `Server` section with
  Dashboard (status cards, active streams with Message and Stop, running
  tasks, recent activity, Scan all / Restart / Shut down), Users (search,
  policy editor, rename, add user, reset password, delete), Libraries & tasks
  (per-library scan and metadata refresh with live progress, scheduled tasks),
  Activity log (search and severity filters), and API keys (create, one-time
  copy, revoke). The sidebar footer shows your profile photo and an `Admin`
  badge when applicable.
- **Library browsing:** Home (Continue Watching hero and carousels), Movies,
  Shows, Favorites, Recents (played history), scoped server Media libraries
  (Movies, Shows, Music videos, Playlists), individual Playlist detail pages,
  and Movie/Series detail screens with infinite scroll pagination, fluid card
  grids that scale smoothly to fill row width without reload flashes on
  resize, themed poster watch progress bars, press feedback on media rows,
  and persistent sort, order, and filter preferences
- **Frosted popup menus and dialogs:** button-anchored dropdowns and
  right-click context menus with frosted blur, smooth entrance/exit motion,
  playlist cover thumbnails and search, and all three metadata refresh modes
  (`Scan for updates`, `Refresh missing`, `Replace metadata`). Modal and
  confirmation dialogs render as full-window glass overlays with `Escape`
  handling and `Tab` / `Shift+Tab` focus looping inside forms
- **Responsive small-window support:** edge-to-edge narrow panel with a
  frosted glass top bar, search pill that shrinks cleanly to avoid overlap,
  and responsive Settings and Account layouts (`Wide` sidebar navigation,
  `Medium` pill tabs, and `Narrow` index/detail views with breadcrumbs)
- **Search palette and global Search:** open a context-scoped search palette
  from the top-bar pill, `/`, or `Ctrl+K` (strictly scoped to the active
  library, with per-context SQLite search history and a scope chip to widen to
  all libraries), with animated keyboard auto-scroll. Press `Tab` to animate
  closed and forward the query to the dedicated global Search page with
  aggregated history across all contexts, genre browsing, counted filter tabs,
  top result card, and people avatars
- **Full-window video player (`libmpv`):** software-rendered on a dedicated
  render thread with zero-copy mailbox presentation, context-aware lazy queues
  (Home, Movies, Shows, Series across seasons, Music videos, Playlists,
  single-item Recents), resume rewind buffer and Play from start, intro/outro
  segment skipping (Off / Ask / Automatic with undo toast, falling back to
  `mpv`'s `chapter-list` on direct play when the server provides no segment
  data), side-matched seek OSD indicators, Up Next countdown card, trickplay
  hover preview, audio/subtitle track switching and external subtitles,
  speed/aspect/quality controls, stats overlay, and playback progress /
  watched-threshold reporting
- **About screen and credits:** hero card with rounded logo and links opened
  via `xdg-open`, Build info card with JSON copy (compile-time version, commit,
  and build date plus runtime `libmpv` API version, display server, Vulkan
  renderer, and Jellyfin server version), Made by and clickable Contributors
  grid generated from the root `CREDITS` file and `git` history, Built with
  tiles, `.rodata`-embedded `View license` glass modals, searchable and
  license-filtered Third-party libraries dialog with JSON copy, and reset
  confirmation
- **Desktop integrations:** MPRIS2 media controls
  (`org.mpris.MediaPlayer2.jellium`), Discord Rich Presence over Unix IPC
  sockets, desktop notifications for newly added series episodes, and sharded
  timestamped logging with configurable retention (12 hours to 1 year) and
  binary-search background cleanup
- **Appearance and keyboard:** Catppuccin Mocha (Dark), Latte (Light), and
  live XDG Desktop Portal `System` theme switching, Reduce motion toggle
  (including scrolling), configurable image quality (`Original` / `High` /
  `Medium` / `Low`), streak-scaled mouse-wheel momentum, horizontal wheel
  gliding, and optional Vim-style `h/j/k/l` navigation replacing arrow keys
- **Network settings:** server address connection test, timeout and retry
  controls, self-signed certificate toggle, custom CA certificate path, local
  cache management, and HTTP proxy configuration
- **Zero telemetry:** no accounts outside your server, no cloud, no analytics

## Roadmap (post-v0.2.1)

- Better, universal keyboard-only navigation across all screens and scroll areas (movies, shows, libraries, scrollbars, and dialogs)
- Fork or patch `sonorahq/gpui` for native trackpad kinetic fling, rubber-band overscroll, and scroll gesture ownership (low priority, post-1.0)
- Material-style scale-up transition for top-level page navigation
- Additional translations beyond English (`en-US`)
- Further UI refinements and polish
- Offline mode / downloads

## Installation

### Fedora 44 and 45 (`aarch64`)

Prebuilt RPM packages are available from the `kazuma` repository:

```sh
sudo dnf install https://package.jelius.dev/setup-kazuma.rpm
sudo dnf install jellium
```

### Fedora 44 and 45 (`amd64`) and other Linux distributions

Prebuilt release tarballs are published on the
[Releases](https://git.jelius.dev/jelius-sama/jellium/releases) page for
`linux/amd64`, `linux/aarch64`, `linux/ppc64le`, and `linux/riscv64`.

> Release tarballs are built on Fedora 43 against `glibc`, `libmpv.so.2`, and
> `libsqlite3.so.0` (and load Vulkan/Wayland via `dlopen`). On `musl`-based
> distributions (such as Alpine Linux), older `glibc` releases, or
> distributions with different library SONAMEs, [build from source](#building)
> instead.

#### 1. Install runtime dependencies

**Fedora (`amd64` / `ppc64le` / `riscv64` tarball):**

```sh
sudo dnf install -y \
  libxcb \
  freetype \
  fontconfig \
  libxkbcommon \
  libxkbcommon-x11 \
  mpv-libs \
  sqlite-libs \
  vulkan-loader \
  libwayland-client
```

**Ubuntu / Debian:**

```sh
sudo apt update && sudo apt install -y \
  libxcb1 \
  libfreetype6 \
  libfontconfig1 \
  libxkbcommon0 \
  libxkbcommon-x11-0 \
  libmpv2 \
  libsqlite3-0 \
  libvulkan1 \
  libwayland-client0
```

**Arch Linux:**

```sh
sudo pacman -Syu --noconfirm \
  libxcb \
  freetype2 \
  fontconfig \
  libxkbcommon \
  libxkbcommon-x11 \
  mpv \
  sqlite \
  vulkan-icd-loader \
  wayland
```

**openSUSE Tumbleweed:**

```sh
sudo zypper install -y \
  libxcb1 \
  libfreetype6 \
  libfontconfig1 \
  libxkbcommon0 \
  libxkbcommon-x11-0 \
  libmpv2 \
  libsqlite3-0 \
  libvulkan1 \
  libwayland-client0
```

**Void Linux (glibc):**

```sh
sudo xbps-install -S \
  libxcb \
  freetype \
  fontconfig \
  libxkbcommon \
  libxkbcommon-x11 \
  mpv \
  sqlite \
  vulkan-loader \
  wayland
```

**Gentoo:**

```sh
sudo emerge --ask \
  x11-libs/libxcb \
  media-libs/freetype \
  media-libs/fontconfig \
  x11-libs/libxkbcommon \
  media-video/mpv \
  dev-db/sqlite \
  media-libs/vulkan-loader \
  dev-libs/wayland
```

#### 2. Download and install the tarball

Replace `VERSION` and `ARCH` (`amd64`, `aarch64`, `ppc64le`, or `riscv64`) with the release
you want:

```sh
VERSION="v0.2.1"
ARCH="amd64"

curl -fLO "https://git.jelius.dev/jelius-sama/jellium/releases/download/${VERSION}/jellium-${VERSION}-linux-${ARCH}.tar.gz"
tar -xzf "jellium-${VERSION}-linux-${ARCH}.tar.gz"

sudo install -Dm0755 "jellium-${VERSION}-linux-${ARCH}/jellium" /usr/local/bin/jellium
sudo install -d /usr/local/share/icons/hicolor/scalable/apps /usr/local/share/applications
sudo curl -fsSL \
  "https://git.jelius.dev/jelius-sama/jellium/raw/branch/main/assets/branding/icon.svg" \
  -o /usr/local/share/icons/hicolor/scalable/apps/jellium.svg
```

*(For a per-user install without `sudo`, use `~/.local/bin/jellium` and
`~/.local/share/icons/hicolor/scalable/apps/jellium.svg` instead, making sure
`~/.local/bin` is on your `PATH`.)*

#### 3. Create the desktop entry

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

*(For a per-user install, write to `~/.local/share/applications/jellium.desktop`.)*

#### 4. Refresh the desktop database (if needed)

Some environments (such as Hyprland with launchers that rescan automatically)
pick up new entries immediately. If Jellium does not appear in your launcher,
run:

```sh
sudo update-desktop-database /usr/local/share/applications
sudo gtk-update-icon-cache -f /usr/local/share/icons/hicolor
```

*(For a per-user install, run `update-desktop-database ~/.local/share/applications`.)*

## Screenshots

<figure align="center">
  <img src="assets/screenshots/v0.1.0/home.png" alt="Home view" width="720">
  <figcaption><em>Home</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/movies.png" alt="Movies library view" width="720">
  <figcaption><em>Movies</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/music-videos.png" alt="Music videos library view" width="720">
  <figcaption><em>Music videos</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/recents.png" alt="Recents view" width="720">
  <figcaption><em>Recents</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/search-1.png" alt="Search view 1" width="720">
  <figcaption><em>Search 1</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/search-2.png" alt="Search view 2" width="720">
  <figcaption><em>Search 2</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/search-3.png" alt="Search view 3" width="720">
  <figcaption><em>Search 3</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/search-palette.png" alt="Search palette" width="720">
  <figcaption><em>Search palette</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/sessions.png" alt="Active sessions view" width="720">
  <figcaption><em>Sessions</em></figcaption>
</figure>

<figure align="center">
  <img src="assets/screenshots/v0.1.0/settings.png" alt="Settings view" width="720">
  <figcaption><em>Settings</em></figcaption>
</figure>

## Building

You need:

- Rust 1.100 or newer — [rustup](https://rustup.rs) is the easy way, since the
  project builds on edition 2024
- A C toolchain — the repo's `.cargo/config.toml` links with `clang` and `mold`
- `libmpv` development headers and runtime library (e.g., `mpv-libs-devel` on
  Fedora or `libmpv-dev` on Debian/Ubuntu)
- A Linux session on Wayland or X11, with a GPU that has working Vulkan drivers

```sh
git clone https://git.jelius.dev/jelius-sama/jellium
cd jellium
cargo run --release
```

The UI framework comes from the `sonorahq/gpui` fork, pinned by commit in
`Cargo.toml`.

## Contributing

The git server is a self-hosted Forgejo with sign-ups disabled, so
contributions arrive as patches by mail, the way the kernel takes them.

1. Clone the repository and work on a branch off `main`.
2. Follow the conventions in [`AGENTS.md`](AGENTS.md): kernel-style commit
   messages (`subsystem: summary`, imperative, around 50 characters, the body
   wrapped at 72), one logical change per patch, and the coding rules the file
   describes.
3. Send the series with
   [`git send-email`](https://git-send-email.io):

```sh
git format-patch --cover-letter origin/main
git send-email --to=personal@jelius.dev *.patch
```

Patches are reviewed by reply, and accepted work is applied by a maintainer.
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
