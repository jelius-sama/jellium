/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    AnyElement, Context, EventEmitter, FontWeight, Hsla, IntoElement, Render, ScrollHandle,
    SharedString, Task, Window, div, prelude::*, px, svg,
};

use i18n::t;
use jellyfin::{JellyfinError, RemoteDevice, Session};
use state::toast::{Kind, Toasts};
use storage::StoredSession;
use ui::{ActiveTheme as _, Button, Label, Scrollbar, Scroller, Text, Wash};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};

const PANEL_PAD: f32 = 32.0;
const CONTENT_MAX_WIDTH: f32 = 760.0;
const WASH_HEIGHT: f32 = 280.0;
const WASH_ALPHA: f32 = 0.35;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const AVATAR_SIZE: f32 = 54.0;
const SMALL_AVATAR_SIZE: f32 = 36.0;
const DEVICE_ICON_BOX: f32 = 36.0;

// TODO: Add options to update the user's profile (display name, password, avatar).
// TODO: Add server management controls when the signed-in user is an administrator
// (dashboard status, library scans, user management, tasks, logs).
// TODO: Add additional session features such as device renaming, session notes,
// and automatic token refresh hints.

/// What the account page tells the rest of the app.
pub enum AccountEvent {
    /// The user signed out of the active session, so the app should revoke/remove it and
    /// open the sign-in screen.
    SignedOut,
    /// The user wants to sign into another server or manage saved sessions without signing
    /// out of the active session.
    SwitchServer,
    /// The user chose another saved session to become the active session.
    SwitchSession(Box<StoredSession>),
}

impl EventEmitter<AccountEvent> for AccountView {}

enum DevicesLoad {
    Loading,
    Ready(Vec<RemoteDevice>),
    Forbidden,
    Failed(String),
}

/// The account and sessions screen opened from the sidebar footer. Displays the active
/// session card, a switcher when multiple sessions are saved locally, and the devices
/// signed into the Jellyfin server.
pub struct AccountView {
    session: Session,
    saved: Vec<StoredSession>,
    devices: DevicesLoad,
    revoking: Option<String>,
    scrollbar: gpui::Entity<Scrollbar>,
    _devices_task: Option<Task<()>>,
}

