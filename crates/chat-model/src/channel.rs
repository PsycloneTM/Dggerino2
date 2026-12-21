// SPDX-License-Identifier: MIT
//! A chat channel: a bounded buffer of messages plus change notifications (port of
//! `common/Channel`).
//!
//! Plan 6.3: a channel offers a read-only snapshot API ([`Channel::message_snapshot`]) and an
//! event stream ([`ChannelEvent`], via [`Channel::subscribe`]). This crate is runtime-free
//! (ADR-005), so the stream is a plain listener list, like [`crate::signal_vector`]. The app layer
//! forwards events to a `broadcast` channel where it wants one. Listeners run on the calling
//! thread after every lock is released.
//!
//! The C++ subclasses (`TwitchChannel`, `DggChannel`, ...) override virtual methods. Here those
//! are the [`ChannelHooks`] trait; a channel without hooks behaves like the C++ base class.
//! See DEVIATIONS.md for what else differs (completion model, logger, system messages, ...).

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::channel_helpers::{add_or_replace_channel_clear, add_or_replace_channel_timeout};
use crate::color::MessageColor;
use crate::element::{ElementKind, LayeredEmote, MessageElement};
use crate::element_flags::MessageElementFlags;
use crate::emote::EmoteMap;
use crate::flags::MessageFlags;
use crate::limited_queue::LimitedQueue;
use crate::message::{Message, MessagePlatform};
use crate::message_similarity::{SimilarityConfig, set_similarity_flags};
use crate::message_sink::{MessageContext, MessageSink, MessageSinkTraits, ModerationMessages};

/// Deepest nesting of message signals (`MAX_RECURSION`). Guards against *trivial* infinite
/// recursion, e.g. a listener that unconditionally adds a message.
const MAX_RECURSION: u8 = 64;

/// How many of the newest messages `upsert_personal_seventv_emotes` searches.
const UPSERT_SEARCH_WINDOW: usize = 5;

/// How many of the newest messages a clear-chat is merged into.
const CLEAR_MERGE_WINDOW: usize = 20;

/// What kind of channel it is (`Channel::Type`). The order matters: Twitch types are
/// `Twitch..TwitchEnd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelType {
    /// May not be backed by a real channel. Messages sent to it are not logged.
    None,
    /// Resolves to another channel's type (see [`crate::indirect_channel::IndirectChannel`]).
    Direct,
    /// Twitch.
    Twitch,
    /// Twitch whispers.
    TwitchWhispers,
    /// Twitch "watching" channel.
    TwitchWatching,
    /// Twitch mentions.
    TwitchMentions,
    /// Twitch live channels.
    TwitchLive,
    /// Twitch AutoMod queue.
    TwitchAutomod,
    /// End marker of the Twitch types; not a real type.
    TwitchEnd,
    /// Kick.
    Kick,
    /// destiny.gg.
    Dgg,
    /// Miscellaneous.
    Misc,
    /// Several channels in one.
    Multi,
}

impl ChannelType {
    /// The name used when the type is saved (`qmagicenumSerializedName`). `None`, `Direct` and
    /// `TwitchEnd` have none (the C++ marks them `FIXME: Remove these (#5703)`).
    pub const fn serialized_name(self) -> Option<&'static str> {
        match self {
            Self::Twitch => Some("twitch"),
            Self::TwitchAutomod => Some("automod"),
            Self::TwitchMentions => Some("mentions"),
            Self::TwitchWatching => Some("watching"),
            Self::TwitchWhispers => Some("whispers"),
            Self::TwitchLive => Some("live"),
            Self::Misc => Some("misc"),
            Self::Kick => Some("kick"),
            Self::Dgg => Some("dgg"),
            Self::Multi => Some("multi"),
            Self::None | Self::Direct | Self::TwitchEnd => None,
        }
    }

    /// The inverse of [`Self::serialized_name`] (case-sensitive).
    pub fn from_serialized_name(name: &str) -> Option<Self> {
        const ALL: [ChannelType; 10] = [
            ChannelType::Twitch,
            ChannelType::TwitchAutomod,
            ChannelType::TwitchMentions,
            ChannelType::TwitchWatching,
            ChannelType::TwitchWhispers,
            ChannelType::TwitchLive,
            ChannelType::Misc,
            ChannelType::Kick,
            ChannelType::Dgg,
            ChannelType::Multi,
        ];
        ALL.into_iter()
            .find(|ty| ty.serialized_name() == Some(name))
    }

    /// `Twitch <= self < TwitchEnd`.
    pub fn is_twitch(self) -> bool {
        self >= Self::Twitch && self < Self::TwitchEnd
    }

    /// Whether this is [`Self::Kick`].
    pub fn is_kick(self) -> bool {
        self == Self::Kick
    }

    /// Whether this is [`Self::Dgg`].
    pub fn is_dgg(self) -> bool {
        self == Self::Dgg
    }

    /// Twitch or Kick.
    pub fn is_twitch_or_kick(self) -> bool {
        self.is_twitch() || self.is_kick()
    }

    /// The platform messages of this channel belong to.
    pub fn message_platform(self) -> MessagePlatform {
        if self.is_kick() {
            MessagePlatform::Kick
        } else if self.is_dgg() {
            MessagePlatform::Dgg
        } else {
            MessagePlatform::AnyOrTwitch
        }
    }
}

