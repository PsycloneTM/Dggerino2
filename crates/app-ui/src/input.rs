// SPDX-License-Identifier: Apache-2.0
#![allow(unused, clippy::unwrap_used)] // upstream example code
// Adapted from GPUI 0.3.0 examples/input.rs (Zed Industries): text input with IME.
use std::{ops::Range, time::Duration};

use gpui::accesskit;
use gpui::{
    A11ySubtreeBuilder, App, Bounds, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId,
    KeyBinding, Keystroke, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PaintQuad, Pixels, Point, Rgba, Role, ShapedLine, SharedString, Style, Task, TextRun,
    UTF16Selection, UnderlineStyle, Window, WindowBounds, WindowOptions, actions, black, div, fill,
    opaque_grey, point, prelude::*, px, relative, rgba, size, white, yellow,
};
use unicode_segmentation::*;

actions!(
    text_input,
    [
        Backspace,
        Undo,
        Redo,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Quit,
    ]
);

/// How long the cursor is shown, and hidden: the Windows default, which Qt follows there.
const BLINK: Duration = Duration::from_millis(530);

/// The text, the selection and whether the box blinks, as the running blink started with them.
type BlinkState = (SharedString, Range<usize>, bool);

/// The colours and the size of an input box.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InputStyle {
    /// Text size in logical pixels.
    pub size: f32,
    pub text: Rgba,
    pub background: Rgba,
    pub caret: Rgba,
    pub placeholder: Rgba,
    /// Behind selected text.
    pub selection: Rgba,
    /// The UI scale.
    pub scale: f32,
    /// Characters after this many are drawn red.
    pub limit: Option<usize>,
}

pub(crate) struct TextInput {
    chat_draft: bool,
    pub(crate) spelling: Option<(SharedString, u64, Vec<Range<usize>>)>,
    history: DraftHistory,
    style: InputStyle,
    cursor_visible: bool,
    blink_state: Option<BlinkState>,
    /// Toggles the cursor. Dropping it stops the blinking.
    blink: Option<Task<()>>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) content: SharedString,
    placeholder: SharedString,
    /// Drawn like the placeholder where the text begins with it: whom a reply is to.
    dimmed: String,
    /// Accessible name.
    label: &'static str,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    /// The shaped lines of the last paint, one per `\n`-separated paragraph.
    last_lines: Option<Vec<ShapedLine>>,
    /// Byte offset where each line of `last_lines` starts within `content`.
    last_line_starts: Option<Vec<usize>>,
    /// The height of one line, for stacking.
    last_line_height: Option<Pixels>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    /// Whether the box keeps line breaks. Only the chat boxes do.
    multiline: bool,
    /// Whether the text is shown as dots, as `QLineEdit::Password` does.
    masked: bool,
}

/// `text` turned into a whisper to `nick` (`SplitInput::setWhisperTarget`): what was typed is
/// kept, and an earlier whisper command and its name are replaced.
pub(crate) fn whisper_text(text: &str, nick: &str) -> String {
    let (command, rest) = text.split_once(' ').unwrap_or((text, ""));
    let message = if matches!(command, "/w" | ".w") {
        let rest = rest.trim_start_matches(' ');
        rest.split_once(' ').map_or("", |(_, message)| message)
    } else {
        text
    };
    format!("/w {nick} {message}")
}

#[derive(Clone)]
struct Draft {
    text: SharedString,
    selection: Range<usize>,
    reversed: bool,
}

/// Which entries of the box's right-click menu have something to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Editable {
    pub(crate) undo: bool,
    pub(crate) redo: bool,
    pub(crate) selection: bool,
    pub(crate) text: bool,
    /// Not the box's to tell: whether the clipboard holds text.
    pub(crate) paste: bool,
}

#[derive(Default)]
struct DraftHistory {
    undo: Vec<Draft>,
    redo: Vec<Draft>,
}

impl Draft {
    fn replace(&mut self, range: Range<usize>, text: &str, history: Option<&mut DraftHistory>) {
        if let Some(history) = history {
            history.record(self.clone());
        }
        let cursor = range.start + text.len();
        self.text = (self.text[..range.start].to_owned() + text + &self.text[range.end..]).into();
        self.selection = cursor..cursor;
        self.reversed = false;
    }
}

