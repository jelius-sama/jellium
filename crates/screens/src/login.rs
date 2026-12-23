/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, Context, Entity, EventEmitter, Focusable as _, FontWeight, KeyDownEvent, Render,
    SharedString, Task, Window, accesskit::Role, div, prelude::*, px, rgba,
};

use i18n::t;
use views::branding;
use jellyfin::Session;
use state::toast::{Kind, Toasts};
use ui::{ActiveTheme as _, Button, Input, Label, Text, Wash};

/// The width of the sign-in column, in pixels.
const COLUMN_WIDTH: f32 = 380.0;

/// What the login page tells the rest of the app.
pub enum LoginEvent {
    /// A server accepted the credentials and the session is ready to use.
    SignedIn(Session),
}

impl EventEmitter<LoginEvent> for LoginView {}

/// The login page: the address of a Jellyfin server, a username and a password, and one
/// button that asks the server for a session. While a sign-in is under way the button
/// answers nothing, and whatever the server said arrives as a toast.
pub struct LoginView {
    server: Entity<Input>,
    username: Entity<Input>,
    password: Entity<Input>,
    /// The sign-in on its way to the server, whose presence also keeps the button idle.
    task: Option<Task<()>>,
    /// Whether the first field still has to take the keyboard. The page may be built long
    /// before it is drawn, so the keyboard moves once the first frame is done.
    focus_pending: bool,
}

impl LoginView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let server = cx.new(|cx| {
            return Input::new(t!("login-server-placeholder"), cx).prefix("https://");
        });
        let username = cx.new(|cx| return Input::new(t!("login-username-placeholder"), cx));
        let password =
            cx.new(|cx| return Input::new(t!("login-password-placeholder"), cx).masked());
        return Self {
            server,
            username,
            password,
            task: None,
            focus_pending: true,
        };
    }

    /// Fills the server and the username from a sign-in the app kept, before the user
    /// types. The password is never kept, so it always starts empty.
    pub fn prefill(&mut self, server: &str, username: &str, cx: &mut Context<Self>) {
        self.server
            .update(cx, |field, cx| field.set_text(server, cx));
        self.username
            .update(cx, |field, cx| field.set_text(username, cx));
        cx.notify();
    }

    /// The fields in the order the keyboard walks them.
    fn fields(&self) -> [&Entity<Input>; 3] {
        return [&self.server, &self.username, &self.password];
    }

    /// Gives the keyboard to the field after the one that holds it, wrapping around.
    fn cycle_focus(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.fields();
        let current = fields.iter().position(|field| {
            return field.read(cx).focus_handle(cx).is_focused(window);
        });
        let next = match (current, reverse) {
            (Some(ix), false) => (ix + 1) % fields.len(),
            (Some(ix), true) => (ix + fields.len() - 1) % fields.len(),
            (None, false) => 0,
            (None, true) => fields.len() - 1,
        };
        let handle = fields[next].read(cx).focus_handle(cx).clone();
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
        let server = self.server.read(cx).text().to_owned();
        let username = self.username.read(cx).text().trim().to_owned();
        let password = self.password.read(cx).text().to_owned();
        if username.is_empty() {
            Toasts::show(Kind::Warning, t!("login-username-required"), cx);
            return;
        }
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
                        Toasts::with_detail(Kind::Failed, t!("login-failed"), err.to_string(), cx);
                    }
                }
                cx.notify();
            });
        });
        self.task = Some(task);
    }

    /// One label above one field, the label drawn in the page's muted secondary text.
    fn labeled_field(
        &self,
        label: SharedString,
        field: &Entity<Input>,
        cx: &App,
    ) -> impl IntoElement {
        let theme = cx.theme();
        return div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                Label::new(label)
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(field.clone());
    }
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_pending {
            self.focus_pending = false;
            let handle = self.server.read(cx).focus_handle(cx).clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        let theme = *cx.theme();
        let connecting = self.task.is_some();
        return div()
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .items_center()
            .on_key_down(cx.listener(Self::on_key))
            // The wash the sign-in lays over the window: two tints in the corners the design
            // puts them in, each reaching half the window's width and three fifths of its
            // height. It stays see-through, so the wallpaper behind a faded window reads on.
            .child(
                Wash::new()
                    .blob(rgba(0x3b2a6355), [0.30, 0.20], [0.50, 0.60])
                    .blob(rgba(0x1f254755), [0.80, 0.90], [0.50, 0.60]),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_3p5()
                    .w(px(COLUMN_WIDTH))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            // The wordmark stands in for the page's title, announced as one;
                            // the text takes its place should the mark fail to rasterize.
                            .map(|this| match branding::wordmark(cx) {
                                Some(mark) => this.child(
                                    div()
                                        .id("sign-in-wordmark")
                                        .role(Role::Heading)
                                        .aria_level(1)
                                        .aria_label(t!("app-name"))
                                        // brand.svg runs 360 by 96, so this keeps its shape.
                                        .child(gpui::img(mark).w(px(135.)).h(px(36.))),
                                ),
                                None => this.child(
                                    Label::new(t!("app-name"))
                                        .heading("sign-in-title", 1)
                                        .text_size(theme.text(Text::Display))
                                        .font_weight(FontWeight::BOLD),
                                ),
                            })
                            .child(
                                Label::new(t!("login-subtitle"))
                                    .text_size(theme.text(Text::Label))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(self.labeled_field(t!("login-server"), &self.server, cx))
                    .child(self.labeled_field(t!("login-username"), &self.username, cx))
                    .child(self.labeled_field(t!("login-password"), &self.password, cx))
                    .child(
                        Button::new("sign-in-button")
                            .label(match connecting {
                                true => t!("login-connecting"),
                                false => t!("login-sign-in"),
                            })
                            .primary()
                            .large()
                            .disabled(connecting)
                            .w_full()
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.submit(cx);
                            })),
                    ),
            );
    }
}