/// What changed in a channel. Replaces the six pajlada signals of the C++.
#[derive(Debug)]
pub enum ChannelEvent<Img, Set> {
    /// `messageAppended`: a message was added at the end.
    MessageAppended {
        /// The new message.
        message: Arc<Message<Img, Set>>,
        /// Flags to use instead of the message's own (specific to a type of split).
        overriding_flags: Option<MessageFlags>,
    },
    /// `messagesAddedAtStart`: older messages were added at the start. Only those that fit.
    MessagesAddedAtStart(Vec<Arc<Message<Img, Set>>>),
    /// `messageReplaced`.
    MessageReplaced {
        /// Index of the replaced message.
        index: usize,
        /// The message that was there.
        previous: Arc<Message<Img, Set>>,
        /// The message that is there now.
        replacement: Arc<Message<Img, Set>>,
    },
    /// `filledInMessages`: messages were inserted by time received. Holds every message that was
    /// passed in, including ones that were already present.
    FilledInMessages(Vec<Arc<Message<Img, Set>>>),
    /// `displayNameChanged`. Raised with [`Channel::notify_display_name_changed`].
    DisplayNameChanged,
    /// `messagesCleared`.
    MessagesCleared,
}

/// Identifies a listener, for [`Channel::unsubscribe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChannelSubscription(u64);

type Listener<Img, Set> = Arc<dyn Fn(&ChannelEvent<Img, Set>) + Send + Sync>;

/// Writes messages to disk (the C++ `ChatLogger`).
pub trait ChatLogger<Img, Set>: Send + Sync {
    /// Logs `message`, sent in `channel_name` on `platform` during stream `stream_id` (empty if
    /// not live).
    fn add_message(
        &self,
        channel_name: &str,
        message: &Arc<Message<Img, Set>>,
        platform: &str,
        stream_id: &str,
    );

    /// The channel is gone; close its log file. Only called if something was logged.
    fn close_channel(&self, channel_name: &str, platform: &str);
}

/// What a channel needs to build messages: merged moderation messages (via
/// [`ModerationMessages`]) and system messages. The C++ calls `MessageBuilder` directly; the
/// implementation arrives with the message builders (WP-404).
pub trait ChannelMessages<Img, Set>: ModerationMessages<Img, Set> {
    /// A system message with the given text (`makeSystemMessage`).
    fn system_message(&self, contents: &str) -> Message<Img, Set>;
}

/// The virtual methods subclasses of the C++ `Channel` override. Every method has the base
/// class' behaviour as default.
pub trait ChannelHooks<Img, Set>: Send + Sync {
    /// The name to show; `None` means the channel's name (`getDisplayName`).
    fn display_name(&self) -> Option<String> {
        None
    }

    /// The localised name; `None` means the channel's name (`getLocalizedName`).
    fn localized_name(&self) -> Option<String> {
        None
    }

    /// `canSendMessage`.
    fn can_send_message(&self) -> bool {
        false
    }

    /// Whether the split input is usable (`isWritable`). `ty` is the channel's type.
    fn is_writable(&self, ty: ChannelType) -> bool {
        !matches!(
            ty,
            ChannelType::TwitchMentions | ChannelType::TwitchLive | ChannelType::TwitchAutomod
        )
    }

    /// `sendMessage`.
    fn send_message(&self, _message: &str) {}

    /// `isMod`.
    fn is_mod(&self) -> bool {
        false
    }

