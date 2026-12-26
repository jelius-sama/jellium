# User-facing strings for Jellium views and screens, in English.

app-name = Jellium

# Navigation and page titles
nav-account = Account
nav-detail = Series detail
nav-favorites = Favorites
nav-home = Home
nav-login = Sign in
nav-movies = Movies
nav-recents = Recents
nav-search = Search
nav-settings = Settings
nav-shows = Shows
nav-watch = Watch

# Sidebar and top bar
search-all-libraries-for = Search all libraries for “{ $query }”
search-browse-genre = Browse by genre
search-clear-all = Clear all
search-clear-scope = Search all libraries
search-esc-clears = Esc clears
search-group-actions = Actions
search-group-other = Other
search-group-people = People
search-in-scope-chip = in { $scope }
search-no-results = No matching results.
search-page-placeholder = Search movies, shows and people
search-palette-empty-history = No recent searches in this library yet.
search-palette-hint-esc = Esc Close
search-palette-hint-nav = ↑↓ Navigate
search-palette-hint-open = ↵ Open
search-palette-hint-tab = Tab Search all libraries
search-palette-open = ↵ Open
search-palette-placeholder = Search in { $scope }…
search-recent-title = Recent searches
search-remove-history = Remove search history entry
search-scope-all-libraries = all libraries
search-searching = Searching…
search-tab-all = All · { $count }
search-tab-episodes = Episodes · { $count }
search-tab-movies = Movies · { $count }
search-tab-people = People · { $count }
search-tab-shows = Shows · { $count }
search-top-result = Top result
search-top-result-episode = Top result · Episode
search-top-result-movie = Top result · Movie
search-top-result-show = Top result · Show
action-resume = Resume
sidebar-account-name = { $username } at { $server }
sidebar-admin-badge = Admin
sidebar-library = Library
sidebar-media = Media
top-bar-back = Back
top-bar-forward = Forward
top-bar-refresh = Refresh
top-bar-search = Search
top-bar-search-in = Search in { $scope }
top-bar-toggle-sidebar = Toggle sidebar

# Item actions and cards
action-add-favorite = Add to favorites
action-delete-playlist = Delete playlist
action-mark-unwatched = Mark as unwatched
action-mark-watched = Mark as watched
action-open-playlist = Open playlist
action-play = Play
action-play-from-start = Play from start
action-refresh-metadata = Refresh metadata
action-refresh-missing = Refresh missing
action-refresh-replace-all = Replace metadata
action-refresh-scan = Scan for updates
action-remove-favorite = Remove from favorites
action-remove-from-playlist = Remove from playlist
card-episode = S{ $season } · E{ $episode }
card-seasons = { $count ->
    [one] { $count } season
   *[other] { $count } seasons
}
media-time-left = { $remaining } left

# Collections menu
collection-add = Add to collection
collection-add-to = Add to { $name }
collection-filter-placeholder = Filter or new collection
collection-new = New collection
collection-new-named = New collection "{ $name }"
collection-no-matches = No matching collections
collection-remove-from = Remove from { $name }

