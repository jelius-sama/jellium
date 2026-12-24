/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, Context, Entity, EventEmitter, Focusable as _, FontWeight, KeyDownEvent, Render,
    SharedString, Task, Window, accesskit::Role, div, prelude::*, px, rgba,
};

use i18n::t;
use jellyfin::Session;
use state::toast::{Kind, Toasts};
use storage::StoredSession;
use ui::{ActiveTheme as _, Button, Input, Label, Text, Wash};
use views::branding;

/// The width of the sign-in column, in pixels.
const COLUMN_WIDTH: f32 = 400.0;
const SAVED_AVATAR_SIZE: f32 = 34.0;

/// What the login page tells the rest of the app.
pub enum LoginEvent {
    /// A server accepted the credentials and the session is ready to store and use.
    /// Signing in to an existing `(server, user_id)` updates that saved session in place.
    SignedIn(Session),
    /// The user chose an existing saved session to switch into.
    SwitchSession(StoredSession),
    /// The user deleted a saved session from the login screen.
    Deleted(i64),
    /// The user chose to return to the active session without signing in again.
    Back,
}

impl EventEmitter<LoginEvent> for LoginView {}

/// The login page: the address of a Jellyfin server, a username and a password, one button
/// that asks the server for a session, and a list of saved sessions that can be switched
/// into, prefilled to update, or deleted.
pub struct LoginView {
    server: Entity<Input>,
    username: Entity<Input>,
    password: Entity<Input>,
    saved: Vec<StoredSession>,
    can_go_back: bool,
    /// The sign-in on its way to the server, whose presence also keeps the button idle.
    task: Option<Task<()>>,
    /// Saved session id currently being switched into (if any).
    switching: Option<i64>,
    /// Whether the first field still has to take the keyboard.
    focus_pending: bool,
    focus_password_pending: bool,
}