    /// `isBroadcaster`.
    fn is_broadcaster(&self) -> bool {
        false
    }

    /// `hasModRights`.
    fn has_mod_rights(&self) -> bool {
        self.is_mod() || self.is_broadcaster()
    }

    /// `hasHighRateLimit`.
    fn has_high_rate_limit(&self) -> bool {
        self.is_mod() || self.is_broadcaster()
    }

    /// `isLive`.
    fn is_live(&self) -> bool {
        false
    }

    /// `isRerun`.
    fn is_rerun(&self) -> bool {
        false
    }

    /// `shouldIgnoreHighlights`. `ty` is the channel's type.
    fn should_ignore_highlights(&self, ty: ChannelType) -> bool {
        matches!(
            ty,
            ChannelType::TwitchAutomod | ChannelType::TwitchMentions | ChannelType::TwitchWhispers
        )
    }

    /// `canReconnect`.
    fn can_reconnect(&self) -> bool {
        false
    }

    /// `reconnect`.
    fn reconnect(&self) {}

    /// Id of the stream that is live, or empty (`getCurrentStreamID`).
    fn current_stream_id(&self) -> String {
        String::new()
    }

    /// `messageRemovedFromStart`: the queue was full and `message` was dropped from the start.
    fn message_removed_from_start(&self, _message: &Arc<Message<Img, Set>>) {}
}

/// The behaviour of the C++ base class.
struct DefaultHooks;

impl<Img, Set> ChannelHooks<Img, Set> for DefaultHooks {}

/// Increments the recursion count for the lifetime of the guard.
struct RecursionGuard<'a>(&'a AtomicU8);

impl<'a> RecursionGuard<'a> {
    /// The C++ increments first and then checks `count < MAX_RECURSION`, so at most
    /// `MAX_RECURSION - 1` calls can be nested.
    fn enter(count: &'a AtomicU8) -> Option<Self> {
        let previous = count.fetch_add(1, Ordering::Relaxed);
        let guard = Self(count);
        // Dropping `guard` undoes the increment.
        (previous + 1 < MAX_RECURSION).then_some(guard)
    }
}

impl Drop for RecursionGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn poison_free<T>(result: Result<T, PoisonError<T>>) -> T {
    result.unwrap_or_else(PoisonError::into_inner)
}

fn days_since_unix_epoch_utc() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs() / 86_400).unwrap_or(0))
}

/// A channel: its messages and who is told when they change.
pub struct Channel<Img, Set> {
    name: String,
    ty: ChannelType,
    platform: String,
    message_platform: MessagePlatform,
    messages: LimitedQueue<Arc<Message<Img, Set>>>,
    hooks: Arc<dyn ChannelHooks<Img, Set>>,
    builder: Arc<dyn ChannelMessages<Img, Set>>,
    logger: Option<Arc<dyn ChatLogger<Img, Set>>>,
    anything_logged: Mutex<bool>,
    recursion_count: AtomicU8,
    listeners: Mutex<Vec<(ChannelSubscription, Listener<Img, Set>)>>,
    next_subscription: AtomicU64,
    last_date_days: AtomicI64,
}

impl<Img, Set> std::fmt::Debug for Channel<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel")
            .field("name", &self.name)
            .field("type", &self.ty)
            .field("messages", &self.messages.len())
            .finish_non_exhaustive()
    }
}

impl<Img, Set> Channel<Img, Set> {
    /// Creates a channel holding at most `scrollback_limit` messages (the C++ reads
    /// `scrollbackSplitLimit`). `builder` creates system and merged moderation messages.
    pub fn new(
        name: impl Into<String>,
        ty: ChannelType,
        scrollback_limit: usize,
        builder: Arc<dyn ChannelMessages<Img, Set>>,
    ) -> Self {
        Self {
            name: name.into(),
            ty,
            platform: if ty.is_twitch() { "twitch" } else { "" }.to_owned(),
            message_platform: ty.message_platform(),
            messages: LimitedQueue::new(scrollback_limit),
            hooks: Arc::new(DefaultHooks),
            builder,
            logger: None,
            anything_logged: Mutex::new(false),
            recursion_count: AtomicU8::new(0),
            listeners: Mutex::new(Vec::new()),
            next_subscription: AtomicU64::new(0),
            last_date_days: AtomicI64::new(days_since_unix_epoch_utc()),
        }
    }