impl AccountView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let saved = storage::load_sessions();
        let mut this = Self {
            session,
            saved,
            devices: DevicesLoad::Loading,
            revoking: None,
            scrollbar,
            _devices_task: None,
        };
        this.load_devices(cx);
        return this;
    }

    fn reload_saved(&mut self, cx: &mut Context<Self>) {
        self.saved = storage::load_sessions();
        cx.notify();
    }

    fn load_devices(&mut self, cx: &mut Context<Self>) {
        self.devices = DevicesLoad::Loading;
        let session = self.session.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::devices(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.devices = match result {
                    Ok(list) => DevicesLoad::Ready(list),
                    Err(JellyfinError::Status(status))
                        if matches!(status.as_u16(), 401 | 403) =>
                    {
                        DevicesLoad::Forbidden
                    }
                    Err(err) => DevicesLoad::Failed(err.to_string()),
                };
                cx.notify();
            });
        });
        self._devices_task = Some(task);
    }

    fn revoke_device(&mut self, device: RemoteDevice, cx: &mut Context<Self>) {
        if self.revoking.is_some() {
            return;
        }
        self.revoking = Some(device.id.clone());
        cx.notify();
        let session = self.session.clone();
        let device_id = device.id.clone();
        let device_name = device.name.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::revoke_device(&session, &device_id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.revoking = None;
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("account-device-revoked", device = device_name),
                            cx,
                        );
                        if let DevicesLoad::Ready(list) = &mut this.devices {
                            list.retain(|item| return item.id != device.id);
                        }
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-device-revoke-failed"),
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

    fn remove_saved(&mut self, stored: StoredSession, cx: &mut Context<Self>) {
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
                            t!("account-session-removed", username = username),
                            cx,
                        );
                        this.reload_saved(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-session-remove-failed"),
                            err.to_string(),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }

    fn wash(&self, theme: &ui::Theme) -> impl IntoElement {
        let wash = Wash::new()
            .corner_radius(theme.radius)
            .blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..theme.primary
                },
                [0.18, 0.15],
                [0.45, 0.70],
            )
            .blob(
                Hsla {
                    a: WASH_ALPHA * 0.85,
                    ..theme.status_info
                },
                [0.72, 0.05],
                [0.45, 0.80],
            );
        return div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(WASH_HEIGHT))
            .child(wash);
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

    fn format_date(iso: &str) -> String {
        let mut parts = iso.split('-');
        let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
            return iso.to_owned();
        };
        let month_name = match month {
            "01" => "Jan",
            "02" => "Feb",
            "03" => "Mar",
            "04" => "Apr",
            "05" => "May",
            "06" => "Jun",
            "07" => "Jul",
            "08" => "Aug",
            "09" => "Sep",
            "10" => "Oct",
            "11" => "Nov",
            "12" => "Dec",
            _ => return iso.to_owned(),
        };
        let day_num = day.trim_start_matches('0');
        let day_display = match day_num.is_empty() {
            true => "0",
            false => day_num,
        };
        return format!("{day_display} {month_name} {year}");
    }

    fn format_activity(raw: Option<&str>) -> String {
        let Some(raw) = raw else {
            return String::new();
        };
        // RFC 3339 timestamps start with YYYY-MM-DD.
        let date = raw.get(0..10).unwrap_or(raw);
        return Self::format_date(date);
    }

    fn device_icon(app_name: &str, device_name: &str) -> &'static str {
        let hay = format!("{app_name} {device_name}").to_lowercase();
        if hay.contains("android")
            || hay.contains("ios")
            || hay.contains("iphone")
            || hay.contains("pixel")
            || hay.contains("mobile")
            || hay.contains("phone")
        {
            return "icons/smartphone.svg";
        }
        if hay.contains("ipad") || hay.contains("tablet") {
            return "icons/tablet.svg";
        }
        if hay.contains("tv") || hay.contains("roku") || hay.contains("kodi") {
            return "icons/tv.svg";
        }
        return "icons/monitor.svg";
    }

    fn pill_badge(label: SharedString, accent: bool, theme: &ui::Theme) -> impl IntoElement {
        let (bg, border, fg) = match accent {
            true => (
                theme.primary.opacity(0.18),
                theme.primary.opacity(0.35),
                theme.primary,
            ),
            false => (theme.secondary, theme.border, theme.muted_foreground),
        };
        return div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded_full()
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(theme.text(Text::Small))
            .text_color(fg)
            .child(label);
    }

    fn hero_card(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let server_display = Self::display_server(&self.session.server);
        let meta = match &self.session.server_version {
            Some(version) => t!(
                "account-meta-with-version",
                server = server_display,
                version = version
            ),
            None => SharedString::from(server_display),
        };
        let signed_in_at = self
            .saved
            .iter()
            .find(|item| return item.matches(&self.session))
            .and_then(|item| return item.signed_in_at.as_deref())
            .map(Self::format_date);

        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_4()
            .p(px(20.0))
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.85))
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .min_w_0()
                    .child(
                        div()
                            .size(px(AVATAR_SIZE))
                            .flex_none()
                            .rounded_full()
                            .bg(theme.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(theme.text(Text::Title))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.primary_foreground)
                            .child(Self::initial_of(&self.session.username)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .min_w_0()
                            .child(
                                Label::new(self.session.username.clone())
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(meta)
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .when_some(signed_in_at, |this, date| {
                                return this.child(
                                    Label::new(t!("account-signed-in-on", date = date))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                );
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("account-switch-server")
                            .outline()
                            .small()
                            .label(t!("account-switch-server"))
                            .on_click(cx.listener(|_this, _event, _window, cx| {
                                cx.emit(AccountEvent::SwitchServer);
                            })),
                    )
                    .child(
                        Button::new("sign-out-button")
                            .outline()
                            .small()
                            .tint(theme.danger)
                            .label(t!("account-sign-out"))
                            .on_click(cx.listener(|_this, _event, _window, cx| {
                                cx.emit(AccountEvent::SignedOut);
                            })),
                    ),
            );
    }

    fn saved_sessions_section(
        &self,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.saved.len() <= 1 {
            return None;
        }
        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .flex()
            .flex_col();

        let total = self.saved.len();
        for (idx, item) in self.saved.iter().enumerate() {
            let is_current = item.matches(&self.session);
            let server_display = Self::display_server(&item.session.server);
            let stored_for_switch = item.clone();
            let stored_for_remove = item.clone();
            let row_id = SharedString::from(format!("account-saved-{}", item.id));
            let switch_id = SharedString::from(format!("account-saved-switch-{}", item.id));
            let remove_id = SharedString::from(format!("account-saved-remove-{}", item.id));

            let row = div()
                .id(row_id)
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px(px(16.0))
                .py(px(12.0))
                .when(idx + 1 < total, |this| {
                    return this.border_b_1().border_color(theme.border.opacity(0.6));
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(
                            div()
                                .size(px(SMALL_AVATAR_SIZE))
                                .flex_none()
                                .rounded_full()
                                .bg(match is_current {
                                    true => theme.primary,
                                    false => theme.secondary,
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(theme.text(Text::Small))
                                .font_weight(FontWeight::BOLD)
                                .text_color(match is_current {
                                    true => theme.primary_foreground,
                                    false => theme.foreground,
                                })
                                .child(Self::initial_of(&item.session.username)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Label::new(item.session.username.clone())
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .when(is_current, |this| {
                                            return this.child(Self::pill_badge(
                                                t!("account-active-badge"),
                                                true,
                                                theme,
                                            ));
                                        }),
                                )
                                .child(
                                    Label::new(server_display)
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                ),
                        ),
                )
                .when(!is_current, |this| {
                    return this.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_none()
                            .child(
                                Button::new(switch_id)
                                    .outline()
                                    .small()
                                    .label(t!("account-switch"))
                                    .on_click(cx.listener(move |_this, _event, _window, cx| {
                                        cx.emit(AccountEvent::SwitchSession(Box::new(
                                            stored_for_switch.clone(),
                                        )));
                                    })),
                            )
                            .child(
                                Button::new(remove_id)
                                    .ghost()
                                    .small()
                                    .icon("icons/trash-2.svg")
                                    .name(t!("account-remove-session"))
                                    .tint(theme.muted_foreground)
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.remove_saved(stored_for_remove.clone(), cx);
                                    })),
                            ),
                    );
                });

            list = list.child(row);
        }

        return Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    Label::new(t!("account-saved-heading"))
                        .heading("account-saved-heading", 2)
                        .text_size(theme.text(Text::Heading))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(list)
                .into_any_element(),
        );
    }

    fn device_row(
        &self,
        device: RemoteDevice,
        has_divider: bool,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = match device.is_current {
            true => t!("account-device-current-title", device = &device.name),
            false => SharedString::from(device.app_name.clone()),
        };
        let activity = match device.is_current {
            true => t!("account-device-active-now"),
            false => SharedString::from(Self::format_activity(device.last_activity.as_deref())),
        };
        let subtitle = match activity.is_empty() {
            true => SharedString::from(device.name.clone()),
            false => t!(
                "account-device-meta",
                device = &device.name,
                activity = activity.as_ref()
            ),
        };
        let icon = Self::device_icon(&device.app_name, &device.name);
        let is_revoking = self.revoking.as_deref() == Some(device.id.as_str());
        let btn_id = SharedString::from(format!("account-device-signout-{}", device.id));

        return div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px(px(16.0))
            .py(px(12.0))
            .when(has_divider, |this| {
                return this.border_b_1().border_color(theme.border.opacity(0.6));
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .size(px(DEVICE_ICON_BOX))
                            .flex_none()
                            .rounded(theme.radius)
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(icon)
                                    .size(px(16.0))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(Label::new(title).font_weight(FontWeight::MEDIUM))
                                    .when(device.is_current, |this| {
                                        return this.child(Self::pill_badge(
                                            t!("account-devices-this"),
                                            true,
                                            theme,
                                        ));
                                    }),
                            )
                            .child(
                                Label::new(subtitle)
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .when(!device.is_current, |this| {
                return this.child(
                    Button::new(btn_id)
                        .outline()
                        .small()
                        .disabled(is_revoking)
                        .label(t!("account-sign-out"))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.revoke_device(device.clone(), cx);
                        })),
                );
            });
    }

    fn current_device_fallback(&self) -> RemoteDevice {
        let name = jellyfin::device_name();
        return RemoteDevice {
            id: self.session.device_id.clone(),
            name,
            app_name: "Jellium".to_owned(),
            app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            last_activity: None,
            is_current: true,
        };
    }

    fn devices_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .flex()
            .flex_col();

        match &self.devices {
            DevicesLoad::Loading => {
                card = card.child(
                    div().px(px(16.0)).py(px(14.0)).child(
                        Label::new(t!("account-devices-loading"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    ),
                );
            }
            DevicesLoad::Ready(list) => {
                if list.is_empty() {
                    card = card.child(self.device_row(
                        self.current_device_fallback(),
                        false,
                        theme,
                        cx,
                    ));
                } else {
                    let total = list.len();
                    for (idx, device) in list.iter().cloned().enumerate() {
                        card = card.child(self.device_row(device, idx + 1 < total, theme, cx));
                    }
                }
            }
            DevicesLoad::Forbidden => {
                card = card
                    .child(self.device_row(self.current_device_fallback(), true, theme, cx))
                    .child(
                        div().px(px(16.0)).py(px(12.0)).child(
                            Label::new(t!("account-devices-admin-note"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                    );
            }
            DevicesLoad::Failed(detail) => {
                card = card
                    .child(self.device_row(self.current_device_fallback(), true, theme, cx))
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        Label::new(t!("account-devices-load-failed"))
                                            .text_size(theme.text(Text::Small))
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(
                                        Label::new(detail.clone())
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    ),
                            )
                            .child(
                                Button::new("account-devices-retry")
                                    .outline()
                                    .small()
                                    .label(t!("account-devices-retry"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.load_devices(cx);
                                        cx.notify();
                                    })),
                            ),
                    );
            }
        }

        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new(t!("account-devices-heading"))
                    .heading("account-devices-heading", 2)
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(card);
    }
}

impl Render for AccountView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let narrow = f32::from(window.bounds().size.width) < NARROW_WIDTH;
        let top_pad = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        return div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(self.wash(&theme))
            .child(
                Scroller::new("account-scroll", &self.scrollbar)
                    .size_full()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CONTENT_MAX_WIDTH))
                            .pt(px(top_pad))
                            .px(px(PANEL_PAD))
                            .pb(px(PANEL_PAD * 1.5))
                            .flex()
                            .flex_col()
                            .gap_6()
                            .child(
                                Label::new(t!("account-title"))
                                    .heading("account-title", 1)
                                    .text_size(theme.text(Text::Display))
                                    .font_weight(FontWeight::BOLD),
                            )
                            .child(self.hero_card(&theme, cx))
                            .when_some(self.saved_sessions_section(&theme, cx), |this, sec| {
                                return this.child(sec);
                            })
                            .child(self.devices_section(&theme, cx))
                            .child(
                                Label::new(t!("account-footer-note"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .child(self.scrollbar.clone());
    }
}
