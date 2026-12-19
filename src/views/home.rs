/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, EventEmitter, IntoElement, Render, Window, div, prelude::*, px, rgb, rgba};

use crate::config::{self, colors};
use crate::jellyfin::Session;

/// What the home page tells the rest of the app.
pub enum HomeEvent {
    /// The user asked to leave the session, so the app can show the login page again.
    SignedOut,
}

impl EventEmitter<HomeEvent> for HomeView {}

/// The first page after a sign-in, until the library views exist: it only confirms the
/// session and offers signing out.
pub struct HomeView {
    session: Session,
}

impl HomeView {
    pub fn new(session: Session) -> Self {
        return Self { session };
    }
}

impl Render for HomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let server = self
            .session
            .server_name
            .clone()
            .unwrap_or_else(|| return self.session.server.clone());
        return div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .w(px(420.0))
                    .p(px(28.0))
                    .bg(rgba(colors::CARD_BG))
                    .backdrop_blur(px(config::CARD_BLUR_PX))
                    .rounded(px(20.0))
                    .squircle()
                    .border_1()
                    .border_color(rgba(colors::CARD_BORDER))
                    .shadow_lg()
                    .child(
                        div()
                            .text_2xl()
                            .text_color(rgb(colors::TEXT))
                            .child(format!("Welcome, {}", self.session.username)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(colors::SUBTEXT))
                            .child(format!("Connected to {server}")),
                    )
                    .child(
                        div()
                            .id("sign-out-button")
                            .px(px(18.0))
                            .py(px(8.0))
                            .bg(rgba(colors::RED_TINT))
                            .hover(|s| return s.bg(rgb(colors::RED)))
                            .text_color(rgb(colors::BASE))
                            .rounded(px(10.0))
                            .squircle()
                            .cursor_pointer()
                            .on_click(cx.listener(|_this, _event, _window, cx| {
                                cx.emit(HomeEvent::SignedOut);
                            }))
                            .child("Sign out"),
                    ),
            );
    }
}
