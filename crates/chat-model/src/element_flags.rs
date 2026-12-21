// SPDX-License-Identifier: MIT
//! Which kinds of element a view shows (port of `MessageElementFlag`). Bit positions match C++.

use bitflags::bitflags;

bitflags! {
    /// Flags describing an element and which elements a view wants. Bits equal the C++ enum.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct MessageElementFlags: u64 {
        /// `Misc`
        const MISC = 1 << 0;
        /// `Text`
        const TEXT = 1 << 1;
        /// `Username`
        const USERNAME = 1 << 2;
        /// `Timestamp`
        const TIMESTAMP = 1 << 3;
        /// `EmoteImage`
        const EMOTE_IMAGE = 1 << 4;
        /// `EmoteText`
        const EMOTE_TEXT = 1 << 5;
        /// `Emote`
        const EMOTE = Self::EMOTE_IMAGE.bits() | Self::EMOTE_TEXT.bits();
        /// `TwitchGif`
        const TWITCH_GIF = 1 << 7;
        /// `ChannelPointReward`
        const CHANNEL_POINT_REWARD = 1 << 8;
        /// `ChannelPointRewardImage`
        const CHANNEL_POINT_REWARD_IMAGE = Self::CHANNEL_POINT_REWARD.bits() | Self::EMOTE_IMAGE.bits();
        /// `BitsStatic`
        const BITS_STATIC = 1 << 11;
        /// `BitsAnimated`
        const BITS_ANIMATED = 1 << 12;
        /// Slot 0: Twitch
        /// - Shared Channel indicator badge
        const BADGE_SHARED_CHANNEL = 1 << 37;
        /// Slot 1: Twitch
        /// - Staff badge
        /// - Admin badge
        /// - Global Moderator badge
        const BADGE_GLOBAL_AUTHORITY = 1 << 13;
        /// Slot 2: Twitch
        /// - Predictions badge
        const BADGE_PREDICTIONS = 1 << 14;
        /// Slot 3: Twitch
        /// - VIP badge
        /// - Moderator badge
        /// - Lead Moderator badge
        /// - Broadcaster badge
        const BADGE_CHANNEL_AUTHORITY = 1 << 15;
        /// Slot 4: Twitch
        /// - Subscription badges
        const BADGE_SUBSCRIPTION = 1 << 16;
        /// Slot 5: Twitch
        /// - Turbo badge
        /// - Prime badge
        /// - Bit badges
        /// - Game badges
        const BADGE_VANITY = 1 << 17;
        /// Slot 6: Chatterino
        /// - Chatterino developer badge
        /// - Chatterino contributor badge
        /// - Chatterino donator badge
        /// - Chatterino top donator badge
        /// - Chatterino special pepe badge
        /// - Chatterino gnome badge
        const BADGE_CHATTERINO = 1 << 18;
        /// Slot 7: 7TV
        /// - 7TV Admin
        /// - 7TV Dungeon Mistress
        /// - 7TV Moderator
        /// - 7TV Subscriber
        /// - 7TV Translator
        /// - 7TV Contributor
        const BADGE_SEVEN_TV = 1 << 36;
        /// Slot 8: BetterTTV
        /// - BetterTTV Pro
        const BADGE_BTTV = 1 << 6;
        /// Slot 9: FrankerFaceZ
        /// - FFZ developer badge
        /// - FFZ bot badge
        /// - FFZ donator badge
        const BADGE_FFZ = 1 << 19;
        /// `Badges`
        const BADGES = Self::BADGE_GLOBAL_AUTHORITY.bits() | Self::BADGE_PREDICTIONS.bits() | Self::BADGE_CHANNEL_AUTHORITY.bits() | Self::BADGE_SUBSCRIPTION.bits() | Self::BADGE_VANITY.bits() | Self::BADGE_CHATTERINO.bits() | Self::BADGE_SEVEN_TV.bits() | Self::BADGE_FFZ.bits() | Self::BADGE_SHARED_CHANNEL.bits() | Self::BADGE_BTTV.bits();
        /// `ChannelName`
        const CHANNEL_NAME = 1 << 20;
        /// `BitsAmount`
        const BITS_AMOUNT = 1 << 21;
        /// `ModeratorTools`
        const MODERATOR_TOOLS = 1 << 22;
        /// `EmojiImage`
        const EMOJI_IMAGE = 1 << 23;
        /// `EmojiText`
        const EMOJI_TEXT = 1 << 24;
        /// `EmojiAll`
        const EMOJI_ALL = Self::EMOJI_IMAGE.bits() | Self::EMOJI_TEXT.bits();
        /// `AlwaysShow`
        const ALWAYS_SHOW = 1 << 25;
        /// used in the ChannelView class to make the collapse buttons visible if
        /// needed
        const COLLAPSED = 1 << 26;
        /// A mention of a username that isn't the author of the message
        const MENTION = 1 << 27;
        /// used to check if links should be lowercased
        const LOWERCASE_LINKS = 1 << 29;
        /// for elements of the message reply
        const REPLIED_MESSAGE = 1 << 32;
        /// for the reply button element
        const REPLY_BUTTON = 1 << 33;
        /// The timestamp in the header (i.e. top part of the "Announcement" message)
        const HEADER_TIMESTAMP = 1 << 38;
        /// Applied to all elements of the announcement header
        const ANNOUNCEMENT_HEADER = 1 << 39;
        /// Applied to all elements of subscription and resubscription headers
        const SUBSCRIPTION_HEADER = 1 << 40;
        /// Applied to all elements of watch streak headers
        const WATCH_STREAK_HEADER = 1 << 41;
        /// `Username` but the username comes from Kick
        const KICK_USERNAME = 1 << 50;
        /// Always show the platform badge.
        const PLATFORM_BADGE_ALWAYS = 1 << 51;
        /// Show the platform badge if the selected channel's platform is different
        /// from the message's.
        const PLATFORM_BADGE_IF_UNSELECTED = 1 << 52;
        /// `Username` of a destiny.gg nick whose flair is rainbow-coloured. Drawn
        /// with the static rainbow paint (see `dggRainbowPaint()`), if 7TV paints
        /// are enabled.
        const DGG_RAINBOW_USERNAME = 1 << 53;
        /// Text on a destiny.gg combo line. The layout centres it vertically on
        /// the line (against the combo's emote) instead of sitting on its bottom.
        const DGG_COMBO_TEXT = 1 << 54;
        /// An image that is no element of its own on a destiny.gg combo line: it
        /// is drawn behind the whole line, stretched over it (the blood splatter
        /// behind a completed x10+ combo). It takes no room and can't be hovered
        /// or selected. See `MessageLayoutContainer::addBackgroundImage()`.
        const DGG_COMBO_SPLAT = 1 << 55;
        /// The count, `X` and `C-C-C-COMBO` (or `HITS`) of a destiny.gg combo
        /// line: the part the blood splatter is drawn behind. The combo's emote
        /// and the spacers are not part of it.
        const DGG_COMBO_BODY = 1 << 56;
        /// `Default`
        const DEFAULT = Self::TIMESTAMP.bits() | Self::BADGES.bits() | Self::USERNAME.bits() | Self::BITS_STATIC.bits() | Self::EMOTE_IMAGE.bits() | Self::BITS_AMOUNT.bits() | Self::TEXT.bits() | Self::ALWAYS_SHOW.bits();
    }
}