# Account screen
account-active-badge = Active
account-connected = Connected to { $server }
account-device-active-now = active now
account-device-current-title = Jellium on { $device }
account-device-meta = { $device } · { $activity }
account-device-revoke-failed = Failed to sign out device
account-device-revoked = Signed out { $device }
account-devices-admin-note = Listing other signed-in devices requires administrator permissions on this server.
account-devices-empty = No other devices found.
account-devices-heading = Devices signed in
account-devices-load-failed = Devices could not be loaded.
account-devices-loading = Loading devices…
account-devices-retry = Try again
account-devices-this = This device
account-footer-note = Jellium keeps its sessions in a local database under your data folder. Signing out removes it from this device.
account-meta-with-version = { $server } · Jellyfin { $version }
account-remove-session = Remove saved session
account-saved-heading = Saved sessions
account-session-remove-failed = Failed to remove saved session
account-session-removed = Removed saved session for { $username }
account-sign-out = Sign out
account-signed-in-on = Signed in on { $date }
account-switch = Switch
account-switch-server = Switch server
account-title = Account
account-welcome = Welcome, { $username }
account-back = Account
account-cancel = Cancel
account-group-you = You
account-nav-profile = Profile
account-nav-profile-desc = Photo, password, and library access
account-nav-sessions = Sessions & devices
account-nav-sessions-desc = Saved accounts and signed-in devices
account-role-admin = Administrator
account-role-user = User
account-profile-heading = Profile
account-profile-photo-change = Change photo
account-profile-photo-remove = Remove
account-profile-photo-updated = Profile photo updated
account-profile-photo-removed = Profile photo removed
account-profile-photo-failed = Could not update profile photo
account-profile-username = Username
account-profile-username-note = Only a server admin can rename accounts.
account-profile-role = Role
account-profile-libraries-heading = Library access
account-profile-libraries-all = All libraries
account-profile-libraries-none = No libraries assigned.
account-profile-libraries-note = Set by your server admin.
account-password-heading = Change password
account-password-current = Current password
account-password-new = New password
account-password-confirm = Confirm new password
account-password-update = Update password
account-password-note = Other devices stay signed in after a password change unless you sign them out from Sessions.
account-password-empty = Enter a new password.
account-password-mismatch = The new passwords do not match.
account-password-updated = Password updated
account-password-wrong = Current password was rejected.
account-password-failed = Could not update password
account-saved-heading-v2 = Saved accounts in Jellium
account-saved-edit = Edit
account-saved-remove = Remove
account-saved-add = Add account or server
account-remove-confirm-title = Remove "{ $name }"?
account-remove-confirm-message = This removes the saved session from this computer. It does not delete the account on the server.
account-remove-confirm-action = Remove account
account-edit-title = Edit saved account
account-edit-desc = Changes only affect this saved session on this computer.
account-edit-label = Label
account-edit-server = Server address
account-edit-username = Username
account-edit-password = Password
account-edit-password-placeholder = Leave blank to keep saved session
account-edit-password-note = Leave as is to keep the saved session. Enter a new password if the old one changed.
account-edit-launch = Open this account on launch
account-edit-launch-desc = Otherwise Jellium restores the last used one
account-edit-test = Test connection
account-edit-testing = Testing…
account-edit-test-ok = Connection succeeded
account-edit-test-failed = Connection failed: { $err }
account-edit-save = Save
account-edit-saved = Saved account updated
account-edit-save-failed = Could not update saved account
account-devices-filter-all = All
account-devices-filter-week = Last 7 days
account-devices-filter-jellium = Jellium only
account-devices-filter-empty = No devices match this filter.
account-devices-signout-all = Sign out all other devices
account-devices-signout-all-title = Sign out all other devices?
account-devices-signout-all-message = Every other device signed in to this account will be signed out right away. This device stays signed in.
account-devices-signout-all-confirm = Sign out devices
account-devices-signout-all-done = Signed out { $count } devices
account-devices-signout-all-failed = Could not sign out all devices

# Detail screens
detail-audio = Audio
detail-cast = Cast
detail-episodes-count = { $count ->
    [one] { $count } episode
   *[other] { $count } episodes
}
detail-episodes-empty = No episodes in this season.
detail-episodes-failed = Episodes could not be loaded.
detail-load-failed = Details could not be loaded.
detail-play = Play
detail-play-episode = Play S{ $season } · E{ $episode }
detail-play-from-start = Play from start
detail-resume-at = Resume from { $position }
detail-resume-episode = Resume S{ $season } · E{ $episode }
detail-seasons-empty = No seasons found.
detail-subtitles = Subtitles
detail-subtitles-off = Off
detail-watched = Watched

# Favorites screen
favorites-count = { $count ->
    [one] { $count } item
   *[other] { $count } items
}
favorites-empty = No favorites yet.
favorites-empty-episodes = No favorite episodes yet.
favorites-empty-movies = No favorite movies yet.
favorites-empty-shows = No favorite shows yet.
favorites-filter-all = All
favorites-filter-episodes = Episodes
favorites-filter-movies = Movies
favorites-filter-shows = Shows
favorites-load-failed = Favorites could not be loaded.
favorites-load-more-failed = Failed to load more favorites
favorites-title = Favorites

