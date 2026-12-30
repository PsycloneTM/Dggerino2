// SPDX-License-Identifier: MIT
//! Fonts for each [`FontStyle`] and the GPUI [`TextMeasurer`].
//!
//! Ported from `src/singletons/Fonts.cpp`; defaults from `src/singletons/Settings.hpp`.

use std::{rc::Rc, sync::Arc};

use chat_layout::TextMeasurer;
use chat_model::font_style::FontStyle;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use cosmic_text::fontdb;
use gpui::{Font, FontFeatures, FontWeight, SharedString, TextRun, WindowTextSystem, font, px};

/// `DEFAULT_FONT_FAMILY`.
pub const DEFAULT_FAMILY: &str = if cfg!(windows) {
    "Segoe UI"
} else if cfg!(target_os = "macos") {
    "Helvetica Neue"
} else {
    "Arial"
};

/// `DEFAULT_FONT_SIZE`, in points.
pub const DEFAULT_SIZE: i32 = if cfg!(windows) {
    10
} else if cfg!(target_os = "macos") {
    16
} else {
    11
};

/// Stands in for Qt's `Monospace` alias, which GPUI does not resolve.
const MONOSPACE: &str = if cfg!(windows) {
    "Consolas"
} else if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};

/// Qt sizes fonts in points; GPUI takes logical pixels (72 per inch on macOS, 96 elsewhere).
pub(crate) const PX_PER_POINT: f32 = if cfg!(target_os = "macos") {
    1.0
} else {
    96.0 / 72.0
};

/// Qt resolves Arial through fontconfig on Linux even when Arial itself is absent.
/// Keep the saved family unchanged while drawing with an installed metric-compatible face.
pub(crate) fn drawing_family(family: &str) -> SharedString {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    if family == "Arial" {
        static ARIAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        return ARIAL
            .get_or_init(|| {
                // Respect distribution and user font aliases, as Qt's fontconfig
                // backend does. The database fallback also works without fc-match.
                if let Some(matched) = fontconfig_family("Arial") {
                    return matched;
                }
                let mut database = fontdb::Database::new();
                database.load_system_fonts();
                let families = [
                    fontdb::Family::Name("Arial"),
                    fontdb::Family::Name("Arimo"),
                    fontdb::Family::Name("Liberation Sans"),
                    fontdb::Family::Name("Nimbus Sans"),
                    fontdb::Family::SansSerif,
                    fontdb::Family::Name("DejaVu Sans"),
                ];
                database
                    .query(&fontdb::Query {
                        families: &families,
                        ..fontdb::Query::default()
                    })
                    .and_then(|id| database.face(id))
                    .and_then(|face| face.families.first())
                    .map_or_else(|| family.to_owned(), |(name, _)| name.clone())
            })
            .clone()
            .into();
    }
    family.to_owned().into()
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn fontconfig_family(family: &str) -> Option<String> {
    let output = std::process::Command::new("fc-match")
        .args(["--format=%{family[0]}", family])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let matched = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!matched.is_empty()).then_some(matched)
}

/// The native controls' font, independent of the message font (`QWidget::font`).
pub(crate) fn control_family() -> SharedString {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        static FAMILY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        FAMILY
            .get_or_init(|| {
                let mut database = fontdb::Database::new();
                database.load_system_fonts();
                // A fontconfig preference can name an absent font (FreeSans on WSL).
                // Pick an installed sans-serif face instead of GPUI's unrelated fallback.
                let families = [
                    fontdb::Family::SansSerif,
                    fontdb::Family::Name("DejaVu Sans"),
                    fontdb::Family::Name("Liberation Sans"),
                    fontdb::Family::Name("Noto Sans"),
                    fontdb::Family::Name("Ubuntu"),
                ];
                let query = fontdb::Query {
                    families: &families,
                    ..fontdb::Query::default()
                };
                database
                    .query(&query)
                    .and_then(|id| database.face(id))
                    .and_then(|face| face.families.first())
                    .map_or_else(|| DEFAULT_FAMILY.to_owned(), |(name, _)| name.clone())
            })
            .clone()
            .into()
    }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        ".SystemUIFont".into()
    }
}

/// Qt's Linux font engine follows fontconfig's LCD order. GPUI's Linux backend
/// otherwise recommends subpixel rendering even when the system uses grayscale.
pub(crate) fn configure_rendering(cx: &mut gpui::App) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let rgba = std::process::Command::new("fc-match")
            .args(["--format=%{rgba}", "sans-serif"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
        cx.set_text_rendering_mode(rendering_mode(rgba.as_deref()));
    }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let _ = cx;
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn rendering_mode(rgba: Option<&str>) -> gpui::TextRenderingMode {
    // FC_RGBA_RGB/BGR/VRGB/VBGR are 1..=4; NONE is 5 and UNKNOWN is 0.
    match rgba {
        Some("1" | "2" | "3" | "4" | "rgb" | "bgr" | "vrgb" | "vbgr") => {
            gpui::TextRenderingMode::Subpixel
        }
        _ => gpui::TextRenderingMode::Grayscale,
    }
}

/// The font settings (`/appearance/currentFont*` and `/appearance/boldScale`).
#[derive(Debug, Clone, PartialEq)]
pub struct FontSettings {
    /// Chat font family.
    pub family: SharedString,
    /// Chat font size in points.
    pub size: i32,
    /// Chat font weight (100 to 900).
    pub weight: i32,
    /// Username boldness on Qt 5's 0 to 99 scale.
    pub bold_scale: f32,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            family: DEFAULT_FAMILY.into(),
            size: DEFAULT_SIZE,
            weight: 400,
            bold_scale: 63.0,
        }
    }
}

