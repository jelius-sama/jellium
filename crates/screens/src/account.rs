/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, ClipboardItem, Context, ElementId,
    Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, KeyDownEvent,
    Pixels, Render, ScrollHandle, SharedString, Task, Window, div, ease_out_quint, prelude::*, px,
    svg,
};

use i18n::t;
use jellyfin::{
    ActiveSession, ActivityEntry, ActivitySeverity, AdminUser, ApiKey, DashboardSnapshot,
    JellyfinError, MediaLibrary, RefreshMode, RemoteDevice, ScheduledTask, Session, TaskState,
    UserPolicyUpdate, UserProfile, VirtualLibrary,
};
use state::toast::{Kind, Toasts};
use storage::StoredSession;
use ui::{
    ActiveTheme as _, Artwork, Button, Input, Label, PRESS_SCALE_CARD, Pressing as _, Scrollbar,
    Scroller, Skeleton, Switch, Text, Wash,
};
use views::chrome::top_bar::{BAR_HEIGHT, NARROW_WIDTH};
use views::dialog::{self, ConfirmDialogSpec, DIALOG_WIDTH, DialogOverlay};
use views::dropdown::{self, DropdownView, Row as DropdownRow};

const PANEL_PAD: f32 = 32.0;
const NARROW_HEAD: f32 = BAR_HEIGHT + 24.0;
const NAV_WIDTH: f32 = 192.0;
const NAV_GAP: f32 = 28.0;
const ENTRY_HEIGHT: f32 = 36.0;
const ENTRY_ICON: f32 = 16.0;
const INDEX_ICON_TILE: f32 = 34.0;
const CONTENT_MAX_WIDTH: f32 = 960.0;
const SECTION_ENTER_SPAN: Duration = Duration::from_millis(220);
const SECTION_ENTER_SCALE: f32 = 0.965;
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
    Dashboard,
    Users,
    LibrariesTasks,
    Activity,
    ApiKeys,
}

impl Section {
    const YOU: [Self; 2] = [Self::Profile, Self::Sessions];
    const SERVER: [Self; 5] = [
        Self::Dashboard,
        Self::Users,
        Self::LibrariesTasks,
        Self::Activity,
        Self::ApiKeys,
    ];

    fn is_admin_only(self) -> bool {
        return matches!(
            self,
            Self::Dashboard
                | Self::Users
                | Self::LibrariesTasks
                | Self::Activity
                | Self::ApiKeys
        );
    }