# Home screen
home-continue = Continue watching
home-continue-remaining = Continue watching · { $remaining } left
home-empty = Your library is empty.
home-load-failed = The library could not be read.
home-more-actions = More actions
home-recent = Recently added
home-resume = Resume
home-retry = Try again

# Login screen
login-active-badge = Active
login-back = Back to app
login-connecting = Connecting…
login-delete-session = Delete saved session
login-failed = Sign-in failed
login-password = Password
login-password-placeholder = password
login-saved-heading = Saved sessions
login-server = Server address
login-server-placeholder = jellyfin.example.com
login-session-delete-failed = Failed to delete saved session
login-session-deleted = Deleted saved session for { $username }
login-session-expired = Your session expired. Sign in again to update it.
login-sign-in = Sign in
login-subtitle = Connect to your Jellyfin server.
login-switch-failed = Could not switch session
login-switching = Switching…
login-update-session = Update session
login-username = Username
login-username-placeholder = username
login-username-required = Enter a username

# Shared library controls
library-retry = Try again
library-sort-ascending = Oldest first
library-sort-button = Sort: { $field }
library-sort-date-added = Date added
library-sort-date-played = Date watched
library-sort-descending = Newest first
library-sort-highest = Highest first
library-sort-longest = Longest first
library-sort-lowest = Lowest first
library-sort-rating = Rating
library-sort-runtime = Runtime
library-sort-shortest = Shortest first
library-sort-title = Title
library-sort-title-asc = A–Z
library-sort-title-desc = Z–A
library-sort-year = Year

# Movies screen
movies-count = { $count ->
    [one] { $count } title
   *[other] { $count } titles
}
movies-empty = No movies found.
movies-empty-favorites = No favorite movies yet.
movies-empty-unwatched = All movies are watched.
movies-filter-all = All
movies-filter-favorites = Favorites
movies-filter-unwatched = Unwatched
movies-load-failed = Movies could not be loaded.
movies-load-more-failed = Failed to load more movies
movies-title = Movies

# Music videos screen
music-videos-count = { $count ->
    [one] { $count } video
   *[other] { $count } videos
}
music-videos-empty = No music videos found.
music-videos-empty-favorites = No favorite music videos yet.
music-videos-empty-unwatched = All music videos are watched.
music-videos-filter-all = All
music-videos-filter-favorites = Favorites
music-videos-filter-unwatched = Unwatched
music-videos-load-failed = Music videos could not be loaded.
music-videos-load-more-failed = Failed to load more music videos
music-videos-title = Music videos

# Playlists screens
playlists-count = { $count ->
    [one] { $count } playlist
    *[other] { $count } playlists
}
playlists-empty = No playlists found.
playlists-empty-favorites = No favorite playlists yet.
playlists-filter-all = All
playlists-filter-favorites = Favorites
playlists-load-failed = Playlists could not be loaded.
playlists-load-more-failed = Failed to load more playlists
playlists-title = Playlists
playlist-detail-empty = This playlist is empty.
playlist-detail-load-failed = Playlist items could not be loaded.
playlist-items = { $count ->
    [one] { $count } item
    *[other] { $count } items
}

