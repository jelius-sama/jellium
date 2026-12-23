/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{Context, EventEmitter, IntoElement, Render, Window, div, prelude::*, px};

use views::branding;
use i18n::t;
use jellyfin::Session;
use ui::{ActiveTheme as _, Button, Label};

/// What the account page tells the rest of the app.
pub enum AccountEvent {
    /// The user asked to leave the session, so the app can show the login page again.
    SignedOut,
}

impl EventEmitter<AccountEvent> for AccountView {}

/// The account the sidebar's foot opens: the session the app holds, who it belongs to and
/// the server it came from, and the way out of it. The cards the sessions will stand in
/// come with the reads that fetch them.
pub struct AccountView {
    session: Session,
}

impl AccountView {
    pub fn new(session: Session) -> Self {
        return Self { session };
    }
}

impl Render for AccountView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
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
                    .bg(theme.popover)
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .when_some(branding::mark(cx), |this, mark| {
                        return this.child(gpui::img(mark).size(px(48.0)));
                    })
                    .child(
                        Label::new(t!("account-welcome", username = &self.session.username))
                            .title(),
                    )
                    .child(
                        Label::new(t!("account-connected", server = &server))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Button::new("sign-out-button")
                            .label(t!("account-sign-out"))
                            .ghost()
                            .on_click(cx.listener(|_this, _event, _window, cx| {
                                cx.emit(AccountEvent::SignedOut);
                            })),
                    ),
            );
    }
}