impl DraftHistory {
    fn record(&mut self, draft: Draft) {
        self.redo.clear();
        if self.undo.len() == 100 {
            self.undo.remove(0);
        }
        self.undo.push(draft);
    }

    fn take_undo(&mut self, current: Draft) -> Option<Draft> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    fn take_redo(&mut self, current: Draft) -> Option<Draft> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }
}

/// What a masked box shows for each character.
const MASK: &str = "●";

/// Where byte `offset` of `content` is once every character is a [`MASK`].
fn masked_offset(content: &str, offset: usize) -> usize {
    let before = content.char_indices().take_while(|(at, _)| *at < offset);
    before.count() * MASK.len()
}

/// The byte of `content` that byte `offset` of its masked form stands for.
fn unmasked_offset(content: &str, offset: usize) -> usize {
    content
        .char_indices()
        .nth(offset / MASK.len())
        .map_or(content.len(), |(at, _)| at)
}

/// Gives the first `to` bytes of `runs` another colour.
fn dim(runs: &mut Vec<TextRun>, to: usize, color: gpui::Hsla) {
    let mut start = 0;
    for run in std::mem::take(runs) {
        let dimmed = to.saturating_sub(start).min(run.len);
        start += run.len;
        if dimmed > 0 {
            runs.push(TextRun {
                len: dimmed,
                color,
                ..run.clone()
            });
        }
        if dimmed < run.len {
            runs.push(TextRun {
                len: run.len - dimmed,
                ..run
            });
        }
    }
}

/// Colours the text of `runs` from byte `from` on red.
fn redden(runs: &mut Vec<TextRun>, from: usize) {
    let mut start = 0;
    for run in std::mem::take(runs) {
        let end = start + run.len;
        let keep = from.saturating_sub(start).min(run.len);
        if keep > 0 {
            runs.push(TextRun {
                len: keep,
                ..run.clone()
            });
        }
        if keep < run.len {
            runs.push(TextRun {
                len: run.len - keep,
                color: gpui::rgb(0xff_00_00).into(),
                ..run
            });
        }
        start = end;
    }
}

/// The index of the line that holds `offset`. `line_starts` begins with 0.
fn line_of(line_starts: &[usize], offset: usize) -> usize {
    line_starts
        .partition_point(|&start| start <= offset)
        .saturating_sub(1)
}

impl TextInput {
    /// Enables multiline editing with a separate undo history for this split.
    pub(crate) fn editable(&self) -> Editable {
        Editable {
            undo: !self.history.undo.is_empty(),
            redo: !self.history.redo.is_empty(),
            selection: !self.selected_range.is_empty(),
            text: !self.content.is_empty(),
            paste: false,
        }
    }

    pub(crate) fn set_chat_draft(&mut self) {
        self.set_multiline();
        self.chat_draft = true;
    }

    fn draft(&self) -> Draft {
        Draft {
            text: self.content.clone(),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
        }
    }

    // SplitInput.cpp keeps completions and whisper prefixes as individual edits.
    fn records_history(&self) -> bool {
        self.chat_draft && !self.masked && self.marked_range.is_none()
    }

    fn before_edit(&mut self) {
        if self.records_history() {
            self.history.record(self.draft());
        }
    }

    fn restore_draft(&mut self, redo: bool, window: &Window, cx: &mut Context<Self>) {
        if !self.records_history() {
            cx.propagate();
            return;
        }
        let current = self.draft();
        let previous = if redo {
            self.history.take_redo(current)
        } else {
            self.history.take_undo(current)
        };
        if let Some(previous) = previous {
            self.content = previous.text;
            self.selected_range = previous.selection;
            self.selection_reversed = previous.reversed;
            self.last_lines = None;
            self.last_line_starts = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.insert_pasted(&text, window, cx);
        }
    }

    /// Puts pasted `text` where the cursor is, on one line unless the box takes more.
    fn insert_pasted(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if self.multiline {
            text
        } else {
            text.replace('\n', " ")
        };
        self.replace_text_in_range(None, &text, window, cx);
    }

