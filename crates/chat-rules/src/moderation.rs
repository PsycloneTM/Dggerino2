// SPDX-License-Identifier: MIT
//! Moderation actions. Ported from `src/controllers/moderationactions/*`.

#![allow(missing_docs)]

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::Url;

/// Type of moderation action.
/// Ported from `ModerationAction::Type` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub enum ModerationActionType {
    #[default]
    Ban,
    Delete,
    Timeout,
    Custom,
}

/// A moderation action pattern with display lines and optional icon.
/// Ported from `ModerationAction` in `ModerationAction.hpp/.cpp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModerationAction {
    /// The action pattern (e.g., "/ban {user}", "/timeout {user} 10m").
    pub pattern: String,
    /// Optional icon URL.
    #[serde(default, serialize_with = "serialize_icon")]
    pub icon: Option<String>,

    // Computed fields (not serialized)
    #[serde(skip)]
    line1: String,
    #[serde(skip)]
    line2: String,
    #[serde(skip)]
    action_type: ModerationActionType,
    #[serde(skip)]
    icon_url: Option<Url>,
}

impl ModerationAction {
    /// Creates a new moderation action from a pattern and optional icon URL.
    /// Ported from `ModerationAction(const QString &action, const QUrl &iconPath)`.
    pub fn new(pattern: impl Into<String>, icon: Option<String>) -> Self {
        let pattern = pattern.into();
        let icon_url = icon.as_ref().and_then(|s| Url::parse(s).ok());

        let (action_type, line1, line2) = Self::parse_pattern(&pattern);

        Self {
            pattern,
            icon,
            line1,
            line2,
            action_type,
            icon_url,
        }
    }

    fn parse_pattern(pattern: &str) -> (ModerationActionType, String, String) {
        if let Some(caps) = regex::Regex::new(r"^[./]timeout.* ([0-9]+)([mhdw]?)")
            .ok()
            .and_then(|re| re.captures(pattern))
        {
            // QString::toInt() in Chatterino is a signed 32-bit conversion;
            // an out-of-range value becomes zero rather than accepting an
            // arbitrarily large Rust integer.
            let amount = caps
                .get(1)
                .and_then(|m| m.as_str().parse::<i32>().ok())
                .map(i64::from)
                .unwrap_or(0);
            let unit = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let (line1, line2) = Self::format_duration(amount, unit);
            return (ModerationActionType::Timeout, line1, line2);
        }

        if pattern.starts_with("/ban ") {
            return (ModerationActionType::Ban, String::new(), String::new());
        }

        if pattern.starts_with("/delete ") {
            return (ModerationActionType::Delete, String::new(), String::new());
        }

        let cleaned: String = pattern
            .chars()
            .filter(|character| !matches!(character, '!' | '/' | '.'))
            .collect();
        // Use characters rather than byte offsets: QString::mid(0, 2) in the
        // C++ implementation is character-based, while String::drain(..2)
        // would panic if the first character occupied multiple UTF-8 bytes.
        let mut characters = cleaned.chars();
        let line1 = characters.by_ref().take(2).collect();
        let line2 = characters.take(2).collect();

        (ModerationActionType::Custom, line1, line2)
    }

    fn format_duration(mut amount: i64, unit: &str) -> (String, String) {
        const MINUTE: i64 = 60;
        const HOUR: i64 = 60 * MINUTE;
        const DAY: i64 = 24 * HOUR;
        const WEEK: i64 = 7 * DAY;

        match unit.to_lowercase().as_str() {
            "m" => amount = amount.saturating_mul(MINUTE),
            "h" => amount = amount.saturating_mul(HOUR),
            "d" => amount = amount.saturating_mul(DAY),
            "w" => amount = amount.saturating_mul(WEEK),
            _ => {}
        }

        let (line1, line2) = if amount < MINUTE {
            (amount.to_string(), "s".into())
        } else if amount < HOUR {
            (format!("{}", amount / MINUTE), "m".into())
        } else if amount < DAY {
            (format!("{}", amount / HOUR), "h".into())
        } else if amount < WEEK {
            (format!("{}", amount / DAY), "d".into())
        } else {
            if amount > 2 * WEEK {
                (">2".into(), "w".into())
            } else {
                (format!("{}", amount / WEEK), "w".into())
            }
        };

        (line1, line2)
    }

    pub fn line1(&self) -> &str {
        &self.line1
    }

    pub fn line2(&self) -> &str {
        &self.line2
    }

    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    pub fn action_type(&self) -> ModerationActionType {
        self.action_type
    }

