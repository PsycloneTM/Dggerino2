// SPDX-License-Identifier: MIT
//! The text of emote overlays (CSS `::before` / `::after`), drawn with `cosmic-text`.
//!
//! C++ draws it with `QFont` and `QPainter` (`src/messages/SpriteSheet.cpp`, `overlayFont` and
//! `drawOverlay`). The overlays are composed into the emote's frames on the image threads, where
//! GPUI's text system can't be reached, so this has its own font system.

use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use chat_images::{OverlayFont, OverlayTextRenderer, TextCanvas, TextMetrics};
use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap,
};

/// The largest font size drawn; the size comes from a stylesheet.
const MAX_PX: f64 = 512.0;

/// The families Qt's default application font is likely to be, the first installed one wins.
const DEFAULT_FAMILIES: [&str; 3] = ["Segoe UI", "Helvetica Neue", "DejaVu Sans"];

/// The weight of normal text.
const NORMAL: u16 = 400;

/// Scanning the installed fonts is slow, so it happens when the first overlay text is drawn.
struct Fonts {
    system: FontSystem,
    cache: SwashCache,
}

impl Fonts {
    fn new() -> Self {
        Self {
            system: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }

    /// The installed spelling of the family `name`.
    fn installed(&self, name: &str) -> Option<String> {
        self.system
            .db()
            .faces()
            .flat_map(|face| face.families.iter())
            .find(|(family, _)| family.eq_ignore_ascii_case(name))
            .map(|(family, _)| family.clone())
    }

    /// `text` on one line.
    fn shape(&mut self, font: &OverlayFont, weight: u16, text: &str) -> Buffer {
        let px = pixel_size(font);
        let named = font.families.iter().find_map(|name| self.installed(name));
        let fallback = if named.is_none() && !font.monospace {
            DEFAULT_FAMILIES
                .iter()
                .find_map(|name| self.installed(name))
        } else {
            None
        };
        let family = match named.as_deref().or(fallback.as_deref()) {
            Some(name) => Family::Name(name),
            None if font.monospace => Family::Monospace,
            None => Family::SansSerif,
        };
        // cosmic-text takes the letter spacing in em
        let spacing = (font.letter_spacing_px / f64::from(px)) as f32;
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(weight))
            .letter_spacing(spacing);
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(px, px * 1.25));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);
        buffer
    }

    /// Draws `text` with its baseline starting at `at`.
    fn draw(
        &mut self,
        font: &OverlayFont,
        weight: u16,
        text: &str,
        color: [u8; 4],
        canvas: &mut TextCanvas<'_>,
        at: (f64, f64),
    ) {
        let buffer = self.shape(font, weight, text);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((at.0 as f32, at.1 as f32), 1.0);
                let Some(image) = self.cache.get_image(&mut self.system, physical.cache_key) else {
                    continue;
                };
                let left = i64::from(physical.x) + i64::from(image.placement.left);
                let top = i64::from(physical.y) - i64::from(image.placement.top);
                let width = image.placement.width as usize;
                if width == 0 {
                    continue;
                }
                match image.content {
                    // an outline: the coverage times the text colour
                    SwashContent::Mask => {
                        for (i, coverage) in image.data.iter().enumerate() {
                            let alpha = (u32::from(*coverage) * u32::from(color[3]) + 127) / 255;
                            blend(
                                canvas,
                                left + (i % width) as i64,
                                top + (i / width) as i64,
                                [color[0], color[1], color[2], alpha as u8],
                            );
                        }
                    }
                    // a colour emoji keeps its own colours
                    SwashContent::Color => {
                        for (i, pixel) in image.data.as_chunks::<4>().0.iter().enumerate() {
                            blend(
                                canvas,
                                left + (i % width) as i64,
                                top + (i / width) as i64,
                                *pixel,
                            );
                        }
                    }
                    SwashContent::SubpixelMask => {}
                }
            }
        }
        // the cache would otherwise grow with every new size and letter
        self.cache.image_cache.clear();
    }
}

fn pixel_size(font: &OverlayFont) -> f32 {
    font.px.clamp(1.0, MAX_PX) as f32
}

/// Source-over of the straight `color` on the premultiplied pixel at (`x`, `y`).
fn blend(canvas: &mut TextCanvas<'_>, x: i64, y: i64, color: [u8; 4]) {
    let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
        return;
    };
    if x >= canvas.width || y >= canvas.height || color[3] == 0 {
        return;
    }
    let at = (y * canvas.width + x) * 4;
    let Some(pixel) = canvas.data.get_mut(at..at + 4) else {
        return;
    };
    let alpha = u32::from(color[3]);
    let source = [color[0], color[1], color[2], 255];
    for (d, s) in pixel.iter_mut().zip(source) {
        let out = u32::from(s) * alpha + u32::from(*d) * (255 - alpha);
        *d = ((out + 127) / 255).min(255) as u8;
    }
}

