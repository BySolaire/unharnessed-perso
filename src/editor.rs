// Adapted for Atelier from GPUI examples/input.rs (Zed Industries, Apache-2.0)
use std::{ops::Range, rc::Rc};

use crate::{links, rgb, rgba};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, Window, actions, div, fill, point, prelude::*,
    px, relative, size,
};
use unicode_segmentation::*;

actions!(
    text_input,
    [
        Backspace,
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
        Newline,
        Up,
        Down,
        SelectUp,
        SelectDown,
        Undo,
        Redo,
        LineStart,
        SelectLineStart,
        LineEnd,
        SelectLineEnd,
        WordLeft,
        SelectWordLeft,
        WordRight,
        SelectWordRight,
        DocumentTop,
        SelectDocumentTop,
        DocumentEnd,
        SelectDocumentEnd,
    ]
);

#[derive(Clone)]
struct Snapshot {
    content: SharedString,
    range: Range<usize>,
    reversed: bool,
}

// A single immutable layout per document. No shared cache between conversations.
#[derive(Clone, Default)]
struct CodeLayout {
    text: SharedString,
    columns: usize,
    rows: Rc<Vec<Range<usize>>>,
    numbers: Rc<Vec<usize>>,
}
impl CodeLayout {
    fn resolve(&self, text: &SharedString, columns: usize) -> Self {
        if self.columns == columns && self.text == *text {
            return self.clone();
        }
        let mut numbers = vec![];
        let rows = code_lines(text, columns, &mut numbers);
        Self {
            text: text.clone(),
            columns,
            rows: Rc::new(rows),
            numbers: Rc::new(numbers),
        }
    }
}
fn line_range(text: &str, pos: usize) -> Range<usize> {
    let from = text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let to = text[pos..].find('\n').map_or(text.len(), |i| pos + i);
    from..to
}
fn word_range(text: &str, pos: usize) -> Range<usize> {
    let line = line_range(text, pos);
    let part = &text[line.clone()];
    let offset = pos - line.start;
    part.split_word_bound_indices()
        .find(|(i, w)| offset < i + w.len() || offset == part.len() && offset == i + w.len())
        .map_or(pos..pos, |(i, w)| line.start + i..line.start + i + w.len())
}
fn word_edge(text: &str, pos: usize, right: bool) -> usize {
    if right {
        text[pos..]
            .unicode_word_indices()
            .next()
            .map_or(text.len(), |(i, w)| pos + i + w.len())
    } else {
        text[..pos]
            .unicode_word_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
}

pub struct TextInput {
    max_lines: usize,
    visible_limit: std::cell::Cell<usize>,
    preferred_col: Option<usize>,
    measure: Measure,
    code: bool,
    capacity: usize,
    spans: Vec<(Range<usize>, gpui::HighlightStyle)>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(usize, std::time::Instant)>,
    focus_handle: FocusHandle,
    pub content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Vec<Row>,
    visual: Rc<Vec<Range<usize>>>,
    layout: CodeLayout,
    top: usize,
    follow: bool,
    wheel: f32,
    is_selecting: bool,
    /// Text after this offset is still being recognised.
    tentative: Option<usize>,
    /// Web addresses are shown with their logo, in drafts only.
    linked: bool,
}

impl TextInput {
    fn links(&self) -> Vec<Range<usize>> {
        if self.linked && self.marked_range.is_none() {
            links::find(&self.content)
        } else {
            vec![]
        }
    }
    /// A place outside of a hidden `https://`.
    fn beside(&self, at: usize, before: bool) -> usize {
        links::whole(&self.content, &self.links(), at)
            .map_or(at, |r| if before { r.start } else { r.end })
    }
    /// Replace the draft with dictated text, as one step of undo.
    pub fn dictate(&mut self, text: String, cx: &mut Context<Self>) {
        if self.tentative.is_none() {
            self.undo.push(self.snapshot());
            self.redo.clear();
        }
        self.selected_range = text.len()..text.len();
        self.content = text.into();
        self.marked_range = None;
        self.follow = true;
        cx.notify()
    }
    pub fn tentative(&mut self, from: Option<usize>) {
        self.tentative = from;
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            range: self.selected_range.clone(),
            reversed: self.selection_reversed,
        }
    }
    fn checkpoint(&mut self, range: &Range<usize>, new_text: &str) {
        if self.marked_range.is_some() {
            return;
        }
        let typing = range.is_empty() && new_text.chars().count() == 1 && !new_text.contains('\n');
        let group = typing
            && self
                .last_edit
                .is_some_and(|(pos, t)| pos == range.start && t.elapsed().as_millis() < 650);
        if !group {
            self.undo.push(self.snapshot());
            if self.undo.len() > 75 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = typing.then(|| (range.start + new_text.len(), std::time::Instant::now()));
    }
    fn restore(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.composing() {
            cx.propagate();
            return;
        }
        let current = self.snapshot();
        let Some(previous) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }) else {
            return;
        };
        if redo {
            self.undo.push(current)
        } else {
            self.redo.push(current)
        }
        self.spans.clear();
        self.content = previous.content;
        self.selected_range = previous.range;
        self.selection_reversed = previous.reversed;
        self.marked_range = None;
        self.last_edit = None;
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let n = if self.code {
            self.content[..self.cursor_offset()]
                .rfind('\n')
                .map_or(0, |i| i + 1)
        } else {
            0
        };
        self.move_to(n, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.cursor_offset();
        let n = if self.code {
            self.content[pos..]
                .find('\n')
                .map_or(self.content.len(), |i| i + pos)
        } else {
            self.content.len()
        };
        self.move_to(n, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        _window.focus(&self.focus_handle);
        if event.click_count == 1
            && !event.modifiers.shift
            && let Some(url) = self.address_at(event.position, event.modifiers.secondary())
        {
            self.is_selecting = false;
            links::open(&url, cx);
            return;
        }
        let pos = self.index_for_mouse_position(event.position);
        self.is_selecting = event.click_count == 1;
        if event.modifiers.shift {
            self.select_to(pos, cx)
        } else if event.click_count >= 2 {
            let range = if event.click_count > 2 {
                let line = line_range(&self.content, pos);
                line.start..(line.end + 1).min(self.content.len())
            } else {
                word_range(&self.content, pos)
            };
            self.move_to(range.start, cx);
            self.select_to(range.end, cx)
        } else {
            self.move_to(pos, cx)
        }
    }
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting && event.pressed_button == Some(MouseButton::Left) {
            self.select_to(self.index_for_mouse_position(event.position), cx);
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
            self.replace_text_in_range(None, &text.replace("\r\n", "\n"), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.beside(offset, false);
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        self.selection_reversed = false;
        self.selected_range = offset..offset;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// The address under the mouse: its logo, or all of it with ⌘ (Ctrl on Windows).
    fn address_at(&self, mouse: Point<Pixels>, all: bool) -> Option<String> {
        let height = px(LINE);
        self.links().into_iter().find_map(|r| {
            let hit = self.last_layout.iter().any(|row| {
                let end = row.start + row.line.len();
                if r.start >= end || r.end <= row.start {
                    return false;
                }
                let x = |i: usize| row.origin.x + row.line.x_for_index(i - row.start);
                let from = point(x(r.start.max(row.start)), row.origin.y);
                if all {
                    let width = x(r.end.min(end)) - from.x;
                    Bounds::new(from, size(width, height)).contains(&mouse)
                } else {
                    r.start >= row.start && links::spot(from, height).contains(&mouse)
                }
            });
            hit.then(|| self.content[r].to_owned())
        })
    }
    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let Some(row) = self
            .last_layout
            .iter()
            .find(|r| position.y < r.origin.y + px(LINE))
            .or(self.last_layout.last())
        else {
            return 0;
        };
        let mut pos = (row.start + row.line.closest_index_for_x(position.x - row.origin.x))
            .min(self.content.len());
        while !self.content.is_char_boundary(pos) {
            pos -= 1
        }
        pos
    }
    fn visual_edge(&self, end: bool) -> usize {
        let pos = self.cursor_offset();
        if self.code
            || self.content.is_empty()
            || self
                .measure
                .0
                .borrow()
                .as_ref()
                .is_none_or(|v| v.text != self.content)
        {
            let line = line_range(&self.content, pos);
            return if end { line.end } else { line.start };
        }
        row_edge(&self.content, &self.visual, pos, end)
    }
    fn vertical(&mut self, step: isize, select: bool, cx: &mut Context<Self>) {
        if self.composing() {
            cx.propagate();
            return;
        }
        if let Some((at, col)) = vertical_target(
            &self.content,
            &self.visual,
            self.cursor_offset(),
            step,
            self.preferred_col,
        ) {
            if select {
                self.select_to(at, cx)
            } else {
                self.move_to(at, cx)
            }
            self.preferred_col = Some(col);
        }
    }
    fn scroll(&mut self, ev: &gpui::ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.visual.len() <= self.capacity {
            return;
        }
        self.wheel -= f32::from(ev.delta.pixel_delta(px(LINE)).y);
        let lines = (self.wheel / LINE).trunc() as isize;
        self.wheel -= lines as f32 * LINE;
        self.top = self
            .top
            .saturating_add_signed(lines)
            .min(self.visual.len() - self.capacity);
        self.follow = false;
        cx.stop_propagation();
        cx.notify()
    }
    /// The caller repaints: a hint is not an edit and must not close menus.
    pub fn set_hint(&mut self, hint: String) -> bool {
        let changed = self.placeholder != hint;
        if changed {
            self.placeholder = hint.into()
        }
        changed
    }
    pub fn token(&self) -> Option<(usize, String)> {
        if !self.selected_range.is_empty() || self.marked_range.is_some() {
            return None;
        }
        let left = &self.content[..self.cursor_offset()];
        let word = left.split_whitespace().last()?;
        if left.ends_with(word) && (word.starts_with('@') || word.starts_with('/') && left == word)
        {
            Some((left.len() - word.len(), word.into()))
        } else {
            None
        }
    }
    pub fn complete(&mut self, start: usize, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = start..self.cursor_offset();
        self.replace_text_in_range(None, text, w, cx)
    }
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.beside(offset, false);
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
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
        let at = self
            .content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0);
        self.beside(at, true)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn reset(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout.clear();
        self.visual = Default::default();
        self.layout = Default::default();
        self.top = 0;
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        self.is_selecting = false;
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

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let normalized;
        let new_text = if new_text.contains('\r') {
            normalized = new_text.replace("\r\n", "\n").replace('\r', "\n");
            &normalized
        } else {
            new_text
        };
        self.spans.clear();
        self.checkpoint(&range, new_text);
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        self.selection_reversed = false;
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let normalized;
        let new_text = if new_text.contains('\r') {
            normalized = new_text.replace("\r\n", "\n").replace('\r', "\n");
            &normalized
        } else {
            new_text
        };
        self.spans.clear();
        self.checkpoint(&range, new_text);
        self.preferred_col = None;
        self.wheel = 0.;
        self.follow = true;
        self.selection_reversed = false;
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| {
                let index = |offset: usize| {
                    let mut n = 0;
                    for (i, ch) in new_text.char_indices() {
                        if n >= offset {
                            return i;
                        }
                        n += ch.len_utf16()
                    }
                    new_text.len()
                };
                range.start + index(r.start)..range.start + index(r.end)
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());

        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let start = self.range_from_utf16(&range_utf16).start;
        let row = self.last_layout.iter().rev().find(|r| r.start <= start)?;
        let _ = bounds;
        Some(Bounds::new(
            point(
                row.origin.x + row.line.x_for_index(start - row.start),
                row.origin.y,
            ),
            size(px(2.), px(LINE)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.index_for_mouse_position(point)))
    }
}
const LIMIT: usize = 6;
fn row_at(lines: &[Range<usize>], pos: usize) -> usize {
    lines.partition_point(|r| r.start <= pos).saturating_sub(1)
}
fn viewport(rows: usize, cursor: usize, top: usize, follow: bool, limit: usize) -> usize {
    let max = rows.saturating_sub(limit);
    if follow {
        top.min(cursor)
            .max((cursor + 1).saturating_sub(limit))
            .min(max)
    } else {
        top.min(max)
    }
}
// All indices are byte offsets in the original UTF-8 prompt. Soft wraps never insert newlines.
fn lines(
    text: &SharedString,
    width: Pixels,
    font: gpui::Font,
    sz: Pixels,
    window: &mut Window,
) -> Vec<Range<usize>> {
    let run = TextRun {
        len: text.len(),
        font,
        color: rgb(0xffffff).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut rows = vec![];
    let mut base = 0;
    if let Ok(shaped) = window.text_system().shape_text(
        text.clone(),
        sz,
        &[run],
        Some((width - px(4.)).max(px(30.))),
        None,
    ) {
        for line in shaped {
            let end = base + line.len();
            let mut start = base;
            for wrap in line.wrap_boundaries() {
                let at = base + line.runs()[wrap.run_ix].glyphs[wrap.glyph_ix].index;
                if at > start && at < end && text.is_char_boundary(at) {
                    rows.push(start..at);
                    start = at;
                }
            }
            rows.push(start..end);
            base = end + 1;
        }
    }
    if rows.is_empty() {
        rows.push(0..text.len())
    }
    rows
}
struct TextElement {
    input: Entity<TextInput>,
}
struct Row {
    start: usize,
    origin: Point<Pixels>,
    line: ShapedLine,
}
struct PrepaintState {
    capacity: usize,
    numbers: Vec<(Point<Pixels>, ShapedLine)>,
    rows: Vec<Row>,
    visual: Rc<Vec<Range<usize>>>,
    layout: CodeLayout,
    top: usize,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    logos: Vec<(links::Logo, Point<Pixels>, gpui::Hitbox)>,
}
impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if self.input.read(cx).code {
            style.size.height = relative(1.).into();
            return (window.request_layout(style, [], cx), ());
        }
        let limit = self.input.read(cx).limit();
        let measure = self.input.read(cx).measure.clone();
        let input = self.input.read(cx);
        let text = links::hide(&input.content, &input.links());
        let face = window.text_style().font();
        let sz = window.text_style().font_size.to_pixels(window.rem_size());
        let height = window.line_height();
        let id = window.request_measured_layout(style, move |known, available, w, _| {
            let width = known.width.unwrap_or_else(|| match available.width {
                gpui::AvailableSpace::Definite(v) => v,
                _ => px(640.),
            });
            let count = measure
                .rows(&text, width, face.clone(), sz, w)
                .len()
                .min(limit);
            size(width, height * count as f32)
        });
        (id, ())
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
        let content = input.content.clone();
        let links = input.links();
        // Asked first: a logo may have to be loaded, which needs the whole app.
        let logos: Vec<_> = links
            .iter()
            .map(|r| links::draft_logo(&content, r, window, cx))
            .collect();
        let input = self.input.read(cx);
        let raw = content.clone();
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();

        let (display_text, text_color) = if content.is_empty() {
            (
                input.placeholder.clone(),
                rgb(crate::look::mix(crate::TEXT, crate::look::RAISED_2, 68)).into(),
            )
        } else {
            (links::hide(&content, &links), style.color)
        };

        let capacity = if input.code {
            (f32::from(bounds.size.height) / f32::from(window.line_height()))
                .floor()
                .max(1.) as usize
        } else {
            input.limit()
        };
        let layout = if input.code {
            input.layout.resolve(
                &display_text,
                ((f32::from(bounds.size.width) - 54.) / 7.84).max(4.) as usize,
            )
        } else {
            CodeLayout::default()
        };
        let visual = if input.code {
            layout.rows.clone()
        } else {
            input.measure.rows(
                &display_text,
                bounds.size.width,
                style.font(),
                style.font_size.to_pixels(window.rem_size()),
                window,
            )
        };
        let active = row_at(&visual, cursor);
        let first = viewport(
            visual.len(),
            active,
            input.top,
            input.follow
                || input.capacity != capacity
                || (!Rc::ptr_eq(&input.visual, &visual) && input.visual != visual),
            capacity,
        );
        let mut state = PrepaintState {
            capacity,
            numbers: vec![],
            rows: vec![],
            selection: vec![],
            logos: vec![],
            cursor: None,
            top: first,
            visual,
            layout,
        };
        for (i, range) in state.visual.iter().enumerate().skip(first).take(capacity) {
            let start = range.start;
            let end = range.end;
            let t = &display_text[range.clone()];
            let run = TextRun {
                len: t.len(),
                font: style.font(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let mut runs = vec![];
            if input.code {
                let mut prev = start;
                let spans = &input.spans;
                let from = spans.partition_point(|(r, _)| r.end <= start);
                for (r, h) in spans[from..].iter().take_while(|(r, _)| r.start < end) {
                    let a = r.start.max(start);
                    let b = r.end.min(end);
                    if a > prev {
                        runs.push(TextRun {
                            len: a - prev,
                            ..run.clone()
                        })
                    }
                    runs.push(TextRun {
                        len: b - a,
                        color: h.color.unwrap_or(run.color),
                        ..run.clone()
                    });
                    prev = b;
                }
                if prev < end {
                    runs.push(TextRun {
                        len: end - prev,
                        ..run.clone()
                    })
                }
            }
            if !input.code && (input.tentative.is_some() || !links.is_empty()) {
                let mut cuts = links::cuts(&raw, &links);
                cuts.extend([start, end]);
                cuts.extend(input.tentative);
                cuts.retain(|c| (start..=end).contains(c));
                cuts.sort_unstable();
                cuts.dedup();
                for part in cuts.windows(2) {
                    let mut color = links::tint(&raw, &links, part[0]).unwrap_or(run.color);
                    if input.tentative.is_some_and(|from| part[0] >= from) {
                        color.a *= 0.5;
                    }
                    runs.push(TextRun {
                        len: part[1] - part[0],
                        color,
                        ..run.clone()
                    })
                }
            }
            if runs.is_empty() {
                runs.push(run.clone())
            }
            let line = window.text_system().shape_line(
                t.to_owned().into(),
                style.font_size.to_pixels(window.rem_size()),
                &runs,
                None,
            );
            let height = window.line_height();
            let mut origin = point(bounds.left(), bounds.top() + height * (i - first) as f32);
            if input.code {
                if i == active {
                    state.selection.push(fill(
                        Bounds::new(origin, size(bounds.size.width, height)),
                        rgba(0x86defc0c),
                    ))
                }
                if state.layout.numbers[i] > 0 {
                    let s = format!("{:>5}", state.layout.numbers[i]);
                    let n = window.text_system().shape_line(
                        s.clone().into(),
                        px(11.),
                        &[TextRun {
                            len: s.len(),
                            color: rgb(if i == active { 0x86defc } else { 0x707078 }).into(),
                            ..run.clone()
                        }],
                        None,
                    );
                    state.numbers.push((origin, n));
                }
                origin.x += px(46.)
            }
            for (r, logo) in links.iter().zip(&logos) {
                if range.contains(&r.start) {
                    let x = line.x_for_index(r.start - start);
                    let at = point(origin.x + x, origin.y);
                    let spot = links::spot(at, window.line_height());
                    let spot = window.insert_hitbox(spot, gpui::HitboxBehavior::Normal);
                    state.logos.push((logo.clone(), at, spot))
                }
            }
            if let Some(mark) = input.marked_range.as_ref()
                && mark.start < end
                && mark.end > start
            {
                let a = line.x_for_index(mark.start.saturating_sub(start));
                let b = line.x_for_index(mark.end.min(end) - start);
                state.selection.push(fill(
                    Bounds::new(
                        point(origin.x + a, origin.y + height - px(1.)),
                        size((b - a).max(px(1.)), px(1.)),
                    ),
                    rgb(crate::ICE),
                ));
            }
            if i == active {
                let x = line.x_for_index(cursor - start);

                if selected_range.is_empty() {
                    // Between two letters, not on top of one. At the start of
                    // a line nothing comes before: leave more room after it.
                    let back = if cursor == start { 1.5 } else { 0.5 };
                    let at = point(origin.x + x - px(back), origin.y + px(1.));
                    let caret = Bounds::new(at, size(px(1.5), height - px(2.)));
                    state.cursor = Some(fill(caret, rgb(0x86defc)).corner_radii(px(0.75)))
                }
            }
            if !selected_range.is_empty()
                && selected_range.start <= end
                && selected_range.end > start
            {
                let x = line.x_for_index(selected_range.start.saturating_sub(start));
                let y = line.x_for_index(selected_range.end.min(end) - start);
                state.selection.push(fill(
                    Bounds::new(
                        point(origin.x + x, origin.y),
                        size((y - x).max(px(3.)), height),
                    ),
                    rgba(0x86defc4d),
                ))
            }
            state.rows.push(Row {
                start,
                origin,
                line,
            });
        }
        if state.visual.len() > capacity {
            let height = bounds.size.height * capacity as f32 / state.visual.len() as f32;
            let y = bounds.top() + bounds.size.height * first as f32 / state.visual.len() as f32;
            state.selection.push(fill(
                Bounds::new(point(bounds.right() - px(2.), y), size(px(2.), height)),
                rgba(0xffffff44),
            ));
        }
        state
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
            window.paint_quad(quad)
        }
        for (pt, n) in &prepaint.numbers {
            let _ = n.paint(*pt, window.line_height(), window, cx);
        }
        for row in &prepaint.rows {
            let _ = row.line.paint(row.origin, window.line_height(), window, cx);
        }
        let height = window.line_height();
        for (logo, at, spot) in prepaint.logos.drain(..) {
            window.set_cursor_style(CursorStyle::PointingHand, &spot);
            links::paint(&logo, at, height, window, cx);
        }
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.capacity = prepaint.capacity;
            input.last_layout = std::mem::take(&mut prepaint.rows);
            input.visual = std::mem::take(&mut prepaint.visual);
            input.layout = std::mem::take(&mut prepaint.layout);
            input.top = prepaint.top;
            input.follow = false;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|s, _: &LineStart, _, cx| {
                let target = s.visual_edge(false);
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectLineStart, _, cx| {
                let target = s.visual_edge(false);
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &LineEnd, _, cx| {
                let target = s.visual_edge(true);
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectLineEnd, _, cx| {
                let target = s.visual_edge(true);
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &WordLeft, _, cx| {
                let pos = s.cursor_offset();
                let target = word_edge(&s.content, pos, false);
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectWordLeft, _, cx| {
                let pos = s.cursor_offset();
                let target = word_edge(&s.content, pos, false);
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &WordRight, _, cx| {
                let pos = s.cursor_offset();
                let target = word_edge(&s.content, pos, true);
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectWordRight, _, cx| {
                let pos = s.cursor_offset();
                let target = word_edge(&s.content, pos, true);
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &DocumentTop, _, cx| {
                let target = 0;
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectDocumentTop, _, cx| {
                let target = 0;
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &DocumentEnd, _, cx| {
                let target = s.content.len();
                s.move_to(target, cx)
            }))
            .on_action(cx.listener(|s, _: &SelectDocumentEnd, _, cx| {
                let target = s.content.len();
                s.select_to(target, cx)
            }))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(|s, _: &Undo, _, cx| s.restore(false, cx)))
            .on_action(cx.listener(|s, _: &Redo, _, cx| s.restore(true, cx)))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|s, _: &Newline, w, cx| {
                if s.composing() {
                    cx.propagate()
                } else if s.max_lines != 1 {
                    s.replace_text_in_range(None, "\n", w, cx)
                }
            }))
            .on_action(cx.listener(|s, _: &Up, _, cx| s.vertical(-1, false, cx)))
            .on_action(cx.listener(|s, _: &Down, _, cx| s.vertical(1, false, cx)))
            .on_action(cx.listener(|s, _: &SelectUp, _, cx| s.vertical(-1, true, cx)))
            .on_action(cx.listener(|s, _: &SelectDown, _, cx| s.vertical(1, true, cx)))
            .on_scroll_wheel(cx.listener(Self::scroll))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .overflow_hidden()
            .line_height(px(LINE))
            .text_size(px(SIZE))
            .when(self.code, |v| {
                v.size_full()
                    .font_family(crate::ui::mono(cx))
                    .text_size(px(13.))
                    .on_action(cx.listener(|s, _: &crate::SendPrompt, w, cx| {
                        let before = &s.content[..s.selected_range.start];
                        let indent = before
                            .rsplit('\n')
                            .next()
                            .unwrap_or("")
                            .chars()
                            .take_while(|c| matches!(c, ' ' | '\t'))
                            .collect::<String>();
                        s.replace_text_in_range(None, &format!("\n{indent}"), w, cx)
                    }))
                    .on_action(cx.listener(|s, _: &crate::Complete, w, cx| {
                        s.replace_text_in_range(None, "    ", w, cx)
                    }))
            })
            .child(
                div()
                    .w_full()
                    .p(px(4.))
                    .when(self.code, |d| d.h_full())
                    .child(TextElement { input: cx.entity() }),
            )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn create(cx: &mut App) -> Entity<TextInput> {
    draft(cx, "Demander à Unharnessed…", String::new())
}
pub fn draft(cx: &mut App, hint: &'static str, text: String) -> Entity<TextInput> {
    let input = field(cx, hint, text, false);
    input.update(cx, |v, _| v.linked = true);
    input
}
// Search and rename fields scroll instead of displacing the rest of the overlay.
pub fn compact_field(
    cx: &mut App,
    hint: &'static str,
    text: String,
    select: bool,
) -> Entity<TextInput> {
    let input = field(cx, hint, text, select);
    input.update(cx, |v, _| v.max_lines = 1);
    input
}
pub fn field(cx: &mut App, hint: &'static str, text: String, select: bool) -> Entity<TextInput> {
    let end = text.len();
    cx.new(|cx| TextInput {
        code: false,
        capacity: LIMIT,
        max_lines: LIMIT,
        visible_limit: std::cell::Cell::new(LIMIT),
        preferred_col: None,
        measure: Measure::default(),
        spans: vec![],
        undo: vec![],
        redo: vec![],
        last_edit: None,
        focus_handle: cx.focus_handle(),
        content: text.into(),
        placeholder: hint.into(),
        selected_range: (if select { 0 } else { end })..end,
        selection_reversed: false,
        marked_range: None,
        last_layout: vec![],
        visual: Default::default(),
        layout: Default::default(),
        top: 0,
        follow: true,
        wheel: 0.,
        is_selecting: false,
        tentative: None,
        linked: false,
    })
}
pub fn bind(cx: &mut App) {
    #[cfg(not(windows))]
    cx.bind_keys([
        KeyBinding::new("cmd-left", LineStart, Some("TextInput")),
        KeyBinding::new("shift-cmd-left", SelectLineStart, Some("TextInput")),
        KeyBinding::new("cmd-right", LineEnd, Some("TextInput")),
        KeyBinding::new("shift-cmd-right", SelectLineEnd, Some("TextInput")),
        KeyBinding::new("alt-left", WordLeft, Some("TextInput")),
        KeyBinding::new("shift-alt-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("alt-right", WordRight, Some("TextInput")),
        KeyBinding::new("shift-alt-right", SelectWordRight, Some("TextInput")),
        KeyBinding::new("cmd-up", DocumentTop, Some("TextInput")),
        KeyBinding::new("shift-cmd-up", SelectDocumentTop, Some("TextInput")),
        KeyBinding::new("cmd-down", DocumentEnd, Some("TextInput")),
        KeyBinding::new("shift-cmd-down", SelectDocumentEnd, Some("TextInput")),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, None),
    ]);
    #[cfg(windows)]
    cx.bind_keys([
        KeyBinding::new("shift-home", SelectLineStart, Some("TextInput")),
        KeyBinding::new("shift-end", SelectLineEnd, Some("TextInput")),
        KeyBinding::new("ctrl-left", WordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-right", WordRight, Some("TextInput")),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, Some("TextInput")),
        KeyBinding::new("ctrl-home", DocumentTop, Some("TextInput")),
        KeyBinding::new("ctrl-shift-home", SelectDocumentTop, Some("TextInput")),
        KeyBinding::new("ctrl-end", DocumentEnd, Some("TextInput")),
        KeyBinding::new("ctrl-shift-end", SelectDocumentEnd, Some("TextInput")),
        KeyBinding::new("ctrl-y", Redo, None),
    ]);
    cx.bind_keys([
        KeyBinding::new("shift-enter", Newline, None),
        KeyBinding::new("up", Up, None),
        KeyBinding::new("shift-up", SelectUp, None),
        KeyBinding::new("shift-down", SelectDown, None),
        KeyBinding::new("down", Down, None),
        KeyBinding::new("backspace", Backspace, None),
        KeyBinding::new("delete", Delete, None),
        KeyBinding::new("left", Left, None),
        KeyBinding::new("right", Right, None),
        KeyBinding::new("shift-left", SelectLeft, None),
        KeyBinding::new("shift-right", SelectRight, None),
        crate::shortcuts::on("cmd-z", Undo, None),
        crate::shortcuts::on("cmd-shift-z", Redo, None),
        crate::shortcuts::on("cmd-a", SelectAll, None),
        crate::shortcuts::on("cmd-v", Paste, None),
        crate::shortcuts::on("cmd-c", Copy, None),
        crate::shortcuts::on("cmd-x", Cut, None),
        KeyBinding::new("home", Home, None),
        KeyBinding::new("end", End, None),
    ]);
}
impl TextInput {
    pub fn composing(&self) -> bool {
        self.marked_range.is_some()
    }
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.reset();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, row_at, viewport};
    #[test]
    fn soft_breaks() {
        let rows = [0..3, 3..7, 8..8, 9..13];
        assert_eq!(row_at(&rows, 3), 1);
        assert_eq!(row_at(&rows, 7), 1);
        assert_eq!(row_at(&rows, 8), 2);
        assert_eq!(row_at(&rows, 13), 3);
    }
    #[test]
    fn scroll() {
        assert_eq!(viewport(12, 11, 0, true, LIMIT), 6);
        assert_eq!(viewport(12, 11, 2, false, LIMIT), 2);
        assert_eq!(viewport(12, 1, 6, true, LIMIT), 1);
        assert_eq!(viewport(3, 1, 6, false, LIMIT), 0);
    }
}

pub fn code(cx: &mut App, text: String) -> Entity<TextInput> {
    let e = field(cx, "", text, false);
    e.update(cx, |v, cx| {
        v.code = true;
        v.move_to(0, cx)
    });
    e
}
impl TextInput {
    pub fn reload_code(&mut self, text: String, cx: &mut Context<Self>) {
        self.reset();
        self.spans.clear();
        self.content = text.into();
        self.move_to(0, cx);
    }
    pub fn syntax(
        &mut self,
        spans: Vec<(Range<usize>, gpui::HighlightStyle)>,
        cx: &mut Context<Self>,
    ) {
        self.spans = spans;
        cx.notify()
    }
    pub fn position(&self) -> String {
        let pre = &self.content[..self.cursor_offset()];
        format!(
            "Ln {}  Col {}",
            pre.bytes().filter(|b| *b == b'\n').count() + 1,
            pre.rsplit('\n')
                .next()
                .unwrap_or("")
                .graphemes(true)
                .count()
                + 1
        )
    }
}
fn code_lines(text: &str, width: usize, numbers: &mut Vec<usize>) -> Vec<Range<usize>> {
    let mut rows = vec![];
    let mut pos = 0;
    for (i, line) in text.split('\n').enumerate() {
        numbers.push(i + 1);
        let end = pos + line.len();
        let mut start = pos;
        if line.len() > width {
            let mut count = 0;
            for (n, g) in line.grapheme_indices(true) {
                let cells = if g.is_ascii() { 1 } else { 2 };
                if count + cells > width {
                    rows.push(start..pos + n);
                    numbers.push(0);
                    start = pos + n;
                    count = 0
                }
                count += cells;
            }
        }
        rows.push(start..end);
        pos = end + 1;
    }
    rows
}
#[test]
fn code_wrap() {
    let mut n = vec![];
    let rows = code_lines("1234a\n🪐\n", 4, &mut n);
    assert_eq!(rows, [0..4, 4..5, 6..10, 11..11]);
    assert_eq!(n, [1, 0, 2, 3]);
}

#[cfg(test)]
mod polish_tests {
    use super::{CodeLayout, Rc, SharedString, line_range, word_edge, word_range};
    #[test]
    fn boundaries() {
        let s = "🥐 café\n東京 🪐";
        let c = s.find('c').unwrap();
        let e = s.find('\n').unwrap();
        assert_eq!(&s[word_range(s, c)], "café");
        assert_eq!(&s[word_range(s, 0)], "🥐");
        assert_eq!(line_range(s, e), 0..e);
        assert_eq!(&s[line_range(s, e + 1)], "東京 🪐");
        assert_eq!(word_edge(s, e, false), c);
        assert_eq!(word_edge(s, c, true), e);
        assert_eq!(word_range("", 0), 0..0);
    }
    #[test]
    fn cache_exact_text_and_width() {
        let t = SharedString::from("aaaa\nb");
        let a = CodeLayout::default().resolve(&t, 5);
        let b = a.resolve(&t, 5);
        assert!(Rc::ptr_eq(&a.rows, &b.rows));
        let c = b.resolve(&"a\nbbbb".into(), 5);
        assert_eq!(*c.rows, [0..1, 2..6]);
        let d = a.resolve(&t, 3);
        assert_eq!(*d.rows, [0..3, 3..4, 5..6]);
        assert_eq!(*d.numbers, [1, 0, 2]);
    }
}

pub fn comment(cx: &mut App) -> Entity<TextInput> {
    let e = field(
        cx,
        "Commentaire · Entrée pour valider",
        String::new(),
        false,
    );
    e.update(cx, |v, _| v.max_lines = 2);
    e
}
impl TextInput {
    pub fn append_review(&mut self, note: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.marked_range.is_some() || self.content.len() + note.len() + 2 > 256 * 1024 {
            return false;
        }
        let pos = self.content.len();
        let sep = if pos == 0 { "" } else { "\n\n" };
        self.last_edit = None;
        self.selected_range = pos..pos;
        self.replace_text_in_range(None, &format!("{sep}{note}"), w, cx);
        true
    }
}

impl TextInput {
    pub fn jump_line(&mut self, line: usize, cx: &mut Context<Self>) {
        if line == 0 {
            return;
        }
        let pos = if line == 1 {
            0
        } else {
            self.content
                .match_indices('\n')
                .nth(line - 2)
                .map_or(self.content.len(), |(i, _)| i + 1)
        };
        self.move_to(pos, cx)
    }
}

impl TextInput {
    pub fn line_number(&self) -> usize {
        self.content[..self.cursor_offset()]
            .bytes()
            .filter(|&b| b == 10)
            .count()
    }
}

// Reuse the same measured soft breaks for layout, drawing and caret tracking.
// A background conversation never forces the active composer to reflow.
#[derive(Clone)]
struct Wrap {
    text: SharedString,
    width: Pixels,
    font: gpui::Font,
    size: Pixels,
    rows: Rc<Vec<Range<usize>>>,
}
#[derive(Default, Clone)]
struct Measure(Rc<std::cell::RefCell<Option<Wrap>>>);
impl Measure {
    fn rows(
        &self,
        text: &SharedString,
        width: Pixels,
        font: gpui::Font,
        size: Pixels,
        w: &mut Window,
    ) -> Rc<Vec<Range<usize>>> {
        if let Some(c) = self.0.borrow().as_ref()
            && c.width == width
            && c.size == size
            && c.font == font
            && c.text == *text
        {
            return c.rows.clone();
        }
        let rows = Rc::new(lines(text, width, font.clone(), size, w));
        *self.0.borrow_mut() = Some(Wrap {
            text: text.clone(),
            width,
            font,
            size,
            rows: rows.clone(),
        });
        rows
    }
}
pub const LINE: f32 = 22.;
pub const SIZE: f32 = 14.5;
fn row_limit(compact: bool) -> usize {
    if compact { 4 } else { LIMIT }
}
pub fn extra(rows: usize, compact: bool) -> f32 {
    (rows.clamp(1, row_limit(compact)) - 1) as f32 * LINE
}
fn capacity(extra: f32, compact: bool) -> usize {
    ((extra.max(0.) / LINE).round() as usize + 1).min(row_limit(compact))
}
impl TextInput {
    pub fn measure_draft(&self, width: f32, compact: bool, w: &mut Window) -> f32 {
        if self.content.is_empty() {
            return 0.;
        }
        let rows = self.measure.rows(
            &links::hide(&self.content, &self.links()),
            px(width - 38.),
            gpui::font(".SystemUIFont"),
            px(SIZE),
            w,
        );
        extra(rows.len(), compact)
    }
    pub fn fit_draft(&self, extra: f32, compact: bool) {
        self.visible_limit.set(capacity(extra, compact));
    }
    fn limit(&self) -> usize {
        self.visible_limit.get().min(self.max_lines)
    }
}
// On a soft break the next byte belongs to the next row. Do not advance to its first
// character when the user asks for ⌘→ on the preceding line.
fn row_edge(text: &str, rows: &[Range<usize>], pos: usize, end: bool) -> usize {
    let i = row_at(rows, pos);
    let Some(line) = rows
        .get(i)
        .filter(|r| r.start <= pos && pos <= r.end && r.end <= text.len())
    else {
        return pos;
    };
    if !end {
        return line.start;
    }
    if rows.get(i + 1).is_some_and(|r| r.start == line.end) {
        return text
            .get(line.clone())
            .and_then(|s| s.grapheme_indices(true).next_back())
            .map_or(line.start, |(n, _)| line.start + n);
    }
    line.end
}
fn vertical_target(
    text: &str,
    rows: &[Range<usize>],
    pos: usize,
    step: isize,
    preferred: Option<usize>,
) -> Option<(usize, usize)> {
    let i = row_at(rows, pos);
    let r = rows.get(i)?;
    let col = preferred.unwrap_or(text.get(r.start..pos)?.graphemes(true).count());
    let Some(to) = i.checked_add_signed(step).filter(|n| *n < rows.len()) else {
        return Some((if step < 0 { 0 } else { text.len() }, col));
    };
    let line = &rows[to];
    let target = text.get(line.clone())?;
    // The byte at a soft break belongs to the next visual line, not this one.
    let at = target
        .grapheme_indices(true)
        .nth(col)
        .map(|p| p.0)
        .map(|n| line.start + n)
        .unwrap_or_else(|| row_edge(text, rows, line.start, true));
    Some((at, col))
}
#[cfg(test)]
mod composing_tests {
    use super::{capacity, extra, vertical_target, viewport};
    #[test]
    fn grows_then_scrolls() {
        for (compact, max) in [(true, 4), (false, 6)] {
            for n in 1..48 {
                let h = extra(n, compact);
                assert_eq!(capacity(h, compact), n.min(max));
                assert_eq!(viewport(n, n - 1, 0, true, max), n.saturating_sub(max));
            }
        }
        assert_eq!(extra(1, false), 0.);
        assert_eq!(extra(2, true), 22.);
        assert_eq!(extra(1024, false), 110.);
        assert_eq!(extra(1024, true), 66.);
    }
    #[test]
    fn vertical_keeps_column_across_an_empty_line() {
        let t = "abcde\n\n12345";
        let r = [0..5, 6..6, 7..12];
        let (p, col) = vertical_target(t, &r, 4, 1, None).unwrap();
        assert_eq!((p, col), (6, 4));
        assert_eq!(vertical_target(t, &r, p, 1, Some(col)), Some((11, 4)));
        assert_eq!(vertical_target(t, &r, p, -1, Some(col)), Some((4, 4)));
    }
    #[test]
    fn vertical_never_splits_emoji_or_combined_accents() {
        let t = "ab\n👩‍💻e\u{301}x";
        let r = [0..2, 3..t.len()];
        assert_eq!(
            vertical_target(t, &r, 1, 1, None),
            Some((3 + "👩‍💻".len(), 1))
        );
        assert_eq!(vertical_target(t, &r, 2, 1, None), Some((t.len() - 1, 2)));
    }
    #[test]
    fn visual_navigation_preserves_joined_characters_and_blank_lines() {
        let t = "a👩‍💻b\n\né";
        let n = "a👩‍💻".len();
        let r = [0..n, n..n + 1, n + 2..n + 2, n + 3..t.len()];
        assert_eq!(super::row_edge(t, &r, 0, true), 1);
        assert_eq!(super::row_edge(t, &r, n, false), n);
        assert_eq!(super::row_edge(t, &r, n, true), n + 1);
        assert_eq!(super::row_edge(t, &r, n + 2, true), n + 2);
        assert_eq!(super::row_edge(t, &r, t.len(), false), n + 3);
    }
    #[test]
    fn soft_wrap_is_not_a_newline() {
        let t = "abcdefgh";
        let r = [0..2, 2..8];
        assert_eq!(vertical_target(t, &r, 7, -1, None), Some((1, 5)));
        assert_eq!(vertical_target(t, &r, 1, 1, Some(5)), Some((7, 5)));
        assert_eq!(vertical_target(t, &r, 8, 1, None), Some((8, 6)));
    }
}
