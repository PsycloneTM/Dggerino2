// SPDX-License-Identifier: MIT
//! Hit testing, copying and selection rectangles of [`MessageLayoutContainer`].

use crate::container::{Line, MessageLayoutContainer};
use crate::element::LayoutElement;
use crate::geometry::{Point, Rect};
use crate::measure::TextMeasurer;
use chat_model::common::CopyMode;
use chat_model::element_flags::MessageElementFlags;
use chat_model::selection::Selection;

impl<P> MessageLayoutContainer<P> {
    /// The element under `p`.
    pub fn element_at(&self, p: Point) -> Option<&LayoutElement<P>> {
        self.elements.iter().find(|e| e.rect.contains(p))
    }

    /// Index into [`Self::elements`] of the element under `p`.
    pub fn element_index_at(&self, p: Point) -> Option<usize> {
        self.elements.iter().position(|e| e.rect.contains(p))
    }

    /// Appends the text of the selection indices `from..to`.
    pub fn add_selection_text(&self, out: &mut String, from: usize, to: usize, mode: CopyMode) {
        let mut index = 0;
        let mut first = true;
        for element in &self.elements {
            if mode != CopyMode::Everything
                && element
                    .flags
                    .intersects(MessageElementFlags::REPLIED_MESSAGE)
            {
                continue;
            }
            if mode == CopyMode::OnlyTextAndEmotes
                && element.flags.intersects(
                    MessageElementFlags::TIMESTAMP
                        | MessageElementFlags::USERNAME
                        | MessageElementFlags::BADGES
                        | MessageElementFlags::CHANNEL_NAME,
                )
            {
                continue;
            }
            let count = element.selection_index_count();
            if first {
                if index + count > from {
                    element.add_copy_text(out, from - index, to.saturating_sub(index));
                    first = false;
                    if index + count >= to {
                        break;
                    }
                }
            } else if index + count >= to {
                element.add_copy_text(out, 0, to.saturating_sub(index));
                break;
            } else {
                element.add_copy_text(out, 0, usize::MAX);
            }
            index += count;
        }
    }

    /// The selection index under `p`.
    pub fn selection_index(&self, p: Point, m: &dyn TextMeasurer) -> usize {
        if self.elements.is_empty() {
            return 0;
        }
        let found = self.lines.iter().position(|l| l.rect.contains(p));
        let (start, end) = match found {
            Some(i) => (
                self.lines[i].start,
                self.lines
                    .get(i + 1)
                    .map_or(self.elements.len(), |l| l.start),
            ),
            None => (
                self.lines.last().map_or(0, |l| l.start),
                self.elements.len(),
            ),
        };
        let mut index = 0;
        for (i, element) in self.elements.iter().take(end).enumerate() {
            if i >= start {
                let margin = if element.trailing_space {
                    self.space_width
                } else {
                    0.0
                };
                if p.x <= element.rect.right() + margin {
                    index += element.mouse_over_index(p, self.scale(), m);
                    break;
                }
            }
            index += element.selection_index_count();
        }
        index
    }

    /// Index of the first character after the timestamp, badges, name and so on.
    pub fn first_message_character_index(&self) -> usize {
        let skipped = MessageElementFlags::REPLIED_MESSAGE
            | MessageElementFlags::TIMESTAMP
            | MessageElementFlags::MODERATOR_TOOLS
            | MessageElementFlags::BADGES
            | MessageElementFlags::USERNAME;
        self.elements
            .iter()
            .take_while(|e| e.flags.intersects(skipped))
            .map(LayoutElement::selection_index_count)
            .sum()
    }

    /// Selection range of the word holding element `hovered`.
    pub fn word_bounds(&self, hovered: usize) -> (usize, usize) {
        let Some(word) = self.elements.get(hovered).map(|e| e.word_id) else {
            return (0, 0);
        };
        let first = self
            .elements
            .iter()
            .position(|e| e.word_id == word)
            .unwrap_or(hovered);
        let start: usize = self.elements[..first]
            .iter()
            .map(LayoutElement::selection_index_count)
            .sum();
        let mut end = start;
        let mut last_has_space = false;
        for e in self.elements[first..]
            .iter()
            .take_while(|e| e.word_id == word)
        {
            end += e.selection_index_count();
            last_has_space = e.trailing_space;
        }
        if last_has_space {
            end = end.saturating_sub(1);
        }
        (start, end)
    }

    /// One past the last selection index.
    pub fn last_character_index(&self) -> usize {
        self.lines.last().map_or(0, |l| l.end_char)
    }

    fn left_right(&self, line: &Line) -> Option<(f64, f64)> {
        let elements = self.elements.get(line.start..line.end)?;
        Some((elements.first()?.rect.x, elements.last()?.rect.right()))
    }

    fn selection_rect(&self, line: &Line, left: f64, right: f64) -> Rect {
        let top = line.rect.y.max(0.0);
        let bottom = self.height().min(line.rect.bottom());
        Rect::new(left, top, right - left, bottom - top)
    }

    // x of selection index `target` on `line`, or the line's right end.
    fn x_on_line(&self, line: &Line, target: usize, m: &dyn TextMeasurer) -> f64 {
        let mut index = line.start_char;
        for e in &self.elements[line.start..line.end] {
            let count = e.selection_index_count();
            if index + count > target {
                return e.x_from_index(target.saturating_sub(index), self.scale(), m);
            }
            index += count;
        }
        self.left_right(line).map_or(0.0, |(_, r)| r)
    }

    /// The rectangles (relative to the message) highlighting `selection` in message
    /// `message_index` (`paintSelection`).
    pub fn selection_rects(
        &self,
        message_index: usize,
        selection: &Selection,
        m: &dyn TextMeasurer,
    ) -> Vec<Rect> {
        let (min, max) = (selection.selection_min, selection.selection_max);
        let mut out = Vec::new();
        if min.message_index > message_index || max.message_index < message_index {
            return out;
        }
        let starts_here = min.message_index == message_index;
        let ends_here = max.message_index == message_index;

        for line in &self.lines {
            let Some((mut left, mut right)) = self.left_right(line) else {
                continue;
            };
            if starts_here {
                if min.char_index >= line.end_char {
                    continue;
                }
                if min.char_index >= line.start_char {
                    // the trailing newline is drawn as a zero-width rectangle
                    left = if min.char_index == line.end_char - 1 {
                        right
                    } else {
                        self.x_on_line(line, min.char_index, m)
                    };
                }
            }
            let last = ends_here && line.end_char >= max.char_index;
            if last {
                right = self.x_on_line(line, max.char_index, m);
            }
            out.push(self.selection_rect(line, left, right.max(left)));
            if last {
                break;
            }
        }
        out
    }
}