    /// A middle click pastes the selection at the pointer, as in every X11 and Wayland box.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn on_middle_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(text) = crate::clipboard::selection(cx) {
            window.focus(&self.focus_handle, cx);
            self.move_to(self.index_for_mouse_position(event.position), window, cx);
            self.insert_pasted(&text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        // Nothing selected here: the chat above may have a selection to copy.
        if self.selected_range.is_empty() {
            cx.propagate();
        } else if !self.masked {
            crate::clipboard::write(
                cx,
                ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()),
            );
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            crate::clipboard::write(
                cx,
                ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()),
            );
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    pub(crate) fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(lines), Some(line_starts), Some(line_height)) = (
            self.last_bounds.as_ref(),
            self.last_lines.as_ref(),
            self.last_line_starts.as_ref(),
            self.last_line_height.as_ref(),
        ) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let line_index = ((f32::from(position.y - bounds.top()) / f32::from(*line_height)).floor()
            as usize)
            .min(lines.len() - 1);
        let line = &lines[line_index];
        let utf8_index = line.closest_index_for_x(position.x - bounds.left());
        if self.masked {
            return unmasked_offset(&self.content, utf8_index);
        }
        line_starts[line_index] + utf8_index
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub(crate) fn clear_cursor(&mut self) {
        self.selected_range = 0..0;
        self.marked_range = None;
    }

    /// The `cursorToStart` and `cursorToEnd` hotkeys.
    pub(crate) fn move_to_edge(
        &mut self,
        start: bool,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = if start { 0 } else { self.content.len() };
        if select {
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx);
        }
    }

    /// Puts `text` at the cursor, a space apart from what is before it.
    pub(crate) fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = &self.content[..self.selected_range.start];
        let space = if before.is_empty() || before.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let text = format!("{space}{text}");
        self.replace_text_in_range(None, &text, window, cx);
    }

    /// Selects the whole text, so that typing replaces it.
    pub(crate) fn select_everything(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx);
    }

    /// Lets the box hold several lines.
    pub(crate) fn set_multiline(&mut self) {
        self.multiline = true;
    }

    /// Shows dots instead of the text, which then can't be copied out of the box.
    pub(crate) fn set_masked(&mut self) {
        self.masked = true;
    }

    /// Starts a new line in place of the selection.
    pub(crate) fn newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    /// Where the cursor is, in bytes, unless text is selected or being composed.
    pub(crate) fn cursor(&self) -> Option<usize> {
        (self.selected_range.is_empty() && self.marked_range.is_none())
            .then_some(self.selected_range.start)
    }

    /// Puts `text` in place of the bytes in `range`, leaving the cursor behind it.
    pub(crate) fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_to_utf16(&range);
        self.replace_text_in_range(Some(range), text, window, cx);
    }

    /// Replaces the whole text, leaving the cursor at its end.
    pub(crate) fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // or the text being composed would be replaced instead
        self.marked_range = None;
        self.replace(0..self.content.len(), text, window, cx);
    }

    /// Chooses the start of the text that is drawn like the placeholder.
    pub(crate) fn set_dimmed(&mut self, dimmed: String) {
        self.dimmed = dimmed;
    }

    /// Empties the box once its window is gone.
    pub(crate) fn wipe(&mut self) {
        self.history = DraftHistory::default();
        self.content = "".into();
        self.clear_cursor();
        self.last_lines = None;
        self.blink_state = None;
    }

    pub(crate) fn reset(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.history = DraftHistory::default();
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_lines = None;
        self.last_line_starts = None;
        self.last_line_height = None;
        self.last_bounds = None;
        self.is_selecting = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let mut draft = self.draft();
        let record = self.records_history();
        draft.replace(range, new_text, record.then_some(&mut self.history));
        self.content = draft.text;
        self.selected_range = draft.selection;
        self.selection_reversed = draft.reversed;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.before_edit();
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let lines = self.last_lines.as_ref()?;
        let line_starts = self.last_line_starts.as_ref()?;
        let line_height = self.last_line_height?;
        // None until the text as it is now has been painted.
        if !lines
            .iter()
            .map(|line| line.text.as_ref())
            .eq(self.content.split('\n'))
        {
            return None;
        }
        // An empty range is the caret, where the IME puts its window.
        let range = self.range_from_utf16(&range_utf16);
        let index = line_of(line_starts, range.start);
        let line = &lines[index];
        let start = (range.start - line_starts[index]).min(line.len());
        let end = range.end.saturating_sub(line_starts[index]).min(line.len());
        let y = bounds.top() + line_height * index as f32;
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), y),
            point(bounds.left() + line.x_for_index(end), y + line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let lines = self.last_lines.as_ref()?;
        let line_starts = self.last_line_starts.as_ref()?;
        let line_height = self.last_line_height?;
        if lines.is_empty() {
            return None;
        }
        // The painted line is the placeholder then.
        if self.content.is_empty() {
            return Some(0);
        }
        // Find which line the point is on.
        let line_index = ((f32::from(line_point.y) / f32::from(line_height)).floor() as usize)
            .min(lines.len() - 1);
        let line = &lines[line_index];
        let line_start = line_starts[line_index];
        let utf8_index = line.closest_index_for_x(line_point.x);
        if self.masked {
            return Some(self.offset_to_utf16(unmasked_offset(&self.content, utf8_index)));
        }
        Some(self.offset_to_utf16(line_start + utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    /// One shaped line per `\n`-separated paragraph, in order.
    lines: Vec<ShapedLine>,
    /// Byte offset where each line starts within `content`.
    line_starts: Vec<usize>,
    /// The height of one line, for stacking.
    line_height: Pixels,
    cursor: Option<PaintQuad>,
    /// One highlight for each selected line.
    selection: Vec<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let lines = content.split('\n').count().max(1);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        // Grow with the number of lines, but never below one line's height.
        style.size.height = (line_height * lines as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let mut content = input.content.clone();
        let mut selected_range = input.selected_range.clone();
        let mut cursor = input.cursor_offset();
        let mut marked = input.marked_range.clone();
        if input.masked {
            let shown = |offset| masked_offset(&input.content, offset);
            selected_range = shown(selected_range.start)..shown(selected_range.end);
            cursor = shown(cursor);
            marked = marked.map(|range| shown(range.start)..shown(range.end));
            content = MASK.repeat(content.chars().count()).into();
        }
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();

        let text_color = style.color;
        // When empty, show the placeholder in its own colour.
        let (display_text, text_color): (SharedString, _) = if content.is_empty() {
            (input.placeholder.clone(), input.style.placeholder.into())
        } else {
            (content.clone(), text_color)
        };
        let base_run = TextRun {
            len: 0,
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };

        // The byte of `content` where it gets too long.
        let red_from = input
            .style
            .limit
            .and_then(|limit| content.char_indices().nth(limit))
            .map(|(at, _)| at);

        let name = input.dimmed.trim_end();
        let dimmed_to = match content.strip_prefix(name) {
            _ if name.is_empty() => 0,
            Some(rest) if rest.is_empty() || rest.starts_with(' ') => name.len(),
            _ => 0,
        };
        let dimmed_color = input.style.placeholder.into();

        let segments: Vec<&str> = display_text.split('\n').collect();
        // Byte offset where each `\n`-separated line starts within `content`.
        let mut line_starts = Vec::with_capacity(segments.len());
        let mut pos = 0usize;
        for (i, segment) in segments.iter().enumerate() {
            line_starts.push(pos);
            pos += segment.len();
            if i < segments.len() - 1 {
                pos += 1; // the `\n`
            }
        }

        let mut lines = Vec::with_capacity(segments.len());
        for (i, segment) in segments.iter().enumerate() {
            let seg_start = line_starts[i];
            let seg_end = seg_start + segment.len();
            let mut runs = Vec::new();
            if let Some(mr) = marked.as_ref()
                && mr.start < seg_end
                && mr.end > seg_start
            {
                let before = mr.start.saturating_sub(seg_start);
                let marked_start = mr.start.max(seg_start) - seg_start;
                let marked_end = mr.end.min(seg_end) - seg_start;
                if before > 0 {
                    runs.push(TextRun {
                        len: before,
                        ..base_run.clone()
                    });
                }
                let marked_len = marked_end - marked_start;
                if marked_len > 0 {
                    runs.push(TextRun {
                        len: marked_len,
                        underline: Some(UnderlineStyle {
                            color: Some(text_color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..base_run.clone()
                    });
                }
                let after = seg_end - (seg_start + marked_end);
                if after > 0 {
                    runs.push(TextRun {
                        len: after,
                        ..base_run.clone()
                    });
                }
            } else {
                let mut start = seg_start;
                if let Some((checked, _, errors)) = &input.spelling
                    && checked == &content
                    && !content.is_empty()
                {
                    for error in errors
                        .iter()
                        .filter(|r| r.start >= seg_start && r.end <= seg_end)
                    {
                        if error.start > start {
                            runs.push(TextRun {
                                len: error.start - start,
                                ..base_run.clone()
                            });
                        }
                        runs.push(TextRun {
                            len: error.len(),
                            underline: Some(UnderlineStyle {
                                color: Some(gpui::rgb(0xff3333).into()),
                                thickness: px(1.0),
                                wavy: true,
                            }),
                            ..base_run.clone()
                        });
                        start = error.end;
                    }
                }
                if start < seg_end || runs.is_empty() {
                    runs.push(TextRun {
                        len: seg_end - start,
                        ..base_run.clone()
                    });
                }
            }
            if dimmed_to > seg_start {
                dim(&mut runs, dimmed_to - seg_start, dimmed_color);
            }
            if let Some(from) = red_from.filter(|&from| from < seg_end) {
                redden(&mut runs, from.saturating_sub(seg_start));
            }
            let line = window.text_system().shape_line(
                SharedString::from(*segment),
                font_size,
                &runs,
                None,
            );
            lines.push(line);
        }

        // A byte offset of `content` as (line index, x within that line).
        let locate = |offset: usize| {
            let index = line_of(&line_starts, offset);
            (index, lines[index].x_for_index(offset - line_starts[index]))
        };
        let top = |index: usize| bounds.top() + line_height * index as f32;

        let mut selection = Vec::new();
        let mut caret = None;
        if selected_range.is_empty() {
            let (index, x) = locate(cursor);
            caret = Some(fill(
                Bounds::new(
                    point(bounds.left() + x, top(index)),
                    size(px(1.), line_height),
                ),
                input.style.caret,
            ));
        } else {
            let (first, first_x) = locate(selected_range.start);
            let (last, last_x) = locate(selected_range.end);
            for (index, line) in lines.iter().enumerate().take(last + 1).skip(first) {
                let x0 = if index == first { first_x } else { px(0.) };
                // a little past the text shows that the line break is selected too
                let x1 = if index == last {
                    last_x
                } else {
                    line.width + px(4.)
                };
                selection.push(fill(
                    Bounds::from_corners(
                        point(bounds.left() + x0, top(index)),
                        point(bounds.left() + x1, top(index) + line_height),
                    ),
                    input.style.selection,
                ));
            }
        }

        PrepaintState {
            lines,
            line_starts,
            line_height,
            cursor: caret,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for quad in prepaint.selection.drain(..) {
            window.paint_quad(quad);
        }
        let line_height = prepaint.line_height;
        for (index, line) in prepaint.lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + line_height * index as f32);
            line.paint(origin, line_height, gpui::TextAlign::Left, None, window, cx)
                .unwrap();
        }
        if focus_handle.is_focused(window)
            && crate::owned::is_active(window)
            && self.input.read(cx).cursor_visible
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_lines = Some(prepaint.lines.clone());
            input.last_line_starts = Some(prepaint.line_starts.clone());
            input.last_line_height = Some(prepaint.line_height);
            input.last_bounds = Some(bounds);
        });
    }
}

impl TextInput {
    /// The text for screen readers, which is as hidden as the one on screen.
    fn spoken(&self) -> SharedString {
        if self.masked {
            MASK.repeat(self.content.chars().count()).into()
        } else {
            self.content.clone()
        }
    }

    /// Describes the text, caret and selection to screen readers.
    fn accessible_text(&self) -> impl FnOnce(&mut A11ySubtreeBuilder) + 'static + use<> {
        let content = self.spoken();
        let offset_in = |offset| {
            if self.masked {
                masked_offset(&self.content, offset)
            } else {
                offset
            }
        };
        let index = |offset: usize| {
            content
                .get(..offset)
                .map_or(0, |s| s.graphemes(true).count())
        };
        let (mut anchor, mut focus) = (
            offset_in(self.selected_range.start),
            offset_in(self.selected_range.end),
        );
        if self.selection_reversed {
            std::mem::swap(&mut anchor, &mut focus);
        }
        let (anchor, focus) = (index(anchor), index(focus));
        move |builder| {
            let node = builder.synthetic_node_id("text");
            let mut run = accesskit::Node::new(Role::TextRun);
            let lengths: Vec<u8> = content
                .graphemes(true)
                .map(|g| u8::try_from(g.len()).unwrap_or(u8::MAX))
                .collect();
            run.set_value(content.to_string());
            run.set_character_lengths(lengths);
            run.set_text_direction(accesskit::TextDirection::LeftToRight);
            builder.push_child(node, run);
            let at = |character_index| accesskit::TextPosition {
                node,
                character_index,
            };
            builder
                .parent_node()
                .set_text_selection(accesskit::TextSelection {
                    anchor: at(anchor),
                    focus: at(focus),
                });
        }
    }
}

impl TextInput {
    #[cfg(test)]
    pub(crate) fn placeholder_text(&self) -> String {
        self.placeholder.to_string()
    }

    /// Changes the text shown while the box is empty.
    pub(crate) fn set_placeholder(&mut self, hint: String, cx: &mut Context<Self>) {
        if self.placeholder != hint {
            self.placeholder = hint.into();
            cx.notify();
        }
    }

    /// Changes the colours and the size.
    pub(crate) fn set_style(&mut self, style: InputStyle, cx: &mut Context<Self>) {
        self.style = style;
        cx.notify();
    }

    /// Blinks while the box has the focus in the active window. Typing or moving the cursor
    /// starts over with the cursor shown.
    fn update_blink(&mut self, window: &Window, cx: &mut Context<Self>) {
        let blinking = self.focus_handle.is_focused(window) && crate::owned::is_active(window);
        let state = (self.content.clone(), self.selected_range.clone(), blinking);
        if self.blink_state.as_ref() == Some(&state) {
            return;
        }
        self.blink_state = Some(state);
        self.cursor_visible = true;
        self.blink = blinking.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let toggled = this.update(cx, |this, cx| {
                        this.cursor_visible = !this.cursor_visible;
                        cx.notify();
                    });
                    if toggled.is_err() {
                        break;
                    }
                }
            })
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_blink(window, cx);
        div()
            .id(("text-input", cx.entity_id().as_u64()))
            .role(Role::TextInput)
            .aria_label(self.label)
            .aria_placeholder(self.placeholder.clone())
            .aria_value(self.spoken())
            .a11y_synthetic_children(self.accessible_text())
            .flex()
            .key_context("Input")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                this.restore_draft(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Redo, window, cx| {
                this.restore_draft(true, window, cx);
            }))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .map(|input| {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                let input =
                    input.on_mouse_down(MouseButton::Middle, cx.listener(Self::on_middle_down));
                input
            })
            .text_color(self.style.text)
            .line_height(px(self.style.size * 9. / 7.))
            .text_size(px(self.style.size))
            .child(
                div()
                    .min_h(px(self.style.size * 9. / 7.))
                    .w_full()
                    .bg(self.style.background)
                    .child(TextElement { input: cx.entity() }),
            )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub(crate) fn bind(cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    cx.bind_keys([
        KeyBinding::new(if mac { "cmd-z" } else { "ctrl-z" }, Undo, Some("Input")),
        KeyBinding::new(
            if mac { "cmd-shift-z" } else { "ctrl-shift-z" },
            Redo,
            Some("Input"),
        ),
    ]);
    #[cfg(windows)]
    cx.bind_keys([KeyBinding::new("ctrl-y", Redo, Some("Input"))]);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("Input")),
        KeyBinding::new("delete", Delete, Some("Input")),
        KeyBinding::new("left", Left, Some("Input")),
        KeyBinding::new("right", Right, Some("Input")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            SelectAll,
            Some("Input"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-v"
            } else {
                "ctrl-v"
            },
            Paste,
            Some("Input"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-c"
            } else {
                "ctrl-c"
            },
            Copy,
            Some("Input"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-x"
            } else {
                "ctrl-x"
            },
            Cut,
            Some("Input"),
        ),
    ]);
}

