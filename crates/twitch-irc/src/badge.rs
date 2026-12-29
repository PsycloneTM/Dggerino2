// SPDX-License-Identifier: MIT
//! Twitch badge name, version and slot. Ported from `src/providers/twitch/TwitchBadge.{hpp,cpp}`;
//! the type itself is in `chat-model`, since messages store it.

use chat_model::element_flags::MessageElementFlags;
use chat_model::message::TwitchBadge;

/// A badge such as `subscriber/18`, with the slot it takes up. Unknown badges are vanity badges.
pub fn twitch_badge(key: impl Into<String>, value: impl Into<String>) -> TwitchBadge {
    let mut badge = TwitchBadge::new(key, value);
    badge.flag = match badge.key.as_str() {
        "staff" | "admin" | "global_mod" => MessageElementFlags::BADGE_GLOBAL_AUTHORITY,
        "predictions" => MessageElementFlags::BADGE_PREDICTIONS,
        "lead_moderator" | "moderator" | "vip" | "broadcaster" => {
            MessageElementFlags::BADGE_CHANNEL_AUTHORITY
        }
        "subscriber" | "founder" => MessageElementFlags::BADGE_SUBSCRIPTION,
        _ => MessageElementFlags::BADGE_VANITY,
    };
    badge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_slots() {
        let flag = |key| twitch_badge(key, "1").flag;
        assert_eq!(flag("staff"), MessageElementFlags::BADGE_GLOBAL_AUTHORITY);
        assert_eq!(flag("predictions"), MessageElementFlags::BADGE_PREDICTIONS);
        assert_eq!(flag("vip"), MessageElementFlags::BADGE_CHANNEL_AUTHORITY);
        assert_eq!(flag("founder"), MessageElementFlags::BADGE_SUBSCRIPTION);
        assert_eq!(flag("glhf-pledge"), MessageElementFlags::BADGE_VANITY);
    }
}
