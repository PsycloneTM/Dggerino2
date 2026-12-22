// SPDX-License-Identifier: MIT
//! Colour themes (the loading half of `singletons/Theme`).

use chat_model::color::{MessageColors, Rgba};
use serde_json::Value;
use std::collections::HashMap;

/// The themes shipped with the application, by key.
pub const BUILT_IN: [(&str, &str); 4] = [
    (
        "White",
        include_str!("../../../resources/themes/White.json"),
    ),
    (
        "Light",
        include_str!("../../../resources/themes/Light.json"),
    ),
    ("Dark", include_str!("../../../resources/themes/Dark.json")),
    (
        "Black",
        include_str!("../../../resources/themes/Black.json"),
    ),
];

/// The default and fallback theme.
const FALLBACK: &str = include_str!("../../../resources/themes/Dark.json");

/// A loaded theme. Colours are addressed by their dotted path below `colors`, for example
/// `messages.textColors.regular`.
#[derive(Debug, Clone, Default)]
pub struct Theme {
    colors: HashMap<String, Rgba>,
}

impl Theme {
    /// Parses a theme. Colours it lacks, or that are invalid, come from the Dark theme.
    ///
    /// # Errors
    /// If `json` is not JSON.
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        let value: Value = serde_json::from_str(json)?;
        let mut theme = Self::fallback();
        theme.read(&value);
        Ok(theme)
    }

    /// A built-in theme, or the Dark one for an unknown key.
    pub fn built_in(key: &str) -> Self {
        BUILT_IN
            .iter()
            .find(|(name, _)| *name == key)
            .and_then(|(_, json)| Self::parse(json).ok())
            .unwrap_or_else(Self::fallback)
    }

    fn fallback() -> Self {
        let mut theme = Self::default();
        if let Ok(value) = serde_json::from_str::<Value>(FALLBACK) {
            theme.read(&value);
        }
        theme
    }

    fn read(&mut self, root: &Value) {
        if let Some(colors) = root.get("colors") {
            self.read_object(colors, "");
        }
    }

    fn read_object(&mut self, value: &Value, path: &str) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let child_path = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{path}.{key}")
                    };
                    self.read_object(child, &child_path);
                }
            }
            Value::String(text) => {
                if let Some(color) = parse_color(text) {
                    self.colors.insert(path.to_owned(), color);
                }
            }
            _ => {}
        }
    }

    /// The colour at `path`; transparent if no theme defines it.
    pub fn color(&self, path: &str) -> Rgba {
        self.colors.get(path).copied().unwrap_or_default()
    }

    /// The colours message text is resolved against.
    pub fn message_colors(&self) -> MessageColors {
        MessageColors {
            regular_text: self.color("messages.textColors.regular"),
            system_text: self.color("messages.textColors.system"),
            link_text: self.color("messages.textColors.link"),
        }
    }
}

/// `#RGB`, `#RRGGBB`, `#AARRGGBB` or `transparent`.
fn parse_color(text: &str) -> Option<Rgba> {
    if text == "transparent" {
        return Some(Rgba::new(0, 0, 0, 0));
    }
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [a, r, g, b] = value.to_be_bytes();
    match hex.len() {
        // each digit is doubled
        3 => {
            let [_, _, high, low] = value.to_be_bytes();
            Some(Rgba::new(high * 17, (low >> 4) * 17, (low & 0xF) * 17, 255))
        }
        6 => Some(Rgba::new(r, g, b, 255)),
        8 => Some(Rgba::new(r, g, b, a)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_color_forms() {
        assert_eq!(parse_color("#fa0"), Some(Rgba::new(255, 170, 0, 255)));
        assert_eq!(parse_color("#4286f4"), Some(Rgba::new(66, 134, 244, 255)));
        assert_eq!(parse_color("#40ffffff"), Some(Rgba::new(255, 255, 255, 64)));
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn missing_colors_fall_back_to_dark() {
        let parsed = Theme::parse(r##"{"colors":{"accent":"#000000"}}"##);
        let dark = Theme::built_in("Dark");
        assert!(
            parsed.is_ok_and(|t| t.color("accent") == Rgba::new(0, 0, 0, 255)
                && t.message_colors() == dark.message_colors())
        );
    }
}
