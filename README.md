<div align="center">
  <img src="assets/branding/icon.svg" width="96" alt="Jellium">
</div>

# Jellium

A native, Linux-only Jellyfin media client built with Rust and
[GPUI](https://github.com/sonorahq/gpui) — no Electron, no webviews, one window
drawn by the GPU, built to feel like a desktop application and not a website in
a wrapper.

Jellium talks to a Jellyfin server over its REST API, stores sessions,
preferences, housekeeping metadata, and search history in SQLite under the XDG
data directory, writes sharded timestamped logs under the XDG state directory,
and draws every surface itself. On [Hyprland](https://hyprland.org) it reads the
compositor's own window opacity and compensates for it, so a window the
compositor fades stays readable while the wallpaper behind it shows through,
and it keeps that in step across compositor config reloads.

> Jellium **v0.1.0** covers browsing, context-scoped and global search,
> full-window `libmpv` video playback, multi-session accounts, desktop
> integrations, and full settings (including Network configuration).

## Features

- **Multi-session accounts:** sign in to one or more Jellyfin servers with
  username and password (scheme optional), switch between saved sessions,
  update or delete saved sessions, and persist the active session across
  restarts
- **Library browsing:** Home (Continue Watching hero and carousels), Movies,
  Shows, Favorites (instant unfavorite), Recents (played history), scoped
  server Media libraries (Movies, Shows, Music videos, Playlists), individual
  Playlist detail pages, and Movie/Series detail screens with infinite scroll
  pagination and persistent sort, order, and filter preferences
- **Search palette and global Search:** open a context-scoped command palette
  from the top-bar pill, `/`, or `Ctrl+K` (strictly scoped to the active
  library, with per-context SQLite search history and a scope chip to widen to
  all libraries). Press `Tab` to animate closed and forward the query to the
  dedicated global Search page with aggregated history across all contexts,
  genre browsing, counted filter tabs, top result card, and people avatars
- **Full-window video player (`libmpv`):** software-rendered on a dedicated
  render thread with zero-copy mailbox presentation, context-aware lazy queues
  (Home, Movies, Shows, Series across seasons, Music videos, Playlists,
  single-item Recents), resume rewind buffer and Play from start, intro/outro
  segment skipping (Off / Ask / Automatic with undo toast), Up Next countdown
  card, trickplay hover preview, audio/subtitle track switching and external
  subtitles, speed/aspect/quality controls, stats overlay, and playback
  progress / watched-threshold reporting
- **Desktop integrations:** MPRIS2 media controls
  (`org.mpris.MediaPlayer2.jellium`), Discord Rich Presence over Unix IPC
  sockets, desktop notifications for newly added series episodes, and sharded
  timestamped logging with configurable retention (12 hours to 1 year) and
  binary-search background cleanup
- **Appearance and keyboard:** Catppuccin Mocha (Dark), Latte (Light), and
  live XDG Desktop Portal `System` theme switching, Reduce motion toggle,
  configurable image quality (`Original` / `High` / `Medium` / `Low`), and
  optional Vim-style `h/j/k/l` navigation replacing arrow keys
- **Network settings:** server address connection test, timeout and retry
  controls, self-signed certificate toggle, custom CA certificate path, local
  cache management, and HTTP proxy configuration
- **Zero telemetry:** no accounts outside your server, no cloud, no analytics

## Roadmap (post-v0.1.0)

- Music library browsing and audio playback
- User profile editing and server administration tools for admin accounts
- Material-style scale-up transition for top-level page navigation
- Additional translations beyond English (`en-US`)

## Screenshots

> Screenshots will be added as the v0.1.0 release settles.

## Design

[`DESIGN.html`](./DESIGN.html) in the repository root is the visual source of
truth: the screens, their geometry, colors and motion. Its implementer notes
are advisory — the code and [`AGENTS.md`](./AGENTS.md) carry the project's own
decisions.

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

## License

Jellium is free software: you can redistribute it and/or modify it under the
terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version — the full text is in [LICENSE](LICENSE).

The icons in `assets/icons` come from the
[Solar icon set](https://github.com/480-Design/Solar-Icon-Set) by
480 Design (CC BY 4.0).

The Inter faces in `assets/fonts` are bundled under the
[SIL Open Font License](https://scripts.sil.org/OFL); their license travels
beside them.

Project logos and names are trademarks of Jelius Basumatary <personal@jelius.dev>; see [`TRADEMARKS.md`](./TRADEMARKS.md) for usage rules in forks and derivative works.