    /// Sets the overrides of the virtual methods (what a C++ subclass does). Call before sharing.
    #[must_use]
    pub fn with_hooks(mut self, hooks: Arc<dyn ChannelHooks<Img, Set>>) -> Self {
        self.hooks = hooks;
        self
    }

    /// Sets where messages are logged. Call before sharing.
    #[must_use]
    pub fn with_logger(mut self, logger: Arc<dyn ChatLogger<Img, Set>>) -> Self {
        self.logger = Some(logger);
        self
    }

    /// Sets the initial [`Self::last_date_days`]. Defaults to today (UTC).
    #[must_use]
    pub fn with_last_date_days(self, days: i64) -> Self {
        self.last_date_days.store(days, Ordering::Relaxed);
        self
    }

    // ---- info ----

    /// The channel's type.
    pub fn channel_type(&self) -> ChannelType {
        self.ty
    }

    /// The channel's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name to show (`getDisplayName`).
    pub fn display_name(&self) -> String {
        self.hooks
            .display_name()
            .unwrap_or_else(|| self.name.clone())
    }

    /// The localised name (`getLocalizedName`).
    pub fn localized_name(&self) -> String {
        self.hooks
            .localized_name()
            .unwrap_or_else(|| self.name.clone())
    }

    /// The platform name used for logging (`"twitch"` for Twitch channels, else empty).
    pub fn platform(&self) -> &str {
        &self.platform
    }

    /// The platform messages in this channel are from (`messagePlatform`).
    pub fn message_platform(&self) -> MessagePlatform {
        self.message_platform
    }

    /// `isTwitchChannel`.
    pub fn is_twitch_channel(&self) -> bool {
        self.ty.is_twitch()
    }

    /// `isKickChannel`.
    pub fn is_kick_channel(&self) -> bool {
        self.ty.is_kick()
    }

    /// `isDggChannel`.
    pub fn is_dgg_channel(&self) -> bool {
        self.ty.is_dgg()
    }

    /// `isTwitchOrKickChannel`.
    pub fn is_twitch_or_kick_channel(&self) -> bool {
        self.ty.is_twitch_or_kick()
    }

    /// Whether the channel has no name (the "empty" channel).
    pub fn is_empty(&self) -> bool {
        self.name.is_empty()
    }

    /// Day of the last date separator shown, as days since the Unix epoch (`lastDate_`). The
    /// view and the recent-messages loader compare and update it.
    pub fn last_date_days(&self) -> i64 {
        self.last_date_days.load(Ordering::Relaxed)
    }

    /// Sets [`Self::last_date_days`].
    pub fn set_last_date_days(&self, days: i64) {
        self.last_date_days.store(days, Ordering::Relaxed);
    }

    // ---- behaviour from the hooks ----

    /// `canSendMessage`.
    pub fn can_send_message(&self) -> bool {
        self.hooks.can_send_message()
    }

    /// Whether the split input will be usable (`isWritable`).
    pub fn is_writable(&self) -> bool {
        self.hooks.is_writable(self.ty)
    }

    /// `sendMessage`.
    pub fn send_message(&self, message: &str) {
        self.hooks.send_message(message);
    }

    /// `isMod`.
    pub fn is_mod(&self) -> bool {
        self.hooks.is_mod()
    }

    /// `isBroadcaster`.
    pub fn is_broadcaster(&self) -> bool {
        self.hooks.is_broadcaster()
    }

    /// `hasModRights`.
    pub fn has_mod_rights(&self) -> bool {
        self.hooks.has_mod_rights()
    }

    /// `hasHighRateLimit`.
    pub fn has_high_rate_limit(&self) -> bool {
        self.hooks.has_high_rate_limit()
    }

    /// `isLive`.
    pub fn is_live(&self) -> bool {
        self.hooks.is_live()
    }

    /// `isRerun`.
    pub fn is_rerun(&self) -> bool {
        self.hooks.is_rerun()
    }

    /// `shouldIgnoreHighlights`.
    pub fn should_ignore_highlights(&self) -> bool {
        self.hooks.should_ignore_highlights(self.ty)
    }

    /// `canReconnect`.
    pub fn can_reconnect(&self) -> bool {
        self.hooks.can_reconnect()
    }

    /// `reconnect`.
    pub fn reconnect(&self) {
        self.hooks.reconnect();
    }

