// SPDX-License-Identifier: MIT
//! A placed piece of a message (port of `MessageLayoutElement`, without painting).
//!
//! Character indices are UTF-16 code units, as in the C++.

use crate::geometry::{Point, Rect};
use crate::measure::TextMeasurer;
use chat_model::element_flags::MessageElementFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::Link;

/// How an element takes part in selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementShape {
    /// Selectable per character.
    Text(FontStyle),
    /// One unit: images and icons.
    Image,
    /// The reply curve: always one unit.
    ReplyCurve,
}

/// An element with a size and, once added to a container, a position.
#[derive(Debug, Clone)]
pub struct LayoutElement<P> {
    /// Position and size.
    pub rect: Rect,
    /// Selection behaviour.
    pub shape: ElementShape,
    /// The creating element's flags.
    pub flags: MessageElementFlags,
    /// Click target.
    pub link: Link,
    /// Drawn text (empty for images).
    pub text: String,
    /// What copying an image element yields (already cleaned up).
    pub copy_text: Option<String>,
    /// Whether a space follows.
    pub trailing_space: bool,
    /// Line number.
    pub line: usize,
    /// Groups the pieces of one wrapped word; -1 if unset.
    pub word_id: i32,
    /// Draw with a right-to-left embedding so punctuation stays put.
    pub reversed_neutral: bool,
    /// Index of the message element this came from (for tooltips); `None` for the ellipsis.
    pub source: Option<usize>,
    /// Whatever the renderer needs to draw this.
    pub paint: P,
}

impl<P> LayoutElement<P> {
    /// An unplaced element of the given size.
    pub fn new(
        shape: ElementShape,
        width: f64,
        height: f64,
        flags: MessageElementFlags,
        paint: P,
    ) -> Self {
        Self {
            rect: Rect::new(0.0, 0.0, width, height),
            shape,
            flags,
            link: Link::default(),
            text: String::new(),
            copy_text: None,
            trailing_space: true,
            line: 0,
            word_id: -1,
            reversed_neutral: false,
            source: None,
            paint,
        }
    }

    pub(crate) fn set_position(&mut self, x: f64, y: f64) {
        self.rect.x = x;
        self.rect.y = y;
    }

    /// Number of selectable positions, trailing space included.
    pub fn selection_index_count(&self) -> usize {
        let space = usize::from(self.trailing_space);
        match self.shape {
            ElementShape::Text(_) => self.text.encode_utf16().count() + space,
            ElementShape::Image => 1 + space,
            ElementShape::ReplyCurve => 1,
        }
    }

    /// Appends the selected part, `from..to` in this element's own indices.
    pub fn add_copy_text(&self, out: &mut String, from: usize, to: usize) {
        match self.shape {
            ElementShape::Text(_) => {
                let units: Vec<u16> = self.text.encode_utf16().collect();
                let start = from.min(units.len());
                let end = to.clamp(start, units.len());
                out.push_str(&String::from_utf16_lossy(&units[start..end]));
                if self.trailing_space && to > units.len() {
                    out.push(' ');
                }
            }
            ElementShape::Image => {
                if let Some(copy) = self.copy_text.as_deref().filter(|c| !c.is_empty()) {
                    out.push_str(copy);
                    if self.trailing_space && to >= 2 {
                        out.push(' ');
                    }
                }
            }
            ElementShape::ReplyCurve => {}
        }
    }

    /// The selection index under the pointer.
    pub fn mouse_over_index(&self, p: Point, scale: f32, m: &dyn TextMeasurer) -> usize {
        let ElementShape::Text(style) = self.shape else {
            return if p.x >= self.rect.center_x() {
                self.selection_index_count()
            } else {
                0
            };
        };
        if p.x < self.rect.x {
            return 0;
        }
        let mut x = self.rect.x;
        let mut index = 0;
        for c in self.text.chars() {
            let width = m.char_advance(style, scale, c);
            // past half of a character selects it
            if x + width * 0.5 > p.x {
                return index;
            }
            x += width;
            index += c.len_utf16();
        }
        index
    }

    /// The left edge of selection index `index`.
    pub fn x_from_index(&self, index: usize, scale: f32, m: &dyn TextMeasurer) -> f64 {
        if index == 0 {
            return self.rect.x;
        }
        let ElementShape::Text(style) = self.shape else {
            return self.rect.right();
        };
        if index >= self.text.encode_utf16().count() {
            return self.rect.right();
        }
        let mut x = self.rect.x;
        let mut i = 0;
        for c in self.text.chars() {
            if i >= index {
                break;
            }
            x += m.char_advance(style, scale, c);
            i += c.len_utf16();
        }
        x
    }
}
