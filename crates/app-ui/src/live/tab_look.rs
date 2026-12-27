// SPDX-License-Identifier: MIT
//! Where the parts of a tab go, in pixels.
//!
//! Ported from `src/widgets/helper/NotebookTab.cpp` (`paintEvent`, `getXRect`,
//! `normalTabWidthForHeight`), for the normal and compact tab styles.

use crate::appearance::TabPosition;

/// `NOTEBOOK_TAB_HEIGHT`
const HEIGHT: f32 = 28.0;
const MAX_WIDTH: f32 = 150.0;
/// The text's margin at each end. The C++ does not scale it with a fraction.
const TEXT_OFFSET: f32 = 4.0;

/// The measures of one tab. "Away" is away from the edge that has the indicator line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TabLook {
    /// The full height of the tab, including `inset`.
    pub height: f32,
    /// The background of a tab that isn't selected starts this far from the line's edge.
    pub inset: f32,
    /// The thickness of the indicator line.
    pub line: f32,
    /// How far the title is moved away from the line's edge, within the full tab.
    pub shift: f32,
    /// The side of the square close button.
    pub close_size: f32,
    /// `/appearance/tabStyle` is "Compact".
    compact: bool,
}

impl TabLook {
    pub fn new(selected: bool, scale: f32) -> Self {
        Self {
            height: (HEIGHT * scale).floor(),
            inset: if selected { 0.0 } else { scale.ceil() },
            line: (if selected { 2.0 } else { 1.0 } * scale).ceil(),
            shift: if selected { 1.0 } else { 2.0 },
            close_size: (16.0 * scale).floor(),
            compact: false,
        }
    }

    /// The same tab in the compact style, if `compact`.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// The tab's width for a title `advance` wide.
    pub fn width(&self, advance: f32, has_close: bool, scale: f32) -> f32 {
        let padding = if has_close { 32.0 } else { 16.0 };
        // `getCompactDivider`
        let padding = if self.compact { padding / 1.5 } else { padding };
        let width = (advance + padding * scale).floor();
        // not `clamp`, which panics if rounding ever puts the bounds the other way round
        width.max(self.height).min((MAX_WIDTH * scale).floor())
    }

    /// The left and right margins of the title.
    pub fn text_margins(&self, close_shown: bool) -> (f32, f32) {
        // half the full height, in whole pixels, as the C++ integer division
        let close = if close_shown {
            (self.height / 2.0).floor()
        } else {
            0.0
        };
        (TEXT_OFFSET, TEXT_OFFSET + close)
    }

    /// The top left of the close button, in a tab `width` wide including `inset`.
    pub fn close_origin(
        &self,
        position: TabPosition,
        width: f32,
        selected: bool,
        scale: f32,
    ) -> (f32, f32) {
        let adjust = if position == TabPosition::Top {
            (self.close_size / 3.0).floor()
        } else {
            (self.close_size / 2.0).floor()
        };
        // `getCompactReducer`
        let from_end = if self.compact { 16.0 } else { 20.0 };
        let mut x = width - 1.0 - (from_end * scale).floor();
        let mut y = ((self.height - 1.0) / 2.0).floor() - adjust;
        // the selected tab's button is one pixel nearer to the line
        if selected {
            match position {
                TabPosition::Top => y -= 1.0,
                TabPosition::Bottom => y += 1.0,
                TabPosition::Left => x -= 1.0,
                TabPosition::Right => x += 1.0,
            }
        }
        (x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_at_scale_one() {
        let selected = TabLook::new(true, 1.0);
        assert_eq!(
            (
                selected.height,
                selected.inset,
                selected.line,
                selected.shift
            ),
            (28.0, 0.0, 2.0, 1.0)
        );
        let other = TabLook::new(false, 1.0);
        assert_eq!((other.inset, other.line, other.shift), (1.0, 1.0, 2.0));
    }

    #[test]
    fn width_is_bounded() {
        let look = TabLook::new(true, 1.0);
        assert_eq!(look.width(50.5, false, 1.0), 66.0);
        assert_eq!(look.width(50.5, true, 1.0), 82.0);
        assert_eq!(look.width(2.0, false, 1.0), 28.0);
        assert_eq!(look.width(500.0, true, 1.0), 150.0);
    }

    #[test]
    fn close_button_place() {
        let look = TabLook::new(false, 1.0);
        assert_eq!(
            look.close_origin(TabPosition::Top, 100.0, false, 1.0),
            (79.0, 8.0)
        );
        assert_eq!(
            look.close_origin(TabPosition::Top, 100.0, true, 1.0),
            (79.0, 7.0)
        );
        assert_eq!(look.text_margins(true), (4.0, 18.0));
    }
}