    /// `getCurrentStreamID`.
    pub fn current_stream_id(&self) -> String {
        self.hooks.current_stream_id()
    }

    // ---- events ----

    /// Registers a listener for [`ChannelEvent`]s and returns its id.
    pub fn subscribe(
        &self,
        listener: impl Fn(&ChannelEvent<Img, Set>) + Send + Sync + 'static,
    ) -> ChannelSubscription {
        let id = ChannelSubscription(self.next_subscription.fetch_add(1, Ordering::Relaxed));
        poison_free(self.listeners.lock()).push((id, Arc::new(listener)));
        id
    }

    /// Removes a listener. Returns whether it was registered.
    pub fn unsubscribe(&self, id: ChannelSubscription) -> bool {
        let mut listeners = poison_free(self.listeners.lock());
        let before = listeners.len();
        listeners.retain(|(other, _)| *other != id);
        listeners.len() != before
    }

    /// Tells listeners that [`Self::display_name`] now returns something else. Subclasses call
    /// this (`displayNameChanged.invoke()`).
    pub fn notify_display_name_changed(&self) {
        self.emit(&ChannelEvent::DisplayNameChanged);
    }

    fn emit(&self, event: &ChannelEvent<Img, Set>) {
        // Copy the list so listeners may subscribe or unsubscribe, and no lock is held.
        let listeners: Vec<_> = poison_free(self.listeners.lock())
            .iter()
            .map(|(_, listener)| Arc::clone(listener))
            .collect();
        for listener in listeners {
            listener(event);
        }
    }