pub(crate) fn new(
    text: &str,
    hint: &'static str,
    label: &'static str,
    style: InputStyle,
    cx: &mut App,
) -> Entity<TextInput> {
    let content: SharedString = text.to_string().into();
    cx.new(|cx| TextInput {
        style,
        cursor_visible: true,
        blink_state: None,
        blink: None,
        focus_handle: cx.focus_handle().tab_stop(true),
        content,
        placeholder: hint.into(),
        dimmed: String::new(),
        label,
        selected_range: 0..0,
        selection_reversed: false,
        marked_range: None,
        last_lines: None,
        last_line_starts: None,
        last_line_height: None,
        last_bounds: None,
        is_selecting: false,
        multiline: false,
        masked: false,
        chat_draft: false,
        spelling: None,
        history: DraftHistory::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_offsets_lead_back_to_the_text() {
        let text = "aé😀b";
        for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(unmasked_offset(text, masked_offset(text, at)), at);
        }
        assert_eq!(masked_offset(text, text.len()), 4 * MASK.len());
        assert_eq!(unmasked_offset("", 0), 0);
    }

    // tests/src/SplitInput.cpp: whisper targets and completion undo.
    fn check_edit(original: &str, start: usize, choice: &str, expected: &str) {
        let mut history = DraftHistory::default();
        let mut draft = Draft {
            text: "".into(),
            selection: 0..0,
            reversed: false,
        };
        draft.replace(0..0, original, Some(&mut history));
        let selection = if start == 0 {
            6..11
        } else {
            original.len()..original.len()
        };
        draft.selection = selection.clone();
        draft.reversed = start == 0;
        draft.replace(start..original.len(), choice, Some(&mut history));
        assert_eq!(&*draft.text, expected);
        assert_eq!(draft.selection, expected.len()..expected.len());
        assert!(!draft.reversed);
        let previous = history.take_undo(draft).unwrap();
        assert_eq!(&*previous.text, original);
        assert_eq!(previous.selection, selection);
        assert_eq!(previous.reversed, start == 0);
        let empty = history.take_undo(previous).unwrap();
        assert!(empty.text.is_empty());
        let previous = history.take_redo(empty).unwrap();
        assert_eq!(&*history.take_redo(previous).unwrap().text, expected);
    }

    #[test]
    fn whisper_keeps_the_selected_text_and_earlier_undo_steps() {
        for (original, expected) in [
            (
                "please stop whispering me",
                "/w forsen please stop whispering me",
            ),
            (".w pajlada FeelsDankMan", "/w forsen FeelsDankMan"),
            ("/w   old  hello", "/w forsen  hello"),
        ] {
            check_edit(original, 0, &whisper_text(original, "forsen"), expected);
            assert_eq!(whisper_text(expected, "forsen"), expected);
        }
    }

    #[test]
    fn whisper_without_message_keeps_one_trailing_space() {
        for text in ["", "/w", "/w ", "/w pajlada", ".w pajlada "] {
            assert_eq!(whisper_text(text, "forsen"), "/w forsen ");
        }
    }

    #[test]
    fn completion_undo_restores_the_word_then_the_empty_draft() {
        check_edit("UR DONE BA", 8, "BAND ", "UR DONE BAND ");
        check_edit("hi :pe", 3, "PEPE ", "hi PEPE ");
        check_edit("hi @pa", 3, "pajlada ", "hi pajlada ");
    }
}
