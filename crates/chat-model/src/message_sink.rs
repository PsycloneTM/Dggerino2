// SPDX-License-Identifier: MIT
//! The interface of a managed buffer of messages (port of `messages/MessageSink.hpp`,
//! `common/enums/MessageContext.hpp` and `common/TimeoutStackStyle.hpp`).

use std::sync::Arc;

use bitflags::bitflags;

use crate::flags::MessageFlags;
use crate::message::Message;
use crate::message_similarity::SimilarityConfig;

/// Context in which a message is added to a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageContext {
    /// The message is the original.
    Original,
    /// The message repeats one that was already added in a channel.
    Repost,
}

/// How stacked timeouts and clears are merged (`TimeoutStackStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeoutStackStyle {
    /// Stack as far as possible.
    StackHard = 0,
    /// Stack, but not past a message of the timed-out user (the default).
    #[default]
    DontStackBeyondUserMessage = 1,
    /// Never stack.
    DontStack = 2,
}

bitflags! {
    /// Behaviour to exercise when parsing or building messages for a sink.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct MessageSinkTraits: u8 {
        /// Messages with `HIGHLIGHTED` and `SHOW_IN_MENTIONS` go to the global mentions channel.
        const ADD_MENTIONS_TO_GLOBAL_CHANNEL = 1 << 0;
        /// A redemption with an unknown reward is queued in the Twitch channel and the message
        /// replaced later.
        const REQUIRES_KNOWN_CHANNEL_POINT_REWARD = 1 << 1;
        /// Messages from the current user may update the Twitch channel's user state.
        const UPDATE_CURRENT_USER_STATE = 1 << 2;
    }
}

/// Builds the messages that merging timeouts and clears needs, and says how to merge.
///
/// The C++ reads the setting and calls `MessageBuilder` directly. The implementation arrives with
/// the message builders (WP-404).
pub trait ModerationMessages<Img, Set>: Send + Sync {
    /// The configured stacking style.
    fn timeout_stack_style(&self) -> TimeoutStackStyle;

    /// A timeout message for `original` stacked `count` times (the C++ `timeoutMessage`
    /// `MessageBuilder`). The caller then sets timeout user, channel, count and flags.
    fn timeout_message(&self, original: &Message<Img, Set>, count: u32) -> Message<Img, Set>;

    /// A clear-chat message for `original` stacked `count` times (`makeClearChatMessage`).
    /// The caller then sets the flags.
    fn clear_chat_message(&self, original: &Message<Img, Set>, count: u32) -> Message<Img, Set>;
}

/// A managed buffer of messages. Methods take `&self`: implementations are shared and use
/// interior mutability.
pub trait MessageSink<Img, Set> {
    /// Adds a message. `overriding_flags` replaces the sink's own flags where supported.
    fn add_message(
        &self,
        message: Arc<Message<Img, Set>>,
        ctx: MessageContext,
        overriding_flags: Option<MessageFlags>,
    );

    /// Adds a timeout message or merges it into an existing one. `now_ms` is the current time in
    /// milliseconds since the Unix epoch.
    fn add_or_replace_timeout(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64);

    /// Adds a clear-chat message (whole chat) or merges it into an existing one.
    fn add_or_replace_clear_chat(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64);

    /// Flags all messages as `DISABLED`.
    fn disable_all_messages(&self);

    /// Flags `message` as similar to recent ones, per the settings in `cfg`. `current_user` is
    /// the logged-in user's login name.
    fn apply_similarity_filters(
        &self,
        message: &Arc<Message<Img, Set>>,
        cfg: &SimilarityConfig,
        current_user: &str,
    );

    /// Finds a message by id, newest first.
    fn find_message_by_id(&self, id: &str) -> Option<Arc<Message<Img, Set>>>;

    /// Behaviour to exercise when building messages for this sink.
    fn sink_traits(&self) -> MessageSinkTraits;
}
