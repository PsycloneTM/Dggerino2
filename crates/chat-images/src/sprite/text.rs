// SPDX-License-Identifier: MIT
//! The text side of sprite overlays, behind a trait so this crate needs no font stack.
//!
//! C++ draws the text of a `::before`/`::after` with `QPainter`/`QFont`. Here the application
//! (`app-ui`, with `cosmic-text`) installs an [`OverlayTextRenderer`] with
//! [`ImageRuntime::set_text_renderer`](crate::ImageRuntime::set_text_renderer). Without one the
//! overlays are still laid out and their shadows drawn, but their text is left out.

use emote_css::SpriteOverlay;

/// The font an overlay asks for (C++ `overlayFont`).
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayFont {
    /// Real family names from the CSS `font-family` list, in order. The generic names (`serif`,
    /// `sans-serif`, `cursive`, `fantasy`) and `monospace` are not in it. When the text has
    /// non-ASCII characters the colour emoji families (`Segoe UI Emoji`, `Apple Color Emoji`,
    /// `Noto Color Emoji`) are appended, like the C++ client does. Empty: the default font.
    pub families: Vec<String>,
    /// The list had `monospace`: prefer a fixed-pitch font.
    pub monospace: bool,
    /// Font size in px (fractional; not rounded like Qt's whole pixel sizes).
    pub px: f64,
    /// Extra space after every character in px.
    pub letter_spacing_px: f64,
}

/// Vertical metrics of a font at its size, in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    /// Ascent plus descent (`QFontMetricsF::height`).
    pub height: f64,
    /// Distance from the top to the baseline.
    pub ascent: f64,
}

/// A premultiplied RGBA8 pixel area that text is drawn on.
#[derive(Debug)]
pub struct TextCanvas<'a> {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height * 4` bytes, row after row, premultiplied. What lies outside is clipped.
    pub data: &'a mut [u8],
}

/// Measures and draws one line of overlay text.
pub trait OverlayTextRenderer: Send + Sync {
    /// The metrics of `font`.
    fn metrics(&self, font: &OverlayFont) -> TextMetrics;

    /// How wide `text` (one line) is, in px, with the letter spacing.
    fn advance(&self, font: &OverlayFont, text: &str) -> f64;

    /// Draws one line of `text`, anti-aliased, source-over, in `color` (r, g, b, a bytes, not
    /// premultiplied), with its pen starting at (`x`, `baseline`) in `canvas` pixels.
    fn draw(
        &self,
        font: &OverlayFont,
        text: &str,
        color: [u8; 4],
        canvas: &mut TextCanvas<'_>,
        x: f64,
        baseline: f64,
    );
}

/// The names of a CSS `font-family` list that are real families; `monospace` is reported
/// separately (C++ `cssFamilies`).
fn css_families(list: &str, monospace: &mut bool) -> Vec<String> {
    let mut out = Vec::new();
    for part in list.split(',') {
        let mut part = part.trim();
        let bytes = part.as_bytes();
        if bytes.len() >= 2
            && (bytes[0] == b'"' || bytes[0] == b'\'')
            && bytes[bytes.len() - 1] == bytes[0]
        {
            part = &part[1..part.len() - 1];
        }
        if part.is_empty() {
            continue;
        }
        let lower = part.to_lowercase();
        match lower.as_str() {
            "monospace" => *monospace = true,
            "serif" | "sans-serif" | "cursive" | "fantasy" => {}
            _ => out.push(part.to_owned()),
        }
    }
    out
}

/// The font of `overlay` (C++ `overlayFont`).
#[must_use]
pub fn overlay_font(overlay: &SpriteOverlay) -> OverlayFont {
    let mut monospace = false;
    let mut families = css_families(&overlay.font_family, &mut monospace);
    if !overlay.text.is_ascii() {
        // an emoji: the families that have colour glyphs
        families
            .extend(["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"].map(str::to_owned));
    }
    OverlayFont {
        families,
        monospace,
        px: if overlay.font_px.is_finite() {
            overlay.font_px.max(1.0)
        } else {
            16.0
        },
        letter_spacing_px: if overlay.letter_spacing_px.is_finite() {
            overlay.letter_spacing_px
        } else {
            0.0
        },
    }
}

/// Breaks `text` at spaces so that no line is wider than `max_width` (a word that is wider stays
/// on a line of its own, as in CSS; C++ `wrapText`).
pub(crate) fn wrap_text(
    renderer: &dyn OverlayTextRenderer,
    font: &OverlayFont,
    text: &str,
    max_width: f64,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && renderer.advance(font, &candidate) > max_width {
            lines.push(std::mem::take(&mut current));
            current = word.to_owned();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}
