/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::ops::Range;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, ClipboardItem, Context, CursorStyle, ElementId,
    Entity, FocusHandle, IntoElement, KeyDownEvent, Keystroke, MouseButton, RenderOnce, Rgba,
    SharedString, Window, div, prelude::*, px,
};

use crate::theme::ActiveTheme as _;

/// The height, corner radius and text size of every field, in pixels.
const FIELD_HEIGHT: f32 = 38.0;
const FIELD_RADIUS: f32 = 10.0;
const FIELD_TEXT_SIZE: f32 = 14.0;
/// The caret is a thin rounded line beside the text it sits at.
const CARET_WIDTH: f32 = 2.0;
const CARET_HEIGHT: f32 = 18.0;
/// How long one blink of the caret takes.
const CARET_BLINK: Duration = Duration::from_millis(1100);
/// What a masked field shows in place of every typed character.
const MASK: &str = "\u{2022}";

/// A single line of text the user can type into. The field owns its value, its caret and
/// its selection and answers key presses itself; keys it does not use, such as Enter and
/// Tab, are left for the view around it. Typing reaches the field through `key_char`, which
/// covers plain latin input; full input-method support can come with an
/// `EntityInputHandler` later.
pub struct TextField {
    value: String,
    /// The byte offset of the caret, always on a character boundary.
    cursor: usize,
    /// Where a selection started, which stays put while shift extends it. The selection
    /// covers the text between the anchor and the caret, and `None` is no selection.
    anchor: Option<usize>,
    focus: FocusHandle,
    masked: bool,
    placeholder: SharedString,
}

impl TextField {
    pub fn new(masked: bool, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        return Self {
            value: String::new(),
            cursor: 0,
            anchor: None,
            focus: cx.focus_handle(),
            masked,
            placeholder: placeholder.into(),
        };
    }

    pub fn value(&self) -> &str {
        return &self.value;
    }

    /// Replaces what the field holds and puts the caret at the end.
    pub fn set_value(&mut self, value: &str) {
        self.value = value.to_owned();
        self.cursor = self.value.len();
        self.anchor = None;
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        return &self.focus;
    }