    pub fn icon_url(&self) -> Option<&Url> {
        self.icon_url.as_ref()
    }

    /// Returns whether an icon URL was configured and parsed successfully.
    /// This is intentionally not named `is_image`: Chatterino's method reports
    /// whether its asynchronous image resource has loaded, a state this model
    /// does not own.
    pub fn has_icon_url(&self) -> bool {
        self.icon_url.is_some()
    }
}

fn serialize_icon<S>(icon: &Option<String>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    // C++ serializes the `icon` property as a string even when it is empty.
    serializer.serialize_str(icon.as_deref().unwrap_or(""))
}

#[derive(Deserialize)]
struct SavedModerationAction {
    #[serde(default)]
    pattern: String,
    #[serde(default)]
    icon: Option<String>,
}

impl<'de> Deserialize<'de> for ModerationAction {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let saved = SavedModerationAction::deserialize(deserializer)?;
        // Rebuild all derived fields just as Chatterino's deserializer calls
        // the ModerationAction constructor.
        Ok(Self::new(saved.pattern, saved.icon))
    }
}

impl Default for ModerationAction {
    fn default() -> Self {
        Self::new("", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_moderation_action_ban() {
        let action = ModerationAction::new("/ban {user}", None);
        assert_eq!(action.action_type(), ModerationActionType::Ban);
        assert_eq!(action.pattern(), "/ban {user}");
    }

    #[test]
    fn test_moderation_action_delete() {
        let action = ModerationAction::new("/delete {msgid}", None);
        assert_eq!(action.action_type(), ModerationActionType::Delete);
    }

    #[test]
    fn test_moderation_action_timeout() {
        let action = ModerationAction::new("/timeout {user} 10m", None);
        assert_eq!(action.action_type(), ModerationActionType::Timeout);
        assert_eq!(action.line1(), "10");
        assert_eq!(action.line2(), "m");
    }

    #[test]
    fn test_moderation_action_timeout_hours() {
        let action = ModerationAction::new("/timeout {user} 2h", None);
        assert_eq!(action.line1(), "2");
        assert_eq!(action.line2(), "h");
    }

    #[test]
    fn test_moderation_action_timeout_days() {
        let action = ModerationAction::new("/timeout {user} 3d", None);
        assert_eq!(action.line1(), "3");
        assert_eq!(action.line2(), "d");
    }

    #[test]
    fn test_moderation_action_timeout_weeks() {
        let action = ModerationAction::new("/timeout {user} 1w", None);
        assert_eq!(action.line1(), "1");
        assert_eq!(action.line2(), "w");
    }

    #[test]
    fn test_moderation_action_timeout_seconds() {
        let action = ModerationAction::new("/timeout {user} 30", None);
        assert_eq!(action.line1(), "30");
        assert_eq!(action.line2(), "s");
    }

    #[test]
    fn moderation_timeout_uses_ascii_digits_and_qt_int_range() {
        let unicode_digit = ModerationAction::new("/timeout {user} ١m", None);
        assert_eq!(unicode_digit.action_type(), ModerationActionType::Custom);

        let out_of_range = ModerationAction::new("/timeout {user} 999999999999999999999w", None);
        assert_eq!(out_of_range.action_type(), ModerationActionType::Timeout);
        assert_eq!(out_of_range.line1(), "0");
        assert_eq!(out_of_range.line2(), "s");
    }

    #[test]
    fn test_moderation_action_custom() {
        let action = ModerationAction::new("/customaction {user}", None);
        assert_eq!(action.action_type(), ModerationActionType::Custom);
        assert_eq!(action.line1(), "cu");
        assert_eq!(action.line2(), "st");
    }

    #[test]
    fn custom_action_handles_multibyte_text_without_panicking() {
        let action = ModerationAction::new("éclair", None);
        assert_eq!(action.line1(), "éc");
        assert_eq!(action.line2(), "la");
    }

    #[test]
    fn deserialization_recomputes_derived_action_fields() {
        let action: ModerationAction =
            serde_json::from_str(r#"{"pattern":"/timeout {user} 10m","icon":""}"#).unwrap();
        assert_eq!(action.action_type(), ModerationActionType::Timeout);
        assert_eq!(action.line1(), "10");
        assert_eq!(action.line2(), "m");

        let serialized = serde_json::to_value(&action).unwrap();
        assert_eq!(serialized["icon"], "");
        assert_eq!(serialized["pattern"], "/timeout {user} 10m");
    }
}