    fn enter(&self) -> Option<RecursionGuard<'_>> {
        RecursionGuard::enter(&self.recursion_count)
    }

    // ---- reading messages ----

    /// A copy of all messages, oldest first (`getMessageSnapshot`).
    pub fn message_snapshot(&self) -> Vec<Arc<Message<Img, Set>>> {
        self.messages.snapshot()
    }

    /// A copy of the newest `n` messages, oldest first (`getMessageSnapshot(n)`).
    pub fn message_snapshot_last(&self, n: usize) -> Vec<Arc<Message<Img, Set>>> {
        self.messages.last_n(n)
    }

    /// The message at the bottom (`getLastMessage`).
    pub fn last_message(&self) -> Option<Arc<Message<Img, Set>>> {
        self.messages.last()
    }

    /// Whether there are any messages.
    pub fn has_messages(&self) -> bool {
        !self.messages.is_empty()
    }

    /// Number of messages.
    pub fn count_messages(&self) -> usize {
        self.messages.len()
    }

    // ---- changing messages ----

    /// Adds a message at the end (`addMessage`). `overriding_flags` are passed on to listeners
    /// and replace the message's own flags where the listener supports it.
    pub fn add_message(
        &self,
        message: Arc<Message<Img, Set>>,
        context: MessageContext,
        overriding_flags: Option<MessageFlags>,
    ) {
        let Some(_guard) = self.enter() else {
            return;
        };

        message.freeze();

        if context == MessageContext::Original && self.ty != ChannelType::None {
            // Only log original messages that don't have `DO_NOT_LOG`.
            let do_not_log = overriding_flags.is_some_and(|f| f.contains(MessageFlags::DO_NOT_LOG))
                || message.flags.contains(MessageFlags::DO_NOT_LOG);
            if !do_not_log && let Some(logger) = &self.logger {
                logger.add_message(
                    &self.name,
                    &message,
                    &self.platform,
                    &self.hooks.current_stream_id(),
                );
                *poison_free(self.anything_logged.lock()) = true;
            }
        }

        if let Some(deleted) = self.messages.push_back(Arc::clone(&message)) {
            self.hooks.message_removed_from_start(&deleted);
        }

        self.emit(&ChannelEvent::MessageAppended {
            message,
            overriding_flags,
        });
    }

    /// Adds messages loaded from history at the start (`addMessagesAtStart`). Only as many as fit
    /// are added; nothing is evicted.
    pub fn add_messages_at_start(&self, messages: &[Arc<Message<Img, Set>>]) {
        let Some(_guard) = self.enter() else {
            return;
        };
        for message in messages {
            message.freeze();
        }
        let added = self.messages.push_front(messages);
        if !added.is_empty() {
            self.emit(&ChannelEvent::MessagesAddedAtStart(added));
        }
    }

    /// Adds a system message (`addSystemMessage(contents)`).
    pub fn add_system_message(&self, contents: &str) {
        let message = Arc::new(self.builder.system_message(contents));
        self.add_message(message, MessageContext::Original, None);
    }

    /// Adds a system message about the timeout of `timeout_user`.
    pub fn add_system_message_for_timeout(&self, contents: &str, timeout_user: &str) {
        let mut message = self.builder.system_message(contents);
        message.timeout_user = timeout_user.to_owned();
        self.add_message(Arc::new(message), MessageContext::Original, None);
    }

    /// Inserts `messages` in order of their timestamp (`fillInMissingMessages`). Messages whose
    /// id is already present are skipped. `messages` must be in ascending order.
    pub fn fill_in_missing_messages(&self, messages: &[Arc<Message<Img, Set>>]) {
        if messages.is_empty() {
            return;
        }
        let Some(_guard) = self.enter() else {
            return;
        };
        for message in messages {
            message.freeze();
        }

        let snapshot = self.messages.snapshot();
        if snapshot.is_empty() {
            // Nothing yet, so they can go in as they are.
            self.messages.push_front(messages);
            self.emit(&ChannelEvent::FilledInMessages(messages.to_vec()));
            return;
        }

        // The ids of every message already in the channel.
        let existing_ids: HashSet<&str> = snapshot
            .iter()
            .filter(|m| !m.flags.contains(MessageFlags::SYSTEM) && !m.id.is_empty())
            .map(|m| m.id.as_str())
            .collect();

        let mut any_inserted = false;
        // The last message of the channel at the time of the snapshot, so that concurrent
        // appends do not move where historical messages are placed.
        let mut last = Arc::clone(&snapshot[snapshot.len() - 1]);
        for message in messages {
            if existing_ids.contains(message.id.as_str()) {
                continue;
            }
            any_inserted = true;

            let mut inserted = false;
            for existing in &snapshot {
                if existing.flags.contains(MessageFlags::SYSTEM) {
                    continue;
                }
                if message.timestamp_ms < existing.timestamp_ms {
                    // The first message that comes after this one; put it right before.
                    self.messages
                        .insert_before(|m| Arc::ptr_eq(m, existing), Arc::clone(message));
                    inserted = true;
                    break;
                }
            }
            if !inserted {
                // Nothing in the channel is newer: append after the end and move the end.
                self.messages
                    .insert_after(|m| Arc::ptr_eq(m, &last), Arc::clone(message));
                last = Arc::clone(message);
            }
        }

        if any_inserted {
            // One event at the end, to avoid repainting for each message.
            self.emit(&ChannelEvent::FilledInMessages(messages.to_vec()));
        }
    }

    /// Replaces `message` (matched by identity) with `replacement`.
    pub fn replace_message(
        &self,
        message: &Arc<Message<Img, Set>>,
        replacement: &Arc<Message<Img, Set>>,
    ) {
        let Some(_guard) = self.enter() else {
            return;
        };
        replacement.freeze();
        let index = self
            .messages
            .replace_where(|m| Arc::ptr_eq(m, message), Arc::clone(replacement));
        if let Some(index) = index {
            self.emit(&ChannelEvent::MessageReplaced {
                index,
                previous: Arc::clone(message),
                replacement: Arc::clone(replacement),
            });
        }
    }

    /// Replaces the message at `index`.
    pub fn replace_message_at(&self, index: usize, replacement: &Arc<Message<Img, Set>>) {
        let Some(_guard) = self.enter() else {
            return;
        };
        replacement.freeze();
        if let Some(previous) = self.messages.replace_at(index, Arc::clone(replacement)) {
            self.emit(&ChannelEvent::MessageReplaced {
                index,
                previous,
                replacement: Arc::clone(replacement),
            });
        }
    }

    /// Replaces `message` (matched by identity), looking at `hint` first.
    ///
    /// The C++ reports `hint` as the index in the event even when the message was found
    /// elsewhere; this reports where it really was (see DEVIATIONS.md).
    pub fn replace_message_with_hint(
        &self,
        hint: usize,
        message: &Arc<Message<Img, Set>>,
        replacement: &Arc<Message<Img, Set>>,
    ) {
        let Some(_guard) = self.enter() else {
            return;
        };
        replacement.freeze();
        let index = self.messages.replace_with_hint(
            hint,
            |m| Arc::ptr_eq(m, message),
            Arc::clone(replacement),
        );
        if let Some(index) = index {
            self.emit(&ChannelEvent::MessageReplaced {
                index,
                previous: Arc::clone(message),
                replacement: Arc::clone(replacement),
            });
        }
    }

    /// Flags the message with this id as `DISABLED` (`disableMessage`).
    pub fn disable_message(&self, id: &str) {
        if let Some(message) = self.find_message_by_id(id) {
            message.flags.insert(MessageFlags::DISABLED);
        }
    }

    /// Fills an empty channel with the messages of several channels, merged newest first by
    /// timestamp (`mergeFrom`). Each source must be in ascending order; the slices are consumed
    /// from the back. No event is raised and the messages are not frozen, as in the C++.
    pub fn merge_from(&self, sources: &mut [&[Arc<Message<Img, Set>>]]) {
        debug_assert!(self.messages.is_empty());
        self.messages.push_front_while(|| {
            let mut best: Option<(usize, i64)> = None;
            for (i, source) in sources.iter().enumerate() {
                if let Some(last) = source.last() {
                    let current = last.timestamp_ms;
                    if best.is_none_or(|(_, newest)| current > newest) {
                        best = Some((i, current));
                    }
                }
            }
            let (index, _) = best?;
            let (newest, rest) = sources[index].split_last()?;
            let newest = Arc::clone(newest);
            sources[index] = rest;
            Some(newest)
        });
    }

    /// Removes all messages (`clearMessages`).
    pub fn clear_messages(&self) {
        let Some(_guard) = self.enter() else {
            return;
        };
        self.messages.clear();
        self.emit(&ChannelEvent::MessagesCleared);
    }

    /// The newest message with this id (`findMessageByID`).
    pub fn find_message_by_id(&self, id: &str) -> Option<Arc<Message<Img, Set>>> {
        self.messages.rfind(|m| m.id == id)
    }
}

