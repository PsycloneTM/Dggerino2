// SPDX-License-Identifier: MIT
//! Font metrics, supplied by the UI (or by a fake in tests).

use chat_model::font_style::FontStyle;

/// The `QFontMetricsF` calls the layout makes.
pub trait TextMeasurer {
    /// Line height of the font.
    fn height(&self, style: FontStyle, scale: f32) -> f64;

    /// Horizontal advance of `text`.
    fn advance(&self, style: FontStyle, scale: f32, text: &str) -> f64;

    /// Horizontal advance of one character.
    fn char_advance(&self, style: FontStyle, scale: f32, c: char) -> f64 {
        self.advance(style, scale, c.encode_utf8(&mut [0; 4]))
    }
}
