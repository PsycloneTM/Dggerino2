// SPDX-License-Identifier: MIT
//! A chat message (port of `messages/Message`).
//!
//! Shared messages are `Arc<Message<Img, Set>>` (the C++ `MessagePtr`). The C++ marks `flags` and
//! `frozen` `mutable` so they can change on a shared, otherwise immutable message; here they are
//! atomics ([`AtomicMessageFlags`], an `AtomicBool`). Everything else is set before sharing.
//!
//! See DEVIATIONS.md for the types that differ from the C++ (`QDateTime`, `QColor`,
//! `ScrollbarHighlight`, the Twitch types, JSON).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use chat_util::debug_count::{self, DebugObject};

use crate::color::Rgba;
use crate::element::MessageElement;
use crate::element_flags::MessageElementFlags;
use crate::flags::MessageFlags;
use crate::message_similarity::SimilarityMessage;
use crate::message_thread::MessageThread;

/// Message flags that can be changed on a shared message.
#[derive(Debug, Default)]
pub struct AtomicMessageFlags(AtomicU64);

impl AtomicMessageFlags {
    /// Creates the flags with an initial value.
    pub fn new(flags: MessageFlags) -> Self {
        Self(AtomicU64::new(flags.bits()))
    }

    /// The current flags.
    pub fn get(&self) -> MessageFlags {
        MessageFlags::from_bits_retain(self.0.load(Ordering::Acquire))
    }

    /// Replaces all flags (`flags = ...` in the C++).
    pub fn set(&self, flags: MessageFlags) {
        self.0.store(flags.bits(), Ordering::Release);
    }

    /// Sets the given flags (`flags.set(...)` in the C++).
    pub fn insert(&self, flags: MessageFlags) {
        self.0.fetch_or(flags.bits(), Ordering::AcqRel);
    }

    /// Clears the given flags.
    pub fn remove(&self, flags: MessageFlags) {
        self.0.fetch_and(!flags.bits(), Ordering::AcqRel);
    }

    /// True if all of `flags` are set (`has`).
    pub fn contains(&self, flags: MessageFlags) -> bool {
        self.get().contains(flags)
    }

    /// True if any of `flags` is set (`hasAny`).
    pub fn intersects(&self, flags: MessageFlags) -> bool {
        self.get().intersects(flags)
    }
}

/// Which platform a message is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MessagePlatform {
    /// Twitch, or unspecified.
    #[default]
    AnyOrTwitch,
    /// Kick.
    Kick,
    /// destiny.gg.
    Dgg,
}

/// Whether and how a message can be replied to (`Message::ReplyStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyStatus {
    /// No reply thread and not replyable (e.g. deleted or too old).
    NotReplyable,
    /// No reply thread, but replyable.
    Replyable,
    /// Part of a reply thread; both message and thread are replyable.
    ReplyableWithThread,
    /// Part of a thread; the thread is replyable but this message is not.
    NotReplyableWithThread,
    /// Part of a thread; neither is replyable (e.g. the thread's root was deleted).
    NotReplyableDueToThread,
}

/// Colour of an announcement (`HelixAnnouncementColor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnnouncementColor {
    /// Blue.
    Blue,
    /// Green.
    Green,
    /// Orange.
    Orange,
    /// Purple.
    Purple,
    /// The executor's chat colour.
    #[default]
    Primary,
}

/// A Twitch badge as in the IRC `badges` tag (`TwitchBadge`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchBadge {
    /// Badge set, e.g. `subscriber`.
    pub key: String,
    /// Badge version, e.g. `18`.
    pub value: String,
    /// The badge slot it takes (the C++ default is `BADGE_VANITY`).
    pub flag: MessageElementFlags,
}

impl TwitchBadge {
    /// A badge in the vanity slot, like the C++ constructor.
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            flag: MessageElementFlags::BADGE_VANITY,
        }
    }
}

/// The user who redeemed a channel point reward.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RewardUser {
    /// Platform id.
    pub id: String,
    /// Login name.
    pub login: String,
    /// Display name.
    pub display_name: String,
}

