// SPDX-License-Identifier: MIT
//! Places elements into wrapped lines (port of `MessageLayoutContainer`).

use crate::element::{ElementShape, LayoutElement};
use crate::geometry::Rect;
use crate::measure::TextMeasurer;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_util::helpers::is_neutral;

const MARGIN_LEFT: f64 = 8.0;
const MARGIN_TOP: f64 = 4.0;
const MARGIN_RIGHT: f64 = 8.0;
const MARGIN_BOTTOM: f64 = 4.0;
const COMPACT_EMOTES_OFFSET: f64 = 4.0;
/// Target width matching Twitch's desktop chat.
const ASCII_ART_WIDTH: f64 = 300.0;
const FAR: f64 = 100_000.0;

/// The settings the container reads.
#[derive(Debug, Clone, Copy)]
pub struct LayoutConfig {
    /// Lines kept of a collapsed message; 0 or less never collapses.
    pub max_collapsed_lines: i32,
    /// Let adjacent emotes touch.
    pub remove_spaces_between_emotes: bool,
}

/// Arguments of one layout pass.
#[derive(Debug, Clone, Copy)]
pub struct LayoutParams {
    /// Available width.
    pub width: f64,
    /// UI scale.
    pub scale: f32,
    /// Image scale.
    pub image_scale: f32,
    /// The message's flags.
    pub flags: MessageFlags,
    /// Settings.
    pub config: LayoutConfig,
}

/// The reading direction of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDirection {
    /// No word has decided it yet.
    Neutral,
    /// Right to left.
    Rtl,
    /// Left to right.
    Ltr,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) start_char: usize,
    pub(crate) end_char: usize,
    pub(crate) rect: Rect,
}

/// Where the element being positioned follows from.
#[derive(Debug, Clone, Copy)]
enum Prev {
    /// A new element, following the last one.
    Appending,
    /// First element of a right-to-left reorder.
    None,
    /// Reorder: follows this element.
    Index(usize),
}

/// A message's elements, wrapped into lines.
#[derive(Debug)]
pub struct MessageLayoutContainer<P> {
    params: LayoutParams,
    width: f64,
    height: f64,
    line: usize,
    current_x: f64,
    current_y: f64,
    char_index: usize,
    line_start: usize,
    line_height: f64,
    pub(crate) space_width: f64,
    text_line_height: f64,
    ellipsis_width: f64,
    current_word_id: i32,
    can_add: bool,
    collapsed: bool,
    line_contains_rtl: bool,
    reordered: bool,
    direction: TextDirection,
    background_layers: Vec<(P, f64)>,
    background_rect: Rect,
    pub(crate) elements: Vec<LayoutElement<P>>,
    pub(crate) lines: Vec<Line>,
}

/// `QString::isRightToLeft`: the first strong character is right-to-left. Uses the
/// right-to-left script blocks rather than full Unicode bidi classes.
fn is_right_to_left(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}'))
}