    fn id(self) -> &'static str {
        return match self {
            Self::Profile => "account-nav-profile",
            Self::Sessions => "account-nav-sessions",
            Self::Dashboard => "account-nav-dashboard",
            Self::Users => "account-nav-users",
            Self::LibrariesTasks => "account-nav-libraries",
            Self::Activity => "account-nav-activity",
            Self::ApiKeys => "account-nav-api-keys",
        };
    }

    fn icon(self) -> &'static str {
        return match self {
            Self::Profile => "icons/circle-user-round.svg",
            Self::Sessions => "icons/monitor.svg",
            Self::Dashboard => "icons/layout-grid.svg",
            Self::Users => "icons/users-round-collaboration.svg",
            Self::LibrariesTasks => "icons/list.svg",
            Self::Activity => "icons/rotate-ccw-clock.svg",
            Self::ApiKeys => "icons/lock.svg",
        };
    }

    fn label(self) -> SharedString {
        return match self {
            Self::Profile => t!("account-nav-profile"),
            Self::Sessions => t!("account-nav-sessions"),
            Self::Dashboard => t!("account-nav-dashboard"),
            Self::Users => t!("account-nav-users"),
            Self::LibrariesTasks => t!("account-nav-libraries"),
            Self::Activity => t!("account-nav-activity"),
            Self::ApiKeys => t!("account-nav-api-keys"),
        };
    }

    fn description(self) -> SharedString {
        return match self {
            Self::Profile => t!("account-nav-profile-desc"),
            Self::Sessions => t!("account-nav-sessions-desc"),
            Self::Dashboard => t!("account-nav-dashboard-desc"),
            Self::Users => t!("account-nav-users-desc"),
            Self::LibrariesTasks => t!("account-nav-libraries-desc"),
            Self::Activity => t!("account-nav-activity-desc"),
            Self::ApiKeys => t!("account-nav-api-keys-desc"),
        };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ActivityFilter {
    #[default]
    All,
    Info,
    Warn,
    Error,
}

struct AddUserDialogState {
    username: Entity<Input>,
    password: Entity<Input>,
    confirm: Entity<Input>,
    submit_focus: FocusHandle,
    is_admin: bool,
    remote_access: bool,
    enable_all_folders: bool,
    enabled_folders: Vec<String>,
    saving: bool,
    error: Option<SharedString>,
}

struct ResetPasswordDialogState {
    user: AdminUser,
    remove_password: bool,
    new_pw: Entity<Input>,
    confirm_pw: Entity<Input>,
    submit_focus: FocusHandle,
    sign_out_all: bool,
    saving: bool,
    error: Option<SharedString>,
}

struct NewApiKeyDialogState {
    app_name: Entity<Input>,
    submit_focus: FocusHandle,
    saving: bool,
    error: Option<SharedString>,
}

struct KeyCreatedDialogState {
    name: String,
    token: String,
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
    /// Reports the server-verified administrator flag and avatar URL so the sidebar stays in sync.
    ProfileLoaded {
        is_admin: bool,
        avatar_url: Option<String>,
    },
    /// The signed-in user's username was renamed by an administrator.
    UsernameUpdated(String),
    /// The active saved session was edited and re-authenticated.
    SessionUpdated(Box<StoredSession>),
    /// Opens or closes a root-level glass dialog overlay spanning the whole window.
    Dialog(Option<Entity<DialogOverlay>>),
    /// Opens a frosted dropdown menu anchored to a trigger button on this screen.
    Dropdown(Entity<DropdownView>),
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
    save_focus: FocusHandle,
    open_on_launch: bool,
    testing: EditTestState,
    saving: bool,
    error: Option<SharedString>,
}

struct MessageDialogState {
    stream: ActiveSession,
    header: Entity<Input>,
    body: Entity<Input>,
    send_focus: FocusHandle,
    timeout_ms: u64,
    sending: bool,
    error: Option<SharedString>,
    duration_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

enum DialogState {
    ConfirmRemove(StoredSession),
    ConfirmSignOutAll,
    ConfirmRestart,
    ConfirmShutdown,
    ConfirmDeleteUser(AdminUser),
    ConfirmRevokeKey(ApiKey),
    EditAccount(EditDialogState),
    MessageStream(MessageDialogState),
    AddUser(AddUserDialogState),
    ResetPassword(ResetPasswordDialogState),
    NewApiKey(NewApiKeyDialogState),
    KeyCreated(KeyCreatedDialogState),
}

/// The redesigned account screen opened from the sidebar footer. Displays the persistent
/// identity header, responsive `You` (`Profile`, `Sessions & devices`) and admin-gated
/// `Server` (`Dashboard`, `Users`, `Libraries & tasks`, `Activity`, `API keys`)
/// sub-navigation, profile management, saved accounts, signed-in devices, server status,
/// active streams, user editor, libraries, tasks, activity log, and API keys.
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
    dashboard: Option<DashboardSnapshot>,
    dashboard_loading: bool,
    admin_busy: bool,
    refresh_bounds: HashMap<String, Rc<Cell<Option<Bounds<Pixels>>>>>,
    users: Vec<AdminUser>,
    users_loaded: bool,
    users_search: Entity<Input>,
    selected_user_id: Option<String>,
    user_name_input: Entity<Input>,
    user_save_focus: FocusHandle,
    user_reset_focus: FocusHandle,
    user_draft: Option<UserPolicyUpdate>,
    user_saving: bool,
    activity_entries: Vec<ActivityEntry>,
    activity_loaded: bool,
    activity_search: Entity<Input>,
    activity_filter: ActivityFilter,
    api_keys: Vec<ApiKey>,
    api_keys_loaded: bool,
    section: Section,
    section_anim_gen: u64,
    narrow_detail: bool,
    username_input: Entity<Input>,
    username_save_focus: FocusHandle,
    username_saving: bool,
    current_pw: Entity<Input>,
    new_pw: Entity<Input>,
    confirm_pw: Entity<Input>,
    pw_submit_focus: FocusHandle,
    pw_busy: bool,
    pw_error: Option<SharedString>,
    dialog: Option<DialogState>,
    focus_handle: FocusHandle,
    scrollbar: Entity<Scrollbar>,
    _profile_task: Option<Task<()>>,
    _devices_task: Option<Task<()>>,
    _admin_task: Option<Task<()>>,
    _admin_poll_task: Option<Task<()>>,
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
        let initial_username = session.username.clone();
        let username_input = cx.new(|cx| {
            let mut input = Input::new("", cx).compact();
            input.set_text(initial_username, cx);
            return input;
        });
        let user_name_input = cx.new(|cx| return Input::new("", cx).compact());
        let username_save_focus = cx.focus_handle();
        let pw_submit_focus = cx.focus_handle();
        let user_save_focus = cx.focus_handle();
        let user_reset_focus = cx.focus_handle();
        let current_pw = cx.new(|cx| return Input::new("", cx).masked());
        let new_pw = cx.new(|cx| return Input::new("", cx).masked());
        let confirm_pw = cx.new(|cx| return Input::new("", cx).masked());
        let users_search = cx.new(|cx| {
            return Input::new(t!("account-users-search"), cx)
                .icon(icons::path("icons/search.svg"))
                .compact();
        });
        let activity_search = cx.new(|cx| {
            return Input::new(t!("account-activity-search"), cx)
                .icon(icons::path("icons/search.svg"))
                .compact();
        });
        cx.observe(&users_search, |_, _, cx| {
            cx.notify();
        })
        .detach();
        cx.observe(&activity_search, |_, _, cx| {
            cx.notify();
        })
        .detach();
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
            dashboard: None,
            dashboard_loading: false,
            admin_busy: false,
            refresh_bounds: HashMap::new(),
            users: Vec::new(),
            users_loaded: false,
            users_search,
            selected_user_id: None,
            user_name_input,
            user_save_focus,
            user_reset_focus,
            user_draft: None,
            user_saving: false,
            activity_entries: Vec::new(),
            activity_loaded: false,
            activity_search,
            activity_filter: ActivityFilter::All,
            api_keys: Vec::new(),
            api_keys_loaded: false,
            section: Section::Profile,
            section_anim_gen: 0,
            narrow_detail: false,
            username_input,
            username_save_focus,
            username_saving: false,
            current_pw,
            new_pw,
            confirm_pw,
            pw_submit_focus,
            pw_busy: false,
            pw_error: None,
            dialog: None,
            focus_handle: cx.focus_handle(),
            scrollbar,
            _profile_task: None,
            _devices_task: None,
            _admin_task: None,
            _admin_poll_task: None,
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
                    move |window, cx| {
                        let theme = *cx.theme();
                        return entity_for_render
                            .read(cx)
                            .render_dialog(entity_for_render.clone(), window, &theme, cx);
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
                    let avatar_url = jellyfin::avatar_url(&this.session, &profile, 64);
                    this.profile = Some(profile);
                    if !is_admin && this.section.is_admin_only() {
                        this.section = Section::Profile;
                        this._admin_poll_task = None;
                    }
                    cx.emit(AccountEvent::ProfileLoaded {
                        is_admin,
                        avatar_url,
                    });
                }
                cx.notify();
            });
        });
        self._profile_task = Some(task);
    }

    fn is_admin(&self) -> bool {
        return self
            .profile
            .as_ref()
            .is_some_and(|profile| return profile.is_admin);
    }

    fn visible_sections(&self) -> Vec<Section> {
        let mut out = Vec::with_capacity(Section::YOU.len() + Section::SERVER.len());
        out.extend_from_slice(&Section::YOU);
        if self.is_admin() {
            out.extend_from_slice(&Section::SERVER);
        }
        return out;
    }

    fn save_own_username(&mut self, cx: &mut Context<Self>) {
        if self.username_saving || !self.is_admin() {
            return;
        }
        let new_name = self.username_input.read(cx).text().trim().to_owned();
        if new_name.is_empty() {
            Toasts::show(Kind::Failed, t!("account-profile-username-empty"), cx);
            return;
        }
        if new_name == self.session.username {
            return;
        }
        self.username_saving = true;
        cx.notify();
        let session = self.session.clone();
        let user_id = self.session.user_id.clone();
        let saved_id = self
            .saved
            .iter()
            .find(|item| return item.matches(&self.session))
            .map(|item| return (item.id, item.label.clone()));
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let res = jellyfin::rename_user(&session, &user_id, &new_name);
                    if res.is_ok()
                        && let Some((id, label)) = saved_id
                    {
                        let mut updated = session;
                        updated.username = new_name.clone();
                        let _ = storage::update_session(id, label.as_deref(), Some(&updated));
                    }
                    return res.map(|_| return new_name);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.username_saving = false;
                match result {
                    Ok(updated_name) => {
                        this.session.username = updated_name.clone();
                        this.reload_saved(cx);
                        cx.emit(AccountEvent::UsernameUpdated(updated_name));
                        Toasts::show(Kind::Success, t!("account-profile-username-updated"), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-profile-username-failed"),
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

    fn select_section(&mut self, section: Section, enter_detail: bool, cx: &mut Context<Self>) {
        if section.is_admin_only() && !self.is_admin() {
            return;
        }
        if self.section != section || (enter_detail && !self.narrow_detail) {
            self.section_anim_gen = self.section_anim_gen.wrapping_add(1);
        }
        self.section = section;
        if enter_detail {
            self.narrow_detail = true;
        }
        match section {
            Section::Dashboard | Section::LibrariesTasks => {
                self.load_dashboard(cx);
                self.start_admin_polling(cx);
            }
            Section::Users => {
                self._admin_poll_task = None;
                self.load_users(cx);
            }
            Section::Activity => {
                self._admin_poll_task = None;
                self.load_activity(cx);
            }
            Section::ApiKeys => {
                self._admin_poll_task = None;
                self.load_api_keys(cx);
            }
            Section::Profile | Section::Sessions => {
                self._admin_poll_task = None;
            }
        }
        cx.notify();
    }

    fn load_users(&mut self, cx: &mut Context<Self>) {
        if !self.is_admin() {
            return;
        }
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let users = jellyfin::admin_users(&session);
                    let libs = jellyfin::media_libraries(&session).unwrap_or_default();
                    return (users, libs);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (users_res, libs) = result;
                if !libs.is_empty() {
                    this.libraries = libs;
                }
                if let Ok(list) = users_res {
                    this.users = list;
                    this.users_loaded = true;
                    let keep = this.selected_user_id.as_deref().and_then(|id| {
                        return this.users.iter().find(|u| return u.id == id).cloned();
                    });
                    if let Some(kept) = keep {
                        if this.user_draft.is_none() {
                            this.user_draft = Some(Self::policy_of(&kept));
                            let name = kept.name.clone();
                            this.user_name_input.update(cx, |input, cx| {
                                input.set_text(name, cx);
                            });
                        }
                    } else if let Some(first) = this.users.first().cloned() {
                        this.selected_user_id = Some(first.id.clone());
                        this.user_draft = Some(Self::policy_of(&first));
                        let name = first.name.clone();
                        this.user_name_input.update(cx, |input, cx| {
                            input.set_text(name, cx);
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn policy_of(user: &AdminUser) -> UserPolicyUpdate {
        return UserPolicyUpdate {
            is_admin: user.is_admin,
            is_disabled: user.is_disabled,
            enable_remote_access: user.enable_remote_access,
            enable_transcoding: user.enable_transcoding,
            enable_all_folders: user.enable_all_folders,
            enabled_folders: user.enabled_folders.clone(),
        };
    }

    fn select_user(&mut self, user: &AdminUser, cx: &mut Context<Self>) {
        self.selected_user_id = Some(user.id.clone());
        self.user_draft = Some(Self::policy_of(user));
        let name = user.name.clone();
        self.user_name_input.update(cx, |input, cx| {
            input.set_text(name, cx);
        });
        cx.notify();
    }

    fn save_selected_user(&mut self, cx: &mut Context<Self>) {
        if self.user_saving {
            return;
        }
        let (Some(user_id), Some(draft)) = (self.selected_user_id.clone(), self.user_draft.clone())
        else {
            return;
        };
        let old_name = self
            .users
            .iter()
            .find(|u| return u.id == user_id)
            .map(|u| return u.name.clone())
            .unwrap_or_default();
        let typed_name = self.user_name_input.read(cx).text().trim().to_owned();
        let rename_to = if !typed_name.is_empty() && typed_name != old_name {
            Some(typed_name)
        } else {
            None
        };
        let user_name = rename_to.clone().unwrap_or_else(|| return old_name.clone());
        let is_self = user_id == self.session.user_id;
        let saved_id = self
            .saved
            .iter()
            .find(|item| return item.matches(&self.session))
            .map(|item| return (item.id, item.label.clone()));
        self.user_saving = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(ref new_name) = rename_to {
                        if let Err(err) = jellyfin::rename_user(&session, &user_id, new_name) {
                            return Err(err);
                        }
                        if is_self && let Some((id, label)) = saved_id {
                            let mut updated = session.clone();
                            updated.username = new_name.clone();
                            let _ = storage::update_session(id, label.as_deref(), Some(&updated));
                        }
                    }
                    if let Err(err) = jellyfin::update_user_policy(&session, &user_id, &draft) {
                        return Err(err);
                    }
                    return Ok(rename_to);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.user_saving = false;
                match result {
                    Ok(renamed) => {
                        if let Some(new_name) = renamed
                            && is_self
                        {
                            this.session.username = new_name.clone();
                            this.username_input.update(cx, |input, cx| {
                                input.set_text(new_name.clone(), cx);
                            });
                            this.reload_saved(cx);
                            cx.emit(AccountEvent::UsernameUpdated(new_name));
                        }
                        Toasts::show(Kind::Success, t!("account-users-saved", name = user_name), cx);
                        this.load_users(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-users-save-failed"),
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

    fn delete_selected_user(&mut self, user: AdminUser, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let id = user.id;
        let name = user.name;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::delete_user(&session, &id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_dialog(None, cx);
                match result {
                    Ok(()) => {
                        this.selected_user_id = None;
                        this.user_draft = None;
                        Toasts::show(Kind::Success, t!("account-users-deleted", name = name), cx);
                        this.load_users(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-users-delete-failed"),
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

    fn cycle_focus_handles(
        handles: &[FocusHandle],
        reverse: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if handles.is_empty() {
            return;
        }
        let current = handles.iter().position(|h| return h.is_focused(window));
        let next = match (current, reverse) {
            (Some(ix), false) => (ix + 1) % handles.len(),
            (Some(ix), true) => (ix + handles.len() - 1) % handles.len(),
            (None, false) => 0,
            (None, true) => handles.len() - 1,
        };
        window.focus(&handles[next], cx);
        window.refresh();
    }

    fn focusable_button(
        id: impl Into<gpui::ElementId>,
        handle: &FocusHandle,
        window: &Window,
        theme: &ui::Theme,
        on_activate: impl Fn(&mut Window, &mut App) + 'static,
        button: impl IntoElement,
    ) -> impl IntoElement {
        let focused = handle.is_focused(window);
        return div()
            .id(id)
            .track_focus(handle)
            .rounded_full()
            .border_2()
            .border_color(match focused {
                true => theme.primary.opacity(0.85),
                false => Hsla::transparent_black(),
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "enter" || key == "space" {
                    on_activate(window, cx);
                    cx.stop_propagation();
                }
            })
            .child(button);
    }

    fn open_add_user_dialog(&mut self, cx: &mut Context<Self>) {
        let username = cx.new(|cx| return Input::new("", cx));
        let password = cx.new(|cx| return Input::new("", cx).masked());
        let confirm = cx.new(|cx| return Input::new("", cx).masked());
        let submit_focus = cx.focus_handle();
        let enabled_folders = self.libraries.iter().map(|l| return l.id.clone()).collect();
        self.set_dialog(
            Some(DialogState::AddUser(AddUserDialogState {
                username,
                password,
                confirm,
                submit_focus,
                is_admin: false,
                remote_access: true,
                enable_all_folders: false,
                enabled_folders,
                saving: false,
                error: None,
            })),
            cx,
        );
    }

    fn submit_add_user(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::AddUser(state)) = &mut self.dialog else {
            return;
        };
        if state.saving {
            return;
        }
        let username = state.username.read(cx).text().trim().to_owned();
        let password = state.password.read(cx).text().to_owned();
        let confirm = state.confirm.read(cx).text().to_owned();
        if username.is_empty() {
            state.error = Some(t!("account-users-add-empty"));
            cx.notify();
            return;
        }
        if password != confirm {
            state.error = Some(t!("account-users-add-mismatch"));
            cx.notify();
            return;
        }
        let is_admin = state.is_admin;
        let remote_access = state.remote_access;
        let enabled_folders = state.enabled_folders.clone();
        let enable_all_folders = state.enable_all_folders;
        state.saving = true;
        state.error = None;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let created = match jellyfin::create_user(&session, &username, &password) {
                        Ok(user) => user,
                        Err(err) => return Err(err.to_string()),
                    };
                    let policy = UserPolicyUpdate {
                        is_admin,
                        is_disabled: false,
                        enable_remote_access: remote_access,
                        enable_transcoding: true,
                        enable_all_folders,
                        enabled_folders,
                    };
                    let _ = jellyfin::update_user_policy(&session, &created.id, &policy);
                    return Ok(created);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(created) => {
                        this.set_dialog(None, cx);
                        Toasts::show(
                            Kind::Success,
                            t!("account-users-created", name = created.name.as_str()),
                            cx,
                        );
                        this.selected_user_id = Some(created.id.clone());
                        this.user_draft = Some(Self::policy_of(&created));
                        this.load_users(cx);
                    }
                    Err(err) => {
                        if let Some(DialogState::AddUser(state)) = &mut this.dialog {
                            state.saving = false;
                            state.error = Some(SharedString::from(err.clone()));
                        }
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-users-create-failed"),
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

    fn open_reset_password_dialog(&mut self, user: AdminUser, cx: &mut Context<Self>) {
        let new_pw = cx.new(|cx| return Input::new("", cx).masked());
        let confirm_pw = cx.new(|cx| return Input::new("", cx).masked());
        let submit_focus = cx.focus_handle();
        self.set_dialog(
            Some(DialogState::ResetPassword(ResetPasswordDialogState {
                user,
                remove_password: false,
                new_pw,
                confirm_pw,
                submit_focus,
                sign_out_all: true,
                saving: false,
                error: None,
            })),
            cx,
        );
    }

    fn submit_reset_password(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::ResetPassword(state)) = &mut self.dialog else {
            return;
        };
        if state.saving {
            return;
        }
        let remove = state.remove_password;
        let new_pw = state.new_pw.read(cx).text().to_owned();
        let confirm = state.confirm_pw.read(cx).text().to_owned();
        if !remove {
            if new_pw.is_empty() {
                state.error = Some(t!("account-reset-empty"));
                cx.notify();
                return;
            }
            if new_pw != confirm {
                state.error = Some(t!("account-reset-mismatch"));
                cx.notify();
                return;
            }
        }
        let user_id = state.user.id.clone();
        let user_name = state.user.name.clone();
        let sign_out_all = state.sign_out_all;
        state.saving = true;
        state.error = None;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let target_pw = match remove {
                        true => None,
                        false => Some(new_pw.as_str()),
                    };
                    if let Err(err) = jellyfin::reset_user_password(&session, &user_id, target_pw) {
                        return Err(err.to_string());
                    }
                    if sign_out_all {
                        let _ = jellyfin::revoke_user_devices(&session, &user_id);
                    }
                    return Ok(());
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.set_dialog(None, cx);
                        Toasts::show(Kind::Success, t!("account-reset-done", name = user_name), cx);
                    }
                    Err(err) => {
                        if let Some(DialogState::ResetPassword(state)) = &mut this.dialog {
                            state.saving = false;
                            state.error = Some(SharedString::from(err.clone()));
                        }
                        Toasts::with_detail(Kind::Failed, t!("account-reset-failed"), err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_activity(&mut self, cx: &mut Context<Self>) {
        if !self.is_admin() {
            return;
        }
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::activity_log(&session, 100);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(entries) = result {
                    this.activity_entries = entries;
                    this.activity_loaded = true;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_api_keys(&mut self, cx: &mut Context<Self>) {
        if !self.is_admin() {
            return;
        }
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::api_keys(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(keys) = result {
                    this.api_keys = keys;
                    this.api_keys_loaded = true;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_new_api_key_dialog(&mut self, cx: &mut Context<Self>) {
        let app_name = cx.new(|cx| return Input::new(t!("account-keys-app-placeholder"), cx));
        let submit_focus = cx.focus_handle();
        self.set_dialog(
            Some(DialogState::NewApiKey(NewApiKeyDialogState {
                app_name,
                submit_focus,
                saving: false,
                error: None,
            })),
            cx,
        );
    }

    fn submit_new_api_key(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::NewApiKey(state)) = &mut self.dialog else {
            return;
        };
        if state.saving {
            return;
        }
        let app_name = state.app_name.read(cx).text().trim().to_owned();
        if app_name.is_empty() {
            state.error = Some(t!("account-keys-name-empty"));
            cx.notify();
            return;
        }
        state.saving = true;
        state.error = None;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::create_api_key(&session, &app_name);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Some(created)) => {
                        this.load_api_keys(cx);
                        this.set_dialog(
                            Some(DialogState::KeyCreated(KeyCreatedDialogState {
                                name: created.name,
                                token: created.access_token,
                            })),
                            cx,
                        );
                    }
                    Ok(None) => {
                        this.set_dialog(None, cx);
                        this.load_api_keys(cx);
                    }
                    Err(err) => {
                        if let Some(DialogState::NewApiKey(state)) = &mut this.dialog {
                            state.saving = false;
                            state.error = Some(SharedString::from(err.to_string()));
                        }
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-keys-create-failed"),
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

    fn revoke_api_key(&mut self, key: ApiKey, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let token = key.access_token;
        let name = key.name;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::revoke_api_key(&session, &token);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_dialog(None, cx);
                match result {
                    Ok(()) => {
                        Toasts::show(Kind::Success, t!("account-keys-revoked", name = name), cx);
                        this.load_api_keys(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-keys-revoke-failed"),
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

    fn load_dashboard(&mut self, cx: &mut Context<Self>) {
        if !self.is_admin() {
            return;
        }
        self.dashboard_loading = self.dashboard.is_none();
        let session = self.session.clone();
        let task = cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::dashboard_snapshot(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dashboard = Some(snapshot);
                this.dashboard_loading = false;
                cx.notify();
            });
        });
        self._admin_task = Some(task);
    }

    fn start_admin_polling(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if !this.is_admin() || !this.section.is_admin_only() {
                            return false;
                        }
                        this.load_dashboard(cx);
                        return true;
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self._admin_poll_task = Some(task);
    }

    fn scan_all_libraries(&mut self, cx: &mut Context<Self>) {
        if self.admin_busy {
            return;
        }
        self.admin_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::scan_all_libraries(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.admin_busy = false;
                match result {
                    Ok(()) => {
                        Toasts::show(Kind::Success, t!("account-dashboard-scan-started"), cx);
                        this.load_dashboard(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-dashboard-scan-failed"),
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

    fn refresh_library(
        &mut self,
        lib_id: String,
        lib_name: String,
        mode: RefreshMode,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::refresh(&session, &lib_id, mode);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("account-libraries-refresh-started", name = lib_name),
                            cx,
                        );
                        this.load_dashboard(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-libraries-refresh-failed", name = lib_name),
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

    fn run_task(&mut self, task_id: String, task_name: String, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::run_scheduled_task(&session, &task_id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("account-tasks-started", name = task_name),
                            cx,
                        );
                        this.load_dashboard(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-tasks-run-failed"),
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

    fn stop_stream(&mut self, stream: ActiveSession, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let id = stream.id;
        let user = stream.user_name;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::stop_session_playback(&session, &id);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        Toasts::show(
                            Kind::Success,
                            t!("account-dashboard-stopped", user = user),
                            cx,
                        );
                        this.load_dashboard(cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-dashboard-stop-failed"),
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

    fn open_message_dialog(&mut self, stream: ActiveSession, cx: &mut Context<Self>) {
        let header = cx.new(|cx| return Input::new(t!("account-message-header-placeholder"), cx));
        let body = cx.new(|cx| return Input::new(t!("account-message-body-placeholder"), cx));
        let send_focus = cx.focus_handle();
        self.set_dialog(
            Some(DialogState::MessageStream(MessageDialogState {
                stream,
                header,
                body,
                send_focus,
                timeout_ms: 10_000,
                sending: false,
                error: None,
                duration_bounds: Rc::new(Cell::new(None)),
            })),
            cx,
        );
    }

    fn send_message_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(DialogState::MessageStream(state)) = &mut self.dialog else {
            return;
        };
        if state.sending {
            return;
        }
        let body_text = state.body.read(cx).text().trim().to_owned();
        if body_text.is_empty() {
            state.error = Some(t!("account-message-empty"));
            cx.notify();
            return;
        }
        let header_text = state.header.read(cx).text().trim().to_owned();
        let timeout_ms = state.timeout_ms;
        let session_id = state.stream.id.clone();
        let user = state.stream.user_name.clone();
        state.sending = true;
        state.error = None;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::send_session_message(
                        &session,
                        &session_id,
                        &header_text,
                        &body_text,
                        timeout_ms,
                    );
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.set_dialog(None, cx);
                        Toasts::show(
                            Kind::Success,
                            t!("account-message-sent", user = user),
                            cx,
                        );
                    }
                    Err(err) => {
                        if let Some(DialogState::MessageStream(state)) = &mut this.dialog {
                            state.sending = false;
                            state.error = Some(SharedString::from(err.to_string()));
                        }
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-message-failed"),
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

    fn restart_server(&mut self, cx: &mut Context<Self>) {
        if self.admin_busy {
            return;
        }
        self.admin_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::restart_server(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.admin_busy = false;
                this.set_dialog(None, cx);
                match result {
                    Ok(()) => {
                        Toasts::show(Kind::Success, t!("account-dashboard-restarting"), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-dashboard-restart-failed"),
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

    fn shutdown_server(&mut self, cx: &mut Context<Self>) {
        if self.admin_busy {
            return;
        }
        self.admin_busy = true;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::shutdown_server(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.admin_busy = false;
                this.set_dialog(None, cx);
                match result {
                    Ok(()) => {
                        Toasts::show(Kind::Success, t!("account-dashboard-shutting-down"), cx);
                    }
                    Err(err) => {
                        Toasts::with_detail(
                            Kind::Failed,
                            t!("account-dashboard-shutdown-failed"),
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
        let save_focus = cx.focus_handle();
        let open_on_launch = self.launch_session_id == Some(stored.id);
        self.set_dialog(
            Some(DialogState::EditAccount(EditDialogState {
                stored,
                label,
                server,
                username,
                password,
                save_focus,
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
                self.section_anim_gen = self.section_anim_gen.wrapping_add(1);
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
        for section in Section::YOU {
            col = col.child(self.nav_button(section, theme, cx));
        }
        if self.is_admin() {
            col = col.child(
                div()
                    .px(px(10.0))
                    .pt(px(14.0))
                    .pb(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Label::new(t!("account-group-server"))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(theme.primary.opacity(0.18))
                            .border_1()
                            .border_color(theme.primary.opacity(0.35))
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.primary)
                            .child(t!("account-group-admin-only")),
                    ),
            );
            for section in Section::SERVER {
                col = col.child(self.nav_button(section, theme, cx));
            }
        }
        return col;
    }

    fn nav_button(
        &self,
        section: Section,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.section == section;
        return Button::new(section.id())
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
                this.select_section(section, true, cx);
            }));
    }

    fn section_tabs(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().flex_wrap().items_center().gap(px(8.0));
        for section in self.visible_sections() {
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
                        this.select_section(section, false, cx);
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
        let sections = self.visible_sections();
        let total = sections.len();
        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.6))
            .overflow_hidden()
            .flex()
            .flex_col();
        for (idx, section) in sections.into_iter().enumerate() {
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
                    .when(idx + 1 < total, |this| {
                        return this.border_b_1().border_color(theme.border.opacity(0.5));
                    })
                    .hover(|style| return style.bg(theme.secondary_hover))
                    .pressing(&press_id, PRESS_SCALE_CARD, window, cx)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_section(section, true, cx);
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

    fn profile_section(
        &self,
        window: &Window,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            .child(match is_admin {
                true => {
                    let username_order = vec![
                        self.username_input.read(cx).focus_handle(cx),
                        self.username_save_focus.clone(),
                    ];
                    let entity_save = cx.entity();
                    div()
                        .id("profile-username-form")
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                            match ev.keystroke.key.as_str() {
                                "tab" => {
                                    Self::cycle_focus_handles(
                                        &username_order,
                                        ev.keystroke.modifiers.shift,
                                        window,
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }
                                "enter" => {
                                    this.save_own_username(cx);
                                    cx.stop_propagation();
                                }
                                _ => {}
                            }
                        }))
                        .child(
                            Label::new(t!("account-profile-username"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w_0().child(self.username_input.clone()))
                                .child(Self::focusable_button(
                                    "account-profile-username-save-focus",
                                    &self.username_save_focus,
                                    window,
                                    theme,
                                    move |_window, cx| {
                                        entity_save.update(cx, |this, cx| {
                                            this.save_own_username(cx);
                                        });
                                    },
                                    Button::new("account-profile-username-save")
                                        .outline()
                                        .small()
                                        .disabled(self.username_saving)
                                        .label(t!("account-profile-username-save"))
                                        .on_click(cx.listener(|this, _ev, _window, cx| {
                                            this.save_own_username(cx);
                                        })),
                                )),
                        )
                        .child(
                            Label::new(t!("account-profile-username-admin-note"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        )
                        .into_any_element()
                }
                false => div()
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
                    )
                    .into_any_element(),
            })
            .child(Self::readonly_field(
                t!("account-profile-role"),
                role_label,
                theme,
            ));

        let library_chips: Vec<SharedString> = match &self.profile {
            Some(profile) if profile.enable_all_folders => {
                if !self.libraries.is_empty() {
                    self.libraries
                        .iter()
                        .map(|lib| return SharedString::from(lib.name.clone()))
                        .collect()
                } else {
                    vec![t!("account-profile-libraries-all")]
                }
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
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Label::new(t!("account-profile-libraries-heading"))
                            .text_size(theme.text(Text::Heading))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(is_admin, |this| {
                        return this.child(
                            Button::new("account-profile-libraries-manage")
                                .ghost()
                                .small()
                                .tint(theme.primary)
                                .label(t!("account-profile-libraries-manage"))
                                .on_click(cx.listener(|this, _ev, _window, cx| {
                                    this.selected_user_id = Some(this.session.user_id.clone());
                                    this.select_section(Section::Users, true, cx);
                                })),
                        );
                    }),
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
                    .children(library_chips.into_iter().enumerate().map(|(idx, name)| {
                        if is_admin {
                            return Button::new(format!("profile-lib-chip-{idx}"))
                                .ghost()
                                .small()
                                .fill(theme.secondary.opacity(0.75), theme.secondary_hover)
                                .border_1()
                                .border_color(theme.border.opacity(0.7))
                                .tint(theme.foreground)
                                .label(name)
                                .on_click(cx.listener(|this, _ev, _window, cx| {
                                    this.selected_user_id = Some(this.session.user_id.clone());
                                    this.select_section(Section::Users, true, cx);
                                }))
                                .into_any_element();
                        }
                        return div()
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded_full()
                            .bg(theme.secondary.opacity(0.75))
                            .border_1()
                            .border_color(theme.border.opacity(0.7))
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.foreground)
                            .child(name)
                            .into_any_element();
                    }))
                    .into_any_element(),
            })
            .child(
                Label::new(match is_admin {
                    true => t!("account-profile-libraries-admin-note"),
                    false => t!("account-profile-libraries-note"),
                })
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground),
            );

        let pw_order = vec![
            self.current_pw.read(cx).focus_handle(cx),
            self.new_pw.read(cx).focus_handle(cx),
            self.confirm_pw.read(cx).focus_handle(cx),
            self.pw_submit_focus.clone(),
        ];
        let entity_pw_submit = cx.entity();
        let password_card = Self::card_shell(theme)
            .id("account-password-form")
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "tab" => {
                        Self::cycle_focus_handles(
                            &pw_order,
                            ev.keystroke.modifiers.shift,
                            window,
                            cx,
                        );
                        cx.stop_propagation();
                    }
                    "enter" => {
                        this.submit_password(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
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
                div().flex().child(Self::focusable_button(
                    "account-password-submit-focus",
                    &self.pw_submit_focus,
                    window,
                    theme,
                    move |_window, cx| {
                        entity_pw_submit.update(cx, |this, cx| {
                            this.submit_password(cx);
                        });
                    },
                    Button::new("account-password-submit")
                        .primary()
                        .small()
                        .disabled(self.pw_busy)
                        .label(t!("account-password-update"))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.submit_password(cx);
                        })),
                )),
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
                card = card.child(Self::skeleton_list_rows(4, theme));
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

    fn format_relative_time(raw: &str) -> String {
        let Some(ts) = Self::parse_iso_secs(raw) else {
            return Self::format_activity(Some(raw));
        };
        let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(dur) => dur.as_secs() as i64,
            Err(_) => return Self::format_activity(Some(raw)),
        };
        let diff = (now - ts).max(0);
        if diff < 60 {
            return "just now".to_owned();
        }
        if diff < 3_600 {
            return format!("{} min ago", diff / 60);
        }
        if diff < 86_400 {
            return format!("{} h ago", diff / 3_600);
        }
        let days = diff / 86_400;
        if days == 1 {
            return "Yesterday".to_owned();
        }
        return format!("{days} days ago");
    }

    fn parse_iso_secs(raw: &str) -> Option<i64> {
        let date = raw.get(0..10)?;
        let time = raw.get(11..19)?;
        let mut dp = date.split('-');
        let y: i64 = match dp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        let m: u64 = match dp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        let d: u64 = match dp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        let mut tp = time.split(':');
        let hh: i64 = match tp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        let mm: i64 = match tp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        let ss: i64 = match tp.next().and_then(|s| return s.parse().ok()) {
            Some(v) => v,
            None => return None,
        };
        return Some(Self::days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss);
    }

    fn format_duration_short(secs: u64) -> String {
        if secs < 60 {
            return format!("{secs} s");
        }
        let mins = secs / 60;
        if mins < 60 {
            return format!("{mins} min");
        }
        return format!("{} h {} m", mins / 60, mins % 60);
    }

    fn library_icon(collection_type: Option<&str>) -> &'static str {
        return match collection_type {
            Some("movies") => "icons/disc-3.svg",
            Some("tvshows") => "icons/tv.svg",
            Some("music") | Some("musicvideos") => "icons/music.svg",
            Some("homevideos") | Some("photos") => "icons/image.svg",
            _ => "icons/folder.svg",
        };
    }

    fn library_type_label(collection_type: Option<&str>) -> &'static str {
        return match collection_type {
            Some("movies") => "Movies",
            Some("tvshows") => "Shows",
            Some("music") => "Music",
            Some("musicvideos") => "Music videos",
            Some("homevideos") => "Home videos",
            Some("photos") => "Photos",
            Some("playlists") => "Playlists",
            _ => "Mixed",
        };
    }

    fn format_count(n: u64) -> String {
        let s = n.to_string();
        let mut out = String::with_capacity(s.len() + s.len() / 3);
        for (idx, ch) in s.chars().rev().enumerate() {
            if idx > 0 && idx % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        return out.chars().rev().collect();
    }

    fn progress_bar(pct: f32, color: Hsla, theme: &ui::Theme) -> impl IntoElement {
        let fraction = (pct / 100.0).clamp(0.0, 1.0);
        return div()
            .w_full()
            .h(px(4.0))
            .rounded_full()
            .bg(theme.secondary)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(fraction))
                    .rounded_full()
                    .bg(color),
            );
    }

    fn status_card(
        label: SharedString,
        value: SharedString,
        sub: AnyElement,
        theme: &ui::Theme,
    ) -> impl IntoElement {
        return div()
            .flex_1()
            .min_w(px(150.0))
            .p(px(16.0))
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Label::new(label)
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Label::new(value)
                    .text_size(theme.text(Text::Title))
                    .font_weight(FontWeight::BOLD),
            )
            .child(sub);
    }

    fn skeleton_list_rows(count: usize, theme: &ui::Theme) -> impl IntoElement {
        return div().w_full().flex().flex_col().children((0..count).map(|idx| {
            return div()
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .flex()
                .items_center()
                .gap_3()
                .when(idx + 1 < count, |this| {
                    return this.border_b_1().border_color(theme.border.opacity(0.5));
                })
                .child(Skeleton::new().size(px(SMALL_AVATAR_SIZE)).rounded_full())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(Skeleton::new().w(px(160.0)).h(px(14.0)).rounded(px(4.0)))
                        .child(Skeleton::new().w(px(220.0)).h(px(11.0)).rounded(px(4.0))),
                )
                .child(Skeleton::new().w(px(64.0)).h(px(26.0)).rounded(theme.radius));
        }));
    }

    fn skeleton_dashboard(theme: &ui::Theme) -> AnyElement {
        let stats = div().w_full().flex().flex_wrap().gap_4().children((0..4).map(|_| {
            return div()
                .flex_1()
                .min_w(px(150.0))
                .p(px(16.0))
                .rounded(theme.radius)
                .bg(theme.popover.opacity(0.65))
                .border_1()
                .border_color(theme.border.opacity(0.65))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(Skeleton::new().w(px(72.0)).h(px(12.0)).rounded(px(4.0)))
                .child(Skeleton::new().w(px(96.0)).h(px(24.0)).rounded(px(6.0)))
                .child(Skeleton::new().w(px(116.0)).h(px(11.0)).rounded(px(4.0)));
        }));
        let cols = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_5()
            .child(
                div()
                    .flex_1()
                    .min_w(px(300.0))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(Skeleton::new().w(px(120.0)).h(px(18.0)).rounded(px(4.0)))
                    .child(
                        div()
                            .w_full()
                            .rounded(theme.radius)
                            .bg(theme.popover.opacity(0.65))
                            .border_1()
                            .border_color(theme.border.opacity(0.65))
                            .overflow_hidden()
                            .child(Self::skeleton_list_rows(2, theme)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(Skeleton::new().w(px(130.0)).h(px(18.0)).rounded(px(4.0)))
                    .child(
                        div()
                            .w_full()
                            .rounded(theme.radius)
                            .bg(theme.popover.opacity(0.65))
                            .border_1()
                            .border_color(theme.border.opacity(0.65))
                            .overflow_hidden()
                            .child(Self::skeleton_list_rows(3, theme)),
                    ),
            );
        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(stats)
            .child(cols)
            .into_any_element();
    }

    fn skeleton_libraries_tasks(theme: &ui::Theme) -> AnyElement {
        let libs = div().w_full().flex().flex_wrap().gap_4().children((0..4).map(|_| {
            return div()
                .flex_1()
                .min_w(px(280.0))
                .p(px(16.0))
                .rounded(theme.radius)
                .bg(theme.popover.opacity(0.65))
                .border_1()
                .border_color(theme.border.opacity(0.65))
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(Skeleton::new().size(px(DEVICE_ICON_BOX)).rounded(theme.radius))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(Skeleton::new().w(px(120.0)).h(px(14.0)).rounded(px(4.0)))
                                .child(Skeleton::new().w(px(80.0)).h(px(11.0)).rounded(px(4.0))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(Skeleton::new().w(px(64.0)).h(px(26.0)).rounded(theme.radius))
                        .child(Skeleton::new().w(px(120.0)).h(px(26.0)).rounded(theme.radius)),
                );
        }));
        let tasks = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .child(Self::skeleton_list_rows(4, theme));
        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(Skeleton::new().w(px(110.0)).h(px(20.0)).rounded(px(4.0)))
                    .child(libs),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(Skeleton::new().w(px(150.0)).h(px(20.0)).rounded(px(4.0)))
                    .child(tasks),
            )
            .into_any_element();
    }

    fn dashboard_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snap) = &self.dashboard else {
            return Self::skeleton_dashboard(theme);
        };

        let server_ver = snap
            .server_info
            .as_ref()
            .map(|i| return i.version.clone())
            .or_else(|| return self.session.server_version.clone())
            .unwrap_or_else(|| return "—".to_owned());
        let has_update = snap
            .server_info
            .as_ref()
            .is_some_and(|i| return i.has_update_available);
        let os_suffix = snap
            .server_info
            .as_ref()
            .and_then(|i| return i.operating_system.as_deref())
            .map(|os| return format!(" · {os}"))
            .unwrap_or_default();

        let playing: Vec<ActiveSession> = snap
            .sessions
            .iter()
            .filter(|s| return s.now_playing_title.is_some())
            .cloned()
            .collect();
        let transcoding_count = playing.iter().filter(|s| return s.is_transcoding).count();
        let online_users = {
            let mut ids = std::collections::HashSet::new();
            for s in &snap.sessions {
                if let Some(uid) = &s.user_id {
                    ids.insert(uid.as_str());
                } else {
                    ids.insert(s.user_name.as_str());
                }
            }
            ids.len()
        };
        let running_tasks: Vec<ScheduledTask> = snap
            .tasks
            .iter()
            .filter(|task| return matches!(task.state, TaskState::Running | TaskState::Cancelling))
            .cloned()
            .collect();

        let stats_row = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap_4()
            .child(Self::status_card(
                t!("account-dashboard-server"),
                SharedString::from(server_ver),
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().size(px(7.0)).rounded_full().bg(match has_update {
                        true => theme.status_warning,
                        false => theme.status_success,
                    }))
                    .child(
                        Label::new(format!(
                            "{}{os_suffix}",
                            match has_update {
                                true => t!("account-dashboard-update-available"),
                                false => t!("account-dashboard-up-to-date"),
                            }
                        ))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                    )
                    .into_any_element(),
                theme,
            ))
            .child(Self::status_card(
                t!("account-dashboard-streams"),
                SharedString::from(playing.len().to_string()),
                Label::new(match transcoding_count > 0 {
                    true => t!("account-dashboard-streams-transcoding", count = transcoding_count),
                    false => t!("account-dashboard-streams-direct"),
                })
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground)
                .into_any_element(),
                theme,
            ))
            .child(Self::status_card(
                t!("account-dashboard-users"),
                SharedString::from(snap.total_users.to_string()),
                Label::new(t!("account-dashboard-users-online", count = online_users))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground)
                    .into_any_element(),
                theme,
            ))
            .child(Self::status_card(
                t!("account-dashboard-libraries"),
                SharedString::from(snap.libraries.len().to_string()),
                Label::new(t!(
                    "account-dashboard-items",
                    count = Self::format_count(snap.counts.total())
                ))
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground)
                .into_any_element(),
                theme,
            ));

        let mut streams_card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();
        if playing.is_empty() {
            streams_card = streams_card.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-dashboard-no-streams"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = playing.len();
            for (idx, stream) in playing.into_iter().enumerate() {
                let title = format!(
                    "{} · {}",
                    stream.user_name,
                    stream.now_playing_title.as_deref().unwrap_or("")
                );
                let method_color = match stream.is_transcoding {
                    true => theme.status_warning,
                    false => theme.status_success,
                };
                let bar_color = match stream.is_transcoding {
                    true => theme.status_warning,
                    false => theme.progress_bar,
                };
                let stream_for_msg = stream.clone();
                let stream_for_stop = stream.clone();
                let msg_id = format!("dash-stream-msg-{}", stream.id);
                let stop_id = format!("dash-stream-stop-{}", stream.id);

                streams_card = streams_card.child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .py(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
                            return this.border_b_1().border_color(theme.border.opacity(0.5));
                        })
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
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
                                                .bg(theme.secondary)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(theme.text(Text::Small))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.foreground)
                                                .child(Self::initial_of(&stream.user_name)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .min_w_0()
                                                .child(
                                                    Label::new(title)
                                                        .font_weight(FontWeight::MEDIUM),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .child(
                                                            Label::new(format!(
                                                                "{} · {}",
                                                                stream.client, stream.device_name
                                                            ))
                                                            .text_size(theme.text(Text::Small))
                                                            .text_color(theme.muted_foreground),
                                                        )
                                                        .when_some(
                                                            stream.play_method.clone(),
                                                            |this, method| {
                                                                return this.child(
                                                                    Label::new(format!(
                                                                        "· {method}"
                                                                    ))
                                                                    .text_size(
                                                                        theme.text(Text::Small),
                                                                    )
                                                                    .text_color(method_color),
                                                                );
                                                            },
                                                        ),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .flex_none()
                                        .child(
                                            Button::new(msg_id)
                                                .outline()
                                                .small()
                                                .name(t!("account-dashboard-message-btn"))
                                                .leading(
                                                    svg()
                                                        .path(icons::path(
                                                            "icons/message-circle.svg",
                                                        ))
                                                        .size(px(14.0))
                                                        .text_color(theme.foreground),
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _ev, _window, cx| {
                                                        this.open_message_dialog(
                                                            stream_for_msg.clone(),
                                                            cx,
                                                        );
                                                    },
                                                )),
                                        )
                                        .child(
                                            Button::new(stop_id)
                                                .outline()
                                                .small()
                                                .name(t!("account-dashboard-stop-btn"))
                                                .leading(
                                                    svg()
                                                        .path(icons::path("icons/stop-filled.svg"))
                                                        .size(px(12.0))
                                                        .text_color(theme.foreground),
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _ev, _window, cx| {
                                                        this.stop_stream(
                                                            stream_for_stop.clone(),
                                                            cx,
                                                        );
                                                    },
                                                )),
                                        ),
                                ),
                        )
                        .when_some(stream.progress_pct, |this, pct| {
                            return this.child(Self::progress_bar(pct, bar_color, theme));
                        }),
                );
            }
        }

        let quick_actions = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new(t!("account-dashboard-quick-actions"))
                    .text_size(theme.text(Text::Heading))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("dash-scan-all")
                            .primary()
                            .small()
                            .disabled(self.admin_busy)
                            .label(t!("account-dashboard-scan-all"))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.scan_all_libraries(cx);
                            })),
                    )
                    .child(
                        dialog::danger_outline_button(
                            "dash-restart-server",
                            t!("account-dashboard-restart"),
                            theme,
                        )
                        .small()
                        .disabled(self.admin_busy)
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.set_dialog(Some(DialogState::ConfirmRestart), cx);
                        })),
                    )
                    .child(
                        dialog::danger_outline_button(
                            "dash-shutdown-server",
                            t!("account-dashboard-shutdown"),
                            theme,
                        )
                        .small()
                        .disabled(self.admin_busy)
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.set_dialog(Some(DialogState::ConfirmShutdown), cx);
                        })),
                    ),
            );

        let mut running_card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap_3();
        if running_tasks.is_empty() {
            running_card = running_card.child(
                Label::new(t!("account-dashboard-no-running-tasks"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            );
        } else {
            for task in running_tasks {
                let pct = task.progress_pct.unwrap_or(0.0);
                running_card = running_card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(Label::new(task.name).font_weight(FontWeight::MEDIUM))
                                .child(
                                    Label::new(format!("{pct:.0}%"))
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                        .child(Self::progress_bar(pct, theme.progress_bar, theme)),
                );
            }
        }

        let mut activity_card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();
        if snap.activity.is_empty() {
            activity_card = activity_card.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-dashboard-no-activity"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = snap.activity.len();
            for (idx, entry) in snap.activity.iter().enumerate() {
                let dot_color = match entry.severity {
                    ActivitySeverity::Info => theme.status_success,
                    ActivitySeverity::Warn => theme.status_warning,
                    ActivitySeverity::Error => theme.danger,
                };
                let rel = Self::format_relative_time(&entry.date);
                let detail = entry
                    .short_overview
                    .as_deref()
                    .or(entry.overview.as_deref())
                    .map(|ov| return format!("{ov} · {rel}"))
                    .unwrap_or(rel);
                activity_card = activity_card.child(
                    div()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex()
                        .items_start()
                        .gap_3()
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
                            return this.border_b_1().border_color(theme.border.opacity(0.5));
                        })
                        .child(
                            div()
                                .mt(px(6.0))
                                .size(px(7.0))
                                .flex_none()
                                .rounded_full()
                                .bg(dot_color),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .min_w_0()
                                .child(
                                    Label::new(entry.name.clone())
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(
                                    Label::new(detail)
                                        .text_size(theme.text(Text::Small))
                                        .text_color(theme.muted_foreground),
                                ),
                        ),
                );
            }
        }

        let main_columns = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_5()
            .child(
                div()
                    .flex_1()
                    .min_w(px(300.0))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                Label::new(t!("account-dashboard-now-playing"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(streams_card),
                    )
                    .child(quick_actions),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                Label::new(t!("account-dashboard-running-tasks"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(running_card),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                Label::new(t!("account-dashboard-recent-activity"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(activity_card),
                    ),
            );

        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(stats_row)
            .child(main_columns)
            .into_any_element();
    }

    fn library_card(
        &mut self,
        lib: VirtualLibrary,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bounds_cell = self
            .refresh_bounds
            .entry(lib.item_id.clone())
            .or_insert_with(|| return Rc::new(Cell::new(None)))
            .clone();
        let icon = Self::library_icon(lib.collection_type.as_deref());
        let type_label = Self::library_type_label(lib.collection_type.as_deref());
        let lib_id_scan = lib.item_id.clone();
        let lib_name_scan = lib.name.clone();
        let lib_id_menu = lib.item_id.clone();
        let lib_name_menu = lib.name.clone();
        let entity = cx.entity();
        let progress = lib.refresh_progress.filter(|p| return *p > 0.0 && *p < 100.0);

        let refresh_btn = dropdown::track_trigger(
            &bounds_cell.clone(),
            Button::new(format!("lib-refresh-{}", lib.item_id))
                .outline()
                .small()
                .trailing("icons/chevron-down.svg")
                .label(t!("account-libraries-refresh"))
                .on_click(cx.listener(move |_this, ev: &gpui::ClickEvent, _window, cx| {
                    let at = dropdown::anchor_below_right(bounds_cell.get(), ev.position());
                    let e1 = entity.clone();
                    let e2 = entity.clone();
                    let e3 = entity.clone();
                    let id1 = lib_id_menu.clone();
                    let name1 = lib_name_menu.clone();
                    let id2 = lib_id_menu.clone();
                    let name2 = lib_name_menu.clone();
                    let id3 = lib_id_menu.clone();
                    let name3 = lib_name_menu.clone();
                    let rows = vec![
                        DropdownRow::act(
                            t!("account-libraries-refresh-scan"),
                            Some("icons/refresh-cw.svg"),
                            move |cx| {
                                let id = id1.clone();
                                let name = name1.clone();
                                e1.update(cx, |this, cx| {
                                    this.refresh_library(id, name, RefreshMode::Scan, cx);
                                });
                            },
                        ),
                        DropdownRow::act(
                            t!("account-libraries-refresh-missing"),
                            Some("icons/search.svg"),
                            move |cx| {
                                let id = id2.clone();
                                let name = name2.clone();
                                e2.update(cx, |this, cx| {
                                    this.refresh_library(id, name, RefreshMode::Missing, cx);
                                });
                            },
                        ),
                        DropdownRow::act(
                            t!("account-libraries-refresh-replace"),
                            Some("icons/refresh-cw.svg"),
                            move |cx| {
                                let id = id3.clone();
                                let name = name3.clone();
                                e3.update(cx, |this, cx| {
                                    this.refresh_library(id, name, RefreshMode::ReplaceAll, cx);
                                });
                            },
                        ),
                    ];
                    let menu = cx.new(|cx| {
                        return DropdownView::menu(at, rows, cx).align_right();
                    });
                    cx.emit(AccountEvent::Dropdown(menu));
                })),
        );

        return div()
            .flex_1()
            .min_w(px(280.0))
            .p(px(16.0))
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .flex()
            .flex_col()
            .gap_3()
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
                            .child(Label::new(lib.name).font_weight(FontWeight::MEDIUM))
                            .child(
                                Label::new(type_label)
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .when_some(progress, |this, pct| {
                return this.child(Self::progress_bar(pct, theme.progress_bar, theme));
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(match progress {
                        Some(pct) => Label::new(t!(
                            "account-libraries-scanning",
                            pct = format!("{pct:.0}")
                        ))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                        None => Label::new(
                            lib.refresh_status
                                .clone()
                                .unwrap_or_default(),
                        )
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new(format!("lib-scan-{}", lib.item_id))
                                    .outline()
                                    .small()
                                    .label(t!("account-libraries-scan"))
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        this.refresh_library(
                                            lib_id_scan.clone(),
                                            lib_name_scan.clone(),
                                            RefreshMode::Scan,
                                            cx,
                                        );
                                    })),
                            )
                            .child(refresh_btn),
                    ),
            );
    }

    fn libraries_tasks_section(
        &mut self,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(snap) = self.dashboard.clone() else {
            return Self::skeleton_libraries_tasks(theme);
        };

        let mut libs_grid = div().w_full().flex().flex_wrap().gap_4();
        if snap.libraries.is_empty() {
            libs_grid = libs_grid.child(
                Label::new(t!("account-libraries-empty"))
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground),
            );
        } else {
            for lib in snap.libraries {
                libs_grid = libs_grid.child(self.library_card(lib, theme, cx));
            }
        }

        let mut tasks_card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();
        if snap.tasks.is_empty() {
            tasks_card = tasks_card.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-tasks-empty"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = snap.tasks.len();
            for (idx, task) in snap.tasks.into_iter().enumerate() {
                let running = matches!(task.state, TaskState::Running | TaskState::Cancelling);
                let status_badge = if running {
                    Some((
                        SharedString::from(format!("{:.0}%", task.progress_pct.unwrap_or(0.0))),
                        theme.status_warning,
                    ))
                } else {
                    match task.last_status.as_deref() {
                        Some("Completed") => Some((t!("account-tasks-ok"), theme.status_success)),
                        Some("Failed") | Some("Aborted") => {
                            Some((t!("account-tasks-failed"), theme.danger))
                        }
                        _ => None,
                    }
                };
                let subtitle_meta = if running {
                    t!("account-tasks-running").to_string()
                } else {
                    let mut parts = Vec::new();
                    if let Some(end) = &task.last_end_time {
                        parts.push(format!("Last run {}", Self::format_relative_time(end)));
                    }
                    if let Some(dur) = task.last_duration_secs {
                        parts.push(Self::format_duration_short(dur));
                    }
                    parts.join(" · ")
                };
                let task_id = task.id.clone();
                let task_name = task.name.clone();

                tasks_card = tasks_card.child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
                            return this.border_b_1().border_color(theme.border.opacity(0.5));
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .min_w_0()
                                .child(Label::new(task.name).font_weight(FontWeight::MEDIUM))
                                .when(!task.description.is_empty(), |this| {
                                    return this.child(
                                        Label::new(task.description)
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    );
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .flex_none()
                                .when(!subtitle_meta.is_empty(), |this| {
                                    return this.child(
                                        Label::new(subtitle_meta)
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    );
                                })
                                .when_some(status_badge, |this, (label, color)| {
                                    return this.child(Self::pill_badge(label, color, theme));
                                })
                                .child(
                                    Button::new(format!("task-run-{}", task.id))
                                        .outline()
                                        .small()
                                        .disabled(running)
                                        .leading(
                                            svg()
                                                .path(icons::path("icons/play-filled.svg"))
                                                .size(px(11.0))
                                                .text_color(theme.foreground),
                                        )
                                        .label(t!("account-tasks-run"))
                                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                                            this.run_task(
                                                task_id.clone(),
                                                task_name.clone(),
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                );
            }
        }

        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                Label::new(t!("account-libraries-heading"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Button::new("libs-scan-all")
                                    .primary()
                                    .small()
                                    .disabled(self.admin_busy)
                                    .label(t!("account-dashboard-scan-all"))
                                    .on_click(cx.listener(|this, _ev, _window, cx| {
                                        this.scan_all_libraries(cx);
                                    })),
                            ),
                    )
                    .child(libs_grid),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new(t!("account-tasks-heading"))
                            .text_size(theme.text(Text::Heading))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(tasks_card),
            )
            .into_any_element();
    }

    fn user_libraries_summary(user: &AdminUser, libs: &[MediaLibrary]) -> String {
        if user.enable_all_folders {
            return t!("account-users-all-libraries").to_string();
        }
        if user.enabled_folders.is_empty() {
            return t!("account-profile-libraries-none").to_string();
        }
        if user.enabled_folders.len() == 1
            && let Some(lib) = libs.iter().find(|l| return l.id == user.enabled_folders[0])
        {
            return format!("{} only", lib.name);
        }
        return format!("{} libraries", user.enabled_folders.len());
    }

    fn toggle_row(
        id: SharedString,
        title: SharedString,
        desc: Option<SharedString>,
        checked: bool,
        theme: &ui::Theme,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        return div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .min_w_0()
                    .child(Label::new(title).font_weight(FontWeight::MEDIUM))
                    .when_some(desc, |this, desc| {
                        return this.child(
                            Label::new(desc)
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        );
                    }),
            )
            .child(Switch::new(id, checked).on_click(on_click));
    }

    fn users_section(
        &self,
        window: &Window,
        theme: &ui::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.users_search.read(cx).text().trim().to_lowercase();
        let filtered: Vec<AdminUser> = self
            .users
            .iter()
            .filter(|u| {
                return query.is_empty() || u.name.to_lowercase().contains(&query);
            })
            .cloned()
            .collect();

        let mut list_card = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();

        if !self.users_loaded {
            list_card = list_card.child(Self::skeleton_list_rows(4, theme));
        } else if filtered.is_empty() {
            list_card = list_card.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-users-empty"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = filtered.len();
            for (idx, user) in filtered.into_iter().enumerate() {
                let selected = self.selected_user_id.as_deref() == Some(user.id.as_str());
                let last_active = user
                    .last_activity_date
                    .as_deref()
                    .map(Self::format_relative_time)
                    .unwrap_or_else(|| return t!("account-users-never-active").to_string());
                let meta = format!(
                    "{last_active} · {}",
                    Self::user_libraries_summary(&user, &self.libraries)
                );
                let user_click = user.clone();
                list_card = list_card.child(
                    div()
                        .id(SharedString::from(format!("admin-user-row-{}", user.id)))
                        .w_full()
                        .px(px(14.0))
                        .py(px(12.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .cursor_pointer()
                        .bg(match selected {
                            true => theme.secondary,
                            false => Hsla::transparent_black(),
                        })
                        .hover(|s| return s.bg(theme.secondary_hover))
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
                            return this.border_b_1().border_color(theme.border.opacity(0.5));
                        })
                        .on_click(cx.listener(move |this, _ev, _window, cx| {
                            this.select_user(&user_click, cx);
                        }))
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
                                        .bg(match selected {
                                            true => theme.primary,
                                            false => theme.secondary,
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(theme.text(Text::Small))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(match selected {
                                            true => theme.primary_foreground,
                                            false => theme.foreground,
                                        })
                                        .child(Self::initial_of(&user.name)),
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
                                                    Label::new(user.name)
                                                        .font_weight(FontWeight::MEDIUM),
                                                )
                                                .when(user.is_admin, |this| {
                                                    return this.child(Self::pill_badge(
                                                        t!("sidebar-admin-badge"),
                                                        theme.primary,
                                                        theme,
                                                    ));
                                                })
                                                .when(user.is_disabled, |this| {
                                                    return this.child(Self::pill_badge(
                                                        t!("account-users-disabled"),
                                                        theme.danger,
                                                        theme,
                                                    ));
                                                }),
                                        )
                                        .child(
                                            Label::new(meta)
                                                .text_size(theme.text(Text::Small))
                                                .text_color(theme.muted_foreground),
                                        ),
                                ),
                        ),
                );
            }
        }

        let left_col = div()
            .flex_1()
            .min_w(px(270.0))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.users_search.clone()))
                    .child(
                        Button::new("admin-user-add")
                            .primary()
                            .small()
                            .leading(
                                svg()
                                    .path(icons::path("icons/plus.svg"))
                                    .size(px(14.0))
                                    .text_color(theme.primary_foreground),
                            )
                            .label(t!("account-users-add"))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.open_add_user_dialog(cx);
                            })),
                    ),
            )
            .child(list_card);

        let selected_user = self.selected_user_id.as_deref().and_then(|id| {
            return self.users.iter().find(|u| return u.id == id).cloned();
        });
        let right_col = match (selected_user, self.user_draft.clone()) {
            (Some(user), Some(draft)) => {
                let is_self = user.id == self.session.user_id;
                let last_active = user
                    .last_activity_date
                    .as_deref()
                    .map(Self::format_relative_time)
                    .unwrap_or_else(|| return t!("account-users-never-active").to_string());
                let entity_admin = cx.entity();
                let entity_enabled = cx.entity();
                let entity_remote = cx.entity();
                let entity_transcode = cx.entity();
                let mut lib_chips = div().flex().flex_wrap().gap_2();
                for lib in &self.libraries {
                    let lib_id = lib.id.clone();
                    let checked = draft.enable_all_folders
                        || draft.enabled_folders.iter().any(|id| return id == &lib_id);
                    let entity_chip = cx.entity();
                    let label = match checked {
                        true => format!("{} ✓", lib.name),
                        false => lib.name.clone(),
                    };
                    lib_chips = lib_chips.child(
                        Button::new(format!("user-lib-chip-{}-{}", user.id, lib.id))
                            .ghost()
                            .small()
                            .fill(
                                match checked {
                                    true => theme.secondary,
                                    false => theme.popover.opacity(0.45),
                                },
                                theme.secondary_hover,
                            )
                            .border_1()
                            .border_color(match checked {
                                true => theme.primary.opacity(0.45),
                                false => theme.border.opacity(0.65),
                            })
                            .tint(match checked {
                                true => theme.foreground,
                                false => theme.muted_foreground,
                            })
                            .label(label)
                            .on_click(move |_ev, _window, cx| {
                                let lib_id = lib_id.clone();
                                entity_chip.update(cx, |this, cx| {
                                    if let Some(d) = &mut this.user_draft {
                                        if d.enable_all_folders {
                                            d.enable_all_folders = false;
                                            d.enabled_folders = this
                                                .libraries
                                                .iter()
                                                .map(|l| return l.id.clone())
                                                .collect();
                                        }
                                        if let Some(pos) =
                                            d.enabled_folders.iter().position(|id| return id == &lib_id)
                                        {
                                            d.enabled_folders.remove(pos);
                                        } else {
                                            d.enabled_folders.push(lib_id.clone());
                                        }
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                let user_for_reset = user.clone();
                let user_for_reset_key = user.clone();
                let user_for_delete = user.clone();
                let entity_user_save = cx.entity();
                let entity_user_reset = cx.entity();
                let user_order = vec![
                    self.user_name_input.read(cx).focus_handle(cx),
                    self.user_save_focus.clone(),
                    self.user_reset_focus.clone(),
                ];
                Self::card_shell(theme)
                    .id("account-user-editor-form")
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        match ev.keystroke.key.as_str() {
                            "tab" => {
                                Self::cycle_focus_handles(
                                    &user_order,
                                    ev.keystroke.modifiers.shift,
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                            "enter" if this.user_name_input.read(cx).focus_handle(cx).is_focused(window) => {
                                this.save_selected_user(cx);
                                cx.stop_propagation();
                            }
                            _ => {}
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(SMALL_AVATAR_SIZE))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(theme.secondary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_weight(FontWeight::BOLD)
                                    .child(Self::initial_of(&user.name)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        Label::new(user.name)
                                            .text_size(theme.text(Text::Heading))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(
                                        Label::new(last_active)
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-profile-username"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(self.user_name_input.clone()),
                    )
                    .child(Self::toggle_row(
                        SharedString::from("user-edit-admin"),
                        t!("account-users-admin-toggle"),
                        Some(t!("account-users-admin-desc")),
                        draft.is_admin,
                        theme,
                        move |_ev, _window, cx| {
                            entity_admin.update(cx, |this, cx| {
                                if let Some(d) = &mut this.user_draft {
                                    d.is_admin = !d.is_admin;
                                    cx.notify();
                                }
                            });
                        },
                    ))
                    .child(Self::toggle_row(
                        SharedString::from("user-edit-enabled"),
                        t!("account-users-enabled-toggle"),
                        None,
                        !draft.is_disabled,
                        theme,
                        move |_ev, _window, cx| {
                            entity_enabled.update(cx, |this, cx| {
                                if let Some(d) = &mut this.user_draft {
                                    d.is_disabled = !d.is_disabled;
                                    cx.notify();
                                }
                            });
                        },
                    ))
                    .child(Self::toggle_row(
                        SharedString::from("user-edit-remote"),
                        t!("account-users-remote-toggle"),
                        None,
                        draft.enable_remote_access,
                        theme,
                        move |_ev, _window, cx| {
                            entity_remote.update(cx, |this, cx| {
                                if let Some(d) = &mut this.user_draft {
                                    d.enable_remote_access = !d.enable_remote_access;
                                    cx.notify();
                                }
                            });
                        },
                    ))
                    .child(Self::toggle_row(
                        SharedString::from("user-edit-transcode"),
                        t!("account-users-transcoding-toggle"),
                        None,
                        draft.enable_transcoding,
                        theme,
                        move |_ev, _window, cx| {
                            entity_transcode.update(cx, |this, cx| {
                                if let Some(d) = &mut this.user_draft {
                                    d.enable_transcoding = !d.enable_transcoding;
                                    cx.notify();
                                }
                            });
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                Label::new(t!("account-users-libraries"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(lib_chips),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(Self::focusable_button(
                                        "user-edit-save-focus",
                                        &self.user_save_focus,
                                        window,
                                        theme,
                                        move |_window, cx| {
                                            entity_user_save.update(cx, |this, cx| {
                                                this.save_selected_user(cx);
                                            });
                                        },
                                        Button::new("user-edit-save")
                                            .primary()
                                            .small()
                                            .disabled(self.user_saving)
                                            .label(t!("account-users-save"))
                                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                                this.save_selected_user(cx);
                                            })),
                                    ))
                                    .child(Self::focusable_button(
                                        "user-edit-reset-pw-focus",
                                        &self.user_reset_focus,
                                        window,
                                        theme,
                                        move |_window, cx| {
                                            let target = user_for_reset_key.clone();
                                            entity_user_reset.update(cx, |this, cx| {
                                                this.open_reset_password_dialog(target, cx);
                                            });
                                        },
                                        Button::new("user-edit-reset-pw")
                                            .outline()
                                            .small()
                                            .label(t!("account-users-reset-password"))
                                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                                this.open_reset_password_dialog(
                                                    user_for_reset.clone(),
                                                    cx,
                                                );
                                            })),
                                    )),
                            )
                            .child(
                                dialog::danger_outline_button(
                                    "user-edit-delete",
                                    t!("account-users-delete"),
                                    theme,
                                )
                                .small()
                                .disabled(is_self)
                                .on_click(cx.listener(move |this, _ev, _window, cx| {
                                    this.set_dialog(
                                        Some(DialogState::ConfirmDeleteUser(
                                            user_for_delete.clone(),
                                        )),
                                        cx,
                                    );
                                })),
                            ),
                    )
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };

        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_5()
            .child(left_col)
            .child(div().flex_1().min_w(px(280.0)).child(right_col));
    }

    fn activity_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.activity_search.read(cx).text().trim().to_lowercase();
        let filtered: Vec<&ActivityEntry> = self
            .activity_entries
            .iter()
            .filter(|entry| {
                let sev_ok = match self.activity_filter {
                    ActivityFilter::All => true,
                    ActivityFilter::Info => entry.severity == ActivitySeverity::Info,
                    ActivityFilter::Warn => entry.severity == ActivitySeverity::Warn,
                    ActivityFilter::Error => entry.severity == ActivitySeverity::Error,
                };
                if !sev_ok {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {}",
                    entry.name,
                    entry.short_overview.as_deref().unwrap_or(""),
                    entry.overview.as_deref().unwrap_or("")
                )
                .to_lowercase();
                return hay.contains(&query);
            })
            .collect();

        let filters = [
            (ActivityFilter::All, "act-filter-all", t!("account-activity-all")),
            (ActivityFilter::Info, "act-filter-info", t!("account-activity-info")),
            (ActivityFilter::Warn, "act-filter-warn", t!("account-activity-warnings")),
            (ActivityFilter::Error, "act-filter-err", t!("account-activity-errors")),
        ];
        let mut filter_row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (filter, id, label) in filters {
            let active = self.activity_filter == filter;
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
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        this.activity_filter = filter;
                        cx.notify();
                    })),
            );
        }

        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();
        if !self.activity_loaded {
            list = list.child(Self::skeleton_list_rows(6, theme));
        } else if filtered.is_empty() {
            list = list.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-activity-empty"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = filtered.len();
            for (idx, entry) in filtered.into_iter().enumerate() {
                let dot_color = match entry.severity {
                    ActivitySeverity::Info => theme.status_success,
                    ActivitySeverity::Warn => theme.status_warning,
                    ActivitySeverity::Error => theme.danger,
                };
                let subtitle = entry
                    .short_overview
                    .as_deref()
                    .or(entry.overview.as_deref())
                    .unwrap_or("")
                    .to_owned();
                let rel = Self::format_relative_time(&entry.date);
                list = list.child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_3()
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
                            return this.border_b_1().border_color(theme.border.opacity(0.5));
                        })
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap_3()
                                .min_w_0()
                                .child(
                                    div()
                                        .mt(px(6.0))
                                        .size(px(7.0))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(dot_color),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .min_w_0()
                                        .child(
                                            Label::new(entry.name.clone())
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .when(!subtitle.is_empty(), |this| {
                                            return this.child(
                                                Label::new(subtitle)
                                                    .text_size(theme.text(Text::Small))
                                                    .text_color(theme.muted_foreground),
                                            );
                                        }),
                                ),
                        )
                        .child(
                            Label::new(rel)
                                .flex_none()
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                );
            }
        }

        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().flex_1().min_w(px(220.0)).child(self.activity_search.clone()))
                    .child(filter_row),
            )
            .child(list);
    }

    fn api_keys_section(&self, theme: &ui::Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .w_full()
            .rounded(theme.radius)
            .bg(theme.popover.opacity(0.65))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .overflow_hidden()
            .flex()
            .flex_col();

        if !self.api_keys_loaded {
            list = list.child(Self::skeleton_list_rows(3, theme));
        } else if self.api_keys.is_empty() {
            list = list.child(
                div().p(px(16.0)).child(
                    Label::new(t!("account-keys-empty"))
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground),
                ),
            );
        } else {
            let total = self.api_keys.len();
            for (idx, key) in self.api_keys.iter().enumerate() {
                let date = key
                    .date_created
                    .as_deref()
                    .map(|raw| return Self::format_activity(Some(raw)))
                    .unwrap_or_else(|| return "—".to_owned());
                let masked = jellyfin::mask_api_key(&key.access_token);
                let token_copy = key.access_token.clone();
                let key_revoke = key.clone();
                list = list.child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .when(idx == 0, |this| {
                            return this.rounded_t(theme.radius - px(1.0));
                        })
                        .when(idx + 1 == total, |this| {
                            return this.rounded_b(theme.radius - px(1.0));
                        })
                        .when(idx + 1 < total, |this| {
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
                                                .path(icons::path("icons/lock.svg"))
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
                                            Label::new(key.name.clone())
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(
                                            Label::new(t!(
                                                "account-keys-created",
                                                date = date,
                                                masked = masked
                                            ))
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
                                .child(
                                    Button::new(format!("api-key-copy-{}", key.id))
                                        .outline()
                                        .small()
                                        .label(t!("account-keys-copy"))
                                        .on_click(move |_ev, _window, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                token_copy.clone(),
                                            ));
                                            Toasts::show(
                                                Kind::Success,
                                                t!("account-keys-copied"),
                                                cx,
                                            );
                                        }),
                                )
                                .child(
                                    dialog::danger_outline_button(
                                        format!("api-key-revoke-{}", key.id),
                                        t!("account-keys-revoke"),
                                        theme,
                                    )
                                    .small()
                                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                                        this.set_dialog(
                                            Some(DialogState::ConfirmRevokeKey(
                                                key_revoke.clone(),
                                            )),
                                            cx,
                                        );
                                    })),
                                ),
                        ),
                );
            }
        }

        return div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!("account-keys-heading"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("account-keys-desc"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        Button::new("api-key-new")
                            .primary()
                            .small()
                            .leading(
                                svg()
                                    .path(icons::path("icons/plus.svg"))
                                    .size(px(14.0))
                                    .text_color(theme.primary_foreground),
                            )
                            .label(t!("account-keys-new"))
                            .on_click(cx.listener(|this, _ev, _window, cx| {
                                this.open_new_api_key_dialog(cx);
                            })),
                    ),
            )
            .child(list);
    }

    fn render_dialog(
        &self,
        entity: Entity<Self>,
        window: &Window,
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
            DialogState::ConfirmRestart => {
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-restart"),
                        title: t!("account-dashboard-restart-title"),
                        message: t!("account-dashboard-restart-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-dashboard-restart-confirm"),
                        destructive: true,
                        busy: self.admin_busy,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            entity_confirm.update(cx, |this, cx| {
                                this.restart_server(cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::ConfirmShutdown => {
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-shutdown"),
                        title: t!("account-dashboard-shutdown-title"),
                        message: t!("account-dashboard-shutdown-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-dashboard-shutdown-confirm"),
                        destructive: true,
                        busy: self.admin_busy,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            entity_confirm.update(cx, |this, cx| {
                                this.shutdown_server(cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::ConfirmDeleteUser(user) => {
                let name = user.name.clone();
                let user_confirm = user.clone();
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-delete-user"),
                        title: t!("account-users-delete-title", name = name),
                        message: t!("account-users-delete-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-users-delete-confirm"),
                        destructive: true,
                        busy: false,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            let user = user_confirm.clone();
                            entity_confirm.update(cx, |this, cx| {
                                this.delete_selected_user(user, cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::ConfirmRevokeKey(key) => {
                let name = key.name.clone();
                let key_confirm = key.clone();
                let entity_cancel = entity.clone();
                let entity_confirm = entity;
                return Some(dialog::confirm_dialog(
                    ConfirmDialogSpec {
                        id: SharedString::from("account-confirm-revoke-key"),
                        title: t!("account-keys-revoke-title", name = name),
                        message: t!("account-keys-revoke-message"),
                        cancel_label: t!("account-cancel"),
                        confirm_label: t!("account-keys-revoke-confirm"),
                        destructive: true,
                        busy: false,
                        on_cancel: Box::new(move |_ev, _window, cx| {
                            entity_cancel.update(cx, |this, cx| {
                                this.set_dialog(None, cx);
                            });
                        }),
                        on_confirm: Box::new(move |_ev, _window, cx| {
                            let key = key_confirm.clone();
                            entity_confirm.update(cx, |this, cx| {
                                this.revoke_api_key(key, cx);
                            });
                        }),
                    },
                    theme,
                    cx,
                ));
            }
            DialogState::AddUser(state) => {
                let entity_dismiss = entity.clone();
                let entity_cancel = entity.clone();
                let entity_save = entity.clone();
                let entity_admin = entity.clone();
                let entity_remote = entity.clone();
                let mut lib_chips = div().flex().flex_wrap().gap_2();
                for lib in &self.libraries {
                    let lib_id = lib.id.clone();
                    let checked = state.enable_all_folders
                        || state.enabled_folders.iter().any(|id| return id == &lib_id);
                    let entity_chip = entity.clone();
                    let label = match checked {
                        true => format!("{} ✓", lib.name),
                        false => lib.name.clone(),
                    };
                    lib_chips = lib_chips.child(
                        Button::new(format!("add-user-lib-{}", lib.id))
                            .ghost()
                            .small()
                            .fill(
                                match checked {
                                    true => theme.secondary,
                                    false => theme.popover.opacity(0.45),
                                },
                                theme.secondary_hover,
                            )
                            .border_1()
                            .border_color(match checked {
                                true => theme.primary.opacity(0.45),
                                false => theme.border.opacity(0.65),
                            })
                            .tint(match checked {
                                true => theme.foreground,
                                false => theme.muted_foreground,
                            })
                            .label(label)
                            .on_click(move |_ev, _window, cx| {
                                let lib_id = lib_id.clone();
                                entity_chip.update(cx, |this, cx| {
                                    if let Some(DialogState::AddUser(s)) = &mut this.dialog {
                                        if let Some(pos) =
                                            s.enabled_folders.iter().position(|id| return id == &lib_id)
                                        {
                                            s.enabled_folders.remove(pos);
                                        } else {
                                            s.enabled_folders.push(lib_id.clone());
                                        }
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                let entity_save_key = entity_save.clone();
                let add_order = vec![
                    state.username.read(cx).focus_handle(cx),
                    state.password.read(cx).focus_handle(cx),
                    state.confirm.read(cx).focus_handle(cx),
                    state.submit_focus.clone(),
                ];
                let body = div()
                    .id("add-user-form")
                    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "tab" {
                            Self::cycle_focus_handles(
                                &add_order,
                                ev.keystroke.modifiers.shift,
                                window,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!("account-users-add-title"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!(
                                    "account-users-add-desc",
                                    server = Self::display_server(&self.session.server)
                                ))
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
                                Label::new(t!("account-users-add-username"))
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
                                Label::new(t!("account-users-add-password"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.password.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-users-add-confirm"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.confirm.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-users-libraries"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(lib_chips),
                    )
                    .child(Self::toggle_row(
                        SharedString::from("add-user-admin"),
                        t!("account-users-admin-toggle"),
                        None,
                        state.is_admin,
                        theme,
                        move |_ev, _window, cx| {
                            entity_admin.update(cx, |this, cx| {
                                if let Some(DialogState::AddUser(s)) = &mut this.dialog {
                                    s.is_admin = !s.is_admin;
                                    cx.notify();
                                }
                            });
                        },
                    ))
                    .child(Self::toggle_row(
                        SharedString::from("add-user-remote"),
                        t!("account-users-remote-toggle"),
                        None,
                        state.remote_access,
                        theme,
                        move |_ev, _window, cx| {
                            entity_remote.update(cx, |this, cx| {
                                if let Some(DialogState::AddUser(s)) = &mut this.dialog {
                                    s.remote_access = !s.remote_access;
                                    cx.notify();
                                }
                            });
                        },
                    ))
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
                            .justify_end()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("add-user-cancel")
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
                            .child(Self::focusable_button(
                                "add-user-submit-focus",
                                &state.submit_focus,
                                window,
                                theme,
                                move |_window, cx| {
                                    entity_save_key.update(cx, |this, cx| {
                                        this.submit_add_user(cx);
                                    });
                                },
                                Button::new("add-user-submit")
                                    .primary()
                                    .small()
                                    .disabled(state.saving)
                                    .label(t!("account-users-add-submit"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_save.update(cx, |this, cx| {
                                            this.submit_add_user(cx);
                                        });
                                    }),
                            )),
                    );
                return Some(
                    dialog::dialog_shell(
                        "account-add-user-dialog",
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
            DialogState::ResetPassword(state) => {
                let entity_dismiss = entity.clone();
                let entity_cancel = entity.clone();
                let entity_save = entity.clone();
                let entity_mode_set = entity.clone();
                let entity_mode_rm = entity.clone();
                let entity_signout = entity;
                let name = state.user.name.clone();
                let entity_save_key = entity_save.clone();
                let reset_order = match state.remove_password {
                    true => vec![state.submit_focus.clone()],
                    false => vec![
                        state.new_pw.read(cx).focus_handle(cx),
                        state.confirm_pw.read(cx).focus_handle(cx),
                        state.submit_focus.clone(),
                    ],
                };
                let body = div()
                    .id("reset-pw-form")
                    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "tab" {
                            Self::cycle_focus_handles(
                                &reset_order,
                                ev.keystroke.modifiers.shift,
                                window,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!("account-reset-title", name = name.clone()))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("account-reset-desc", name = name.clone()))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .id("reset-mode-set")
                            .p(px(12.0))
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(match !state.remove_password {
                                true => theme.primary.opacity(0.6),
                                false => theme.border.opacity(0.7),
                            })
                            .bg(match !state.remove_password {
                                true => theme.primary.opacity(0.08),
                                false => Hsla::transparent_black(),
                            })
                            .cursor_pointer()
                            .on_click(move |_ev, _window, cx| {
                                entity_mode_set.update(cx, |this, cx| {
                                    if let Some(DialogState::ResetPassword(s)) = &mut this.dialog {
                                        s.remove_password = false;
                                        cx.notify();
                                    }
                                });
                            })
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(14.0))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(match !state.remove_password {
                                                true => theme.primary,
                                                false => theme.muted_foreground,
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(!state.remove_password, |this| {
                                                return this.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .bg(theme.primary),
                                                );
                                            }),
                                    )
                                    .child(
                                        Label::new(t!("account-reset-set-title"))
                                            .font_weight(FontWeight::MEDIUM),
                                    ),
                            )
                            .child(
                                Label::new(t!("account-reset-set-desc"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .when(!state.remove_password, |this| {
                        return this
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        Label::new(t!("account-reset-new-pw"))
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(state.new_pw.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        Label::new(t!("account-reset-confirm-pw"))
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(state.confirm_pw.clone()),
                            );
                    })
                    .child(
                        div()
                            .id("reset-mode-remove")
                            .p(px(12.0))
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(match state.remove_password {
                                true => theme.primary.opacity(0.6),
                                false => theme.border.opacity(0.7),
                            })
                            .bg(match state.remove_password {
                                true => theme.primary.opacity(0.08),
                                false => Hsla::transparent_black(),
                            })
                            .cursor_pointer()
                            .on_click(move |_ev, _window, cx| {
                                entity_mode_rm.update(cx, |this, cx| {
                                    if let Some(DialogState::ResetPassword(s)) = &mut this.dialog {
                                        s.remove_password = true;
                                        cx.notify();
                                    }
                                });
                            })
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(14.0))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(match state.remove_password {
                                                true => theme.primary,
                                                false => theme.muted_foreground,
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(state.remove_password, |this| {
                                                return this.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .bg(theme.primary),
                                                );
                                            }),
                                    )
                                    .child(
                                        Label::new(t!("account-reset-remove-title"))
                                            .font_weight(FontWeight::MEDIUM),
                                    ),
                            )
                            .child(
                                Label::new(t!("account-reset-remove-desc", name = name.clone()))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(Self::toggle_row(
                        SharedString::from("reset-signout-all"),
                        t!("account-reset-signout-all", name = name),
                        Some(t!("account-reset-signout-desc")),
                        state.sign_out_all,
                        theme,
                        move |_ev, _window, cx| {
                            entity_signout.update(cx, |this, cx| {
                                if let Some(DialogState::ResetPassword(s)) = &mut this.dialog {
                                    s.sign_out_all = !s.sign_out_all;
                                    cx.notify();
                                }
                            });
                        },
                    ))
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
                            .justify_end()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("reset-pw-cancel")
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
                            .child(Self::focusable_button(
                                "reset-pw-submit-focus",
                                &state.submit_focus,
                                window,
                                theme,
                                move |_window, cx| {
                                    entity_save_key.update(cx, |this, cx| {
                                        this.submit_reset_password(cx);
                                    });
                                },
                                Button::new("reset-pw-submit")
                                    .primary()
                                    .small()
                                    .disabled(state.saving)
                                    .label(t!("account-reset-submit"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_save.update(cx, |this, cx| {
                                            this.submit_reset_password(cx);
                                        });
                                    }),
                            )),
                    );
                return Some(
                    dialog::dialog_shell(
                        "account-reset-pw-dialog",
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
            DialogState::NewApiKey(state) => {
                let entity_dismiss = entity.clone();
                let entity_cancel = entity.clone();
                let entity_save = entity;
                let entity_save_key = entity_save.clone();
                let key_order = vec![
                    state.app_name.read(cx).focus_handle(cx),
                    state.submit_focus.clone(),
                ];
                let body = div()
                    .id("new-key-form")
                    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "tab" {
                            Self::cycle_focus_handles(
                                &key_order,
                                ev.keystroke.modifiers.shift,
                                window,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!("account-keys-new-title"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("account-keys-new-desc"))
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
                                Label::new(t!("account-keys-app-name"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.app_name.clone()),
                    )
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
                            .justify_end()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("new-key-cancel")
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
                            .child(Self::focusable_button(
                                "new-key-submit-focus",
                                &state.submit_focus,
                                window,
                                theme,
                                move |_window, cx| {
                                    entity_save_key.update(cx, |this, cx| {
                                        this.submit_new_api_key(cx);
                                    });
                                },
                                Button::new("new-key-submit")
                                    .primary()
                                    .small()
                                    .disabled(state.saving)
                                    .label(t!("account-keys-create"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_save.update(cx, |this, cx| {
                                            this.submit_new_api_key(cx);
                                        });
                                    }),
                            )),
                    );
                return Some(
                    dialog::dialog_shell(
                        "account-new-key-dialog",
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
            DialogState::KeyCreated(state) => {
                let entity_dismiss = entity.clone();
                let entity_done = entity;
                let token_copy = state.token.clone();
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
                                Label::new(t!("account-keys-created-title"))
                                    .text_size(theme.text(Text::Heading))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(t!("account-keys-created-desc"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(theme.radius)
                            .bg(theme.background.opacity(0.6))
                            .border_1()
                            .border_color(theme.border)
                            .child(Label::new(state.token.clone()).text_color(theme.foreground)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("created-key-copy")
                                    .outline()
                                    .small()
                                    .label(t!("account-keys-copy"))
                                    .on_click(move |_ev, _window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            token_copy.clone(),
                                        ));
                                        Toasts::show(Kind::Success, t!("account-keys-copied"), cx);
                                    }),
                            )
                            .child(
                                Button::new("created-key-done")
                                    .primary()
                                    .small()
                                    .label(t!("account-keys-done"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_done.update(cx, |this, cx| {
                                            this.set_dialog(None, cx);
                                        });
                                    }),
                            ),
                    );
                let _ = state.name.as_str();
                return Some(
                    dialog::dialog_shell(
                        "account-key-created-dialog",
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
            DialogState::MessageStream(state) => {
                let entity_dismiss = entity.clone();
                let entity_cancel = entity.clone();
                let entity_send = entity.clone();
                let entity_duration = entity;
                let subtitle = format!(
                    "{} · {} on {}",
                    state.stream.now_playing_title.as_deref().unwrap_or(""),
                    state.stream.client,
                    state.stream.device_name
                );
                let duration_label = match state.timeout_ms {
                    5_000 => t!("account-message-5s"),
                    30_000 => t!("account-message-30s"),
                    60_000 => t!("account-message-60s"),
                    _ => t!("account-message-10s"),
                };
                let bounds_cell = state.duration_bounds.clone();
                let duration_btn = dropdown::track_trigger(
                    &bounds_cell.clone(),
                    Button::new("account-message-duration")
                        .outline()
                        .w_full()
                        .justify_between()
                        .trailing("icons/chevron-down.svg")
                        .label(duration_label)
                        .on_click(move |ev: &gpui::ClickEvent, _window, cx| {
                            let at = dropdown::anchor_below(bounds_cell.get(), ev.position());
                            let options = [
                                (5_000u64, t!("account-message-5s")),
                                (10_000u64, t!("account-message-10s")),
                                (30_000u64, t!("account-message-30s")),
                                (60_000u64, t!("account-message-60s")),
                            ];
                            let rows: Vec<DropdownRow> = options
                                .into_iter()
                                .map(|(ms, label)| {
                                    let target = entity_duration.clone();
                                    return DropdownRow::act(label, None, move |cx| {
                                        target.update(cx, |this, cx| {
                                            if let Some(DialogState::MessageStream(state)) =
                                                &mut this.dialog
                                            {
                                                state.timeout_ms = ms;
                                                cx.notify();
                                            }
                                        });
                                    });
                                })
                                .collect();
                            let menu = cx.new(|cx| return DropdownView::menu(at, rows, cx));
                            entity_duration.update(cx, |_this, cx| {
                                cx.emit(AccountEvent::Dropdown(menu));
                            });
                        }),
                );

                let entity_send_key = entity_send.clone();
                let msg_order = vec![
                    state.header.read(cx).focus_handle(cx),
                    state.body.read(cx).focus_handle(cx),
                    state.send_focus.clone(),
                ];
                let body = div()
                    .id("message-stream-form")
                    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "tab" {
                            Self::cycle_focus_handles(
                                &msg_order,
                                ev.keystroke.modifiers.shift,
                                window,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                Label::new(t!(
                                    "account-message-title",
                                    user = &state.stream.user_name
                                ))
                                .text_size(theme.text(Text::Heading))
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                Label::new(subtitle)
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
                                Label::new(t!("account-message-header-label"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.header.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-message-body-label"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(state.body.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                Label::new(t!("account-message-duration"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(duration_btn)
                            .child(
                                Label::new(t!("account-message-note"))
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    )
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
                            .justify_end()
                            .gap_2()
                            .pt(px(4.0))
                            .child(
                                Button::new("account-message-cancel")
                                    .outline()
                                    .small()
                                    .disabled(state.sending)
                                    .label(t!("account-cancel"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_cancel.update(cx, |this, cx| {
                                            this.set_dialog(None, cx);
                                        });
                                    }),
                            )
                            .child(Self::focusable_button(
                                "account-message-send-focus",
                                &state.send_focus,
                                window,
                                theme,
                                move |_window, cx| {
                                    entity_send_key.update(cx, |this, cx| {
                                        this.send_message_dialog(cx);
                                    });
                                },
                                Button::new("account-message-send")
                                    .primary()
                                    .small()
                                    .disabled(state.sending)
                                    .label(t!("account-message-send"))
                                    .on_click(move |_ev, _window, cx| {
                                        entity_send.update(cx, |this, cx| {
                                            this.send_message_dialog(cx);
                                        });
                                    }),
                            )),
                    );

                return Some(
                    dialog::dialog_shell(
                        "account-message-dialog",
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
                let entity_save_key = entity_save.clone();
                let edit_order = vec![
                    state.label.read(cx).focus_handle(cx),
                    state.server.read(cx).focus_handle(cx),
                    state.username.read(cx).focus_handle(cx),
                    state.password.read(cx).focus_handle(cx),
                    state.save_focus.clone(),
                ];
                let body = div()
                    .id("edit-account-form")
                    .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "tab" {
                            Self::cycle_focus_handles(
                                &edit_order,
                                ev.keystroke.modifiers.shift,
                                window,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })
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
                                    .child(Self::focusable_button(
                                        "account-edit-save-focus",
                                        &state.save_focus,
                                        window,
                                        theme,
                                        move |_window, cx| {
                                            entity_save_key.update(cx, |this, cx| {
                                                this.save_edit_dialog(cx);
                                            });
                                        },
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
                                    )),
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
        if !self.is_admin() && self.section.is_admin_only() {
            self.section = Section::Profile;
        }
        let section_body = match self.section {
            Section::Profile => self.profile_section(window, &theme, cx).into_any_element(),
            Section::Sessions => self.sessions_section(&theme, cx).into_any_element(),
            Section::Dashboard => self.dashboard_section(&theme, cx).into_any_element(),
            Section::Users => self.users_section(window, &theme, cx).into_any_element(),
            Section::LibrariesTasks => self.libraries_tasks_section(&theme, cx).into_any_element(),
            Section::Activity => self.activity_section(&theme, cx).into_any_element(),
            Section::ApiKeys => self.api_keys_section(&theme, cx).into_any_element(),
        };

        let animate = |id: String, content: gpui::Div, cx: &App| -> AnyElement {
            if cx.reduce_motion() {
                return content.into_any_element();
            }
            return content
                .with_animation(
                    ElementId::Name(id.into()),
                    Animation::new(SECTION_ENTER_SPAN).with_easing(ease_out_quint()),
                    |this, delta| {
                        let scale = SECTION_ENTER_SCALE + (1.0 - SECTION_ENTER_SCALE) * delta;
                        return this
                            .layer_scale(scale)
                            .when(delta < 0.995, |el| {
                                return el.opacity(0.25 + 0.75 * delta);
                            });
                    },
                )
                .into_any_element();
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
                .child(animate(
                    format!("account-narrow-index-{}", self.section_anim_gen),
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_6()
                        .child(self.narrow_index(&theme, window, cx))
                        .child(
                            Label::new(t!("account-footer-note"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                    cx,
                ))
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
                            this.section_anim_gen = this.section_anim_gen.wrapping_add(1);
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
                .child(animate(
                    format!("account-narrow-detail-{}", self.section_anim_gen),
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_5()
                        .child(
                            Label::new(self.section.label())
                                .text_size(theme.text(Text::Title))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(section_body),
                    cx,
                ))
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
                .child(animate(
                    format!("account-medium-section-{}", self.section_anim_gen),
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_5()
                        .child(section_body)
                        .child(
                            Label::new(t!("account-footer-note"))
                                .text_size(theme.text(Text::Small))
                                .text_color(theme.muted_foreground),
                        ),
                    cx,
                ))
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
                            div().flex_1().min_w_0().child(animate(
                                format!("account-wide-section-{}", self.section_anim_gen),
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap_6()
                                    .child(section_body)
                                    .child(
                                        Label::new(t!("account-footer-note"))
                                            .text_size(theme.text(Text::Small))
                                            .text_color(theme.muted_foreground),
                                    ),
                                cx,
                            )),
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
