/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

mod actions;
mod assets;
mod cache;
mod config;
mod discord;
mod http;
mod hyprland;
mod logging;
mod mpris;
mod notifications;
mod root;
mod themes;

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{App, Bounds, KeyBinding, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

use crate::actions::{NavigateBack, NavigateForward, Quit};
use crate::config::{TARGET_OPACITY, WINDOW_HEIGHT, WINDOW_WIDTH};
use crate::root::RootView;
use router::Destination;
use state::SystemState;
use state::toast::Toasts;
use ui::{
    ActiveTheme as _, Backspace, BackspaceToStart, BackspaceWord, Copy, Cut, Delete, DeleteToEnd,
    DeleteWord, Dismiss, End, Home, INPUT_CONTEXT, Left, Paste, Redo, Right, SelectAll,
    SelectEnd, SelectHome, SelectLeft, SelectRight, SelectWordLeft, SelectWordRight, Space, Undo,
    WordLeft, WordRight,
};

/// The keys the app answers: the text fields' editing keys over the ui crate's input
/// context, and the app's own keys anywhere. The actions come from the ui crate and the
/// app's own action list; the app owns which keys reach them.
fn bindings() -> Vec<KeyBinding> {
    let input = Some(INPUT_CONTEXT);
    let anywhere: Option<&str> = None;
    return vec![
        KeyBinding::new("backspace", Backspace, input),
        KeyBinding::new("ctrl-backspace", BackspaceWord, input),
        KeyBinding::new("alt-backspace", BackspaceWord, input),
        KeyBinding::new("cmd-backspace", BackspaceToStart, input),
        KeyBinding::new("delete", Delete, input),
        KeyBinding::new("ctrl-delete", DeleteWord, input),
        KeyBinding::new("cmd-delete", DeleteToEnd, input),
        KeyBinding::new("left", Left, input),
        KeyBinding::new("right", Right, input),
        KeyBinding::new("ctrl-left", WordLeft, input),
        KeyBinding::new("ctrl-right", WordRight, input),
        KeyBinding::new("alt-left", WordLeft, input),
        KeyBinding::new("alt-right", WordRight, input),
        KeyBinding::new("shift-left", SelectLeft, input),
        KeyBinding::new("shift-right", SelectRight, input),
        KeyBinding::new("shift-ctrl-left", SelectWordLeft, input),
        KeyBinding::new("shift-ctrl-right", SelectWordRight, input),
        KeyBinding::new("shift-alt-left", SelectWordLeft, input),
        KeyBinding::new("shift-alt-right", SelectWordRight, input),
        KeyBinding::new("home", Home, input),
        KeyBinding::new("ctrl-home", Home, input),
        KeyBinding::new("end", End, input),
        KeyBinding::new("ctrl-end", End, input),
        KeyBinding::new("shift-home", SelectHome, input),
        KeyBinding::new("shift-end", SelectEnd, input),
        KeyBinding::new("shift-ctrl-home", SelectHome, input),
        KeyBinding::new("shift-ctrl-end", SelectEnd, input),
        KeyBinding::new("ctrl-a", SelectAll, input),
        KeyBinding::new("ctrl-v", Paste, input),
        KeyBinding::new("ctrl-c", Copy, input),
        KeyBinding::new("ctrl-x", Cut, input),
        KeyBinding::new("ctrl-z", Undo, input),
        KeyBinding::new("shift-ctrl-z", Redo, input),
        KeyBinding::new("ctrl-y", Redo, input),
        KeyBinding::new("ctrl-w", BackspaceWord, input),
        KeyBinding::new("space", Space, input),
        KeyBinding::new("escape", Dismiss, input),
        KeyBinding::new("ctrl-q", Quit, anywhere),
        KeyBinding::new("cmd-q", Quit, anywhere),
        KeyBinding::new("alt-left", NavigateBack, anywhere),
        KeyBinding::new("alt-right", NavigateForward, anywhere),
        KeyBinding::new("back", NavigateBack, anywhere),
        KeyBinding::new("forward", NavigateForward, anywhere),
    ];
}

fn network_config(settings: &storage::Settings) -> jellyfin::NetworkConfig {
    let proxy = if settings.http_proxy_enabled && !settings.http_proxy_url.trim().is_empty() {
        Some(settings.http_proxy_url.trim().to_owned())
    } else {
        None
    };
    return jellyfin::NetworkConfig {
        timeout_secs: settings.connection_timeout_secs,
        retry_count: settings.retry_count,
        allow_self_signed: settings.allow_self_signed,
        custom_ca_path: settings.custom_ca_path.clone(),
        http_proxy_url: proxy,
    };
}

fn main() {
    let initial_settings = storage::load_settings();
    logging::init(initial_settings.log_level);
    let initial_network = network_config(&initial_settings);
    jellyfin::configure_network(initial_network.clone());

    application()
        .with_assets(assets::Assets)
        // The artwork the pages draw is fetched through this client, which gpui asks for
        // whenever a cover is laid out; without one every picture fails to load.
        .with_http_client(Arc::new(http::Client::new(
            &initial_network,
            initial_settings.cache_max_mb,
        )))
        .run(|cx: &mut App| {
            cx.bind_keys(bindings());

            let startup_settings = storage::load_settings();
            themes::install(startup_settings.theme, cx);
            themes::apply_motion(startup_settings.reduce_motion, cx);
            icons::set("solar");
            views::branding::install(cx);
            // The design names Inter as the face of the interface, and the bundled copies
            // go into the text system so every request for the family lands on them, on
            // any desktop, the face the desktop wears included.
            let fonts = vec![
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice()),
            ];
            match cx.text_system().add_fonts(fonts) {
                Ok(_) => {}
                Err(err) => eprintln!("[fonts] the bundled Inter could not be loaded: {err}"),
            }
            Toasts::install(cx);
            SystemState::install(cx);
            let nav_mode = match startup_settings.vim_navigation {
                storage::VimNavigation::Default => views::nav_keys::NavMode::Default,
                storage::VimNavigation::On => views::nav_keys::NavMode::Vim,
                storage::VimNavigation::Off => views::nav_keys::NavMode::Off,
            };
            views::nav_keys::set(nav_mode, cx);
            let art_quality = match startup_settings.image_quality {
                storage::ImageQuality::Original => views::image_quality::ArtQuality::Original,
                storage::ImageQuality::High => views::image_quality::ArtQuality::High,
                storage::ImageQuality::Medium => views::image_quality::ArtQuality::Medium,
                storage::ImageQuality::Low => views::image_quality::ArtQuality::Low,
            };
            views::image_quality::set(art_quality, cx);
            router::init(Destination::Login, cx);

            cx.on_action(|_: &Quit, cx| {
                cx.quit();
            });
            cx.on_action(|_: &NavigateBack, cx| {
                router::back(cx);
            });
            cx.on_action(|_: &NavigateForward, cx| {
                router::forward(cx);
            });

            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let opacity = hyprland::compensated_app_alpha(TARGET_OPACITY);
            // The look's blur decides the window's background: a blurred window where the
            // platform can blur the desktop behind it, a plain see-through one where not.
            let background = ui::backdrop(cx.theme().blur_window, cx.theme().transparent);

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: background,
                    ..Default::default()
                },
                move |_window, cx| {
                    return cx.new(move |cx| {
                        return RootView::new(opacity, cx);
                    });
                },
            )
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