# Player screen
player-aspect-auto = Auto
player-aspect-fill = Fill
player-aspect-ratio = Aspect ratio
player-audio-tab = Audio
player-back = Back
player-cancel = Cancel
player-direct-play = Direct play
player-external-sub-failed = Failed to load subtitle
player-external-sub-loaded = Loaded external subtitle
player-fullscreen = Fullscreen
player-hwdec = Hardware decoding
player-intro-skipped = Intro skipped
player-load-external-sub = Load external subtitle…
player-load-failed = Playback could not be started
player-loading = Loading…
player-next = Next
player-off = Off
player-outro-skipped = Credits skipped
player-pause = Pause
player-picture-heading = Picture
player-play = Play
player-play-next-auto = Play next episode automatically
player-play-now = Play now
player-playing = Playing
player-played = Played
player-previous = Previous
player-quality-auto = Auto · Direct play
player-quality-heading = Quality
player-queue-heading = Up next
player-queue-next = Next
player-seek-back = Seek back { $seconds }s
player-seek-forward = Seek forward { $seconds }s
player-settings = Playback settings
player-skip-credits = Skip credits
player-skip-intro = Skip intro
player-speed-heading = Speed
player-stats = Playback stats
player-stats-audio = Audio
player-stats-bitrate = Bitrate
player-stats-buffer = Buffer
player-stats-decoder = Decoder
player-stats-dropped = Dropped
player-stats-mode = Mode
player-stats-video = Video
player-sub-delay = Delay
player-sub-settings-hint = Defaults live in Settings, Audio & Subtitles.
player-sub-size = Size
player-subtitles-tab = Subtitles
player-transcode = Transcode
player-undo = Undo
player-up-next-in = Up next · in { $seconds } s
player-volume = Volume
player-you-are-watching = You are watching

# Shows screen
shows-count = { $count ->
    [one] { $count } show
   *[other] { $count } shows
}
shows-empty = No shows found.
shows-empty-continuing = No continuing shows found.
shows-empty-favorites = No favorite shows yet.
shows-empty-unwatched = All shows are watched.
shows-filter-all = All
shows-filter-continuing = Continuing
shows-filter-favorites = Favorites
shows-filter-unwatched = Unwatched
shows-load-failed = Shows could not be loaded.
shows-load-more-failed = Failed to load more shows
shows-title = Shows

# Placeholder screen
placeholder-body = This page is a stand-in until its view is built.

# Recents screen
recents-earlier = Earlier
recents-empty = Nothing watched or started yet.
recents-episode-subtitle = S{ $season } · E{ $episode } · { $title }
recents-load-failed = Recents could not be loaded.
recents-load-more-failed = Failed to load more recents
recents-movie = Movie
recents-movie-year = Movie · { $year }
recents-subtitle = Watched and started
recents-title = Recents
recents-today = Today
recents-watched = Watched ✓
recents-yesterday = Yesterday

