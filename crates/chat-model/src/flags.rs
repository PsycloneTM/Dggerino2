// SPDX-License-Identifier: MIT
//! Message flags (port of `messages/MessageFlag.hpp`). Bit positions match the C++ enum.

use bitflags::bitflags;

bitflags! {
    /// Per-message flags. Bit values are identical to the C++ `MessageFlag` enum.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct MessageFlags: u64 {
        /// `System`
        const SYSTEM = 1 << 0;
        /// `Timeout`
        const TIMEOUT = 1 << 1;
        /// `Highlighted`
        const HIGHLIGHTED = 1 << 2;
        /// disable notification sound
        const DO_NOT_TRIGGER_NOTIFICATION = 1 << 3;
        /// `Centered`
        const CENTERED = 1 << 4;
        /// `Disabled`
        const DISABLED = 1 << 5;
        /// `DisableCompactEmotes`
        const DISABLE_COMPACT_EMOTES = 1 << 6;
        /// `Collapsed`
        const COLLAPSED = 1 << 7;
        /// `ConnectedMessage`
        const CONNECTED_MESSAGE = 1 << 8;
        /// `DisconnectedMessage`
        const DISCONNECTED_MESSAGE = 1 << 9;
        /// `Untimeout`
        const UNTIMEOUT = 1 << 10;
        /// `PubSub`
        const PUB_SUB = 1 << 11;
        /// `Subscription`
        const SUBSCRIPTION = 1 << 12;
        /// `DoNotLog`
        const DO_NOT_LOG = 1 << 13;
        /// `AutoMod`
        const AUTO_MOD = 1 << 14;
        /// `RecentMessage`
        const RECENT_MESSAGE = 1 << 15;
        /// `Whisper`
        const WHISPER = 1 << 16;
        /// `Debug`
        const DEBUG = 1 << 18;
        /// `Similar`
        const SIMILAR = 1 << 19;
        /// `RedeemedHighlight`
        const REDEEMED_HIGHLIGHT = 1 << 20;
        /// `RedeemedChannelPointReward`
        const REDEEMED_CHANNEL_POINT_REWARD = 1 << 21;
        /// `ShowInMentions`
        const SHOW_IN_MENTIONS = 1 << 22;
        /// `FirstMessage`
        const FIRST_MESSAGE = 1 << 23;
        /// `ReplyMessage`
        const REPLY_MESSAGE = 1 << 24;
        /// `SubscribedThread`
        const SUBSCRIBED_THREAD = 1 << 26;
        /// `CheerMessage`
        const CHEER_MESSAGE = 1 << 27;
        /// `LiveUpdatesAdd`
        const LIVE_UPDATES_ADD = 1 << 28;
        /// `LiveUpdatesRemove`
        const LIVE_UPDATES_REMOVE = 1 << 29;
        /// `LiveUpdatesUpdate`
        const LIVE_UPDATES_UPDATE = 1 << 30;
        /// The header of a message caught by AutoMod containing allow/disallow
        const AUTO_MOD_OFFENDING_MESSAGE_HEADER = 1 << 31;
        /// The message caught by AutoMod containing the user who sent the message & its contents
        const AUTO_MOD_OFFENDING_MESSAGE = 1 << 32;
        /// `LowTrustUsers`
        const LOW_TRUST_USERS = 1 << 33;
        /// The message is sent by a user marked as restricted with Twitch's "Low Trust"/"Suspicious User" feature
        const RESTRICTED_MESSAGE = 1 << 34;
        /// The message is sent by a user marked as monitor with Twitch's "Low Trust"/"Suspicious User" feature
        const MONITORED_MESSAGE = 1 << 35;
        /// The message is an ACTION message (/me)
        const ACTION = 1 << 36;
        /// The message is sent in a different source channel as part of a Shared Chat session
        const SHARED_MESSAGE = 1 << 37;
        /// AutoMod message that showed up due to containing a blocked term in the channel
        const AUTO_MOD_BLOCKED_TERM = 1 << 38;
        /// The message is a full clear chat message (/clear)
        const CLEAR_CHAT = 1 << 39;
        /// The message is built from EventSub
        const EVENT_SUB = 1 << 40;
        /// The message is a moderation action.
        /// Example messages that would count as moderation actions:
        /// - forsen has been banned
        /// - forsen deleted message from forsen
        /// - forsen added "blockedterm" as a blocked term
        /// - Your message is being checked by mods and has not been sent
        const MODERATION_ACTION = 1 << 41;
        /// The message can't be replied to
        /// Examples:
        /// - message was deleted via single channel chat message deletion (IRC: CLEARMSG, EVENTSUB: channel.chat.message_delete)
        /// - message was deleted via chat clear user messages (IRC: CLEARCHAT(user), EVENTSUB: channel.chat.clear_user_messages)
        /// Note: If this message is inside a reply thread, the root must not have the flag either.
        const INVALID_REPLY_TARGET = 1 << 42;
        /// `WatchStreak`
        const WATCH_STREAK = 1 << 43;
        /// `Announcement`
        const ANNOUNCEMENT = 1 << 44;
        /// Notifications that do not yet have special handling/categorization
        const UNCATEGORIZED_NOTIFICATION = 1 << 45;
        /// The message was detected as ASCII art and has its layout width limited to the default web chat width.
        const ASCII_ART = 1 << 46;
        /// destiny.gg events (each has its own built-in highlight)
        const DGG_SUBSCRIPTION = 1 << 47;
        /// A gifted subscription or a mass gift
        const DGG_GIFT = 1 << 48;
        /// `DggDonation`
        const DGG_DONATION = 1 << 49;
        /// `DggSpotlight`
        const DGG_SPOTLIGHT = 1 << 50;
        /// `DggBroadcast`
        const DGG_BROADCAST = 1 << 51;
        /// `DggXPost`
        const DGG_X_POST = 1 << 52;
        /// `DggVestaboard`
        const DGG_VESTABOARD = 1 << 53;
    }
}
