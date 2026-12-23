/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, ClickEvent, Context, EventEmitter, Hsla, IntoElement, Render, SharedString, Window, div,
    prelude::*, px, svg,
};

use i18n::{lookup, t};
use router::{Destination, trail};
use ui::{ActiveTheme as _, Button, Kbd, Sprung};

/// The height the design gives the bar, the side of its square buttons, and the room the
/// buttons leave between them. The shell leaves this much room for the bar while it rides
/// the column, so it is public.
pub const BAR_HEIGHT: f32 = 48.0;

/// The window width below which the window is narrow: the sidebar rides as a sheet over the
/// walk and search rides as a button beside the refresh rather than a pill opened in place.
/// The shell and the bar both read it, so it lives here.
pub const NARROW_WIDTH: f32 = 700.0;
const BAR_BUTTON: f32 = 34.0;
const BAR_GAP: f32 = 6.0;
const BAR_SIDE: f32 = 14.0;
/// The search pill's width and height, centered in the bar on the pages that carry one.
const PILL_WIDTH: f32 = 440.0;
const PILL_HEIGHT: f32 = 34.0;

/// What the top bar asks of the shell: the sidebar's fold, and a fresh look at the page.
pub enum TopBarEvent {
    /// The bar's panel-left entry, asking to fold or unfold the sidebar.
    ToggleSidebar,
    /// The bar's refresh entry, asking the shell to rebuild the page on show.
    Refresh,
}

impl EventEmitter<TopBarEvent> for TopBarView {}

/// The localization key of the library the search pill searches in, per page, and `None`
/// for the pages without a pill: the sign-in, the pages that are themselves a search, the
/// settings and the account.
pub fn search_scope(destination: &Destination) -> Option<&'static str> {
    match destination {
        Destination::Home => Some("search-scope-all-libraries"),
        Destination::Movies => Some("nav-movies"),
        Destination::Shows => Some("nav-shows"),
        Destination::Favorites => Some("nav-favorites"),
        Destination::Recents => Some("nav-recents"),
        _ => None,
    }
}

/// The bar the window walks with: the sidebar's fold, the trail's back and forward, the
/// page's refresh, and the search pill of the page on show, which the pages without one
/// leave out entirely. The fold and the refresh ask the shell, the trail walks itself, and
/// the pill walks the navigation to the page that searches.
pub struct TopBarView {
    /// Whether the walk's sidebar is shown: the folded rail on the wide window, the open
    /// sheet on the narrow one, which the fold entry marks.
    shown: bool,
    /// The library the pill searches in, held for the fade out while the walk leaves a page
    /// that carries one.
    label: Option<&'static str>,
    /// The share the pill shows, springing between held and gone as the walk enters and
    /// leaves the pages that carry one.
    pill: Sprung,
}

impl TopBarView {
    pub fn new(shown: bool, pill: bool) -> Self {
        return Self {
            shown,
            label: None,
            pill: Sprung::at(f32::from(pill)),
        };
    }

    /// One of the bar's square buttons: the icon, the name screen readers hear, the color,
    /// and what the press does.
    fn icon_button(
        id: &'static str,
        icon: &'static str,
        name: SharedString,
        tint: Hsla,
        disabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Button {
        return Button::new(id)
            .ghost()
            .h(px(BAR_BUTTON))
            .w(px(BAR_BUTTON))
            .rounded(px(8.))
            .icon(icon)
            .name(name)
            .tint(tint)
            .disabled(disabled)
            .on_click(on_click);
    }
}

impl Render for TopBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let navigation = trail(cx);
        let current = navigation.read(cx).current();
        let can_back = navigation.read(cx).can_go_back();
        let can_forward = navigation.read(cx).can_go_forward();
        let narrow = f32::from(window.bounds().size.width) < NARROW_WIDTH;
        // The pill fades with its own spring as the walk enters and leaves the pages that
        // carry one; the library it names is held while it fades out.
        let scope = search_scope(&current);
        if let Some(scope) = scope {
            self.label = Some(scope);
        }
        let target = f32::from(scope.is_some());
        let pill = if cx.reduce_motion() {
            self.pill.jump(target);
            target
        } else {
            self.pill.follow(target, ui::Springs::RESPONSIVE, 0.001, window, cx)
        };
        return div()
            .relative()
            .h(px(BAR_HEIGHT))
            .flex()
            .items_center()
            .gap(px(BAR_GAP))
            .px(px(BAR_SIDE))
            .flex_none()
            .child(Self::icon_button(
                "top-bar-fold",
                match self.shown {
                    true => "icons/panel-left-close.svg",
                    false => "icons/panel-left-open.svg",
                },
                t!("top-bar-toggle-sidebar"),
                match self.shown {
                    true => theme.primary,
                    false => theme.muted_foreground,
                },
                false,
                cx.listener(|_this, _event, _window, cx| {
                    cx.emit(TopBarEvent::ToggleSidebar);
                }),
            ))
            .child(Self::icon_button(
                "top-bar-back",
                "icons/chevron-left.svg",
                t!("top-bar-back"),
                theme.muted_foreground,
                !can_back,
                |_, _, cx| {
                    router::back(cx);
                },
            ))
            .child(Self::icon_button(
                "top-bar-forward",
                "icons/chevron-right.svg",
                t!("top-bar-forward"),
                theme.muted_foreground,
                !can_forward,
                |_, _, cx| {
                    router::forward(cx);
                },
            ))
            .child(Self::icon_button(
                "top-bar-refresh",
                "icons/refresh-cw.svg",
                t!("top-bar-refresh"),
                theme.muted_foreground,
                false,
                cx.listener(|_this, _event, _window, cx| {
                    cx.emit(TopBarEvent::Refresh);
                }),
            ))
            // The narrow window has no room for the pill's width, so search rides as a
            // plain button beside the refresh: a walk to the search page rather than a
            // palette opened in place.
            .when(narrow, |this| {
                return this.child(Self::icon_button(
                    "top-bar-search",
                    "icons/search.svg",
                    t!("top-bar-search"),
                    theme.muted_foreground,
                    false,
                    |_, _, cx| {
                        router::navigate(Destination::Search, cx);
                    },
                ));
            })
            .when(!narrow, |this| this.when_some(self.label, |this, scope| {
                let scope = lookup(scope, None);
                this.child(
                    // The pill sits centered in the bar whatever the buttons beside it
                    // weigh, so it rides an overlay row of its own; the row itself takes no
                    // presses and passes the ones on it to the pill.
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Button::new("top-bar-search")
                                .outline()
                                .h(px(PILL_HEIGHT))
                                .w(px(PILL_WIDTH))
                                .tint(theme.muted_foreground)
                                .opacity(pill)
                                .when(pill < 0.01, |this| this.invisible())
                                .leading(
                                    svg()
                                        .path(icons::path("icons/search.svg"))
                                        .size(px(16.))
                                        .flex_none(),
                                )
                                .label(t!("top-bar-search-in", scope = &scope))
                                .aside(Kbd::new("/"))
                                .on_click(|_, _, cx| {
                                    router::navigate(Destination::Search, cx);
                                }),
                        ),
                )
            }));
    }
}
