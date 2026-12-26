/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyDownEvent, Render, ScrollHandle, SharedString, Task, Window, div, prelude::*,
    px, svg,
};

use i18n::t;
use jellyfin::{JellyfinError, MediaLibrary, RemoteDevice, Session, UserProfile};
use state::toast::{Kind, Toasts};
use storage::StoredSession;
use ui::{
    ActiveTheme as _, Artwork, Button, Input, Label, PRESS_SCALE_CARD, Pressing as _, Scrollbar,
    Scroller, Switch, Text, Wash,
};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dialog::{self, ConfirmDialogSpec, DIALOG_WIDTH, DialogOverlay};

const PANEL_PAD: f32 = 32.0;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const NAV_WIDTH: f32 = 192.0;
const NAV_GAP: f32 = 28.0;
const ENTRY_HEIGHT: f32 = 36.0;
const ENTRY_ICON: f32 = 16.0;
const INDEX_ICON_TILE: f32 = 34.0;
const CONTENT_MAX_WIDTH: f32 = 960.0;
const WASH_HEIGHT: f32 = 280.0;
const WASH_ALPHA: f32 = 0.35;
const HERO_AVATAR_SIZE: f32 = 68.0;
const PROFILE_AVATAR_SIZE: f32 = 68.0;
const SMALL_AVATAR_SIZE: f32 = 36.0;
const DEVICE_ICON_BOX: f32 = 36.0;
const NARROW_BREAKPOINT: f32 = 600.0;
const MEDIUM_BREAKPOINT: f32 = 900.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    Narrow,
    Medium,
    Wide,
}

fn layout_mode(width: f32) -> LayoutMode {
    if width < NARROW_BREAKPOINT {
        return LayoutMode::Narrow;
    }
    if width < MEDIUM_BREAKPOINT {
        return LayoutMode::Medium;
    }
    return LayoutMode::Wide;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Profile,
    Sessions,
}

impl Section {
    const ALL: [Self; 2] = [Self::Profile, Self::Sessions];

    fn id(self) -> &'static str {
        return match self {
            Self::Profile => "account-nav-profile",
            Self::Sessions => "account-nav-sessions",
        };
    }

    fn icon(self) -> &'static str {
        return match self {
            Self::Profile => "icons/circle-user-round.svg",
            Self::Sessions => "icons/monitor.svg",
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::Profile => t!("account-nav-profile"),
            Self::Sessions => t!("account-nav-sessions"),
        };
    }

    fn description(self) -> SharedString {
        return match self {
            Self::Profile => t!("account-nav-profile-desc"),
            Self::Sessions => t!("account-nav-sessions-desc"),
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DeviceFilter {
    #[default]
    All,
    LastWeek,
    JelliumOnly,
}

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
    /// Reports the server-verified administrator flag so the sidebar badge stays in sync.
    ProfileLoaded { is_admin: bool },
    /// The active saved session was edited and re-authenticated.
    SessionUpdated(Box<StoredSession>),
    /// Opens or closes a root-level glass dialog overlay spanning the whole window.
    Dialog(Option<Entity<DialogOverlay>>),
}

impl EventEmitter<AccountEvent> for AccountView {}

enum DevicesLoad {
    Loading,
    Ready(Vec<RemoteDevice>),
    Forbidden,
    Failed(String),
}

enum EditTestState {
    Idle,
    Testing,
    Ok,
    Failed(String),
}

struct EditDialogState {
    stored: StoredSession,
    label: Entity<Input>,
    server: Entity<Input>,
    username: Entity<Input>,
    password: Entity<Input>,
    open_on_launch: bool,
    testing: EditTestState,
    saving: bool,
    error: Option<SharedString>,
}

enum DialogState {
    ConfirmRemove(StoredSession),
    ConfirmSignOutAll,
    EditAccount(EditDialogState),
}

/// The redesigned account screen opened from the sidebar footer. Displays the persistent
/// identity header, responsive `You` sub-navigation (`Profile`, `Sessions & devices`),
/// profile photo/password/library access management, saved accounts with edit dialog, and
/// signed-in devices with filtering and bulk sign-out.
pub struct AccountView {
    session: Session,
    saved: Vec<StoredSession>,
    launch_session_id: Option<i64>,
    profile: Option<UserProfile>,
    libraries: Vec<MediaLibrary>,
    devices: DevicesLoad,
    device_filter: DeviceFilter,
    revoking: Option<String>,
    revoking_all: bool,
    photo_busy: bool,
    section: Section,
    narrow_detail: bool,
    current_pw: Entity<Input>,
    new_pw: Entity<Input>,
    confirm_pw: Entity<Input>,
    pw_busy: bool,
    pw_error: Option<SharedString>,
    dialog: Option<DialogState>,
    focus_handle: FocusHandle,
    scrollbar: Entity<Scrollbar>,
    _profile_task: Option<Task<()>>,
    _devices_task: Option<Task<()>>,
}

impl Focusable for AccountView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        return self.focus_handle.clone();
    }
}