/// A channel point reward (data of `ChannelPointReward`; the JSON constructor is Twitch code).
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelPointReward<Set> {
    /// Redemption id.
    pub id: String,
    /// Channel id.
    pub channel_id: String,
    /// Reward title.
    pub title: String,
    /// Cost in points.
    pub cost: i32,
    /// Reward image.
    pub image: Set,
    /// The redemption asks for user input.
    pub is_user_input_required: bool,
    /// The reward is a bits reward.
    pub is_bits: bool,
    /// Emote id (celebrations only).
    pub emote_id: String,
    /// Emote name (celebrations only).
    pub emote_name: String,
    /// Who redeemed it.
    pub user: RewardUser,
}

/// A chat message.
#[derive(Debug)]
pub struct Message<Img, Set> {
    /// Flags; may change after sharing.
    pub flags: AtomicMessageFlags,
    /// Message id.
    pub id: String,
    /// Text searched by the search popup.
    pub search_text: String,
    /// The message text.
    pub message_text: String,
    /// Sender login name (used ambiguously in the C++).
    pub login_name: String,
    /// Sender display name.
    pub display_name: String,
    /// Localised sender name.
    pub localized_name: String,
    /// Sender platform id.
    pub user_id: String,
    /// Timed-out user (timeout messages).
    pub timeout_user: String,
    /// Channel the message is from.
    pub channel_name: String,
    /// Username colour; `None` is the C++ invalid `QColor`.
    pub username_color: Option<Rgba>,
    /// Time of the message in milliseconds since the Unix epoch (UTC).
    pub timestamp_ms: i64,
    /// Twitch badges.
    pub twitch_badges: Vec<TwitchBadge>,
    /// Extra data per Twitch badge.
    pub twitch_badge_infos: HashMap<String, String>,
    /// External badges as `provider:badgename`, e.g. `betterttv:pro`.
    pub external_badges: Vec<String>,
    /// Highlight colour.
    pub highlight_color: Option<Rgba>,
    /// The reply thread. Every reply holds one; the root does not.
    pub reply_thread: Option<Arc<MessageThread<Img, Set>>>,
    /// The message replied to.
    pub reply_parent: Option<Arc<Message<Img, Set>>>,
    /// How many times this message was merged (stacked timeouts).
    pub count: u32,
    /// Set to stop further modification (only used for plugins in the C++).
    pub frozen: AtomicBool,
    /// Platform.
    pub platform: MessagePlatform,
    /// The elements.
    pub elements: Vec<MessageElement<Img, Set>>,
    /// Channel point reward.
    pub reward: Option<Arc<ChannelPointReward<Set>>>,
    /// Bits cheered.
    pub bits: u32,
    /// Announcement colour.
    pub announcement_color: AnnouncementColor,
}

impl<Img, Set> Default for Message<Img, Set> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Img, Set> Message<Img, Set> {
    /// An empty message (`count` is 1, like the C++).
    pub fn new() -> Self {
        debug_count::increase(DebugObject::Message);
        Self {
            flags: AtomicMessageFlags::default(),
            id: String::new(),
            search_text: String::new(),
            message_text: String::new(),
            login_name: String::new(),
            display_name: String::new(),
            localized_name: String::new(),
            user_id: String::new(),
            timeout_user: String::new(),
            channel_name: String::new(),
            username_color: None,
            timestamp_ms: 0,
            twitch_badges: Vec::new(),
            twitch_badge_infos: HashMap::new(),
            external_badges: Vec::new(),
            highlight_color: None,
            reply_thread: None,
            reply_parent: None,
            count: 1,
            frozen: AtomicBool::new(false),
            platform: MessagePlatform::AnyOrTwitch,
            elements: Vec::new(),
            reward: None,
            bits: 0,
            announcement_color: AnnouncementColor::Primary,
        }
    }

    /// Marks the message as not modifiable.
    pub fn freeze(&self) {
        self.frozen.store(true, Ordering::Release);
    }

