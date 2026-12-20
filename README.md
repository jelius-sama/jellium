<div align="center">
  <img src="assets/branding/icon.svg" width="96" alt="Jellium">
</div>

# Jellium

A native, Linux-only Jellyfin media client built with Rust and
[GPUI](https://github.com/sonorahq/gpui) — no Electron, no webviews, one window
drawn by the GPU.

Jellium talks to a Jellyfin server over its REST API, keeps the access token it
earns in a sqlite database under the XDG data directory, and draws every surface
itself. On [Hyprland](https://hyprland.org) it reads the compositor's own window
opacity and compensates for it, so a window the compositor fades stays readable
while the wallpaper behind it shows through, and it keeps that in step across
compositor config reloads.

> Jellium is in early development. Signing in works end to end; the library
> views are what comes next.

## Features

- A native GPUI interface of solid surfaces, themed Catppuccin Mocha with Latte
  waiting behind a switch and mauve as the accent
- Sign-in to any Jellyfin server: the address as typed — a bare host becomes
  `http://` — password authentication, and a token that is kept while the
  password never is
- Sessions kept in sqlite under the XDG data directory, with the token checked
  against the server when the app starts and forgotten the moment the server
  turns it down
- A Hyprland-aware window background, compensated against the compositor's own
  opacity
- Toasts for everything that fails, after Sonner

## Roadmap

- Browsing and searching movie and show libraries
- Playback through mpv, with subtitles and audio track selection
- Watch state and playback progress reported back to the server
- Transcoding for when a file does not fit the connection
- Settings, including the switch to the light theme

## Screenshots

> The interface is still taking shape. Screenshots land here as it settles.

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

Jellium is [GPL-3.0-or-later](LICENSE). The icons in `assets/icons` come from
the [Solar icon set](https://github.com/480-Design/Solar-Icon-Set) by
480 Design (CC BY 4.0).