impl<Img: Clone, Set: Clone> Channel<Img, Set> {
    /// Re-parses the user's last message after their personal 7TV emotes arrived, turning words
    /// that match `emote_map` into emotes (`upsertPersonalSeventvEmotes`). Searches the newest
    /// five messages. Zero-width emotes join the emote before them as a layered emote.
    pub fn upsert_personal_seventv_emotes(&self, user_login: &str, emote_map: &EmoteMap<Set>) {
        let snapshot = self.message_snapshot_last(UPSERT_SEARCH_WINDOW);
        let Some(message) = snapshot
            .iter()
            .rev()
            .find(|message| message.login_name == user_login)
        else {
            return;
        };

        let mut cloned = message.clone_message();
        let old_elements = std::mem::take(&mut cloned.elements);
        let mut elements = Vec::with_capacity(old_elements.len());
        for element in old_elements {
            // Only plain message text: links and mentions are their own kinds.
            if matches!(element.kind, ElementKind::Text(_))
                && element.flags.contains(MessageElementFlags::TEXT)
            {
                upsert_words(&mut elements, element, emote_map);
            } else {
                elements.push(element);
            }
        }
        cloned.elements = elements;

        self.replace_message(message, &Arc::new(cloned));
    }
}

/// Replaces the words of a text element that are emotes of `emote_map` (the C++ `upsertWords`).
fn upsert_words<Img, Set>(
    elements: &mut Vec<MessageElement<Img, Set>>,
    text_element: MessageElement<Img, Set>,
    emote_map: &EmoteMap<Set>,
) where
    Img: Clone,
    Set: Clone,
{
    let ElementKind::Text(data) = &text_element.kind else {
        elements.push(text_element);
        return;
    };
    let (text_flags, color, style) = (text_element.flags, data.color, data.style);

    let mut words: Vec<String> = Vec::new();
    let mut any_change = false;

    // Appends a text element with the pending words. The C++ does this even when there are none
    // (an emote right after an emote leaves an empty text element); kept for parity.
    let flush = |elements: &mut Vec<MessageElement<Img, Set>>, words: &mut Vec<String>| {
        elements.push(MessageElement::text_from_words(
            std::mem::take(words),
            text_flags,
            color,
            style,
        ));
    };

    for word in &data.words {
        let Some(emote) = emote_map.0.get(word.as_str()) else {
            words.push(word.clone());
            continue;
        };
        any_change = true;

        if emote.zero_width && try_insert_zero_width(elements, &words, emote, color) {
            continue;
        }

        flush(elements, &mut words);
        elements.push(MessageElement::emote(
            Arc::clone(emote),
            MessageElementFlags::EMOTE,
            MessageColor::default(),
        ));
    }

    if any_change {
        flush(elements, &mut words);
    } else {
        elements.push(text_element);
    }
}

