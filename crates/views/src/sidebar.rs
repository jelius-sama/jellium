/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, Context, Entity, FontWeight, Hsla, IntoElement, Render, ScrollHandle, SharedString,
    Window, div, prelude::*, px, svg,
};

use i18n::{lookup, t};
use jellyfin::{MediaLibrary, Session};
use router::Destination;
use ui::{ActiveTheme as _, Artwork, Button, Label, Scrollbar, Scroller, Text};

/// The geometry the design gives the sidebar, in pixels: its width and padding, the gap
/// between its rows, the room an entry leaves around its icon and name, the room a section
/// label leaves, and the side of the avatar in the account row. The width is public because
/// the shell springs the fold between it and nothing.
pub const SIDEBAR_WIDTH: f32 = 208.0;
const SIDEBAR_PAD_TOP: f32 = 6.0;
const SIDEBAR_PAD_SIDE: f32 = 10.0;
const SIDEBAR_PAD_BOTTOM: f32 = 12.0;
const SIDEBAR_GAP: f32 = 2.0;
const ENTRY_ICON: f32 = 18.0;
const SECTION_TOP: f32 = 18.0;
const SECTION_BOTTOM: f32 = 6.0;
/// The room the rule over the foot group leaves below itself.
const ACCOUNT_PAD_Y: f32 = 8.0;
const ACCOUNT_GAP: f32 = 10.0;
const AVATAR_SIDE: f32 = 30.0;
/// The height an entry stands at, the room the design's padding leaves around its row, and
/// the height the account row's avatar and two lines stand in.
const ENTRY_HEIGHT: f32 = 38.0;
const ACCOUNT_HEIGHT: f32 = 53.0;
/// The gap an entry leaves between its icon and its name, and the side padding the
/// design's entries wear.
const ENTRY_GAP: f32 = 12.0;
const ENTRY_PAD_X: f32 = 10.0;

/// One entry in the sidebar's walking lists: its stable element id suffix, where it leads,
/// the icon drawn before its name, and the localization key for its name.
struct Entry {
    id: &'static str,
    destination: Destination,
    icon: &'static str,
    label: &'static str,
}

/// The walking lists above the library, the library's own entries, and the settings entry
/// at the foot, each with the icon the design's glyph stands for.
const WALK: [Entry; 3] = [
    Entry {
        id: "Home",
        destination: Destination::Home,
        icon: "icons/house.svg",
        label: "nav-home",
    },
    Entry {
        id: "Search",
        destination: Destination::Search,
        icon: "icons/search.svg",
        label: "nav-search",
    },
    Entry {
        id: "Recents",
        destination: Destination::Recents,
        icon: "icons/rotate-ccw-clock.svg",
        label: "nav-recents",
    },
];
const LIBRARY: [Entry; 3] = [
    Entry {
        id: "Movies",
        destination: Destination::Movies,
        icon: "icons/disc-3.svg",
        label: "nav-movies",
    },
    Entry {
        id: "Shows",
        destination: Destination::Shows,
        icon: "icons/tv.svg",
        label: "nav-shows",
    },
    Entry {
        id: "Favorites",
        destination: Destination::Favorites,
        icon: "icons/heart.svg",
        label: "nav-favorites",
    },
];
const SETTINGS: Entry = Entry {
    id: "Settings",
    destination: Destination::Settings,
    icon: "icons/settings.svg",
    label: "nav-settings",
};

/// The sidebar the window walks its pages from: the walking lists, the libraries, and the
/// settings and account at its foot. Which entry is open is read from the navigation at
/// draw time, and an entry's press walks the navigation itself.
pub struct SidebarView {
    session: Session,
    is_admin: bool,
    avatar_url: Option<String>,
    libraries: Vec<MediaLibrary>,
    scrollbar: Entity<Scrollbar>,
}