impl<P> MessageLayoutContainer<P> {
    /// Starts an empty layout (`beginLayout`).
    pub fn new(params: LayoutParams, m: &dyn TextMeasurer) -> Self {
        let scale = f64::from(params.scale);
        let margins = (MARGIN_LEFT * scale).trunc() + (MARGIN_RIGHT * scale).trunc();
        let width = if params.flags.contains(MessageFlags::ASCII_ART) {
            params.width.min(ASCII_ART_WIDTH * scale + margins)
        } else {
            params.width
        };
        let style = FontStyle::ChatMedium;
        Self {
            params,
            width,
            height: 0.0,
            line: 0,
            current_x: 0.0,
            current_y: 0.0,
            char_index: 0,
            line_start: 0,
            line_height: 0.0,
            space_width: m.char_advance(style, params.scale, ' '),
            text_line_height: m.height(style, params.scale),
            ellipsis_width: m.advance(style, params.scale, "..."),
            current_word_id: 0,
            can_add: true,
            collapsed: false,
            line_contains_rtl: false,
            reordered: false,
            direction: TextDirection::Neutral,
            background_layers: Vec::new(),
            background_rect: Rect::default(),
            elements: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Finishes the layout. `ellipsis` supplies the paint data of the `...` added to a
    /// collapsed message.
    pub fn end_layout(&mut self, ellipsis: impl FnOnce() -> P) {
        if !self.can_add {
            let mut element = LayoutElement::new(
                ElementShape::Text(FontStyle::ChatMediumBold),
                self.ellipsis_width,
                self.text_line_height,
                MessageElementFlags::COLLAPSED,
                ellipsis(),
            );
            element.text = "...".to_owned();
            if self.direction == TextDirection::Rtl
                && let Some(last) = self.lines.last()
            {
                for e in &mut self.elements[last.start..] {
                    e.rect.x += self.ellipsis_width;
                }
            }
            self.force_add(element);
            self.collapsed = true;
        }

        if !self.at_start_of_line() {
            self.break_line();
        }

        if !self.background_layers.is_empty() {
            self.background_rect = self
                .elements
                .iter()
                .filter(|e| e.flags.intersects(MessageElementFlags::DGG_COMBO_BODY))
                .fold(Rect::default(), |acc, e| acc.united(&e.rect));
        }

        self.height += self.line_height;

        if let Some(first) = self.lines.first_mut() {
            first.rect.height = first.rect.bottom() + FAR;
            first.rect.y = -FAR;
        }
        let (count, chars) = (self.elements.len(), self.char_index);
        if let Some(last) = self.lines.last_mut() {
            last.rect.height = FAR - last.rect.y;
            last.end = count;
            last.end_char = chars;
        }

        if let Some(e) = self.elements.last_mut() {
            e.trailing_space = false;
        }

        if self.reordered {
            self.elements
                .sort_by(|a, b| a.line.cmp(&b.line).then(a.rect.x.total_cmp(&b.rect.x)));
        }
    }

    /// Adds an element, wrapping first if it doesn't fit. Dropped once collapsed.
    pub fn add_element(&mut self, element: LayoutElement<P>) {
        if !self.fits_in_line(element.rect.width) {
            self.break_line();
        }
        self.add_element_no_line_break(element);
    }

    /// Adds an element to the current line even if it doesn't fit.
    pub fn add_element_no_line_break(&mut self, element: LayoutElement<P>) {
        if self.can_add {
            self.force_add(element);
        }
    }

    fn force_add(&mut self, element: LayoutElement<P>) {
        self.elements.push(element);
        self.place(self.elements.len() - 1, Prev::Appending);
    }

    /// Adds an image drawn behind the combo body.
    pub fn add_background_image(&mut self, paint: P, opacity: f64) {
        self.background_layers.push((paint, opacity));
    }

    /// Positions `self.elements[index]` at the cursor and advances it.
    fn place(&mut self, index: usize, prev: Prev) {
        let appending = matches!(prev, Prev::Appending);
        let rtl_adjusting = self.direction == TextDirection::Rtl && !appending;
        let scale = f64::from(self.params.scale);

        let element = &self.elements[index];
        let flags = element.flags;
        let (width, height) = (element.rect.width, element.rect.height);
        let trailing_space = element.trailing_space;
        let rtl_element = is_right_to_left(&element.text);
        if rtl_element {
            self.line_contains_rtl = true;
        }
        // the first non-neutral message word decides the direction
        if appending
            && self.direction == TextDirection::Neutral
            && flags.intersects(MessageElementFlags::TEXT)
            && !flags.intersects(MessageElementFlags::REPLIED_MESSAGE)
        {
            if rtl_element {
                self.direction = TextDirection::Rtl;
            } else if !is_neutral(&element.text) {
                self.direction = TextDirection::Ltr;
            }
        }

        // top margin
        if appending && index == 0 {
            self.current_y = (MARGIN_TOP * scale).trunc();
        }

        let compact = self.is_compact_emote(flags);
        let line_height = if compact {
            height - COMPACT_EMOTES_OFFSET * scale
        } else {
            height
        };
        self.line_height = self.line_height.max(line_height);

        let mut y_offset = 0.0;
        if flags.intersects(MessageElementFlags::CHANNEL_POINT_REWARD)
            && !flags.intersects(MessageElementFlags::EMOTE_IMAGE)
        {
            y_offset -= MARGIN_TOP * scale;
        }

        let previous = match prev {
            Prev::Appending => index.checked_sub(1),
            Prev::None => None,
            Prev::Index(i) => Some(i),
        };
        if self.params.config.remove_spaces_between_emotes
            && flags.intersects(MessageElementFlags::EMOTE_IMAGE)
            && previous.is_some_and(|i| {
                let p = &self.elements[i];
                p.trailing_space
                    && p.line == self.line
                    && p.flags.intersects(MessageElementFlags::EMOTE_IMAGE)
            })
        {
            self.current_x += if rtl_adjusting {
                self.space_width
            } else {
                -self.space_width
            };
        }

        // in a right-to-left pass the cursor is the top right corner
        let x_offset = if rtl_adjusting { -width } else { 0.0 };
        let (x, y) = (
            self.current_x + x_offset,
            self.current_y - height + y_offset,
        );
        let line = self.line;
        let element = &mut self.elements[index];
        element.set_position(x, y);
        element.line = line;

        let space = if trailing_space {
            self.space_width
        } else {
            0.0
        };
        if rtl_adjusting {
            self.current_x -= width + space;
        } else {
            self.current_x += width + space;
        }
    }

    fn is_compact_emote(&self, flags: MessageElementFlags) -> bool {
        !self
            .params
            .flags
            .contains(MessageFlags::DISABLE_COMPACT_EMOTES)
            && flags.intersects(MessageElementFlags::EMOTE_IMAGE)
    }

    /// Ends the current line.
    pub fn break_line(&mut self) {
        let scale = f64::from(self.params.scale);
        if self.line_contains_rtl || self.direction == TextDirection::Rtl {
            if let Some(i) = self
                .elements
                .iter()
                .position(|e| e.flags.intersects(MessageElementFlags::USERNAME))
            {
                self.reorder_rtl(i + 1);
            }
            self.line_contains_rtl = false;
            self.reordered = true;
        }

        let mut x_offset = 0.0;
        if self.params.flags.contains(MessageFlags::CENTERED)
            && let Some(last) = self.elements.last()
        {
            let margins = (MARGIN_LEFT * scale).trunc() + (MARGIN_RIGHT * scale).trunc();
            x_offset = (self.width - margins - last.rect.right()) / 2.0;
        }

        for i in self.line_start..self.elements.len() {
            let flags = self.elements[i].flags;
            let mut y_extra = if self.is_compact_emote(flags) {
                COMPACT_EMOTES_OFFSET / 2.0 * scale
            } else {
                0.0
            };
            let line_height = self.line_height;
            let element = &mut self.elements[i];
            // DGG combo text is centred on the line rather than sitting on its bottom
            if flags.intersects(MessageElementFlags::DGG_COMBO_TEXT) {
                y_extra -= (line_height - element.rect.height).max(0.0) / 2.0;
            }
            element.set_position(
                element.rect.x + x_offset + MARGIN_LEFT * scale,
                element.rect.y + line_height + y_extra,
            );
        }

        if let Some(last) = self.lines.last_mut() {
            last.end = self.line_start;
            last.end_char = self.char_index;
        }
        self.lines.push(Line {
            start: self.line_start,
            end: 0,
            start_char: self.char_index,
            end_char: 0,
            rect: Rect::new(-FAR, self.current_y, 2.0 * FAR, self.line_height),
        });
        self.char_index += self.elements[self.line_start..]
            .iter()
            .map(LayoutElement::selection_index_count)
            .sum::<usize>();
        self.line_start = self.elements.len();

        if self.can_collapse() && self.line_number() + 1 >= self.params.config.max_collapsed_lines {
            self.can_add = false;
            return;
        }

        self.current_x = 0.0;
        self.current_y += self.line_height;
        self.height = self.current_y + (MARGIN_BOTTOM * scale).trunc();
        self.line_height = 0.0;
        self.line += 1;
    }

    fn reorder_rtl(&mut self, first_text: usize) {
        let Some(end) = self.elements.len().checked_sub(1) else {
            return;
        };
        if first_text >= end || self.line_start >= self.elements.len() {
            return;
        }
        let start = self.line_start.max(first_text);
        let rtl = self.direction == TextDirection::Rtl;
        let ltr = self.direction == TextDirection::Ltr;

        let mut order = Vec::new();
        let mut swapped = Vec::new();
        let mut reversing = false;
        for (i, element) in self.elements.iter_mut().enumerate().skip(start) {
            let neutral = is_neutral(&element.text);
            let neutral_or_name = neutral || element.flags.intersects(MessageElementFlags::MENTION);
            if neutral && ((rtl && !reversing) || (ltr && reversing)) {
                element.reversed_neutral = true;
            }
            if (is_right_to_left(&element.text) != rtl && !neutral_or_name)
                || (neutral_or_name && reversing)
            {
                swapped.push(i);
                reversing = true;
            } else {
                order.extend(swapped.drain(..).rev());
                order.push(i);
                reversing = false;
            }
        }
        order.extend(swapped.drain(..).rev());

        self.current_x = if rtl {
            self.elements[end].rect.right()
        } else {
            self.elements[start].rect.x
        };
        let mut prev = Prev::None;
        for i in order {
            if !self.can_add {
                break;
            }
            self.place(i, prev);
            prev = Prev::Index(i);
        }
    }

    fn can_collapse(&self) -> bool {
        self.params.config.max_collapsed_lines > 0
            && self.params.flags.contains(MessageFlags::COLLAPSED)
    }

    fn line_number(&self) -> i32 {
        i32::try_from(self.line).unwrap_or(i32::MAX - 1)
    }

    /// Width left on the current line.
    pub fn remaining_width(&self) -> f64 {
        let scale = f64::from(self.params.scale);
        let ellipsis = if self.line_number() + 1 == self.params.config.max_collapsed_lines {
            self.ellipsis_width
        } else {
            0.0
        };
        self.width
            - (MARGIN_LEFT * scale).trunc()
            - (MARGIN_RIGHT * scale).trunc()
            - ellipsis
            - self.current_x
    }

    /// Whether `width` fits on the current line.
    pub fn fits_in_line(&self, width: f64) -> bool {
        width <= self.remaining_width()
    }

    /// Whether the current line is empty.
    pub fn at_start_of_line(&self) -> bool {
        self.line_start == self.elements.len()
    }

    /// A fresh id for a word split across lines.
    pub fn next_word_id(&mut self) -> i32 {
        let id = self.current_word_id;
        self.current_word_id += 1;
        id
    }

    /// The placed elements.
    pub fn elements(&self) -> &[LayoutElement<P>] {
        &self.elements
    }

    /// Background images with their opacity, bottom first.
    pub fn background_layers(&self) -> &[(P, f64)] {
        &self.background_layers
    }

    /// The area the background images cover.
    pub fn background_rect(&self) -> Rect {
        self.background_rect
    }

    /// Layout width.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// Layout height.
    pub fn height(&self) -> f64 {
        self.height
    }

    /// UI scale.
    pub fn scale(&self) -> f32 {
        self.params.scale
    }

    /// Image scale.
    pub fn image_scale(&self) -> f32 {
        self.params.image_scale
    }

    /// The reading direction.
    pub fn text_direction(&self) -> TextDirection {
        self.direction
    }

    /// Whether lines were cut off.
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }
}