# Settings screen
settings-about-build = Build
settings-about-build-desc = Version { $version } · Commit { $commit } · Built { $date }
settings-about-contributors = Contributors
settings-about-contributors-desc = Jelius Basumatary and contributors.
settings-about-license = License and credits
settings-about-license-desc = GPL-3.0-or-later. Icons by 480 Design (Solar icon set, CC BY 4.0). Inter font (SIL OFL).
settings-about-open-data = Open data folder
settings-about-open-data-desc = Open the directory containing jellium.db.
settings-about-reset = Reset all settings
settings-about-reset-action = Reset
settings-about-reset-desc = Restore every preference in the database to its default value.
settings-about-reset-done = Settings reset to defaults
settings-about-reset-failed = Failed to reset settings
settings-action-open = Open
settings-audio-languages = Preferred audio languages
settings-audio-languages-desc = Comma-separated fallback order, such as English, Original.
settings-audio-languages-placeholder = English, Original
settings-auto-play-next = Play next episode automatically
settings-auto-play-next-desc = Show a countdown card when an episode is about to end.
settings-cache = Local cache
settings-cache-clear = Clear cache
settings-cache-cleared = Local cache cleared
settings-cache-desc = Disk space used for cached artwork ({ $size }).
settings-cache-max = Max cache size
settings-cache-max-desc = Maximum disk space allowed for cached artwork (evicts oldest entries).
settings-ca-path = Custom CA certificate path
settings-ca-path-desc = Path to a PEM certificate bundle for private CAs.
settings-ca-path-placeholder = /path/to/ca.pem
settings-connection-ok = Server connection succeeded
settings-connection-failed = Server connection failed
settings-connection-test = Test connection
settings-default-volume = Default volume
settings-default-volume-desc = Starting volume when playback opens.
settings-hwdec = Hardware decoding
settings-hwdec-auto = Auto
settings-hwdec-desc = Used by mpv when the GPU supports it.
settings-hwdec-nvdec = NVDEC
settings-hwdec-off = Off
settings-hwdec-vaapi = VAAPI
settings-hwdec-vulkan = Vulkan
settings-image-high = High
settings-image-low = Low
settings-image-medium = Medium
settings-image-original = Original
settings-image-quality = Image quality
settings-image-quality-desc = Artwork resolution requested from the server.
settings-library-favorites-filter = Default Favorites filter
settings-library-favorites-sort = Default Favorites sort
settings-library-movies-filter = Default Movies filter
settings-library-movies-sort = Default Movies sort
settings-library-music-videos-filter = Default Music videos filter
settings-library-music-videos-sort = Default Music videos sort
settings-library-playlists-filter = Default Playlists filter
settings-library-playlists-sort = Default Playlists sort
settings-library-shows-filter = Default Shows filter
settings-library-shows-sort = Default Shows sort
settings-library-sort-filter-desc = Initial selection when opening this library. Changes made inside the library also update this setting.
settings-log-debug = Debug
settings-log-error = Error
settings-log-info = Info
settings-log-level = Logging level
settings-log-level-desc = Verbosity of diagnostic output.
settings-log-retention = Log retention
settings-log-retention-12h = 12 hours
settings-log-retention-1d = 1 day
settings-log-retention-1w = 1 week
settings-log-retention-3m = 3 months
settings-log-retention-6m = 6 months
settings-log-retention-1y = 1 year
settings-log-retention-desc = How long sharded log files are kept before background cleanup removes older entries.
settings-log-warn = Warn
settings-max-quality = Maximum streaming quality
settings-max-quality-auto = Auto
settings-max-quality-desc = Above this threshold, the server transcodes.
settings-mpris = MPRIS media controls
settings-mpris-desc = Let desktop media keys and now-playing widgets control Jellium.
settings-notifications = Desktop notifications
settings-notifications-desc = Allow Jellium to show desktop notifications.
settings-open-account = Account
settings-open-log-folder = Open log folder
settings-open-log-folder-desc = Open the directory containing logs for support.
settings-prefer-direct-play = Prefer direct play
settings-prefer-direct-play-desc = Turn off to force transcoding whenever needed.
settings-prefer-sdh = Prefer SDH or full subtitles
settings-prefer-sdh-desc = Choose full or SDH tracks over forced subtitles.
settings-proxy-enabled = HTTP proxy
settings-proxy-enabled-desc = Route Jellyfin requests through an HTTP proxy.
settings-proxy-url = Proxy URL
settings-proxy-url-desc = Address of the HTTP proxy server.
settings-proxy-url-placeholder = http://127.0.0.1:8080
settings-reduce-motion = Reduce motion
settings-reduce-motion-desc = Skip springs and transitions.
settings-remember-volume = Remember volume and mute
settings-remember-volume-desc = Restore your last volume and mute state on launch.
settings-retry-count = Retry count
settings-retry-count-desc = Number of retries after a transient request error.
settings-rich-presence = Rich presence
settings-rich-presence-desc = Share now-playing status with Discord or similar services.
settings-save-failed = Failed to save setting
settings-sec-about = About
settings-sec-about-summary = Version and licenses
settings-sec-appearance = Appearance
settings-sec-appearance-summary = Theme, motion, image quality
settings-sec-audio-subtitles = Audio & Subtitles
settings-sec-audio-subtitles-summary = Languages and subtitle mode
settings-sec-keyboard = Keyboard
settings-sec-keyboard-summary = Shortcuts, Vim-style navigation
settings-sec-library = Library
settings-sec-library-summary = Browsing defaults
settings-sec-network = Network
settings-sec-network-summary = Connection, certificates, proxy, cache
settings-sec-playback = Playback
settings-sec-playback-summary = Decoding, quality, skipping, seek
settings-sec-system = System & Privacy
settings-sec-system-summary = Integrations and logging
settings-seek-long = Long seek step
settings-seek-long-desc = Jump distance for long forward/backward seeks.
settings-seek-short = Short seek step
settings-seek-short-desc = Jump distance for short forward/backward seeks.
settings-self-signed = Allow self-signed certificates
settings-self-signed-desc = Warning: disables TLS certificate verification. Only enable for trusted self-hosted servers.
settings-server-address = Server address
settings-server-address-desc = Current server: { $server }. Also accessible from Account.
settings-skip-ask = Ask
settings-skip-auto = Automatic
settings-skip-intros = Skip intros and credits
settings-skip-intros-desc = Only applies when the server provides segment data.
settings-skip-off = Off
settings-subtitle-bg-box = Subtitle background box
settings-subtitle-bg-box-desc = Draw a translucent dark box behind subtitles.
settings-subtitle-color = Subtitle color
settings-subtitle-color-cyan = Cyan
settings-subtitle-color-desc = Text color used when rendering non-ASS subtitles.
settings-subtitle-color-green = Green
settings-subtitle-color-white = White
settings-subtitle-color-yellow = Yellow
settings-subtitle-delay-step = Subtitle delay step
settings-subtitle-delay-step-desc = Adjustment step when nudging subtitle timing.
settings-subtitle-edge = Subtitle outline or shadow
settings-subtitle-edge-desc = Edge style for readability over bright scenes.
settings-subtitle-edge-none = None
settings-subtitle-edge-outline = Outline
settings-subtitle-edge-shadow = Shadow
settings-subtitle-embedded-ass = Use embedded ASS/SSA styling
settings-subtitle-embedded-ass-desc = Keep styled subtitles as authored instead of overriding them.
settings-subtitle-font = Subtitle font
settings-subtitle-font-desc = Font family used when overriding subtitle styling.
settings-subtitle-font-placeholder = Inter
settings-subtitle-languages = Preferred subtitle languages
settings-subtitle-languages-desc = Comma-separated fallback order.
settings-subtitle-languages-placeholder = English
settings-subtitle-mode = Subtitle mode
settings-subtitle-mode-always = Always
settings-subtitle-mode-desc = When to select subtitles automatically.
settings-subtitle-mode-forced = Forced only
settings-subtitle-mode-off = Off
settings-subtitle-mode-smart = Smart
settings-subtitle-position = Subtitle vertical position
settings-subtitle-position-desc = Vertical placement percentage from the top of the frame.
settings-subtitle-size = Subtitle size
settings-subtitle-size-desc = Relative scale applied to rendered subtitles.
settings-telemetry = Telemetry
settings-telemetry-desc = None — Jellium sends no telemetry or usage data.
settings-theme = Theme
settings-theme-dark = Dark
settings-theme-desc = Dark uses Catppuccin Mocha, light uses Latte, System follows your desktop.
settings-theme-light = Light
settings-theme-system = System
settings-timeout = Connection timeout
settings-timeout-desc = Seconds to wait before timing out a server request.
settings-title = Settings
settings-vim-default = Default
settings-vim-nav = Vim-style navigation (h j k l)
settings-vim-nav-desc = Move focus across grids and lists with h, j, k, and l.
settings-vim-off = Off
settings-vim-on = On
settings-volume-step = Volume step
settings-volume-step-desc = Amount changed per volume adjustment step.
settings-watched-threshold = Mark as watched at
settings-watched-threshold-desc = Percentage threshold used to mark an item as watched.

# Action toasts
toast-collection-add-failed = Failed to add item to collection
toast-collection-added = Added to { $name }
toast-collection-remove-failed = Failed to remove item from collection
toast-collection-removed = Removed from { $name }
toast-favorite-added = Added to favorites
toast-favorite-failed = Failed to update favorite status
toast-favorite-removed = Removed from favorites
toast-metadata-failed = Failed to refresh metadata
toast-metadata-refreshed = Metadata refreshed
toast-playlist-delete-failed = Could not delete playlist
toast-playlist-deleted = Playlist deleted
toast-playlist-remove-failed = Could not remove item from playlist
toast-playlist-removed = Removed from playlist
toast-unwatched = Marked as unwatched
toast-watched = Marked as watched
toast-watched-failed = Failed to update watched status