/// `getUsernameBoldness`: the closest legacy weight, as an OpenType weight.
fn username_weight(bold_scale: f32) -> i32 {
    const MAP: [(i32, i32); 9] = [
        (0, 100),
        (12, 200),
        (25, 300),
        (50, 400),
        (57, 500),
        (63, 600),
        (75, 700),
        (81, 800),
        (87, 900),
    ];
    // C++ reads the float setting into an `int`.
    let target = bold_scale as i32;
    MAP.iter()
        .min_by_key(|(old, _)| old.abs_diff(target))
        .map_or(500, |&(_, weight)| weight)
}

impl FontSettings {
    /// The font of `style` and its size in logical pixels at `scale`.
    pub fn resolve(&self, style: FontStyle, scale: f32) -> (Font, f32) {
        use FontStyle as S;

        let chat = self.size as f32;
        let points = match style {
            S::ChatSmall => 0.6 * chat,
            S::ChatMediumSmall => 0.8 * chat,
            S::ChatMedium | S::ChatMediumBold | S::ChatMediumItalic | S::TimestampMedium => chat,
            S::ChatLarge => 1.2 * chat,
            S::ChatVeryLarge => 1.4 * chat,
            S::Tiny => 8.0,
            S::UiMedium | S::UiMediumBold | S::UiTabs => 9.0,
        };
        let family: SharedString = match style {
            S::Tiny => MONOSPACE.into(),
            S::UiMedium | S::UiMediumBold | S::UiTabs => DEFAULT_FAMILY.into(),
            _ => self.family.clone(),
        };
        let weight = match style {
            S::ChatMediumBold => username_weight(self.bold_scale),
            S::Tiny | S::UiMedium | S::UiTabs => 400,
            S::UiMediumBold => 700,
            _ => self.weight,
        };

        let mut resolved = font(drawing_family(&family));
        resolved.weight = FontWeight(weight as f32);
        if style == S::ChatMediumItalic {
            resolved.style = gpui::FontStyle::Italic;
        }
        if style == S::TimestampMedium {
            resolved.features = FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]));
        }
        // C++ truncates the scaled point size to an `int`, and Qt draws a whole number of pixels.
        (resolved, ((points * scale).trunc() * PX_PER_POINT).round())
    }
}

/// Measures text with the window's text system, so layout and painting agree.
pub struct GpuiMeasurer {
    system: Rc<WindowTextSystem>,
    settings: FontSettings,
}

impl GpuiMeasurer {
    /// Pass `window.text_system().clone()`; its line cache is trimmed every frame.
    pub fn new(system: Rc<WindowTextSystem>, settings: FontSettings) -> Self {
        Self { system, settings }
    }

    /// Width and line height of `text`.
    fn measure(&self, style: FontStyle, scale: f32, text: &str) -> (f64, f64) {
        let (font, size) = self.settings.resolve(style, scale);
        let run = TextRun {
            len: text.len(),
            font,
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line =
            self.system
                .layout_line(SharedString::from(text.to_owned()), px(size), &[run], None);
        (
            f64::from(f32::from(line.width)),
            f64::from(f32::from(line.ascent) + f32::from(line.descent)),
        )
    }
}

impl TextMeasurer for GpuiMeasurer {
    fn height(&self, style: FontStyle, scale: f32) -> f64 {
        self.measure(style, scale, " ").1
    }

    fn advance(&self, style: FontStyle, scale: f32, text: &str) -> f64 {
        self.measure(style, scale, text).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[test]
    fn text_rendering_follows_fontconfig_lcd_settings() {
        for value in [None, Some(""), Some("0"), Some("5"), Some("none")] {
            assert_eq!(rendering_mode(value), gpui::TextRenderingMode::Grayscale);
        }
        for value in ["1", "2", "3", "4", "rgb", "bgr", "vrgb", "vbgr"] {
            assert_eq!(
                rendering_mode(Some(value)),
                gpui::TextRenderingMode::Subpixel
            );
        }
    }

    #[test]
    fn username_boldness_takes_the_closest_legacy_weight() {
        assert_eq!(username_weight(63.0), 600);
        assert_eq!(username_weight(50.0), 400);
        assert_eq!(username_weight(100.0), 900);
    }

    #[test]
    fn scaled_point_size_is_truncated_before_conversion() {
        let settings = FontSettings {
            size: 11,
            ..FontSettings::default()
        };
        let (_, size) = settings.resolve(FontStyle::ChatSmall, 1.0);
        assert!((size - (6.0 * PX_PER_POINT).round()).abs() < f32::EPSILON);
    }
}