/// Merges a zero-width emote into the emote before it. Fails if words are pending (the last
/// element will be text) or there is no previous emote.
///
/// Largely the same as `TwitchMessageBuilder::tryAppendEmote`.
fn try_insert_zero_width<Img, Set>(
    elements: &mut Vec<MessageElement<Img, Set>>,
    pending_words: &[String],
    emote: &crate::emote::EmotePtr<Set>,
    text_color: MessageColor,
) -> bool {
    if !pending_words.is_empty() {
        return false;
    }
    let Some(last) = elements.last_mut() else {
        return false;
    };

    match &mut last.kind {
        ElementKind::Emote { emote: base, .. } => {
            let base = Arc::clone(base);
            let base_flags = last.flags;
            let layers = vec![
                LayeredEmote {
                    ptr: base,
                    flags: base_flags,
                },
                LayeredEmote {
                    ptr: Arc::clone(emote),
                    flags: MessageElementFlags::EMOTE,
                },
            ];
            // Replace the emote element with a layered one.
            elements.pop();
            elements.push(MessageElement::layered_emote(
                layers,
                base_flags | MessageElementFlags::EMOTE,
                text_color,
            ));
            true
        }
        ElementKind::LayeredEmote { .. } => {
            last.add_emote_layer(LayeredEmote {
                ptr: Arc::clone(emote),
                flags: MessageElementFlags::EMOTE,
            });
            last.add_flags(MessageElementFlags::EMOTE);
            true
        }
        _ => false,
    }
}

impl<Img, Set> Drop for Channel<Img, Set> {
    fn drop(&mut self) {
        let anything_logged = *poison_free(self.anything_logged.lock());
        if anything_logged && let Some(logger) = &self.logger {
            logger.close_channel(&self.name, &self.platform);
        }
    }
}

impl<Img, Set> MessageSink<Img, Set> for Channel<Img, Set> {
    fn add_message(
        &self,
        message: Arc<Message<Img, Set>>,
        ctx: MessageContext,
        overriding_flags: Option<MessageFlags>,
    ) {
        Self::add_message(self, message, ctx, overriding_flags);
    }

    fn add_or_replace_timeout(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64) {
        add_or_replace_channel_timeout(
            &self.message_snapshot(),
            clearchat_message,
            now_ms,
            self.builder.as_ref(),
            |_index, message, replacement| self.replace_message(message, &replacement),
            |message| self.add_message(message, MessageContext::Original, None),
            true,
        );
    }

    fn add_or_replace_clear_chat(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64) {
        add_or_replace_channel_clear(
            &self.message_snapshot_last(CLEAR_MERGE_WINDOW),
            clearchat_message,
            now_ms,
            self.builder.as_ref(),
            |_index, message, replacement| self.replace_message(message, &replacement),
            |message| self.add_message(message, MessageContext::Original, None),
        );
    }

    fn disable_all_messages(&self) {
        let skipped = MessageFlags::SYSTEM | MessageFlags::TIMEOUT | MessageFlags::WHISPER;
        for message in self.message_snapshot() {
            if message.flags.intersects(skipped) {
                continue;
            }
            message.flags.insert(MessageFlags::DISABLED);
        }
    }

    fn apply_similarity_filters(
        &self,
        message: &Arc<Message<Img, Set>>,
        cfg: &SimilarityConfig,
        current_user: &str,
    ) {
        let history = self.message_snapshot();
        let mut flags = message.flags.get();
        set_similarity_flags(&mut flags, message, &history, cfg, current_user);
        message.flags.set(flags);
    }

    fn find_message_by_id(&self, id: &str) -> Option<Arc<Message<Img, Set>>> {
        Self::find_message_by_id(self, id)
    }

    fn sink_traits(&self) -> MessageSinkTraits {
        MessageSinkTraits::ADD_MENTIONS_TO_GLOBAL_CHANNEL
            | MessageSinkTraits::REQUIRES_KNOWN_CHANNEL_POINT_REWARD
            | MessageSinkTraits::UPDATE_CURRENT_USER_STATE
    }
}
