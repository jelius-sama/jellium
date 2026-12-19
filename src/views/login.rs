/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, KeyDownEvent, Render, Task, Window, div,
    prelude::*, px, svg,
};

use crate::jellyfin::{self, Session};
use crate::theme::{ActiveTheme as _, Theme, with_opacity};
use crate::ui::text_field::{TextField, TextFieldElement, text_field};
use crate::ui::toast::{Kind, Toasts};

/// The width of the sign-in card, in pixels.
const CARD_WIDTH: f32 = 420.0;

/// What the login page tells the rest of the app.
pub enum LoginEvent {
    /// A server accepted the credentials and the session is ready to use.
    SignedIn(Session),
}

impl EventEmitter<LoginEvent> for LoginView {}

/// The login page: the address of a Jellyfin server, a username and a password, and one
/// button that asks the server for a session. While a sign-in is under way the button
/// answers nothing, and whatever the server said shows under the fields.
pub struct LoginView {
    server: Entity<TextField>,
    username: Entity<TextField>,
    password: Entity<TextField>,
    /// The sign-in on its way to the server, whose presence also keeps the button idle.
    task: Option<Task<()>>,
    error: Option<String>,
    /// Whether the first field still has to take the keyboard. The page may be built long
    /// before it is drawn, so the keyboard moves once the first frame is done.
    focus_pending: bool,
}

impl LoginView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let server = cx.new(|cx| {
            return TextField::new(false, "http://192.168.1.100:8096", cx);
        });
        let username = cx.new(|cx| return TextField::new(false, "Username", cx));
        let password = cx.new(|cx| return TextField::new(true, "Password", cx));
        return Self {
            server,
            username,
            password,
            task: None,
            error: None,
            focus_pending: true,
        };
    }

    /// Fills the server and the username from a sign-in the app kept, before the user
    /// types. The password is never kept, so it always starts empty.
    pub fn prefill(&mut self, server: &str, username: &str, cx: &mut Context<Self>) {
        self.server.update(cx, |field, _| field.set_value(server));
        self.username
            .update(cx, |field, _| field.set_value(username));
        cx.notify();
    }

    /// The fields in the order the keyboard walks them.
    fn fields(&self) -> [&Entity<TextField>; 3] {
        return [&self.server, &self.username, &self.password];
    }

    /// Gives the keyboard to the field after the one that holds it, wrapping around.
    fn cycle_focus(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        let current = fields.iter().position(|field| {
            return field.read(cx).focus_handle().is_focused(window);
        });
        let next = match (current, reverse) {
            (Some(ix), false) => (ix + 1) % fields.len(),
            (Some(ix), true) => (ix + fields.len() - 1) % fields.len(),
            (None, false) => 0,
            (None, true) => fields.len() - 1,
        };
        let handle = fields[next].read(cx).focus_handle().clone();
        window.focus(&handle, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" => {
                self.cycle_focus(event.keystroke.modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "enter" => {
                self.submit(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// Asks the server for a session on a task of its own, so the page keeps drawing while
    /// the network answers. A press while one is under way does nothing.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.task.is_some() {
            return;
        }
        let server = self.server.read(cx).value().to_owned();
        let username = self.username.read(cx).value().trim().to_owned();
        let password = self.password.read(cx).value().to_owned();
        if username.is_empty() {
            self.error = Some("enter a username".to_owned());
            cx.notify();
            return;
        }
        self.error = None;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::sign_in(&server, &username, &password);
                })
                .await;
            // The page may have gone away while the sign-in ran; its answer is nobody's any
            // more, so both a delivered and a lost update are fine here.
            let _ = this.update(cx, |this, cx| {
                this.task = None;
                match result {
                    Ok(session) => {
                        cx.emit(LoginEvent::SignedIn(session));
                    }
                    Err(err) => {
                        Toasts::with_detail(Kind::Failed, "Sign-in failed", err.to_string(), cx);
                    }
                }
                cx.notify();
            });
        });
        self.task = Some(task);
    }

    /// One label above one field.
    fn labeled_field(&self, label: &'static str, element: TextFieldElement, theme: Theme) -> Div {
        return div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground)
                    .child(label),
            )
            .child(element);
    }
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_pending {
            self.focus_pending = false;
            let handle = self.server.read(cx).focus_handle().clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        let theme = *cx.theme();
        let connecting = self.task.is_some();
        return div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .on_key_down(cx.listener(Self::on_key))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .w(px(CARD_WIDTH))
                    .p(px(28.0))
                    .bg(theme.surface)
                    .rounded(px(20.0))
                    .squircle()
                    .border_1()
                    .border_color(theme.surface_border)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_3()
                            .child(
                                svg()
                                    .path("branding/logo.svg")
                                    .size(px(36.0))
                                    .flex_none()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_2xl()
                                            .text_color(theme.foreground)
                                            .child("Sign in"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child("Connect to your Jellyfin server"),
                                    ),
                            ),
                    )
                    .child(self.labeled_field(
                        "Server",
                        text_field("server-field", &self.server),
                        theme,
                    ))
                    .child(self.labeled_field(
                        "Username",
                        text_field("username-field", &self.username),
                        theme,
                    ))
                    .child(self.labeled_field(
                        "Password",
                        text_field("password-field", &self.password),
                        theme,
                    ))
                    .when_some(self.error.clone(), |this, error| {
                        return this.child(
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .squircle()
                                .bg(theme.danger_surface)
                                .text_sm()
                                .text_color(theme.danger)
                                .child(error),
                        );
                    })
                    .child(
                        div()
                            .id("sign-in-button")
                            .flex()
                            .justify_center()
                            .items_center()
                            .w_full()
                            .py(px(10.0))
                            .rounded(px(10.0))
                            .squircle()
                            .bg(match connecting {
                                true => with_opacity(theme.primary, 0.6),
                                false => theme.primary,
                            })
                            .when(!connecting, |this| {
                                return this.hover(|s| return s.bg(theme.primary_hover));
                            })
                            .text_color(theme.primary_foreground)
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.submit(cx);
                            }))
                            .child(match connecting {
                                true => "Connecting\u{2026}",
                                false => "Sign in",
                            }),
                    ),
            );
    }
}