impl AccountView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let current_pw = cx.new(|cx| return Input::new("", cx).masked());
        let new_pw = cx.new(|cx| return Input::new("", cx).masked());
        let confirm_pw = cx.new(|cx| return Input::new("", cx).masked());
        let saved = storage::load_sessions();
        let launch_session_id = storage::load_meta("launch_session_id")
            .and_then(|raw| return raw.trim().parse::<i64>().ok());
        let mut this = Self {
            session,
            saved,
            launch_session_id,
            profile: None,
            libraries: Vec::new(),
            devices: DevicesLoad::Loading,
            device_filter: DeviceFilter::All,
            revoking: None,
            revoking_all: false,
            photo_busy: false,
            section: Section::Profile,
            narrow_detail: false,
            current_pw,
            new_pw,
            confirm_pw,
            pw_busy: false,
            pw_error: None,
            dialog: None,
            focus_handle: cx.focus_handle(),
            scrollbar,
            _profile_task: None,
            _devices_task: None,
        };
        this.load_profile(cx);
        this.load_devices(cx);
        return this;
    }

    fn set_dialog(&mut self, dialog: Option<DialogState>, cx: &mut Context<Self>) {
        let had = self.dialog.is_some();
        let has = dialog.is_some();
        self.dialog = dialog;
        if has && !had {
            let entity = cx.entity();
            let overlay = cx.new(|cx| {
                cx.observe(&entity, |_, _, cx| {
                    cx.notify();
                })
                .detach();
                let entity_for_render = entity.clone();
                let entity_for_dismiss = entity.clone();
                return DialogOverlay::new(
                    move |_window, cx| {
                        let theme = *cx.theme();
                        return entity_for_render
                            .read(cx)
                            .render_dialog(entity_for_render.clone(), &theme, cx);
                    },
                    move |cx| {
                        entity_for_dismiss.update(cx, |this, cx| {
                            this.set_dialog(None, cx);
                        });
                    },
                );
            });
            cx.emit(AccountEvent::Dialog(Some(overlay)));
        } else if !has && had {
            cx.emit(AccountEvent::Dialog(None));
        }
        cx.notify();
    }
    fn reload_saved(&mut self, cx: &mut Context<Self>) {
        self.saved = storage::load_sessions();
        self.launch_session_id = storage::load_meta("launch_session_id")
            .and_then(|raw| return raw.trim().parse::<i64>().ok());
        cx.notify();
    }

    fn load_profile(&mut self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let profile = jellyfin::user_profile(&session);
                    let libs = jellyfin::media_libraries(&session).unwrap_or_default();
                    return (profile, libs);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (profile_res, libs) = result;
                this.libraries = libs;
                if let Ok(profile) = profile_res {
                    let is_admin = profile.is_admin;
                    this.profile = Some(profile);
                    cx.emit(AccountEvent::ProfileLoaded { is_admin });
                }
                cx.notify();
            });
        });
        self._profile_task = Some(task);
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

    fn pick_and_upload_avatar(&mut self, cx: &mut Context<Self>) {
        if self.photo_busy {
            return;
        }
        self.photo_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let filter = ashpd::desktop::file_chooser::FileFilter::new("Images")
                        .mimetype("image/png")
                        .mimetype("image/jpeg")
                        .mimetype("image/webp");
                    let req = ashpd::desktop::file_chooser::OpenFileRequest::default()
                        .title("Select profile photo")
                        .multiple(false)
                        .filter(filter)
                        .send()
                        .await;
                    let response = match req {
                        Ok(req) => match req.response() {
                            Ok(resp) => resp,
                            Err(_) => return Ok(false),
                        },
                        Err(_) => return Ok(false),
                    };
                    let uri = match response.uris().first() {
                        Some(uri) => uri,
                        None => return Ok(false),
                    };
                    let raw = uri.as_str();
                    let path_str = raw.strip_prefix("file://").unwrap_or(raw);
                    let path = Path::new(path_str);
                    let bytes = match std::fs::read(path) {
                        Ok(bytes) => bytes,
                        Err(err) => return Err(err.to_string()),
                    };
                    let content_type = match path
                        .extension()
                        .and_then(|ext| return ext.to_str())
                        .map(|ext| return ext.to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("png") => "image/png",
                        Some("webp") => "image/webp",
                        _ => "image/jpeg",
                    };
                    return match jellyfin::upload_avatar(&session, &bytes, content_type) {
                        Ok(()) => Ok(true),
                        Err(err) => Err(err.to_string()),
                    };
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.photo_busy = false;
                match outcome {
                    Ok(true) => {
                        Toasts::show(Kind::Success, t!("account-profile-photo-updated"), cx);
                        this.load_profile(cx);
                    }
                    Ok(false) => {}
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-profile-photo-failed"),
                            err,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_avatar(&mut self, cx: &mut Context<Self>) {
        if self.photo_busy {
            return;
        }
        self.photo_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::delete_avatar(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.photo_busy = false;
                match result {
                    Ok(()) => {
                        Toasts::show(Kind::Success, t!("account-profile-photo-removed"), cx);
                        this.load_profile(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-profile-photo-failed"),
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

    fn submit_password(&mut self, cx: &mut Context<Self>) {
        if self.pw_busy {
            return;
        }
        let current = self.current_pw.read(cx).text().to_owned();
        let new_pw = self.new_pw.read(cx).text().to_owned();
        let confirm = self.confirm_pw.read(cx).text().to_owned();
        if new_pw.is_empty() {
            self.pw_error = Some(t!("account-password-empty"));
            cx.notify();
            return;
        }
        if new_pw != confirm {
            self.pw_error = Some(t!("account-password-mismatch"));
            cx.notify();
            return;
        }
        self.pw_error = None;
        self.pw_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::change_password(&session, &current, &new_pw);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pw_busy = false;
                match result {
                    Ok(()) => {
                        this.current_pw.update(cx, |input, cx| {
                            input.set_text("", cx);
                        });
                        this.new_pw.update(cx, |input, cx| {
                            input.set_text("", cx);
                        });
                        this.confirm_pw.update(cx, |input, cx| {
                            input.set_text("", cx);
                        });
                        Toasts::show(Kind::Success, t!("account-password-updated"), cx);
                    }
                    Err(JellyfinError::PasswordRejected) => {
                        this.pw_error = Some(t!("account-password-wrong"));
                    }
                    Err(err) => {
                        this.pw_error = Some(SharedString::from(err.to_string()));
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-password-failed"),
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

    fn revoke_device(&mut self, device: RemoteDevice, cx: &mut Context<Self>) {
        if self.revoking.is_some() || self.revoking_all {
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

    fn revoke_all_other_devices(&mut self, cx: &mut Context<Self>) {
        if self.revoking_all {
            return;
        }
        let targets: Vec<String> = match &self.devices {
            DevicesLoad::Ready(list) => list
                .iter()
                .filter(|item| return !item.is_current)
                .map(|item| return item.id.clone())
                .collect(),
            _ => Vec::new(),
        };
        if targets.is_empty() {
            self.set_dialog(None, cx);
            return;
        }
        self.revoking_all = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let (removed, failed) = cx
                .background_executor()
                .spawn(async move {
                    let mut removed = Vec::new();
                    let mut failed = 0usize;
                    for id in targets {
                        match jellyfin::revoke_device(&session, &id) {
                            Ok(()) => removed.push(id),
                            Err(_) => failed += 1,
                        }
                    }
                    return (removed, failed);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.revoking_all = false;
                this.set_dialog(None, cx);
                if let DevicesLoad::Ready(list) = &mut this.devices {
                    list.retain(|item| return !removed.contains(&item.id));
                }
                if failed == 0 {
                    Toasts::show(
                        Kind::Success,
                        t!("account-devices-signout-all-done", count = removed.len()),
                        cx,
                    );
                } else {
                    Toasts::show(Kind::Failed, t!("account-devices-signout-all-failed"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_saved(&mut self, stored: StoredSession, cx: &mut Context<Self>) {
        let id = stored.id;
        let name = stored.display_name().to_owned();
        let was_launch = self.launch_session_id == Some(id);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let res = storage::delete_session(id);
                    if res.is_ok() && was_launch {
                        let _ = storage::set_meta("launch_session_id", "");
                    }
                    return res;
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_dialog(None, cx);
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("account-session-removed", username = name),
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
                cx.notify();
            });
        })
        .detach();
    }

    fn open_edit_dialog(&mut self, stored: StoredSession, cx: &mut Context<Self>) {
        let initial_label = stored.label.clone().unwrap_or_default();
        let initial_server = stored.session.server.clone();
        let initial_user = stored.session.username.clone();
        let label = cx.new(|cx| {
            let mut input = Input::new(&stored.session.username, cx);
            if !initial_label.is_empty() {
                input.set_text(initial_label, cx);
            }
            return input;
        });
        let server = cx.new(|cx| {
            let mut input = Input::new("https://tv.example.org", cx);
            input.set_text(initial_server, cx);
            return input;
        });
        let username = cx.new(|cx| {
            let mut input = Input::new("", cx);
            input.set_text(initial_user, cx);
            return input;
        });
        let password = cx.new(|cx| {
            return Input::new(t!("account-edit-password-placeholder"), cx).masked();
        });
        let open_on_launch = self.launch_session_id == Some(stored.id);
        self.set_dialog(
            Some(DialogState::EditAccount(EditDialogState {
                stored,
                label,
                server,
                username,
                password,
                open_on_launch,
                testing: EditTestState::Idle,
                saving: false,
                error: None,
            })),
            cx,
        );
    }

    fn test_edit_connection(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::EditAccount(state)) = &mut self.dialog else {
            return;
        };
        if matches!(state.testing, EditTestState::Testing) || state.saving {
            return;
        }
        let stored = state.stored.clone();
        let server = state.server.read(cx).text().trim().to_owned();
        let username = state.username.read(cx).text().trim().to_owned();
        let password = state.password.read(cx).text().to_owned();
        state.testing = EditTestState::Testing;
        state.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if !password.is_empty() {
                        return jellyfin::sign_in(&server, &username, &password)
                            .map(|_| {});
                    }
                    let mut check = stored.session;
                    check.server = server.trim_end_matches('/').to_owned();
                    check.username = username;
                    return jellyfin::verify_session(&check);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(DialogState::EditAccount(state)) = &mut this.dialog {
                    state.testing = match result {
                        Ok(()) => EditTestState::Ok,
                        Err(err) => EditTestState::Failed(err.to_string()),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_edit_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::EditAccount(state)) = &mut self.dialog else {
            return;
        };
        if state.saving {
            return;
        }
        let stored = state.stored.clone();
        let label = state.label.read(cx).text().trim().to_owned();
        let server = state.server.read(cx).text().trim().to_owned();
        let username = state.username.read(cx).text().trim().to_owned();
        let password = state.password.read(cx).text().to_owned();
        let open_on_launch = state.open_on_launch;
        let previous_launch = self.launch_session_id;
        state.saving = true;
        state.error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome: Result<(Option<StoredSession>, bool), String> = cx
                .background_executor()
                .spawn(async move {
                    let server_changed =
                        server.trim_end_matches('/') != stored.session.server;
                    let user_changed = username != stored.session.username;
                    let reauth_session = if !password.is_empty() || server_changed || user_changed {
                        if password.is_empty() {
                            return Err("Enter your password to change the server or username.".to_owned());
                        }
                        match jellyfin::sign_in(&server, &username, &password) {
                            Ok(signed_in) => Some(signed_in),
                            Err(err) => return Err(err.to_string()),
                        }
                    } else {
                        None
                    };
                    let label_arg = match label.is_empty() {
                        true => Some(""),
                        false => Some(label.as_str()),
                    };
                    let updated = match storage::update_session(
                        stored.id,
                        label_arg,
                        reauth_session.as_ref(),
                    ) {
                        Ok(row) => row,
                        Err(err) => return Err(err.to_string()),
                    };
                    if open_on_launch {
                        let _ = storage::set_meta("launch_session_id", &stored.id.to_string());
                    } else if previous_launch == Some(stored.id) {
                        let _ = storage::set_meta("launch_session_id", "");
                    }
                    return Ok((updated, reauth_session.is_some()));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok((updated, reauthed)) => {
                        this.set_dialog(None, cx);
                        this.reload_saved(cx);
                        if reauthed
                            && let Some(row) = updated
                            && row.is_active
                        {
                            this.session = row.session.clone();
                            cx.emit(AccountEvent::SessionUpdated(Box::new(row)));
                        }
                        Toasts::show(Kind::Success, t!("account-edit-saved"), cx);
                    }
                    Err(err) => {
                        if let Some(DialogState::EditAccount(state)) = &mut this.dialog {
                            state.saving = false;
                            state.error = Some(SharedString::from(err.clone()));
                        }
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-edit-save-failed"),
                            err,
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" {
            if self.dialog.is_some() {
                self.set_dialog(None, cx);
                cx.stop_propagation();
                return;
            }
            let width = f32::from(window.bounds().size.width);
            if layout_mode(width) == LayoutMode::Narrow && self.narrow_detail {
                self.narrow_detail = false;
                cx.notify();
                cx.stop_propagation();
            }
        }
    }

    fn wash(&self, theme: &ui::Theme) -> impl IntoElement {
        let wash = Wash::new()
            .corner_radius(theme.radius)
            .blob(
                Hsla {
                    a: WASH_ALPHA,
                    ..theme.primary
                },
                [0.18, 0.12],
                [0.45, 0.72],
            )
            .blob(
                Hsla {
                    a: WASH_ALPHA * 0.85,
                    ..theme.status_info
                },
                [0.72, 0.06],
                [0.45, 0.82],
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
        let date = raw.get(0..10).unwrap_or(raw);
        return Self::format_date(date);
    }

    fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
        let y = match month <= 2 {
            true => year - 1,
            false => year,
        };
        let era = match y >= 0 {
            true => y,
            false => y - 399,
        } / 400;
        let yoe = (y - era * 400) as u64;
        let mp = match month > 2 {
            true => month - 3,
            false => month + 9,
        };
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        return era * 146_097 + doe as i64 - 719_468;
    }

    fn is_within_days(iso_ts: Option<&str>, max_days: i64) -> bool {
        let Some(raw) = iso_ts else {
            return false;
        };
        let date = raw.get(0..10).unwrap_or(raw);
        let mut parts = date.split('-');
        let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        let (Ok(year), Ok(month), Ok(day)) =
            (y.parse::<i64>(), m.parse::<u64>(), d.parse::<u64>())
        else {
            return false;
        };
        let now_days = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(dur) => (dur.as_secs() / 86_400) as i64,
            Err(_) => return true,
        };
        let item_days = Self::days_from_civil(year, month, day);
        return (now_days - item_days) <= max_days;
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

    fn pill_badge(label: SharedString, color: Hsla, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .flex_none()
            .px(px(8.0))
            .py(px(2.0))
            .rounded_full()
            .bg(color.opacity(0.16))
            .border_1()
            .border_color(color.opacity(0.35))
            .text_size(theme.text(Text::Small))
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .child(label);
    }

    fn avatar_circle(&self, size: f32, theme: &ui::Theme) -> AnyElement {
        let url = self
            .profile
            .as_ref()
            .and_then(|profile| return jellyfin::avatar_url(&self.session, profile, (size * 2.0) as u32));
        if let Some(url) = url {
            return div()
                .size(px(size))
                .flex_none()
                .rounded_full()
                .overflow_hidden()
                .bg(theme.primary)
                .child(Artwork::new(Some(url)).size(px(size)).circle())
                .into_any_element();
        }
        return div()
            .size(px(size))
            .flex_none()
            .rounded_full()
            .bg(theme.primary)
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme.text(Text::Display))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.primary_foreground)
            .child(Self::initial_of(&self.session.username))
            .into_any_element();
    }

    fn hero_header(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let server_display = Self::display_server(&self.session.server);
        let signed_in_at = self
            .saved
            .iter()
            .find(|item| return item.matches(&self.session))
            .and_then(|item| return item.signed_in_at.as_deref())
            .map(Self::format_date);
        let subtitle = match signed_in_at {
            Some(date) => format!(
                "{server_display} · {}",
                t!("account-signed-in-on", date = date)
            ),
            None => server_display,
        };
        let is_admin = self
            .profile
            .as_ref()
            .is_some_and(|profile| return profile.is_admin);

        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .min_w_0()
                    .child(self.avatar_circle(HERO_AVATAR_SIZE, theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Label::new(self.session.username.clone())
                                            .heading("account-title", 1)
                                            .text_size(theme.text(Text::Display))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .when(is_admin, |this| {
                                        return this.child(Self::pill_badge(
                                            t!("account-role-admin"),
                                            theme.primary,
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
                        dialog::danger_outline_button(
                            "sign-out-button",
                            t!("account-sign-out"),
                            theme,
                        )
                        .small()
                        .on_click(cx.listener(|_this, _event, _window, cx| {
                            cx.emit(AccountEvent::SignedOut);
                        })),
                    ),
            );
    }

    fn nav_list(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut col = div()
            .w(px(NAV_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div().px(px(10.0)).pb(px(4.0)).child(
                    Label::new(t!("account-group-you"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        for section in Section::ALL {
            let active = self.section == section;
            col = col.child(
                Button::new(section.id())
                    .ghost()
                    .fill(
                        match active {
                            true => theme.secondary,
                            false => Hsla::transparent_black(),
                        },
                        theme.secondary_hover,
                    )
                    .w_full()
                    .h(px(ENTRY_HEIGHT))
                    .justify_start()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .tint(match active {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .leading(
                        svg()
                            .path(icons::path(section.icon()))
                            .size(px(ENTRY_ICON))
                            .flex_none()
                            .text_color(match active {
                                true => theme.primary,
                                false => theme.muted_foreground,
                            }),
                    )
                    .label(section.label())
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.section = section;
                        this.narrow_detail = true;
                        cx.notify();
                    })),
            );
        }
        return col;
    }

    fn section_tabs(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().flex_wrap().items_center().gap(px(8.0));
        for section in Section::ALL {
            let active = self.section == section;
            row = row.child(
                Button::new(format!("{}-tab", section.id()))
                    .ghost()
                    .small()
                    .fill(
                        match active {
                            true => theme.secondary,
                            false => theme.popover.opacity(0.55),
                        },
                        theme.secondary_hover,
                    )
                    .border_1()
                    .border_color(match active {
                        true => theme.primary.opacity(0.35),
                        false => theme.border.opacity(0.6),
                    })
                    .tint(match active {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .label(section.label())
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.section = section;
                        cx.notify();
                    })),
            );
        }
        return row;
    }

    fn narrow_index(
        &self,
        theme: &ui::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.6))
            .overflow_hidden()
            .flex()
            .flex_col();
        for (idx, section) in Section::ALL.iter().copied().enumerate() {
            let press_id = gpui::ElementId::from(SharedString::from(format!(
                "{}-index-press",
                section.id()
            )));
            list = list.child(
                div()
                    .id(SharedString::from(format!("{}-index", section.id())))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px(px(16.0))
                    .py(px(14.0))
                    .when(idx + 1 < Section::ALL.len(), |this| {
                        return this.border_b_1().border_color(theme.border.opacity(0.5));
                    })
                    .hover(|style| return style.bg(theme.secondary_hover))
                    .pressing(&press_id, PRESS_SCALE_CARD, window, cx)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.section = section;
                        this.narrow_detail = true;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(INDEX_ICON_TILE))
                                    .flex_none()
                                    .rounded(theme.radius)
                                    .bg(theme.secondary)
                                    .border_1()
                                    .border_color(theme.border.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path(icons::path(section.icon()))
                                            .size(px(16.0))
                                            .text_color(theme.primary),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .min_w_0()
                                    .child(
                                        Label::new(section.label())
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(
                                        Label::new(section.description())
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    ),
                            ),
                    )
                    .child(
                        svg()
                            .path(icons::path("icons/chevron-right.svg"))
                            .size(px(16.0))
                            .flex_none()
                            .text_color(theme.muted_foreground),
                    ),
            );
        }
        return list;
    }

    fn readonly_field(label: SharedString, value: SharedString, theme: &ui::Theme) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                Label::new(label)
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .w_full()
                    .h(px(38.0))
                    .px(px(12.0))
                    .rounded(theme.radius)
                    .bg(theme.background.opacity(0.45))
                    .border_1()
                    .border_color(theme.border.opacity(0.7))
                    .flex()
                    .items_center()
                    .child(Label::new(value).text_color(theme.foreground)),
            );
    }

    fn card_shell(theme: &ui::Theme) -> gpui::Div {
        return div()
            .w_full()
            .p(px(20.0))
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .flex()
            .flex_col()
            .gap_4();
    }

    fn profile_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let has_avatar = self
            .profile
            .as_ref()
            .is_some_and(|profile| return profile.primary_image_tag.is_some());
        let is_admin = self
            .profile
            .as_ref()
            .is_some_and(|profile| return profile.is_admin);
        let role_label = match is_admin {
            true => t!("account-role-admin"),
            false => t!("account-role-user"),
        };

        let profile_card = Self::card_shell(theme)
            .child(
                Label::new(t!("account-profile-heading"))
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.avatar_circle(PROFILE_AVATAR_SIZE, theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                Button::new("account-photo-change")
                                    .outline()
                                    .small()
                                    .disabled(self.photo_busy)
                                    .label(t!("account-profile-photo-change"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.pick_and_upload_avatar(cx);
                                    })),
                            )
                            .child(
                                Button::new("account-photo-remove")
                                    .outline()
                                    .small()
                                    .disabled(self.photo_busy || !has_avatar)
                                    .label(t!("account-profile-photo-remove"))
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.remove_avatar(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(Self::readonly_field(
                        t!("account-profile-username"),
                        SharedString::from(self.session.username.clone()),
                        theme,
                    ))
                    .child(
                        Label::new(t!("account-profile-username-note"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(Self::readonly_field(
                t!("account-profile-role"),
                role_label,
                theme,
            ));

        let library_chips: Vec<SharedString> = match &self.profile {
            Some(profile) if profile.enable_all_folders => {
                vec![t!("account-profile-libraries-all")]
            }
            Some(profile) => {
                let mut names = Vec::new();
                for id in &profile.enabled_folders {
                    if let Some(lib) = self.libraries.iter().find(|lib| return &lib.id == id) {
                        names.push(SharedString::from(lib.name.clone()));
                    }
                }
                if names.is_empty() && !self.libraries.is_empty() {
                    self.libraries
                        .iter()
                        .map(|lib| return SharedString::from(lib.name.clone()))
                        .collect()
                } else {
                    names
                }
            }
            None => self
                .libraries
                .iter()
                .map(|lib| return SharedString::from(lib.name.clone()))
                .collect(),
        };

        let libraries_card = Self::card_shell(theme)
            .child(
                Label::new(t!("account-profile-libraries-heading"))
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(match library_chips.is_empty() {
                true => Label::new(t!("account-profile-libraries-none"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground)
                    .into_any_element(),
                false => div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(library_chips.into_iter().map(|name| {
                        return div()
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded_full()
                            .bg(theme.secondary.opacity(0.75))
                            .border_1()
                            .border_color(theme.border.opacity(0.7))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.foreground)
                            .child(name);
                    }))
                    .into_any_element(),
            })
            .child(
                Label::new(t!("account-profile-libraries-note"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            );

        let password_card = Self::card_shell(theme)
            .child(
                Label::new(t!("account-password-heading"))
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        Label::new(t!("account-password-current"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    )
                    .child(self.current_pw.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        Label::new(t!("account-password-new"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    )
                    .child(self.new_pw.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        Label::new(t!("account-password-confirm"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    )
                    .child(self.confirm_pw.clone()),
            )
            .when_some(self.pw_error.clone(), |this, err| {
                return this.child(
                    Label::new(err)
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.danger),
                );
            })
            .child(
                div().flex().child(
                    Button::new("account-password-submit")
                        .primary()
                        .small()
                        .disabled(self.pw_busy)
                        .label(t!("account-password-update"))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.submit_password(cx);
                        })),
                ),
            )
            .child(
                Label::new(t!("account-password-note"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            );

        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_5()
            .child(
                div()
                    .flex_1()
                    .min_w(px(260.0))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(profile_card)
                    .child(libraries_card),
            )
            .child(div().flex_1().min_w(px(260.0)).child(password_card));
    }

    fn saved_accounts_card(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();

        for item in &self.saved {
            let is_current = item.matches(&self.session);
            let display_name = item.display_name().to_owned();
            let server_display = Self::display_server(&item.session.server);
            let subtitle = match display_name != item.session.username {
                true => format!("{} · {server_display}", item.session.username),
                false => server_display,
            };
            let stored_for_edit = item.clone();
            let stored_for_switch = item.clone();
            let stored_for_remove = item.clone();

            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px(px(16.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(theme.border.opacity(0.5))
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
                                    .child(Self::initial_of(&display_name)),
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
                                                Label::new(display_name)
                                                    .font_weight(FontWeight::MEDIUM),
                                            )
                                            .when(is_current, |this| {
                                                return this.child(Self::pill_badge(
                                                    t!("account-active-badge"),
                                                    theme.status_success,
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_none()
                            .when(!is_current, |this| {
                                return this.child(
                                    Button::new(format!("account-saved-switch-{}", item.id))
                                        .outline()
                                        .small()
                                        .label(t!("account-switch"))
                                        .on_click(cx.listener(move |_this, _event, _window, cx| {
                                            cx.emit(AccountEvent::SwitchSession(Box::new(
                                                stored_for_switch.clone(),
                                            )));
                                        })),
                                );
                            })
                            .child(
                                Button::new(format!("account-saved-edit-{}", item.id))
                                    .outline()
                                    .small()
                                    .label(t!("account-saved-edit"))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.open_edit_dialog(stored_for_edit.clone(), cx);
                                    })),
                            )
                            .when(!is_current, |this| {
                                return this.child(
                                    dialog::danger_outline_button(
                                        format!("account-saved-remove-{}", item.id),
                                        t!("account-saved-remove"),
                                        theme,
                                    )
                                    .small()
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        this.set_dialog(
                                            Some(DialogState::ConfirmRemove(
                                                stored_for_remove.clone(),
                                            )),
                                            cx,
                                        );
                                    })),
                                );
                            }),
                    ),
            );
        }

        list = list.child(
            div().px(px(16.0)).py(px(10.0)).flex().child(
                Button::new("account-saved-add")
                    .ghost()
                    .small()
                    .tint(theme.primary)
                    .leading(
                        svg()
                            .path(icons::path("icons/plus.svg"))
                            .size(px(14.0))
                            .flex_none()
                            .text_color(theme.primary),
                    )
                    .label(t!("account-saved-add"))
                    .on_click(cx.listener(|_this, _event, _window, cx| {
                        cx.emit(AccountEvent::SwitchServer);
                    })),
            ),
        );

        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new(t!("account-saved-heading-v2"))
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(list);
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
        let version_or_name = match (device.is_current, &device.app_version) {
            (true, Some(version)) => format!("Jellium {version}"),
            _ => device.name.clone(),
        };
        let subtitle = match activity.is_empty() {
            true => SharedString::from(version_or_name),
            false => t!(
                "account-device-meta",
                device = version_or_name,
                activity = activity.as_ref()
            ),
        };
        let icon = Self::device_icon(&device.app_name, &device.name);
        let is_revoking =
            self.revoking_all || self.revoking.as_deref() == Some(device.id.as_str());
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
                return this.border_b_1().border_color(theme.border.opacity(0.5));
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
                            .border_color(theme.border.opacity(0.65))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(icons::path(icon))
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
                                            theme.primary,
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

    fn matches_filter(device: &RemoteDevice, filter: DeviceFilter) -> bool {
        return match filter {
            DeviceFilter::All => true,
            DeviceFilter::LastWeek => {
                device.is_current || Self::is_within_days(device.last_activity.as_deref(), 7)
            }
            DeviceFilter::JelliumOnly => {
                device.is_current || device.app_name.to_lowercase().contains("jellium")
            }
        };
    }

    fn devices_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let other_count = match &self.devices {
            DevicesLoad::Ready(list) => list.iter().filter(|d| return !d.is_current).count(),
            _ => 0,
        };

        let mut card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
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
                let filtered: Vec<RemoteDevice> = if list.is_empty() {
                    vec![self.current_device_fallback()]
                } else {
                    list.iter()
                        .filter(|d| return Self::matches_filter(d, self.device_filter))
                        .cloned()
                        .collect()
                };
                if filtered.is_empty() {
                    card = card.child(
                        div().px(px(16.0)).py(px(14.0)).child(
                            Label::new(t!("account-devices-filter-empty"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                    );
                } else {
                    let total = filtered.len();
                    for (idx, device) in filtered.into_iter().enumerate() {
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

        let filters = [
            (DeviceFilter::All, "account-devices-filter-all", t!("account-devices-filter-all")),
            (DeviceFilter::LastWeek, "account-devices-filter-week", t!("account-devices-filter-week")),
            (DeviceFilter::JelliumOnly, "account-devices-filter-jellium", t!("account-devices-filter-jellium")),
        ];
        let mut filter_row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (filter, id, label) in filters {
            let active = self.device_filter == filter;
            filter_row = filter_row.child(
                Button::new(id)
                    .ghost()
                    .small()
                    .fill(
                        match active {
                            true => theme.secondary,
                            false => theme.popover.opacity(0.45),
                        },
                        theme.secondary_hover,
                    )
                    .border_1()
                    .border_color(match active {
                        true => theme.border,
                        false => theme.border.opacity(0.55),
                    })
                    .tint(match active {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .label(label)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.device_filter = filter;
                        cx.notify();
                    })),
            );
        }

        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(
                                Label::new(t!("account-devices-heading"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(filter_row),
                    )
                    .when(other_count > 0, |this| {
                        return this.child(
                            dialog::danger_outline_button(
                                "account-devices-signout-all",
                                t!("account-devices-signout-all"),
                                theme,
                            )
                            .small()
                            .disabled(self.revoking_all)
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.set_dialog(Some(DialogState::ConfirmSignOutAll), cx);
                            })),
                        );
                    }),
            )
            .child(card);
    }

    fn sessions_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(self.saved_accounts_card(theme, cx))
            .child(self.devices_section(theme, cx));
    }

    fn render_dialog(
        &self,
        entity: Entity<Self>,
        theme: &ui::Theme,
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let dialog_state = self.dialog.as_ref()?;
        match dialog_state {
            DialogState::ConfirmRemove(stored) => {
                let name = stored.display_name().to_owned();
                let stored_confirm = stored.clone();
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-remove"),
                        title: t!("account-remove-confirm-title", name = name),
                        message: t!("account-remove-confirm-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-remove-confirm-action"),
                        destructive: true,
                        busy: false,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            let stored = stored_confirm.clone();
                            entity_confirm.update(cx, |this, cx| {
                                this.remove_saved(stored, cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::ConfirmSignOutAll => {
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-signout-all"),
                        title: t!("account-devices-signout-all-title"),
                        message: t!("account-devices-signout-all-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-devices-signout-all-confirm"),
                        destructive: true,
                        busy: self.revoking_all,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            entity_confirm.update(cx, |this, cx| {
                                this.revoke_all_other_devices(cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::EditAccount(state) => {
                let entity_dismiss = entity.clone();
                let entity_cancel = entity.clone();
                let entity_toggle = entity.clone();
                let entity_test = entity.clone();
                let entity_save = entity;
                let testing = matches!(state.testing, EditTestState::Testing);
                let test_feedback = match &state.testing {
                    EditTestState::Idle => None,
                    EditTestState::Testing => {
                        Some((t!("account-edit-testing"), theme.muted_foreground))
                    }
                    EditTestState::Ok => {
                        Some((t!("account-edit-test-ok"), theme.status_success))
                    }
                    EditTestState::Failed(err) => Some((
                        t!("account-edit-test-failed", err = err.as_str()),
                        theme.danger,
                    )),
                };
                let body = div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!("account-edit-title"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("account-edit-desc"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-edit-label"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.label.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-edit-server"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.server.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-edit-username"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.username.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-edit-password"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.password.clone())
                            .child(
                                Label::new(t!("account-edit-password-note"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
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
                                        Label::new(t!("account-edit-launch"))
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(
                                        Label::new(t!("account-edit-launch-desc"))
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    ),
                            )
                            .child(
                                Switch::new("account-edit-launch-toggle", state.open_on_launch)
                                    .on_click(move |_ev, _window, cx| {
                                        entity_toggle.update(cx, |this, cx| {
                                            if let Some(DialogState::EditAccount(state)) =
                                                &mut this.dialog
                                            {
                                                state.open_on_launch = !state.open_on_launch;
                                                cx.notify();
                                            }
                                        });
                                    }),
                            ),
                    )
                    .when_some(test_feedback, |this, (msg, color)| {
                        return this.child(
                            Label::new(msg)
                                .text_size(theme.text(Text::Small))
                                .text_color(color),
                        );
                    })
                    .when_some(state.error.clone(), |this, err| {
                        return this.child(
                            Label::new(err)
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.danger),
                        );
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("account-edit-test")
                                    .outline()
                                    .small()
                                    .disabled(testing || state.saving)
                                    .label(match testing {
                                        true => t!("account-edit-testing"),
                                        false => t!("account-edit-test"),
                                    })
                                    .on_click(move |_ev, _window, cx| {
                                        entity_test.update(cx, |this, cx| {
                                            this.test_edit_connection(cx);
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("account-edit-cancel")
                                            .outline()
                                            .small()
                                            .disabled(state.saving)
                                            .label(t!("account-cancel"))
                                            .on_click(move |_ev, _window, cx| {
                                                entity_cancel.update(cx, |this, cx| {
                                                    this.set_dialog(None, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("account-edit-save")
                                            .primary()
                                            .small()
                                            .disabled(state.saving)
                                            .label(t!("account-edit-save"))
                                            .on_click(move |_ev, _window, cx| {
                                                entity_save.update(cx, |this, cx| {
                                                    this.save_edit_dialog(cx);
                                                });
                                            }),
                                    ),
                            ),
                    );

                return Some(
                    dialog::dialog_shell(
                        "account-edit-dialog",
                        DIALOG_WIDTH,
                        theme,
                        cx,
                        move |_ev, _window, cx| {
                            entity_dismiss.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        },
                        body,
                    )
                    .into_any_element(),
                );
            }
        }
    }
}

impl Render for AccountView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let width = f32::from(window.bounds().size.width);
        let mode = layout_mode(width);
        let narrow = width < NARROW_WIDTH;
        let top_pad = match narrow {
            true => NARROW_HEAD,
            false => PANEL_PAD,
        };
        let section_body = match self.section {
            Section::Profile => self.profile_section(&theme, cx).into_any_element(),
            Section::Sessions => self.sessions_section(&theme, cx).into_any_element(),
        };

        let content = match mode {
            LayoutMode::Narrow if !self.narrow_detail => div()
                .w_full()
                .max_w(px(CONTENT_MAX_WIDTH))
                .pt(px(top_pad))
                .px(px(PANEL_PAD))
                .pb(px(PANEL_PAD * 1.5))
                .flex()
                .flex_col()
                .gap_6()
                .child(self.hero_header(&theme, cx))
                .child(self.narrow_index(&theme, window, cx))
                .child(
                    Label::new(t!("account-footer-note"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element(),
            LayoutMode::Narrow => div()
                .w_full()
                .max_w(px(CONTENT_MAX_WIDTH))
                .pt(px(top_pad))
                .px(px(PANEL_PAD))
                .pb(px(PANEL_PAD * 1.5))
                .flex()
                .flex_col()
                .gap_5()
                .child(
                    div()
                        .id("account-narrow-back")
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(|style| return style.opacity(0.8))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.narrow_detail = false;
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(icons::path("icons/chevron-left.svg"))
                                .size(px(14.0))
                                .flex_none()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            Label::new(t!("account-back"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(self.hero_header(&theme, cx))
                .child(
                    Label::new(self.section.label())
                        .text_size(theme.text(Text::Title))
                        .font_weight(FontWeight::BOLD),
                )
                .child(section_body)
                .into_any_element(),
            LayoutMode::Medium => div()
                .w_full()
                .max_w(px(CONTENT_MAX_WIDTH))
                .pt(px(top_pad))
                .px(px(PANEL_PAD))
                .pb(px(PANEL_PAD * 1.5))
                .flex()
                .flex_col()
                .gap_5()
                .child(self.hero_header(&theme, cx))
                .child(self.section_tabs(&theme, cx))
                .child(section_body)
                .child(
                    Label::new(t!("account-footer-note"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element(),
            LayoutMode::Wide => div()
                .w_full()
                .max_w(px(CONTENT_MAX_WIDTH))
                .pt(px(top_pad))
                .px(px(PANEL_PAD))
                .pb(px(PANEL_PAD * 1.5))
                .flex()
                .flex_col()
                .gap_6()
                .child(self.hero_header(&theme, cx))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(px(NAV_GAP))
                        .child(self.nav_list(&theme, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_6()
                                .child(section_body)
                                .child(
                                    Label::new(t!("account-footer-note"))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                ),
                        ),
                )
                .into_any_element(),
        };

        return div()
            .id("account-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .overflow_hidden()
            .child(self.wash(&theme))
            .child(
                Scroller::new("account-scroll", &self.scrollbar)
                    .size_full()
                    .child(content),
            )
            .child(self.scrollbar.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_mode_matches_breakpoints() {
        assert_eq!(layout_mode(480.0), LayoutMode::Narrow);
        assert_eq!(layout_mode(599.0), LayoutMode::Narrow);
        assert_eq!(layout_mode(600.0), LayoutMode::Medium);
        assert_eq!(layout_mode(899.0), LayoutMode::Medium);
        assert_eq!(layout_mode(900.0), LayoutMode::Wide);
    }

    #[test]
    fn days_from_civil_computes_known_dates() {
        assert_eq!(AccountView::days_from_civil(1970, 1, 1), 0);
        assert_eq!(AccountView::days_from_civil(1970, 1, 2), 1);
        assert_eq!(
            AccountView::days_from_civil(2026, 12, 26)
                - AccountView::days_from_civil(2026, 12, 19),
            7
        );
    }
}