/// Loads the fonts for [`mask`] on a thread of its own.
static NAME_FONTS: LazyLock<Arc<OnceLock<Mutex<Fonts>>>> = LazyLock::new(|| {
    let fonts = Arc::new(OnceLock::new());
    let loaded = fonts.clone();
    let load = move || {
        // nobody else sets it
        let _ = loaded.set(Mutex::new(Fonts::new()));
    };
    let thread = std::thread::Builder::new().name("name-fonts".to_owned());
    if let Err(error) = thread.spawn(load) {
        tracing::warn!(%error, "could not load the fonts for painted names");
    }
    fonts
});

/// How much of each pixel of an area `text` covers, row after row. `at` is where its baseline
/// starts. `None` until the fonts are loaded.
pub(crate) fn mask(
    text: &str,
    (family, weight, px): (&str, u16, f64),
    (width, height): (usize, usize),
    at: (f64, f64),
) -> Option<Vec<u8>> {
    let mut fonts = NAME_FONTS
        .get()?
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut data = vec![0; width * height * 4];
    let mut canvas = TextCanvas {
        width,
        height,
        data: &mut data,
    };
    let font = OverlayFont {
        families: vec![family.to_owned()],
        monospace: false,
        px,
        letter_spacing_px: 0.0,
    };
    fonts.draw(&font, weight, text, [255; 4], &mut canvas, at);
    let pixels = data.as_chunks::<4>().0;
    Some(pixels.iter().map(|pixel| pixel[3]).collect())
}

/// The overlay text renderer of the application.
pub(crate) struct OverlayText {
    fonts: Mutex<Option<Fonts>>,
}

impl OverlayText {
    pub(crate) fn new() -> Self {
        Self {
            fonts: Mutex::new(None),
        }
    }

    fn with_fonts<T>(&self, f: impl FnOnce(&mut Fonts) -> T) -> T {
        let mut fonts = self.fonts.lock().unwrap_or_else(PoisonError::into_inner);
        f(fonts.get_or_insert_with(Fonts::new))
    }
}

impl OverlayTextRenderer for OverlayText {
    fn metrics(&self, font: &OverlayFont) -> TextMetrics {
        let px = pixel_size(font);
        self.with_fonts(|fonts| {
            let buffer = fonts.shape(font, NORMAL, "x");
            let glyph = buffer
                .layout_runs()
                .find_map(|run| run.glyphs.first().map(|g| (g.font_id, g.font_weight)));
            let found = glyph.and_then(|(id, weight)| fonts.system.get_font(id, weight));
            let (ascent, descent) = found.map_or((px * 0.8, px * 0.2), |found| {
                let metrics = found.as_swash().metrics(&[]).scale(px);
                (metrics.ascent, metrics.descent.abs())
            });
            TextMetrics {
                height: f64::from(ascent + descent),
                ascent: f64::from(ascent),
            }
        })
    }

    fn advance(&self, font: &OverlayFont, text: &str) -> f64 {
        self.with_fonts(|fonts| {
            fonts
                .shape(font, NORMAL, text)
                .layout_runs()
                .map(|run| f64::from(run.line_w))
                .fold(0.0, f64::max)
        })
    }

    fn draw(
        &self,
        font: &OverlayFont,
        text: &str,
        color: [u8; 4],
        canvas: &mut TextCanvas<'_>,
        x: f64,
        baseline: f64,
    ) {
        self.with_fonts(|fonts| {
            fonts.draw(font, NORMAL, text, color, canvas, (x, baseline));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> OverlayFont {
        OverlayFont {
            families: Vec::new(),
            monospace: false,
            px: 20.0,
            letter_spacing_px: 0.0,
        }
    }

    #[test]
    fn blend_is_premultiplied_and_clipped() {
        let mut data = [0u8; 4];
        let mut canvas = TextCanvas {
            width: 1,
            height: 1,
            data: &mut data,
        };
        blend(&mut canvas, -1, 0, [255, 255, 255, 255]);
        blend(&mut canvas, 1, 0, [255, 255, 255, 255]);
        assert_eq!(canvas.data, [0, 0, 0, 0]);
        blend(&mut canvas, 0, 0, [200, 100, 0, 128]);
        assert_eq!(canvas.data, [100, 50, 0, 128]);
    }

    #[test]
    fn draws_text_when_a_font_is_installed() {
        let renderer = OverlayText::new();
        if renderer.with_fonts(|fonts| fonts.system.db().is_empty()) {
            return;
        }
        let mut data = vec![0u8; 64 * 32 * 4];
        let mut canvas = TextCanvas {
            width: 64,
            height: 32,
            data: &mut data,
        };
        assert!(renderer.advance(&font(), "420") > 0.0);
        assert!(renderer.metrics(&font()).height > 0.0);
        renderer.draw(&font(), "420", [255; 4], &mut canvas, 2.0, 24.0);
        assert!(data.iter().any(|&byte| byte != 0));
    }
}
