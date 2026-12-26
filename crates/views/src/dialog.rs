/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

//! Reusable glass modal and confirmation dialogs matching the Account redesign.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, FontWeight, Hsla, IntoElement, Render,
    SharedString, Window, div, prelude::*, px, relative,
};

use ui::{Button, Glass as _, Label, Linger, Rising as _, Text, blurring, popover_fill};

type DialogAction = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type OverlayRenderer = Box<dyn Fn(&mut Window, &mut App) -> Option<AnyElement> + 'static>;

/// Root-level modal overlay entity so glass dialogs and their blurred scrim span the entire
/// window (including the sidebar and top bar), matching the Account design spec.
pub struct DialogOverlay {
    render_fn: OverlayRenderer,
    on_dismiss: Rc<dyn Fn(&mut App) + 'static>,
}

impl DialogOverlay {
    pub fn new(
        render_fn: impl Fn(&mut Window, &mut App) -> Option<AnyElement> + 'static,
        on_dismiss: impl Fn(&mut App) + 'static,
    ) -> Self {
        return Self {
            render_fn: Box::new(render_fn),
            on_dismiss: Rc::new(on_dismiss),
        };
    }

    /// Returns the dialog's dismiss callback (used when `Escape` is pressed globally).
    pub fn dismiss_action(&self) -> Rc<dyn Fn(&mut App) + 'static> {
        return self.on_dismiss.clone();
    }
}

impl Render for DialogOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        return (self.render_fn)(window, cx).unwrap_or_else(|| return div().into_any_element());
    }
}

/// Default dialog card width matching the Account design spec.
pub const DIALOG_WIDTH: f32 = 460.0;
const SCRIM_ALPHA: f32 = 0.45;
const SCRIM_BLUR: f32 = 10.0;
const DIALOG_PAD: f32 = 24.0;

/// Styling helper for destructive outline buttons (Sign out, Remove, Revoke, Delete, Restart, Shut down).
pub fn danger_outline_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &ui::Theme,
) -> Button {
    return Button::new(id)
        .ghost()
        .fill(theme.danger.opacity(0.12), theme.danger.opacity(0.22))
        .border_1()
        .border_color(theme.danger.opacity(0.45))
        .tint(theme.danger)
        .label(label);
}

/// Renders a modal card over a blurred, occluding scrim using sibling `frost_under` blur and
/// `Rising` + `Linger` entrance/exit motion. Clicking outside the card calls `on_dismiss`.
pub fn dialog_shell(
    id: impl Into<ElementId>,
    width: f32,
    theme: &ui::Theme,
    cx: &App,
    on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    body: impl IntoElement,
) -> impl IntoElement {
    let base_id = id.into();
    let scrim_linger_id = SharedString::from(format!("{}-scrim-linger", base_id));
    let scrim_hit_id = SharedString::from(format!("{}-scrim-hit", base_id));
    let panel_linger_id = SharedString::from(format!("{}-panel-linger", base_id));
    let panel_rise_id = SharedString::from(format!("{}-panel-rise", base_id));
    let panel_frost_id = SharedString::from(format!("{}-panel-frost", base_id));
    let radius = theme.radius + px(4.0);
    let can_blur = blurring(cx);
    let panel_bg = popover_fill(cx);
    let scrim_bg = match can_blur {
        true => Hsla {
            a: SCRIM_ALPHA,
            ..theme.background
        },
        false => Hsla {
            a: 0.72,
            ..theme.background
        },
    };

    let scrim = div()
        .id(scrim_hit_id)
        .absolute()
        .inset_0()
        .occlude()
        .bg(scrim_bg)
        .when(can_blur, |this| {
            return this.backdrop_blur(px(SCRIM_BLUR));
        })
        .on_click(on_dismiss);

    let panel_content = div()
        .w_full()
        .rounded(radius)
        .bg(panel_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .p(px(DIALOG_PAD))
        .child(body)
        .rising(panel_rise_id);

    let panel = div()
        .relative()
        .w(px(width))
        .max_w(relative(0.92))
        .rounded(radius)
        .occlude()
        .when(can_blur, |this| {
            return this.frost_under(radius, panel_frost_id);
        })
        .child(panel_content);

    return div()
        .id(base_id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Linger::new(scrim_linger_id, scrim).fading())
        .child(Linger::new(panel_linger_id, panel));
}

/// Specification for a standard confirmation dialog.
pub struct ConfirmDialogSpec {
    pub id: SharedString,
    pub title: SharedString,
    pub message: SharedString,
    pub cancel_label: SharedString,
    pub confirm_label: SharedString,
    pub destructive: bool,
    pub busy: bool,
    pub on_cancel: DialogAction,
    pub on_confirm: DialogAction,
}

/// Renders a 460px glass confirmation dialog with Cancel and Confirm/Destructive actions.
pub fn confirm_dialog(spec: ConfirmDialogSpec, theme: &ui::Theme, cx: &App) -> AnyElement {
    let cancel_id = SharedString::from(format!("{}-cancel", spec.id));
    let confirm_id = SharedString::from(format!("{}-confirm", spec.id));
    let on_scrim = spec.on_cancel;
    let on_cancel_rc = std::rc::Rc::new(on_scrim);
    let on_cancel_btn = on_cancel_rc.clone();
    let on_confirm = spec.on_confirm;
    let confirm_btn = match spec.destructive {
        true => danger_outline_button(confirm_id, spec.confirm_label, theme)
            .small()
            .disabled(spec.busy)
            .on_click(move |ev, window, cx| {
                on_confirm(ev, window, cx);
            }),
        false => Button::new(confirm_id)
            .primary()
            .small()
            .disabled(spec.busy)
            .label(spec.confirm_label)
            .on_click(move |ev, window, cx| {
                on_confirm(ev, window, cx);
            }),
    };

    let body = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    Label::new(spec.title)
                        .text_size(theme.text(Text::Heading))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    Label::new(spec.message)
                        .text_size(theme.text(Text::Body))
                        .text_color(theme.muted_foreground),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .pt(px(4.0))
                .child(
                    Button::new(cancel_id)
                        .outline()
                        .small()
                        .disabled(spec.busy)
                        .label(spec.cancel_label)
                        .on_click(move |ev, window, cx| {
                            on_cancel_btn(ev, window, cx);
                        }),
                )
                .child(confirm_btn),
        );

    return dialog_shell(
        spec.id,
        DIALOG_WIDTH,
        theme,
        cx,
        move |ev, window, cx| {
            on_cancel_rc(ev, window, cx);
        },
        body,
    )
    .into_any_element();
}