    /// Whether [`Self::freeze`] was called.
    pub fn is_frozen(&self) -> bool {
        self.frozen.load(Ordering::Acquire)
    }

    /// Colour for the scroll bar, if the message is highlighted.
    pub fn scroll_bar_highlight(&self) -> Option<Rgba> {
        if self.flags.contains(MessageFlags::HIGHLIGHTED) {
            self.highlight_color
        } else {
            None
        }
    }

    /// Whether the message can be replied to. `now_ms` is the current time in milliseconds
    /// since the Unix epoch.
    pub fn is_replyable(&self, now_ms: i64) -> ReplyStatus {
        if self.login_name.is_empty() {
            return ReplyStatus::NotReplyable;
        }
        const ONE_DAY_SECS: i64 = 24 * 60 * 60;
        let not_replyable_flags = MessageFlags::SYSTEM
            | MessageFlags::SUBSCRIPTION
            | MessageFlags::TIMEOUT
            | MessageFlags::WHISPER
            | MessageFlags::MODERATION_ACTION
            | MessageFlags::INVALID_REPLY_TARGET;
        // `QDateTime::secsTo` truncates toward zero.
        let too_old = (now_ms - self.timestamp_ms) / 1000 > ONE_DAY_SECS;
        let message_replyable = !(self.flags.intersects(not_replyable_flags) || too_old);

        if let Some(root) = self.reply_thread.as_ref().and_then(|thread| thread.root()) {
            if root.is_replyable(now_ms) == ReplyStatus::NotReplyable {
                // The thread's root must be replyable for any reply to be.
                return ReplyStatus::NotReplyableDueToThread;
            }
            return if message_replyable {
                ReplyStatus::ReplyableWithThread
            } else {
                ReplyStatus::NotReplyableWithThread
            };
        }
        if message_replyable {
            ReplyStatus::Replyable
        } else {
            ReplyStatus::NotReplyable
        }
    }
}

impl<Img: Clone, Set: Clone> Message<Img, Set> {
    /// An identical, non-frozen message independent of this one (`Message::clone`).
    pub fn clone_message(&self) -> Self {
        let mut cloned = Self::new();
        cloned.flags.set(self.flags.get());
        cloned.id.clone_from(&self.id);
        cloned.search_text.clone_from(&self.search_text);
        cloned.message_text.clone_from(&self.message_text);
        cloned.login_name.clone_from(&self.login_name);
        cloned.display_name.clone_from(&self.display_name);
        cloned.localized_name.clone_from(&self.localized_name);
        cloned.user_id.clone_from(&self.user_id);
        cloned.timeout_user.clone_from(&self.timeout_user);
        cloned.channel_name.clone_from(&self.channel_name);
        cloned.username_color = self.username_color;
        cloned.timestamp_ms = self.timestamp_ms;
        cloned.twitch_badges.clone_from(&self.twitch_badges);
        cloned
            .twitch_badge_infos
            .clone_from(&self.twitch_badge_infos);
        cloned.external_badges.clone_from(&self.external_badges);
        cloned.highlight_color = self.highlight_color;
        cloned.reply_thread = self.reply_thread.clone();
        cloned.platform = self.platform;
        cloned.reply_parent = self.reply_parent.clone();
        cloned.count = self.count;
        cloned.reward = self.reward.clone();
        cloned.bits = self.bits;
        cloned.announcement_color = self.announcement_color;
        cloned.elements.clone_from(&self.elements);
        cloned
    }
}

impl<Img, Set> Drop for Message<Img, Set> {
    fn drop(&mut self) {
        debug_count::decrease(DebugObject::Message);
    }
}

impl<Img, Set> SimilarityMessage for Arc<Message<Img, Set>> {
    fn login_name(&self) -> &str {
        &self.login_name
    }

    fn message_text(&self) -> &str {
        &self.message_text
    }

    fn timestamp_ms(&self) -> i64 {
        self.timestamp_ms
    }
}