impl SidebarView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let me = cx.entity_id();
        let scrollbar = cx.new(move |_| Scrollbar::new(ScrollHandle::new()).watching(me));
        let mut this = Self {
            session,
            is_admin: false,
            avatar_url: None,
            libraries: Vec::new(),
            scrollbar,
        };
        this.fetch_libraries(cx);
        return this;
    }

    /// Updates whether the signed-in account holds administrator permissions, showing or
    /// hiding the compact `Admin` badge beside the username in the footer.
    pub fn set_admin(&mut self, is_admin: bool, cx: &mut Context<Self>) {
        if self.is_admin != is_admin {
            self.is_admin = is_admin;
            cx.notify();
        }
    }

    /// Updates the signed-in account's avatar URL in the sidebar footer, falling back to
    /// the initial circle when `None`.
    pub fn set_avatar_url(&mut self, avatar_url: Option<String>, cx: &mut Context<Self>) {
        if self.avatar_url != avatar_url {
            self.avatar_url = avatar_url;
            cx.notify();
        }
    }

    /// Updates the displayed username in the sidebar footer after an admin rename.
    pub fn set_username(&mut self, username: String, cx: &mut Context<Self>) {
        if self.session.username != username {
            self.session.username = username;
            cx.notify();
        }
    }

    fn fetch_libraries(&mut self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    return jellyfin::media_libraries(&session);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(libraries) => {
                        this.libraries = libraries;
                        cx.notify();
                    }
                    Err(err) => {
                        eprintln!("[sidebar] failed to load media libraries: {err}");
                    }
                }
            });
        })
        .detach();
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

    fn media_entry(
        &self,
        library: &MediaLibrary,
        current: &Destination,
        cx: &App,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let destination = Destination::Library {
            id: library.id.clone(),
            name: library.name.clone(),
            collection_type: library.collection_type.clone(),
        };
        let on = *current == destination;
        let icon = Self::library_icon(library.collection_type.as_deref());
        return Button::new(format!("sidebar-media-{}", library.id))
            .ghost()
            .fill(
                match on {
                    true => theme.secondary,
                    false => Hsla::transparent_black(),
                },
                theme.secondary_hover,
            )
            .w_full()
            .justify_start()
            .gap(px(ENTRY_GAP))
            .px(px(ENTRY_PAD_X))
            .h(px(ENTRY_HEIGHT))
            .tint(match on {
                true => theme.foreground,
                false => theme.muted_foreground,
            })
            .on_click(move |_, _, cx| {
                router::navigate(destination.clone(), cx);
            })
            .leading(
                svg()
                    .path(icons::path(icon))
                    .size(px(ENTRY_ICON))
                    .flex_none()
                    .text_color(match on {
                        true => theme.primary,
                        false => theme.muted_foreground,
                    }),
            )
            .label(library.name.clone());
    }

    /// One walking entry: its icon, its name, and the fill and colors of the page it marks
    /// as open. The entry is a button of the design system, so it wears the hover and press
    /// springs every other button in the app wears; the icon carries the open page's color
    /// as its leading slot, and the name takes the tint.
    fn entry(&self, entry: &Entry, current: &Destination, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let on = entry.destination == *current;
        return Button::new(format!("sidebar-entry-{}", entry.id))
            .ghost()
            .fill(
                match on {
                    true => theme.secondary,
                    false => Hsla::transparent_black(),
                },
                theme.secondary_hover,
            )
            .w_full()
            .justify_start()
            .gap(px(ENTRY_GAP))
            .px(px(ENTRY_PAD_X))
            .h(px(ENTRY_HEIGHT))
            .tint(match on {
                true => theme.foreground,
                false => theme.muted_foreground,
            })
            .on_click({
                let destination = entry.destination.clone();
                move |_, _, cx| {
                    router::navigate(destination.clone(), cx);
                }
            })
            .leading(
                svg()
                    .path(icons::path(entry.icon))
                    .size(px(ENTRY_ICON))
                    .flex_none()
                    .text_color(match on {
                        true => theme.primary,
                        false => theme.muted_foreground,
                    }),
            )
            .label(lookup(entry.label, None));
    }

    /// The label of a section, muted and small above its entries.
    fn section(&self, label: SharedString, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        return Label::new(label)
            .text_size(theme.text(Text::Small))
            .text_color(theme.muted_foreground)
            .pt(px(SECTION_TOP))
            .px(px(SIDEBAR_PAD_SIDE))
            .pb(px(SECTION_BOTTOM));
    }

    /// The account row at the foot, a button like the entries above: the avatar, the name
    /// and the server under it ride in its leading slot, the whole row's stack.
    fn account(&self, current: &Destination, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let on = *current == Destination::Account;
        let initial = self
            .session
            .username
            .chars()
            .next()
            .map(|character| character.to_uppercase().to_string())
            .unwrap_or_default();
        return Button::new("sidebar-account")
            .name(t!(
                "sidebar-account-name",
                username = &self.session.username,
                server = &self.session.server
            ))
            .ghost()
            .fill(
                match on {
                    true => theme.secondary,
                    false => Hsla::transparent_black(),
                },
                theme.secondary_hover,
            )
            .w_full()
            .justify_start()
            .h(px(ACCOUNT_HEIGHT))
            .on_click(|_, _, cx| {
                router::navigate(Destination::Account, cx);
            })
            .leading(
                div()
                    .flex()
                    .items_center()
                    .gap(px(ACCOUNT_GAP))
                    .child(match self.avatar_url.clone() {
                        Some(url) => div()
                            .size(px(AVATAR_SIDE))
                            .flex_none()
                            .rounded(px(AVATAR_SIDE / 2.))
                            .overflow_hidden()
                            .bg(theme.primary)
                            .child(Artwork::new(Some(url)).size(px(AVATAR_SIDE)).circle())
                            .into_any_element(),
                        None => div()
                            .size(px(AVATAR_SIDE))
                            .flex_none()
                            .rounded(px(AVATAR_SIDE / 2.))
                            .bg(theme.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.primary_foreground)
                            .child(initial)
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .child(
                                        Label::new(self.session.username.clone())
                                            .text_color(match on {
                                                true => theme.foreground,
                                                false => theme.muted_foreground,
                                            }),
                                    )
                                    .when(self.is_admin, |this| {
                                        return this.child(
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
                                                .child(t!("sidebar-admin-badge")),
                                        );
                                    }),
                            )
                            .child(
                                Label::new(self.session.server.clone())
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            );
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = router::trail(cx).read(cx).current();
        let theme = cx.theme();
        let nav_items = div()
            .flex()
            .flex_col()
            .gap(px(SIDEBAR_GAP))
            .pt(px(SIDEBAR_PAD_TOP))
            .px(px(SIDEBAR_PAD_SIDE))
            .pb(px(SIDEBAR_PAD_BOTTOM))
            .children(WALK.iter().map(|entry| self.entry(entry, &current, cx)))
            .child(self.section(t!("sidebar-library"), cx))
            .children(LIBRARY.iter().map(|entry| self.entry(entry, &current, cx)))
            .when(!self.libraries.is_empty(), |this| {
                return this
                    .child(self.section(t!("sidebar-media"), cx))
                    .children(
                        self.libraries
                            .iter()
                            .map(|library| return self.media_entry(library, &current, cx)),
                    );
            });
        // Keep top navigation scrollable while Settings and Account remain pinned at the foot.
        return div()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        Scroller::new("sidebar-rows", &self.scrollbar)
                            .fade_scrolled(theme.metrics.inset)
                            .fade_remaining(theme.metrics.inset)
                            .size_full()
                            .child(nav_items),
                    ),
            )
            .child(
                div()
                    .px(px(SIDEBAR_PAD_SIDE))
                    .pb(px(SIDEBAR_PAD_BOTTOM))
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(SIDEBAR_GAP))
                            .border_t_1()
                            .border_color(theme.sidebar_border)
                            .pt(px(ACCOUNT_PAD_Y))
                            .child(self.entry(&SETTINGS, &current, cx))
                            .child(self.account(&current, cx)),
                    ),
            );
    }
}
