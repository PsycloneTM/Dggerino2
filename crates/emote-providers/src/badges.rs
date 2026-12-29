// SPDX-License-Identifier: MIT
//! The badges that providers give to users.

use chat_model::element::BadgeVariant;
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::EmotePtr;
use chat_util::badge_registry::HasBadgeId;

/// A badge in a [`chat_util::badge_registry::BadgeRegistry`].
#[derive(Debug)]
pub struct BadgeEmote<Set>(pub EmotePtr<Set>);

impl<Set> Clone for BadgeEmote<Set> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<Set> HasBadgeId for BadgeEmote<Set> {
    fn badge_id(&self) -> &str {
        self.0.id.as_str()
    }
}

/// A badge that does not come from the chat platform.
#[derive(Debug, Clone)]
pub struct ProviderBadge<Set> {
    /// The badge. Its name is `provider:badgename`, such as `betterttv:pro`.
    pub emote: EmotePtr<Set>,
    /// The badge slot, such as [`MessageElementFlags::BADGE_FFZ`].
    pub flag: MessageElementFlags,
    /// How it is drawn.
    pub variant: BadgeVariant,
}