impl LoginView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        return Self::with_back(false, cx);
    }

    pub fn with_back(can_go_back: bool, cx: &mut Context<Self>) -> Self {
        let server = cx.new(|cx| {
            return Input::new(t!("login-server-placeholder"), cx).prefix("https://");
        });
        let username = cx.new(|cx| return Input::new(t!("login-username-placeholder"), cx));
        let password =
            cx.new(|cx| return Input::new(t!("login-password-placeholder"), cx).masked());
        let saved = storage::load_sessions();
        return Self {
            server,
            username,
            password,
            saved,
            can_go_back,
            task: None,
            switching: None,
            focus_pending: true,
            focus_password_pending: false,
        };
    }

    /// Fills the server and the username from a sign-in the app kept, before the user
    /// types. The password is never kept, so it always starts empty.
    pub fn prefill(&mut self, server: &str, username: &str, cx: &mut Context<Self>) {
        self.server
            .update(cx, |field, cx| field.set_text(server, cx));
        self.username
            .update(cx, |field, cx| field.set_text(username, cx));
        self.password.update(cx, |field, cx| field.set_text("", cx));
        self.focus_pending = false;
        self.focus_password_pending = true;
        cx.notify();
    }

    /// Clears the busy indicator after a failed saved-session switch attempt.
    pub fn finish_switch(&mut self, cx: &mut Context<Self>) {
        self.switching = None;
        cx.notify();
    }

    /// Reloads the saved session list from the database.
    pub fn reload_sessions(&mut self, cx: &mut Context<Self>) {
        self.saved = storage::load_sessions();
        cx.notify();
    }

    fn delete_saved(&mut self, stored: StoredSession, cx: &mut Context<Self>) {
        let id = stored.id;
        let username = stored.session.username.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return storage::delete_session(id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("login-session-deleted", username = username),
                            cx,
                        );
                        this.saved.retain(|item| return item.id != id);
                        if this.saved.iter().all(|item| return !item.is_active) {
                            this.can_go_back = false;
                        }
                        cx.emit(LoginEvent::Deleted(id));
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("login-session-delete-failed"),
                            err.to_string(),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
            "escape" if self.can_go_back => {
                cx.emit(LoginEvent::Back);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// Asks the server for a session on a task of its own, so the page keeps drawing while
    /// the network answers. A press while one is under way does nothing.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.task.is_some() || self.switching.is_some() {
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

    fn display_server(server: &str) -> String {
        let stripped = server
            .strip_prefix("https://")
            .or_else(|| return server.strip_prefix("http://"))
            .unwrap_or(server);
        return stripped.trim_end_matches('/').to_owned();
    }

    fn initial_of(username: &str) -> String {
        return username
            .chars()
            .next()
            .map(|ch| return ch.to_uppercase().to_string())
            .unwrap_or_else(|| return "?".to_owned());
    }

    fn saved_sessions_list(
        &self,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if self.saved.is_empty() {
            return None;
        }
        let mut card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.75))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .flex()
            .flex_col();

        let total = self.saved.len();
        let busy = self.task.is_some() || self.switching.is_some();

        for (idx, stored) in self.saved.iter().enumerate() {
            let is_switching = self.switching == Some(stored.id);
            let server_display = Self::display_server(&stored.session.server);
            let switch_item = stored.clone();
            let update_server = stored.session.server.clone();
            let update_user = stored.session.username.clone();
            let delete_item = stored.clone();
            let row_id = SharedString::from(format!("login-saved-{}", stored.id));
            let edit_id = SharedString::from(format!("login-saved-edit-{}", stored.id));
            let del_id = SharedString::from(format!("login-saved-delete-{}", stored.id));

            let row = div()
                .id(row_id)
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px(px(12.0))
                .py(px(10.0))
                .when(idx + 1 < total, |this| {
                    return this.border_b_1().border_color(theme.border.opacity(0.6));
                })
                .child(
                    div()
                        .id(SharedString::from(format!("login-saved-pick-{}", stored.id)))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .rounded(theme.radius)
                        .p(px(4.0))
                        .cursor_pointer()
                        .hover(|s| return s.bg(theme.secondary_hover))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            if this.task.is_some() || this.switching.is_some() {
                                return;
                            }
                            this.switching = Some(switch_item.id);
                            cx.emit(LoginEvent::SwitchSession(switch_item.clone()));
                            cx.notify();
                        }))
                        .child(
                            div()
                                .size(px(SAVED_AVATAR_SIZE))
                                .flex_none()
                                .rounded_full()
                                .bg(match stored.is_active {
                                    true => theme.primary,
                                    false => theme.secondary,
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(theme.text(Text::Small))
                                .font_weight(FontWeight::BOLD)
                                .text_color(match stored.is_active {
                                    true => theme.primary_foreground,
                                    false => theme.foreground,
                                })
                                .child(Self::initial_of(&stored.session.username)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            Label::new(stored.session.username.clone())
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .when(stored.is_active, |this| {
                                            return this.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded_full()
                                                    .bg(theme.primary.opacity(0.18))
                                                    .text_size(theme.text(Text::Small))
                                                    .text_color(theme.primary)
                                                    .child(t!("login-active-badge")),
                                            );
                                        }),
                                )
                                .child(
                                    Label::new(match is_switching {
                                        true => t!("login-switching"),
                                        false => SharedString::from(server_display),
                                    })
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_none()
                        .child(
                            Button::new(edit_id)
                                .ghost()
                                .small()
                                .disabled(busy)
                                .icon("icons/pencil.svg")
                                .name(t!("login-update-session"))
                                .tint(theme.muted_foreground)
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.prefill(&update_server, &update_user, cx);
                                })),
                        )
                        .child(
                            Button::new(del_id)
                                .ghost()
                                .small()
                                .disabled(busy)
                                .icon("icons/trash-2.svg")
                                .name(t!("login-delete-session"))
                                .tint(theme.muted_foreground)
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    this.delete_saved(delete_item.clone(), cx);
                                })),
                        ),
                );

            card = card.child(row);
        }

        return Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt(px(8.0))
                .child(
                    Label::new(t!("login-saved-heading"))
                        .text_size(theme.text(Text::Label))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted_foreground),
                )
                .child(card),
        );
    }
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_password_pending {
            self.focus_password_pending = false;
            let handle = self.password.read(cx).focus_handle(cx).clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        } else if self.focus_pending {
            self.focus_pending = false;
            let handle = self.server.read(cx).focus_handle(cx).clone();
            window.defer(cx, move |window, cx| {
                window.focus(&handle, cx);
            });
        }
        let theme = *cx.theme();
        let connecting = self.task.is_some();
        let busy = connecting || self.switching.is_some();
        return div()
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .items_center()
            .on_key_down(cx.listener(Self::on_key))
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
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .map(|this| match branding::wordmark(cx) {
                                        Some(mark) => this.child(
                                            div()
                                                .id("sign-in-wordmark")
                                                .role(Role::Heading)
                                                .aria_level(1)
                                                .aria_label(t!("app-name"))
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
                            .when(self.can_go_back, |this| {
                                return this.child(
                                    Button::new("login-back-button")
                                        .ghost()
                                        .small()
                                        .label(t!("login-back"))
                                        .on_click(cx.listener(|_this, _event, _window, cx| {
                                            cx.emit(LoginEvent::Back);
                                        })),
                                );
                            }),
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
                            .disabled(busy)
                            .w_full()
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.submit(cx);
                            })),
                    )
                    .when_some(self.saved_sessions_list(&theme, cx), |this, list| {
                        return this.child(list);
                    }),
            );
    }
}
