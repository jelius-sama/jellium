/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, Pixels, Point,
    RenderOnce, SharedString, Window, div, prelude::*, px,
};

use ui::{ActiveTheme as _, Artwork, Button, Label, PRESS_SCALE_CARD, Pressing as _, Text};

const THUMB_WIDTH: f32 = 136.0;
const THUMB_HEIGHT: f32 = 77.0;
const THUMB_RADIUS: f32 = 8.0;
const PROGRESS_HEIGHT: f32 = 4.0;
const ROW_PAD_X: f32 = 12.0;
const ROW_PAD_Y: f32 = 10.0;
const ROW_GAP: f32 = 16.0;
const INDEX_WIDTH: f32 = 24.0;
const PLAY_BUTTON_SIZE: f32 = 34.0;

type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type MenuHandler = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

/// Horizontal media row shared by the show detail episode list and the recents screen.
/// Displays a 16:9 thumbnail (with optional progress bar), title, subtitle/overview,
/// trailing status text, and optional leading index number or trailing play button.
#[derive(IntoElement)]
pub struct MediaRow {
    id: ElementId,
    cover: Option<String>,
    title: SharedString,
    subtitle: Option<SharedString>,
    trailing: Option<SharedString>,
    leading_index: Option<u32>,
    progress: Option<f32>,
    highlighted: bool,
    play_label: Option<SharedString>,
    on_click: Option<ClickHandler>,
    on_context_menu: Option<MenuHandler>,
    on_play: Option<ClickHandler>,
}

impl MediaRow {
    pub fn new(id: impl Into<ElementId>, cover: Option<String>, title: impl Into<SharedString>) -> Self {
        return Self {
            id: id.into(),
            cover,
            title: title.into(),
            subtitle: None,
            trailing: None,
            leading_index: None,
            progress: None,
            highlighted: false,
            play_label: None,
            on_click: None,
            on_context_menu: None,
            on_play: None,
        };
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        return self;
    }

    pub fn trailing(mut self, trailing: impl Into<SharedString>) -> Self {
        self.trailing = Some(trailing.into());
        return self;
    }

    pub fn leading_index(mut self, index: u32) -> Self {
        self.leading_index = Some(index);
        return self;
    }

    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = Some(progress.clamp(0.0, 1.0));
        return self;
    }

    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        return self;
    }

    pub fn play_button(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.play_label = Some(label.into());
        self.on_play = Some(Rc::new(handler));
        return self;
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        return self;
    }

    pub fn on_context_menu(
        mut self,
        handler: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_context_menu = Some(Rc::new(handler));
        return self;
    }
}

impl RenderOnce for MediaRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *cx.theme();
        let row_bg = match self.highlighted {
            true => theme.secondary.opacity(0.65),
            false => Hsla::transparent_black(),
        };
        let row_border = match self.highlighted {
            true => theme.border,
            false => Hsla::transparent_black(),
        };
        let press_id = self.id.clone();
        let has_click = self.on_click.is_some();
        let play_id = ElementId::Name(SharedString::from(format!("{:?}-play", self.id)));
        let mut row = div()
            .id(self.id)
            .w_full()
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(ROW_PAD_X))
            .py(px(ROW_PAD_Y))
            .rounded(theme.radius)
            .bg(row_bg)
            .border_1()
            .border_color(row_border)
            .hover(move |style| return style.bg(theme.secondary_hover.opacity(0.55)))
            .when_some(self.leading_index, |this, index| {
                return this.child(
                    div()
                        .w(px(INDEX_WIDTH))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .child(
                            Label::new(index.to_string())
                                .text_size(theme.text(Text::Label))
                                .text_color(theme.muted_foreground),
                        ),
                );
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(THUMB_WIDTH))
                    .h(px(THUMB_HEIGHT))
                    .rounded(px(THUMB_RADIUS))
                    .overflow_hidden()
                    .child(
                        Artwork::new(self.cover)
                            .size(px(THUMB_WIDTH))
                            .wide(px(THUMB_HEIGHT))
                            .corner_radius(px(THUMB_RADIUS)),
                    )
                    .when_some(self.progress, |this, share| {
                        return this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(PROGRESS_HEIGHT))
                                .bg(Hsla::black().opacity(0.45))
                                .child(
                                    div()
                                        .h_full()
                                        .w(px(THUMB_WIDTH * share))
                                        .bg(theme.primary),
                                ),
                        );
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Label::new(self.title)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .when_some(self.subtitle, |this, subtitle| {
                        return this.child(
                            Label::new(subtitle)
                                .text_size(theme.text(Text::Label))
                                .text_color(theme.muted_foreground)
                                .truncate(),
                        );
                    }),
            )
            .when(self.trailing.is_some() || self.on_play.is_some(), |this| {
                let trailing = self.trailing;
                let play_label = self.play_label;
                let on_play = self.on_play;
                return this.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when_some(trailing, |this, text| {
                            return this.child(
                                Label::new(text)
                                    .text_size(theme.text(Text::Label))
                                    .text_color(theme.muted_foreground),
                            );
                        })
                        .when_some(on_play, |this, on_play| {
                            let label = play_label.unwrap_or_default();
                            return this.child(
                                div()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_mouse_down(MouseButton::Right, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        Button::new(play_id)
                                            .ghost()
                                            .h(px(PLAY_BUTTON_SIZE))
                                            .w(px(PLAY_BUTTON_SIZE))
                                            .rounded(px(PLAY_BUTTON_SIZE / 2.0))
                                            .fill(
                                                theme.secondary,
                                                theme.secondary_hover,
                                            )
                                            .icon("icons/play-filled.svg")
                                            .name(label)
                                            .on_click(move |_, window, cx| {
                                                cx.stop_propagation();
                                                on_play(window, cx);
                                            }),
                                    ),
                            );
                        }),
                );
            });
        if let Some(on_context_menu) = self.on_context_menu {
            row = row.on_mouse_down(
                MouseButton::Right,
                move |event: &MouseDownEvent, window, cx| {
                    on_context_menu(event.position, window, cx);
                },
            );
        }
        if let Some(on_click) = self.on_click {
            row = row.on_click(move |_, window, cx| {
                on_click(window, cx);
            });
        }
        return match has_click {
            true => row
                .pressing(&press_id, PRESS_SCALE_CARD, window, cx)
                .into_any_element(),
            false => row.into_any_element(),
        };
    }
}
