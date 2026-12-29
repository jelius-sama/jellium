/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

mod account;
mod acts;
mod admin;
mod auth;
mod client;
mod detail;
mod devices;
mod library;
mod playback;
mod search;
mod socket;
mod wire;

use std::fmt;

pub use account::{
    UserProfile, avatar_url, change_password, delete_avatar, rename_user, upload_avatar,
    user_profile,
};
pub use acts::{
    ItemState, Playlist, RefreshMode, add_to_playlist, create_playlist, delete_playlist, favorite,
    item, played, playlist_cover, playlist_entries, playlists, refresh, remove_from_playlist,
};
pub use admin::{
    ActiveSession, ActivityEntry, ActivitySeverity, AdminUser, ApiKey, DashboardSnapshot,
    ItemCounts, ScheduledTask, ServerInfo, TaskState, UserPolicyUpdate, VirtualLibrary,
    active_sessions, activity_log, admin_users, api_keys, create_api_key, create_user,
    dashboard_snapshot, delete_user, item_counts, mask_api_key, reset_user_password,
    restart_server, revoke_api_key, revoke_user_devices, run_scheduled_task, scan_all_libraries,
    scheduled_tasks, send_session_message, server_info, shutdown_server, stop_session_playback,
    update_user_policy, user_count, virtual_libraries,
};
pub use auth::device_name;
pub use client::{NetworkConfig, Session, build_client, configure_network, retry_count, sign_in, sign_out, verify_session};
pub use devices::{RemoteDevice, devices, revoke_device};
pub use playback::{
    Chapter, MediaSegment, PlaybackInfo, SegmentKind, TrickplayInfo, duration_to_ticks,
    media_segments, playback_info, report_playing, report_progress, report_stopped,
    segments_from_chapters, ticks_to_duration, trickplay_tile,
};
pub use detail::{
    Episode, ItemDetail, MediaTrack, Person, Season, episodes, item_detail, next_up, person_image,
    seasons,
};
pub use library::{
    EpisodeNotice, FavoriteFilter, Item, Kind, LibraryPage, MediaLibrary, MovieFilter, ShowFilter,
    SortField, SortOrder, cover, favorites, latest_episodes, media_libraries, movies, movies_in,
    music_videos_in, played_history, playlist_entries_page, playlists_in, recent, resume, shows,
    shows_in,
};
pub use search::{SearchResults, SearchScope, genres, items_by_genre, search};
pub use socket::{
    AddedItem, AddedKind, EventSocket, PollEvent, ServerEvent, SocketError, items_by_ids,
    parse_server_event, socket_url,
};

/// What can go wrong while talking to a Jellyfin server, as words the login page can show.
#[derive(Debug)]
pub enum JellyfinError {
    /// The server address the user typed holds nothing.
    EmptyAddress,
    /// The server could not be reached at all: the address is wrong, the port is closed or
    /// the server is down.
    Unreachable(reqwest::Error),
    /// The server refused the username or the password.
    PasswordRejected,
    /// The server answered a request with a status the client cannot use.
    Status(reqwest::StatusCode),
    /// The server answered with something other than the expected json.
    InvalidAnswer(&'static str),
}

impl fmt::Display for JellyfinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JellyfinError::EmptyAddress => {
                return write!(f, "the server address is empty");
            }
            JellyfinError::Unreachable(err) => {
                return write!(f, "cannot reach the server: {}", err);
            }
            JellyfinError::PasswordRejected => {
                return write!(f, "wrong username or password");
            }
            JellyfinError::Status(status) => {
                return write!(f, "the server answered with {}", status);
            }
            JellyfinError::InvalidAnswer(what) => {
                return write!(
                    f,
                    "the server answered with an unexpected {} response",
                    what
                );
            }
        }
    }
}