    /// Applies one key press and answers whether the key belonged to the field. A press with
    /// a shortcut that edits nothing here, such as Ctrl+R, is left for the view around it.
    pub fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut App) -> bool {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let shortcut = keystroke.modifiers.control || keystroke.modifiers.platform;
        let shift = keystroke.modifiers.shift;
        match key {
            "left" => {
                self.move_cursor(-1, shift);
                return true;
            }
            "right" => {
                self.move_cursor(1, shift);
                return true;
            }
            "home" => {
                self.place_cursor(0, shift);
                return true;
            }
            "end" => {
                self.place_cursor(self.value.len(), shift);
                return true;
            }
            "backspace" => {
                self.backspace();
                return true;
            }
            "delete" => {
                self.delete();
                return true;
            }
            "a" if shortcut => {
                self.anchor = Some(0);
                self.cursor = self.value.len();
                return true;
            }
            "c" if shortcut => {
                return self.copy_selection(cx);
            }
            "x" if shortcut => {
                return self.cut_selection(cx);
            }
            "v" if shortcut => {
                self.paste(cx);
                return true;
            }
            // Enter and Tab belong to the view: they sign in and walk between the fields.
            "enter" | "tab" => {
                return false;
            }
            _ => {}
        }
        if shortcut || keystroke.modifiers.alt {
            return false;
        }
        match typed_text(keystroke) {
            Some(text) => {
                self.insert(&text);
                return true;
            }
            None => return false,
        }
    }

    /// The byte range the selection covers, empty at the caret when there is none.
    fn selection(&self) -> Range<usize> {
        let anchor = match self.anchor {
            Some(anchor) => anchor,
            None => return self.cursor..self.cursor,
        };
        return anchor.min(self.cursor)..anchor.max(self.cursor);
    }

    /// The three runs the field draws: the text before the selection, the selected run and
    /// the text after it, each masked when the field hides what it holds.
    fn runs(&self) -> (String, String, String) {
        let range = self.selection();
        match self.masked {
            false => (
                self.value[..range.start].to_owned(),
                self.value[range.start..range.end].to_owned(),
                self.value[range.end..].to_owned(),
            ),
            true => (
                MASK.repeat(self.value[..range.start].chars().count()),
                MASK.repeat(self.value[range.start..range.end].chars().count()),
                MASK.repeat(self.value[range.end..].chars().count()),
            ),
        }
    }

    /// Puts the caret at `at`. With shift held the running selection extends from where it
    /// started instead of going away.
    fn place_cursor(&mut self, at: usize, extend: bool) {
        let before = self.cursor;
        self.cursor = at;
        match extend {
            true => {
                self.anchor.get_or_insert(before);
            }
            false => {
                self.anchor = None;
            }
        }
    }

    /// Types `text`, taking the selected run away first when one is up.
    fn insert(&mut self, text: &str) {
        let range = self.selection();
        if range.is_empty() {
            self.value.insert_str(self.cursor, text);
            self.cursor += text.len();
            return;
        }
        self.value.replace_range(range.clone(), text);
        self.cursor = range.start + text.len();
        self.anchor = None;
    }

    /// Takes the selected text away and leaves the caret where it started, or answers
    /// without doing anything when nothing is selected.
    fn delete_selection(&mut self) {
        let range = self.selection();
        if range.is_empty() {
            return;
        }
        self.value.replace_range(range.clone(), "");
        self.cursor = range.start;
        self.anchor = None;
    }

    /// Copies the selected text, or answers false when there is nothing to copy.
    fn copy_selection(&self, cx: &App) -> bool {
        let range = self.selection();
        if range.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(self.value[range].to_owned()));
        return true;
    }

    /// Copies the selected text and takes it away, or answers false when there is nothing
    /// to cut.
    fn cut_selection(&mut self, cx: &App) -> bool {
        if !self.copy_selection(cx) {
            return false;
        }
        self.delete_selection();
        return true;
    }

    /// Takes the character left of the caret away, or the whole selection when one is up.
    fn backspace(&mut self) {
        if !self.selection().is_empty() {
            self.delete_selection();
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let start = match self.value[..self.cursor].chars().next_back() {
            Some(ch) => self.cursor - ch.len_utf8(),
            None => return,
        };
        self.value.replace_range(start..self.cursor, "");
        self.cursor = start;
    }

    /// Takes the character under the caret away, or the whole selection when one is up.
    fn delete(&mut self) {
        if !self.selection().is_empty() {
            self.delete_selection();
            return;
        }
        if self.cursor >= self.value.len() {
            return;
        }
        let end = match self.value[self.cursor..].chars().next() {
            Some(ch) => self.cursor + ch.len_utf8(),
            None => return,
        };
        self.value.replace_range(self.cursor..end, "");
    }

    /// Moves the caret one character, extending the selection with shift held.
    fn move_cursor(&mut self, direction: isize, extend: bool) {
        match direction {
            -1 => {
                if let Some(ch) = self.value[..self.cursor].chars().next_back() {
                    self.place_cursor(self.cursor - ch.len_utf8(), extend);
                }
            }
            1 => {
                if let Some(ch) = self.value[self.cursor..].chars().next() {
                    self.place_cursor(self.cursor + ch.len_utf8(), extend);
                }
            }
            _ => {}
        }
    }

    /// Types what the clipboard holds, without the newlines a single line cannot show.
    fn paste(&mut self, cx: &App) {
        let item = match cx.read_from_clipboard() {
            Some(item) => item,
            None => return,
        };
        let text = match item.text() {
            Some(text) => text,
            None => return,
        };
        let text: String = text
            .chars()
            .filter(|ch| *ch != '\n' && *ch != '\r')
            .collect();
        if !text.is_empty() {
            self.insert(&text);
        }
    }
}

/// A field drawn from its [`TextField`] state: a rounded, translucent box that shows the
/// text, a placeholder while it is empty, and a blinking caret while it holds the keyboard.
#[derive(IntoElement)]
pub struct TextFieldElement {
    state: Entity<TextField>,
    id: ElementId,
}

