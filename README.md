<div align="center">
  <img src="assets/branding/icon.svg" width="96" alt="Jellium">
</div>

# Jellium

A native, Linux-only Jellyfin media client built with Rust and
[GPUI](https://github.com/sonorahq/gpui) — no Electron, no webviews, one window
drawn by the GPU, built to feel like a desktop application and not a website in
a wrapper.

Jellium talks to a Jellyfin server over its REST API, keeps the access token it
earns in a sqlite database under the XDG data directory, and draws every surface
itself. On [Hyprland](https://hyprland.org) it reads the compositor's own window
opacity and compensates for it, so a window the compositor fades stays readable
while the wallpaper behind it shows through, and it keeps that in step across
compositor config reloads.

> Jellium is in early development. Signing in works end to end; the library
> views are what comes next.

## Features

- Runs against your own server — no accounts, no cloud, no telemetry
- Sign-in with a username and password, where the address can be typed without
  its scheme
- Sessions that survive a restart: the app comes back signed in, and asks
  again only when the server no longer knows the session
- A shell that adapts to its window: the sidebar stands as a column on a wide
  window and rides as a sheet on a narrow one, and search waits as a pill on a
  wide window or as a button beside the refresh on a narrow one
- Motion that reads as motion: springs on the walks between pages, on the
  fold and on the sheet, and a dissolve when the startup hands over to the
  page the session earned
- A polished dark interface built on Catppuccin Mocha, drawn by the GPU from
  top to bottom

## Roadmap

- Browsing and searching movie and show libraries
- Playback through mpv, with subtitles and audio track selection
- Watch state and playback progress reported back to the server
- Transcoding for when a file does not fit the connection
- Motion throughout: springs and smooth transitions on every view, the way a
  native app moves
- The command palette the search pill promises, scoped to the library on show
- Keyboard navigation across the whole interface
- Settings, including the switch to the light theme

## Screenshots

> The interface is still taking shape. Screenshots land here as it settles.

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
