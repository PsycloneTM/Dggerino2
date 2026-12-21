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
