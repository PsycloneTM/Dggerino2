// SPDX-License-Identifier: MIT
//! Colours for message elements (port of `messages/MessageColor`).
//!
//! `QColor` is replaced by the toolkit-free [`Rgba`]. The Lua `toLua`/`fromLua` helpers are
//! dropped because plugins are out of scope.

/// An 8-bit RGBA colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha (255 is opaque).
    pub a: u8,
}

impl Rgba {
    /// Creates a colour.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// `Theme::normalizeColor`: keeps text readable on the theme's background.
    #[must_use]
    pub fn normalized(self, light_theme: bool) -> Self {
        let [r, g, b] = [self.r, self.g, self.b].map(|c| f32::from(c) / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let mut l = (max + min) / 2.0;
        let s = if delta > 0.0 {
            delta / (1.0 - (2.0 * l - 1.0).abs())
        } else {
            0.0
        };
        // greys have no hue: -1, as in Qt
        let h = if delta <= 0.0 {
            -1.0
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.0) / 6.0
        } else if max == g {
            ((b - r) / delta + 2.0) / 6.0
        } else {
            ((r - g) / delta + 4.0) / 6.0
        };
        let before = l;
        if light_theme {
            l = l.min(0.5);
            if l > 0.4 && h > 0.1 && h < 0.333_33 {
                l -= ((h - 0.1) / (0.3333 - 0.1) * std::f32::consts::PI).sin() * s * 0.4;
            }
        } else {
            l = l.max(0.5);
            if l < 0.6 && h > 0.544_44 && h < 0.833_33 {
                l += ((h - 0.544_44) / (0.8333 - 0.544_44) * std::f32::consts::PI).sin() * s * 0.4;
            }
        }
        if (l - before).abs() < f32::EPSILON {
            return self;
        }
        let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let channel = |offset: f32| {
            let k = (offset + h.max(0.0) * 12.0) % 12.0;
            let value = l - chroma / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
            (value * 255.0).round() as u8
        };
        Self::new(channel(0.0), channel(8.0), channel(4.0), self.a)
    }

    /// Formats as `#AARRGGBB`, like `QColor::name(QColor::HexArgb)`.
    pub fn to_hex_argb(self) -> String {
        format!("#{:02x}{:02x}{:02x}{:02x}", self.a, self.r, self.g, self.b)
    }
}

/// The theme colours a [`MessageColor`] resolves against (`MessageColors` in C++).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MessageColors {
    /// Regular text.
    pub regular_text: Rgba,
    /// System message text.
    pub system_text: Rgba,
    /// Link text.
    pub link_text: Rgba,
}

/// A colour that is either custom or taken from the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MessageColor {
    /// An explicit colour.
    Custom(Rgba),
    /// The theme's regular text colour.
    #[default]
    Text,
    /// The theme's link colour.
    Link,
    /// The theme's system message colour.
    System,
}

impl MessageColor {
    /// Resolves against the theme colours.
    pub fn resolve(&self, colors: &MessageColors) -> Rgba {
        match *self {
            Self::Custom(c) => c,
            Self::Text => colors.regular_text,
            Self::System => colors.system_text,
            Self::Link => colors.link_text,
        }
    }

    /// Debug string, matching C++ `toString` (`#AARRGGBB` or the type name).
    pub fn to_display_string(&self) -> String {
        match self {
            Self::Custom(c) => c.to_hex_argb(),
            Self::Text => "Text".into(),
            Self::System => "System".into(),
            Self::Link => "Link".into(),
        }
    }
}

impl From<Rgba> for MessageColor {
    fn from(c: Rgba) -> Self {
        Self::Custom(c)
    }
}