/// Draws the field `state` holds, under the element id `id`.
pub fn text_field(id: impl Into<ElementId>, state: &Entity<TextField>) -> TextFieldElement {
    return TextFieldElement {
        id: id.into(),
        state: state.clone(),
    };
}

impl RenderOnce for TextFieldElement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let field = self.state.read(cx);
        let focused = field.focus.is_focused(window);
        let empty = field.value.is_empty();
        let placeholder = field.placeholder.clone();
        let theme = *cx.theme();
        let text_color = theme.foreground;
        let (head, marked, tail) = field.runs();
        let selection = field.selection();

        let mut runs: Vec<AnyElement> = Vec::new();
        runs.push(div().text_color(text_color).child(head).into_any_element());
        if focused && !selection.is_empty() && field.cursor == selection.start {
            runs.push(caret(theme.caret).into_any_element());
        }
        if !selection.is_empty() {
            runs.push(
                div()
                    .bg(theme.selection)
                    .text_color(text_color)
                    .child(marked)
                    .into_any_element(),
            );
        }
        if focused && (selection.is_empty() || field.cursor == selection.end) {
            runs.push(caret(theme.caret).into_any_element());
        }
        runs.push(div().text_color(text_color).child(tail).into_any_element());

        return div()
            .id(self.id)
            .flex()
            .items_center()
            .w_full()
            .h(px(FIELD_HEIGHT))
            .px(px(12.0))
            .bg(theme.input)
            .border_1()
            .border_color(match focused {
                true => theme.input_border_focus,
                false => theme.input_border,
            })
            .rounded(px(FIELD_RADIUS))
            .squircle()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .text_size(px(FIELD_TEXT_SIZE))
            .track_focus(&field.focus.clone())
            .on_mouse_down(MouseButton::Left, {
                let state = self.state.clone();
                move |_event, window, cx| {
                    let handle = state.read(cx).focus_handle().clone();
                    window.focus(&handle, cx);
                }
            })
            .on_key_down({
                let state = self.state.clone();
                move |event, _window, cx| {
                    state.update(cx, |field, cx| {
                        if field.handle_key(event, cx) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    });
                }
            })
            .when(empty && focused, |this| {
                return this.child(caret(theme.caret));
            })
            .when(empty && !focused, |this| {
                return this.child(div().text_color(theme.placeholder).child(placeholder));
            })
            .when(!empty, |this| return this.children(runs));
    }
}

/// The blinking caret, a thin rounded line that breathes while the field holds the keyboard.
fn caret(color: Rgba) -> impl IntoElement {
    return div()
        .w(px(CARET_WIDTH))
        .h(px(CARET_HEIGHT))
        .mx(px(1.0))
        .rounded_full()
        .bg(color)
        .with_animation(
            "caret",
            Animation::new(CARET_BLINK)
                .repeat()
                .with_easing(caret_breathe),
            |caret, delta| return caret.opacity(delta),
        );
}

/// The easing of the caret blink: one breath from faint to solid and back.
fn caret_breathe(delta: f32) -> f32 {
    return 0.15 + 0.85 * (0.5 - 0.5 * (delta * std::f32::consts::TAU).cos());
}

/// The text a key press would type, when it types anything. gpui hands the typed character
/// in `key_char`; a key with no `key_char` falls back to the key itself, uppercased when
/// shift is held, and the space bar is named `"space"`.
fn typed_text(keystroke: &Keystroke) -> Option<String> {
    if let Some(text) = keystroke.key_char.as_deref() {
        return single_char(text, false);
    }
    match keystroke.key.as_str() {
        "space" => return Some(" ".to_owned()),
        key => return single_char(key, keystroke.modifiers.shift),
    }
}

/// The text as one printable character to type, or `None`. A single-line field takes no
/// control characters.
fn single_char(text: &str, shifted: bool) -> Option<String> {
    let mut chars = text.chars();
    let ch = match chars.next() {
        Some(ch) => ch,
        None => return None,
    };
    if chars.next().is_some() {
        return None;
    }
    if ch.is_control() {
        return None;
    }
    return Some(match shifted {
        true => ch.to_uppercase().to_string(),
        false => ch.to_string(),
    });
}
