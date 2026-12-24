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
search-scope-all-libraries = all libraries
sidebar-account-name = { $username } at { $server }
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
action-mark-unwatched = Mark as unwatched
action-mark-watched = Mark as watched
action-play = Play
action-play-from-start = Play from start
action-refresh-metadata = Refresh metadata
action-remove-favorite = Remove from favorites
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
account-connected = Connected to { $server }
account-sign-out = Sign out
account-welcome = Welcome, { $username }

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
login-connecting = Connecting…
login-failed = Sign-in failed
login-password = Password
login-password-placeholder = password
login-server = Server address
login-server-placeholder = jellyfin.example.com
login-sign-in = Sign in
login-subtitle = Connect to your Jellyfin server.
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
toast-unwatched = Marked as unwatched
toast-watched = Marked as watched
toast-watched-failed = Failed to update watched status
