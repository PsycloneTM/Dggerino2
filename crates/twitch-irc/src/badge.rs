// SPDX-License-Identifier: MIT
//! Twitch badge name and version. Ported from `src/providers/twitch/TwitchBadge.{hpp,cpp}`.

use chat_model::element_flags::MessageElementFlags;

/// A badge from a `badges` tag, such as `subscriber/18`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TwitchBadge {
    /// The badge set, such as `subscriber`.
    pub key: String,
    /// The version in the set, such as `18`.
    pub value: String,
}

impl TwitchBadge {
    /// Creates a badge.
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }

    /// The badge slot this badge takes up. Unknown badges are vanity badges.
    pub fn flag(&self) -> MessageElementFlags {
        match self.key.as_str() {
            "staff" | "admin" | "global_mod" => MessageElementFlags::BADGE_GLOBAL_AUTHORITY,
            "predictions" => MessageElementFlags::BADGE_PREDICTIONS,
            "lead_moderator" | "moderator" | "vip" | "broadcaster" => {
                MessageElementFlags::BADGE_CHANNEL_AUTHORITY
            }
            "subscriber" | "founder" => MessageElementFlags::BADGE_SUBSCRIPTION,
            _ => MessageElementFlags::BADGE_VANITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_slots() {
        let flag = |key| TwitchBadge::new(key, "1").flag();
        assert_eq!(flag("staff"), MessageElementFlags::BADGE_GLOBAL_AUTHORITY);
        assert_eq!(flag("predictions"), MessageElementFlags::BADGE_PREDICTIONS);
        assert_eq!(flag("vip"), MessageElementFlags::BADGE_CHANNEL_AUTHORITY);
        assert_eq!(flag("founder"), MessageElementFlags::BADGE_SUBSCRIPTION);
        assert_eq!(flag("glhf-pledge"), MessageElementFlags::BADGE_VANITY);
    }
}
