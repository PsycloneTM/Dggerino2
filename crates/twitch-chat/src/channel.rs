// SPDX-License-Identifier: MIT
//! A Twitch channel: its messages and what is known about it. Ported from
//! `src/providers/twitch/TwitchChannel.cpp`.
//!
//! The channel only holds state. [`crate::server`] talks to Twitch and fills it in. Like the
//! signals in C++, a [`TwitchChannelEvent`] follows each change, sent when no lock is held.

use std::collections::{HashMap, VecDeque};
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use chat_model::channel::{Channel, ChannelHooks, ChannelMessages, ChannelType, ChatLogger};
use chat_model::channel_chatters::ChannelChatters;
use chat_model::element::TimeOfDay;
use chat_model::emote::{EmoteMap, EmotePtr};
use chat_model::flags::MessageFlags;
use chat_model::message::{ChannelPointReward, Message};
use chat_model::message_sink::MessageContext;
use chat_net::SubscriptionGuard;
use chat_util::format_time::format_time_secs;
use chat_util::helpers::unix_seconds;
use emote_providers::{ChannelSubscriptions, SeventvChannel};
use tokio::sync::broadcast;
use twitch_eventsub::{SubscriptionHandle, SubscriptionRequest};
use twitch_helix::{MinimalUser, PinnedChatMessage, Stream};
use twitch_irc::{IrcMessage, Tags};

use crate::badges::TwitchBadges;
use crate::channel_messages::emotes_changed_message;
use crate::cheermotes::CheerEmotes;
use crate::message_builder::MessageChannel;
use crate::replies::ReplyThreads;

/// Added to a message that repeats the last one, because Twitch would drop it.
const MAGIC_MESSAGE_SUFFIX: &str = " \u{34f}";
/// How many messages can wait for their channel point reward.
const MAX_WAITING_REWARDS: usize = 16;
/// Emotes that change within this time share a line.
const EMOTE_CHANGE_GROUP_MS: i64 = 5000;
const CLIP_COOLDOWN: Duration = Duration::from_secs(5);
const SHARED_CHAT_PROBE_INTERVAL: Duration = Duration::from_secs(30);
const EVENT_BACKLOG: usize = 64;

/// What changed in a channel, apart from its messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwitchChannelEvent {
    /// Another title, category, viewer count or live status.
    StreamStatusChanged,
    /// Another chat mode, such as slow mode.
    RoomModesChanged,
    /// The user became a moderator, VIP or staff there, or no longer is.
    UserStateChanged,
    /// The time until the user can write again. Read [`TwitchChannel::send_wait`] every second
    /// until it is empty.
    SendWaitChanged,
    /// Other channels in its shared chat.
    SharedChatChanged,
    /// Another pinned message, or none.
    PinnedMessageChanged,
}

/// What a channel needs from the server.
pub trait TwitchChannelBackend: Send + Sync {
    /// The login name of the user.
    fn user_name(&self) -> String;

    /// Sends what the user wrote, unless a command should have handled it.
    fn send_message(&self, channel: &str, message: &str);

    /// Connects again.
    fn reconnect(&self);

    /// Nobody uses the channel any more.
    fn channel_closed(&self, channel: &str);
}

/// The stream of a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamStatus {
    /// Whether it is live.
    pub live: bool,
    /// Whether it is a rerun.
    pub rerun: bool,
    /// The number of viewers.
    pub viewer_count: i64,
    /// The title.
    pub title: String,
    /// The category.
    pub game: String,
    /// The category's ID.
    pub game_id: String,
    /// For how long, such as `1h 5m`.
    pub uptime: String,
    /// The same in seconds.
    pub uptime_seconds: i64,
    /// `live` or `rerun`.
    pub stream_type: String,
    /// The ID of the stream.
    pub stream_id: String,
}

/// The modes of a chat (`RoomModes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomModes {
    /// Only subscribers may write.
    pub subscribers_only: bool,
    /// Messages must be unique.
    pub r9k: bool,
    /// Only emotes are allowed.
    pub emote_only: bool,
    /// Only those who follow for this many minutes may write. Negative if it is off.
    pub follower_only: i32,
    /// Seconds between the messages of a user. Zero if it is off.
    pub slow_mode: i32,
}

impl Default for RoomModes {
    fn default() -> Self {
        Self {
            subscribers_only: false,
            r9k: false,
            emote_only: false,
            follower_only: -1,
            slow_mode: 0,
        }
    }
}

impl RoomModes {
    /// Applies a `ROOMSTATE`, which may have all modes or only the one that changed.
    fn update(&mut self, tags: &Tags) {
        let on = |name| tags.get(name).map(|value| value == "1");
        let number = |name| tags.get(name).map(|value| value.parse().unwrap_or(0));
        self.emote_only = on("emote-only").unwrap_or(self.emote_only);
        self.subscribers_only = on("subs-only").unwrap_or(self.subscribers_only);
        self.r9k = on("r9k").unwrap_or(self.r9k);
        self.slow_mode = number("slow").unwrap_or(self.slow_mode);
        self.follower_only = number("followers-only").unwrap_or(self.follower_only);
    }
}

/// What the user is in a channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserState {
    /// Moderator.
    pub is_mod: bool,
    /// VIP.
    pub is_vip: bool,
    /// Twitch staff.
    pub is_staff: bool,
}

/// Channel emotes of one provider.
#[derive(Debug)]
pub struct ChannelEmotes<Set> {
    /// Follower emotes of the channel, if the user's own emotes don't have them already.
    pub twitch: Arc<EmoteMap<Set>>,
    /// BetterTTV.
    pub bttv: Arc<EmoteMap<Set>>,
    /// FrankerFaceZ.
    pub ffz: Arc<EmoteMap<Set>>,
    /// 7TV.
    pub seventv: Arc<EmoteMap<Set>>,
}

impl<Set> Default for ChannelEmotes<Set> {
    fn default() -> Self {
        Self {
            twitch: Arc::default(),
            bttv: Arc::default(),
            ffz: Arc::default(),
            seventv: Arc::default(),
        }
    }
}

impl<Set> Clone for ChannelEmotes<Set> {
    fn clone(&self) -> Self {
        Self {
            twitch: self.twitch.clone(),
            bttv: self.bttv.clone(),
            ffz: self.ffz.clone(),
            seventv: self.seventv.clone(),
        }
    }
}

/// The last line about emotes that were added or removed.
struct EmoteChange<Img, Set> {
    platform: String,
    names: Vec<String>,
    message: Weak<Message<Img, Set>>,
}

/// When the providers may be told again that the user is here.
#[derive(Debug, Default)]
pub(crate) struct NextActivity {
    pub(crate) bttv: Option<Instant>,
    pub(crate) seventv: Option<Instant>,
}

struct State<Img, Set> {
    room_id: String,
    /// As Twitch tells it, in whatever script.
    actual_display_name: String,
    display_name: String,
    localized_name: String,
    stream: StreamStatus,
    modes: RoomModes,
    user: UserState,
    last_sent_message: String,
    send_wait_end: Option<Instant>,
    emotes: ChannelEmotes<Set>,
    badges: Arc<TwitchBadges<Set>>,
    cheer_emotes: Arc<CheerEmotes<Set>>,
    ffz_moderator_badge: Option<EmotePtr<Set>>,
    ffz_vip_badge: Option<EmotePtr<Set>>,
    /// The FrankerFaceZ badges that users only have in this channel, by user ID.
    ffz_user_badges: Arc<HashMap<String, Vec<i64>>>,
    rewards: HashMap<String, ChannelPointReward<Set>>,
    waiting_rewards: VecDeque<(String, IrcMessage)>,
    emote_change: Option<EmoteChange<Img, Set>>,
    chatter_count: i64,
    connected_at_ms: Option<i64>,
    is_disconnected: bool,
    is_loading_history: bool,
    is_stream_known: bool,
    next_clip: Option<Instant>,
    is_making_clip: bool,
    shared_chat: Vec<MinimalUser>,
    is_watching_shared_chat: bool,
    next_shared_chat_probe: Option<Instant>,
    pin: Option<Arc<PinnedChatMessage>>,
    pin_request: u64,
    /// What Twitch reports about the channel, for as long as these are kept.
    subscriptions: Vec<SubscriptionHandle>,
    /// The same for PubSub.
    pubsub_subscription: Option<SubscriptionGuard>,
    /// The same for BetterTTV and 7TV.
    provider_subscriptions: Option<ChannelSubscriptions>,
    seventv_subscription: Option<SubscriptionGuard>,
    seventv: SeventvChannel,
    next_activity: NextActivity,
}

struct Shared<Img, Set> {
    name: String,
    state: Mutex<State<Img, Set>>,
    threads: Mutex<ReplyThreads<Img, Set>>,
    events: broadcast::Sender<TwitchChannelEvent>,
    backend: Arc<dyn TwitchChannelBackend>,
}

impl<Img, Set> Shared<Img, Set> {
    fn state(&self) -> MutexGuard<'_, State<Img, Set>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn threads(&self) -> MutexGuard<'_, ReplyThreads<Img, Set>> {
        self.threads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: TwitchChannelEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }
}

impl<Img: Send + Sync, Set: Send + Sync> ChannelHooks<Img, Set> for Shared<Img, Set> {
    fn display_name(&self) -> Option<String> {
        Some(self.state().display_name.clone())
    }

    fn localized_name(&self) -> Option<String> {
        Some(self.state().localized_name.clone())
    }

    fn can_send_message(&self) -> bool {
        !self.name.is_empty()
    }

    fn send_message(&self, message: &str) {
        self.backend.send_message(&self.name, message);
    }

    fn is_mod(&self) -> bool {
        self.state().user.is_mod
    }

    fn is_broadcaster(&self) -> bool {
        self.name == self.backend.user_name()
    }

    fn has_high_rate_limit(&self) -> bool {
        let user = self.state().user;
        user.is_mod || user.is_vip || self.name == self.backend.user_name()
    }

    fn is_live(&self) -> bool {
        self.state().stream.live
    }

    fn is_rerun(&self) -> bool {
        self.state().stream.rerun
    }

    fn can_reconnect(&self) -> bool {
        true
    }

    fn reconnect(&self) {
        self.backend.reconnect();
    }

    fn current_stream_id(&self) -> String {
        let state = self.state();
        if state.stream.live {
            state.stream.stream_id.clone()
        } else {
            String::new()
        }
    }

    fn message_removed_from_start(&self, message: &Arc<Message<Img, Set>>) {
        // The lock is taken while a line is added. The regular cleanup removes the thread then.
        if let Some(thread) = &message.reply_thread
            && thread.live_count_excluding(message) == 0
            && let Ok(mut threads) = self.threads.try_lock()
        {
            threads.remove(thread.root_id());
        }
    }
}

/// A Twitch channel.
pub struct TwitchChannel<Img: 'static, Set: 'static> {
    channel: Channel<Img, Set>,
    shared: Arc<Shared<Img, Set>>,
    chatters: ChannelChatters,
}

impl<Img, Set> std::fmt::Debug for TwitchChannel<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TwitchChannel")
            .field("channel", &self.channel)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> Deref for TwitchChannel<Img, Set> {
    type Target = Channel<Img, Set>;

    fn deref(&self) -> &Self::Target {
        &self.channel
    }
}

impl<Img, Set> Drop for TwitchChannel<Img, Set> {
    fn drop(&mut self) {
        self.shared.backend.channel_closed(&self.shared.name);
    }
}

impl<Img: Send + Sync, Set: Send + Sync> TwitchChannel<Img, Set> {
    /// A channel by its login name, before anything is known about it. `logger` logs its messages.
    pub fn new(
        name: &str,
        scrollback_limit: usize,
        builder: Arc<dyn ChannelMessages<Img, Set>>,
        backend: Arc<dyn TwitchChannelBackend>,
        logger: Option<Arc<dyn ChatLogger<Img, Set>>>,
    ) -> Self {
        let state = State {
            room_id: String::new(),
            actual_display_name: name.to_owned(),
            display_name: name.to_owned(),
            localized_name: name.to_owned(),
            stream: StreamStatus::default(),
            modes: RoomModes::default(),
            user: UserState::default(),
            last_sent_message: String::new(),
            send_wait_end: None,
            emotes: ChannelEmotes::default(),
            badges: Arc::default(),
            cheer_emotes: Arc::default(),
            ffz_moderator_badge: None,
            ffz_vip_badge: None,
            ffz_user_badges: Arc::default(),
            rewards: HashMap::new(),
            waiting_rewards: VecDeque::new(),
            emote_change: None,
            chatter_count: 0,
            connected_at_ms: None,
            is_disconnected: false,
            is_loading_history: false,
            is_stream_known: false,
            next_clip: None,
            is_making_clip: false,
            shared_chat: Vec::new(),
            is_watching_shared_chat: false,
            next_shared_chat_probe: None,
            pin: None,
            pin_request: 0,
            subscriptions: Vec::new(),
            pubsub_subscription: None,
            provider_subscriptions: None,
            seventv_subscription: None,
            seventv: SeventvChannel::default(),
            next_activity: NextActivity::default(),
        };
        let shared = Arc::new(Shared {
            name: name.to_owned(),
            state: Mutex::new(state),
            threads: Mutex::default(),
            events: broadcast::channel(EVENT_BACKLOG).0,
            backend,
        });
        let channel = Channel::new(name, ChannelType::Twitch, scrollback_limit, builder)
            .with_hooks(shared.clone());
        Self {
            channel: match logger {
                Some(logger) => channel.with_logger(logger),
                None => channel,
            },
            shared,
            chatters: ChannelChatters::new(),
        }
    }

    /// The messages.
    pub fn channel(&self) -> &Channel<Img, Set> {
        &self.channel
    }

    /// The users seen in the channel, and their colours.
    pub fn chatters(&self) -> &ChannelChatters {
        &self.chatters
    }

    /// Told about changes other than messages.
    pub fn events(&self) -> broadcast::Receiver<TwitchChannelEvent> {
        self.shared.events.subscribe()
    }

    /// The reply threads.
    pub fn threads(&self) -> MutexGuard<'_, ReplyThreads<Img, Set>> {
        self.shared.threads()
    }

    fn state(&self) -> MutexGuard<'_, State<Img, Set>> {
        self.shared.state()
    }

    /// The channel's ID. Empty until Twitch tells it.
    pub fn room_id(&self) -> String {
        self.state().room_id.clone()
    }

    /// The channel's names.
    pub fn names(&self) -> MinimalUser {
        let state = self.state();
        MinimalUser {
            id: state.room_id.clone(),
            login: self.name().to_owned(),
            display_name: state.actual_display_name.clone(),
        }
    }

    /// Learns the channel's ID. Returns whether it is another one, which means that everything
    /// about the channel has to be loaded.
    pub fn set_room_id(&self, id: &str, now_ms: i64) -> bool {
        let mut state = self.state();
        if state.room_id == id {
            return false;
        }
        id.clone_into(&mut state.room_id);
        state.is_disconnected = false;
        state.connected_at_ms = Some(now_ms);
        true
    }

    /// Learns how the channel's name is written.
    pub fn set_display_name(&self, name: &str) {
        let shown = {
            let mut state = self.state();
            if state.actual_display_name == name {
                return;
            }
            name.clone_into(&mut state.actual_display_name);
            let login = self.name();
            if name.to_lowercase() == login.to_lowercase() {
                name.clone_into(&mut state.display_name);
                name.clone_into(&mut state.localized_name);
            } else {
                login.clone_into(&mut state.display_name);
                state.localized_name = format!("{login}({name})");
            }
            state.display_name.clone()
        };
        self.chatters.add_recent_chatter(&shown);
        self.channel.notify_display_name_changed();
    }

    // ---- the user in this channel ----

    /// What the user is in this channel.
    pub fn user_state(&self) -> UserState {
        self.state().user
    }

    /// Returns whether the user became a moderator.
    pub fn update_user_state(&self, update: impl FnOnce(&mut UserState)) -> bool {
        let (before, after) = {
            let mut state = self.state();
            let before = state.user;
            update(&mut state.user);
            (before, state.user)
        };
        if before != after {
            self.shared.emit(TwitchChannelEvent::UserStateChanged);
        }
        after.is_mod && !before.is_mod
    }

    /// The channel as messages need it, given to `with`.
    pub fn with_message_channel<T>(
        &self,
        is_watching: bool,
        with: impl FnOnce(&MessageChannel<'_>) -> T,
    ) -> T {
        let user_name = self.shared.backend.user_name();
        let (room_id, in_shared_chat, is_mod, is_live) = {
            let state = self.state();
            (
                state.room_id.clone(),
                !state.shared_chat.is_empty(),
                state.user.is_mod,
                state.stream.live,
            )
        };
        with(&MessageChannel {
            name: self.name(),
            room_id: &room_id,
            in_shared_chat,
            is_broadcaster: self.name() == user_name,
            is_mod,
            user_name: &user_name,
            is_live,
            is_watching,
            chatters: &self.chatters,
        })
    }

    /// Keeps only the subscriptions in `requests`, and makes those that are new.
    pub fn set_subscriptions(
        &self,
        requests: impl Iterator<Item = SubscriptionRequest>,
        subscribe: impl Fn(SubscriptionRequest) -> SubscriptionHandle,
    ) {
        let mut state = self.state();
        let mut old = std::mem::take(&mut state.subscriptions);
        state.subscriptions = requests
            .map(|request| {
                let known = old.iter().position(|handle| *handle.request() == request);
                known.map_or_else(|| subscribe(request), |index| old.swap_remove(index))
            })
            .collect();
    }

    /// The modes of the chat.
    pub fn room_modes(&self) -> RoomModes {
        self.state().modes.clone()
    }

    /// Applies the modes in a `ROOMSTATE`.
    pub fn update_room_modes(&self, tags: &Tags) {
        let slow_mode = {
            let mut state = self.state();
            state.modes.update(tags);
            state.modes.slow_mode
        };
        if slow_mode == 0 {
            self.set_send_wait(0);
        }
        self.shared.emit(TwitchChannelEvent::RoomModesChanged);
    }

    /// The user can only write again in this many seconds.
    pub fn set_send_wait(&self, seconds: i32) {
        {
            let mut state = self.state();
            let seconds = u64::try_from(seconds).unwrap_or(0);
            if seconds == 0 && state.send_wait_end.is_none() {
                return;
            }
            state.send_wait_end =
                (seconds > 0).then(|| Instant::now() + Duration::from_secs(seconds));
        }
        self.shared.emit(TwitchChannelEvent::SendWaitChanged);
    }

    /// How long the user has to wait before writing again, such as `1m 5s`. Empty if they don't.
    pub fn send_wait(&self) -> String {
        let end = self.state().send_wait_end;
        let wait = end.map_or(Duration::ZERO, |end| {
            end.saturating_duration_since(Instant::now())
        });
        match i64::try_from(wait.as_secs()) {
            Ok(seconds) if seconds > 0 => format_time_secs(seconds, 2),
            _ => String::new(),
        }
    }

    /// Changes a message before it is sent: no needless spaces, and never the same twice, because
    /// Twitch would drop that.
    pub fn prepare_message(&self, message: &str, allow_duplicates: bool) -> String {
        let mut message = message.split_whitespace().collect::<Vec<_>>().join(" ");
        if message.is_empty()
            || !allow_duplicates
            || self.has_high_rate_limit()
            || message != self.state().last_sent_message
        {
            return message;
        }
        let skipped = usize::from(message.starts_with(['/', '.']));
        match message.match_indices(' ').nth(skipped) {
            Some((space, _)) => message.insert(space, ' '),
            None => message.push_str(MAGIC_MESSAGE_SUFFIX),
        }
        message
    }

    /// Remembers a message that was sent.
    pub fn set_last_sent_message(&self, message: String) {
        self.state().last_sent_message = message;
    }

    // ---- connection and history ----

    /// The connection works.
    pub fn mark_connected(&self, now_ms: i64) {
        let mut state = self.state();
        if state.connected_at_ms.is_some() && !state.is_disconnected {
            state.connected_at_ms = Some(now_ms);
        }
    }

    /// The connection is gone.
    pub fn mark_disconnected(&self) {
        let mut state = self.state();
        state.is_disconnected = !state.room_id.is_empty();
    }

    /// The channel was joined. If it was before too, returns when it was last connected, because
    /// the messages since then are missing.
    pub fn mark_joined(&self, now_ms: i64) -> Option<i64> {
        let mut state = self.state();
        if !state.is_disconnected {
            return None;
        }
        state.is_disconnected = false;
        state.connected_at_ms.replace(now_ms).or(Some(now_ms))
    }

    /// Starts to load older messages. Returns `false` if that is happening already.
    pub fn start_loading_history(&self) -> bool {
        !std::mem::replace(&mut self.state().is_loading_history, true)
    }

    /// Older messages are loaded, or can't be.
    pub fn finish_loading_history(&self) {
        self.state().is_loading_history = false;
    }

    /// Whether older messages are being loaded.
    pub fn is_loading_history(&self) -> bool {
        self.state().is_loading_history
    }

    // ---- the stream ----

    /// The stream.
    pub fn stream_status(&self) -> StreamStatus {
        self.state().stream.clone()
    }

    /// Updates the stream, or ends it. Returns whether the channel went live or offline.
    pub fn set_stream(&self, stream: Option<&Stream>, now_seconds: i64) -> bool {
        if let Some(stream) = stream
            && !stream.user_name.is_empty()
        {
            self.set_display_name(&stream.user_name);
        }
        let changed = {
            let mut state = self.state();
            let status = &mut state.stream;
            let was_live = std::mem::replace(&mut status.live, stream.is_some());
            if let Some(stream) = stream {
                stream.id.clone_into(&mut status.stream_id);
                status.viewer_count = stream.viewer_count;
                stream.game_id.clone_into(&mut status.game_id);
                stream.game_name.clone_into(&mut status.game);
                stream.title.clone_into(&mut status.title);
                let seconds =
                    unix_seconds(&stream.started_at).map_or(0, |start| now_seconds - start);
                status.uptime = format!("{}h {}m", seconds / 3600, seconds % 3600 / 60);
                status.uptime_seconds = seconds;
                status.rerun = stream
                    .tags
                    .iter()
                    .any(|tag| tag.eq_ignore_ascii_case("rerun"));
                let kind = if status.rerun { "rerun" } else { &stream.kind };
                kind.clone_into(&mut status.stream_type);
            } else {
                status.rerun = false;
            }
            was_live != status.live
        };
        if changed || stream.is_some() {
            self.shared.emit(TwitchChannelEvent::StreamStatusChanged);
        }
        changed
    }

    /// Returns `true` the first time, when Twitch has told whether the channel is live.
    pub fn is_first_stream_check(&self) -> bool {
        !std::mem::replace(&mut self.state().is_stream_known, true)
    }

    /// Another title, which offline channels have too.
    pub fn set_title(&self, title: &str) {
        {
            let mut state = self.state();
            if state.stream.title == title {
                return;
            }
            title.clone_into(&mut state.stream.title);
        }
        self.shared.emit(TwitchChannelEvent::StreamStatusChanged);
    }

    /// How many users are in the chat, as far as Twitch tells moderators.
    pub fn chatter_count(&self) -> i64 {
        self.state().chatter_count
    }

    /// See [`Self::chatter_count`].
    pub fn set_chatter_count(&self, count: i64) {
        self.state().chatter_count = count;
    }

    // ---- images ----

    /// The channel's emotes.
    pub fn emotes(&self) -> ChannelEmotes<Set> {
        self.state().emotes.clone()
    }

    /// Changes the channel's emotes.
    pub fn update_emotes<R>(&self, update: impl FnOnce(&mut ChannelEmotes<Set>) -> R) -> R {
        update(&mut self.state().emotes)
    }

    /// What 7TV calls the channel. Empty if it isn't at 7TV.
    pub fn seventv(&self) -> SeventvChannel {
        self.state().seventv.clone()
    }

    pub(crate) fn set_seventv(&self, seventv: SeventvChannel) {
        self.state().seventv = seventv;
    }

    pub(crate) fn keep_seventv_subscription(&self, subscription: Option<SubscriptionGuard>) {
        // The old one is dropped last, so that what both need stays subscribed.
        let _old = std::mem::replace(&mut self.state().seventv_subscription, subscription);
    }

    pub(crate) fn keep_provider_subscriptions(&self, subscriptions: ChannelSubscriptions) {
        let _old = self.state().provider_subscriptions.replace(subscriptions);
    }

    pub(crate) fn keep_pubsub_subscription(&self, subscription: SubscriptionGuard) {
        let _old = self.state().pubsub_subscription.replace(subscription);
    }

    /// Whether a provider should be told that the user is here. If so, the next time is after
    /// `interval`.
    pub(crate) fn next_activity(
        &self,
        provider: impl Fn(&mut NextActivity) -> &mut Option<Instant>,
        now: Instant,
        interval: Duration,
    ) -> bool {
        let mut state = self.state();
        let next = provider(&mut state.next_activity);
        let is_due = next.is_none_or(|next| next <= now);
        if is_due {
            *next = Some(now + interval);
        }
        is_due
    }

    pub(crate) fn set_next_activity(
        &self,
        provider: impl Fn(&mut NextActivity) -> &mut Option<Instant>,
        next: Instant,
    ) {
        *provider(&mut self.state().next_activity) = Some(next);
    }

    /// The channel's own Twitch badges.
    pub fn badges(&self) -> Arc<TwitchBadges<Set>> {
        self.state().badges.clone()
    }

    /// See [`Self::badges`].
    pub fn set_badges(&self, badges: TwitchBadges<Set>) {
        self.state().badges = Arc::new(badges);
    }

    /// The channel's cheermotes.
    pub fn cheer_emotes(&self) -> Arc<CheerEmotes<Set>> {
        self.state().cheer_emotes.clone()
    }

    /// See [`Self::cheer_emotes`].
    pub fn set_cheer_emotes(&self, emotes: CheerEmotes<Set>) {
        self.state().cheer_emotes = Arc::new(emotes);
    }

    /// The channel's own FrankerFaceZ badges for moderators and VIPs.
    pub fn ffz_role_badges(&self) -> (Option<EmotePtr<Set>>, Option<EmotePtr<Set>>) {
        let state = self.state();
        (
            state.ffz_moderator_badge.clone(),
            state.ffz_vip_badge.clone(),
        )
    }

    /// See [`Self::ffz_role_badges`].
    pub fn set_ffz_role_badges(
        &self,
        moderator: Option<EmotePtr<Set>>,
        vip: Option<EmotePtr<Set>>,
    ) {
        let mut state = self.state();
        state.ffz_moderator_badge = moderator;
        state.ffz_vip_badge = vip;
    }

    /// The IDs of the FrankerFaceZ badges that users only have in this channel, by user ID.
    pub fn ffz_user_badges(&self) -> Arc<HashMap<String, Vec<i64>>> {
        self.state().ffz_user_badges.clone()
    }

    /// See [`Self::ffz_user_badges`].
    pub fn set_ffz_user_badges(&self, badges: HashMap<String, Vec<i64>>) {
        self.state().ffz_user_badges = Arc::new(badges);
    }

    // ---- channel point rewards ----

    /// A reward that Twitch has reported.
    pub fn reward(&self, id: &str) -> Option<ChannelPointReward<Set>>
    where
        Set: Clone,
    {
        self.state().rewards.get(id).cloned()
    }

    /// Keeps a message until its reward is known.
    pub fn await_reward(&self, id: String, message: IrcMessage) {
        let waiting = &mut self.state().waiting_rewards;
        if waiting.len() == MAX_WAITING_REWARDS {
            waiting.pop_front();
        }
        waiting.push_back((id, message));
    }

    /// Adds a reward that comes with a message. Returns the messages that waited for it.
    pub fn add_reward(&self, reward: ChannelPointReward<Set>) -> Vec<IrcMessage> {
        let mut state = self.state();
        if state.rewards.contains_key(&reward.id) {
            return Vec::new();
        }
        let waiting = std::mem::take(&mut state.waiting_rewards);
        let (ready, waiting) = waiting.into_iter().partition(|(id, _)| *id == reward.id);
        state.waiting_rewards = waiting;
        state.rewards.insert(reward.id.clone(), reward);
        let ready: VecDeque<(String, IrcMessage)> = ready;
        ready.into_iter().map(|(_, message)| message).collect()
    }

    // ---- lines about emotes ----

    /// Tells that an emote was added or removed. Several within five seconds share a line.
    pub fn add_emote_change(
        &self,
        is_added: bool,
        platform: &str,
        actor: &str,
        name: &str,
        now_ms: i64,
        time: TimeOfDay,
    ) {
        let flag = if is_added {
            MessageFlags::LIVE_UPDATES_ADD
        } else {
            MessageFlags::LIVE_UPDATES_REMOVE
        };
        let last = self.state().emote_change.take();
        let last = last.filter(|last| last.platform == platform);
        let last = last.and_then(|last| {
            let message = last.message.upgrade()?;
            let is_same = message.flags.contains(flag)
                && message.timestamp_ms >= now_ms - EMOTE_CHANGE_GROUP_MS
                && message.login_name == actor;
            is_same.then_some((message, last.names))
        });
        let (replaced, mut names) = last.map_or((None, Vec::new()), |(message, names)| {
            (Some(message), names)
        });
        names.push(name.to_owned());

        let message = emotes_changed_message(is_added, platform, actor, &names, now_ms, time);
        if let Some(replaced) = &replaced {
            message.flags.insert(replaced.flags.get());
        }
        let message = Arc::new(message);
        self.state().emote_change = Some(EmoteChange {
            platform: platform.to_owned(),
            names,
            message: Arc::downgrade(&message),
        });
        match replaced {
            Some(replaced) => {
                self.channel.replace_message(&replaced, &message);
            }
            None => self
                .channel
                .add_message(message, MessageContext::Original, None),
        }
    }

    // ---- clips ----

    /// Starts to make a clip. Returns `false` if that is happening already, or was moments ago.
    pub fn start_clip(&self) -> bool {
        let mut state = self.state();
        let is_early = state.next_clip.is_some_and(|next| Instant::now() < next);
        if state.is_making_clip || is_early {
            return false;
        }
        state.is_making_clip = true;
        true
    }

    /// The clip is made, or can't be.
    pub fn finish_clip(&self) {
        let mut state = self.state();
        state.is_making_clip = false;
        state.next_clip = Some(Instant::now() + CLIP_COOLDOWN);
    }

    // ---- shared chat ----

    /// The other channels in its shared chat.
    pub fn shared_chat(&self) -> Vec<MinimalUser> {
        self.state().shared_chat.clone()
    }

    /// Whether to ask Twitch about shared chat now, after a message that seems to be shared.
    pub fn should_probe_shared_chat(&self) -> bool {
        let mut state = self.state();
        let now = Instant::now();
        if state.is_watching_shared_chat
            || state.next_shared_chat_probe.is_some_and(|next| now < next)
        {
            return false;
        }
        state.next_shared_chat_probe = Some(now + SHARED_CHAT_PROBE_INTERVAL);
        true
    }

    /// Applies the channels in its shared chat, itself included. Returns whether they are others
    /// than before, and their names have to be loaded.
    pub fn check_shared_chat(&self, ids: &[String]) -> bool {
        {
            let mut state = self.state();
            if !ids.is_empty() {
                let others = ids.iter().filter(|id| **id != state.room_id);
                let known = &state.shared_chat;
                return ids.len() - 1 != known.len()
                    || others
                        .into_iter()
                        .any(|id| known.iter().all(|user| user.id != *id));
            }
            state.next_shared_chat_probe = None;
            state.is_watching_shared_chat = false;
            state.shared_chat.clear();
        }
        self.shared.emit(TwitchChannelEvent::SharedChatChanged);
        false
    }

    /// Sets the channels in its shared chat, itself included. From now on, ask Twitch about it
    /// regularly.
    pub fn set_shared_chat(&self, users: impl IntoIterator<Item = MinimalUser>) {
        {
            let mut state = self.state();
            let users = users.into_iter().filter(|user| user.id != state.room_id);
            state.shared_chat = users.collect();
            state.is_watching_shared_chat = true;
        }
        self.shared.emit(TwitchChannelEvent::SharedChatChanged);
    }

    /// Whether to ask Twitch about shared chat regularly.
    pub fn is_watching_shared_chat(&self) -> bool {
        self.state().is_watching_shared_chat
    }

    // ---- the pinned message ----

    /// The pinned message.
    pub fn pinned_message(&self) -> Option<Arc<PinnedChatMessage>> {
        self.state().pin.clone()
    }

    /// Starts to load the pinned message. Give the result to [`Self::set_pinned_message`].
    pub fn start_loading_pin(&self) -> u64 {
        let mut state = self.state();
        state.pin_request += 1;
        state.pin_request
    }

    /// Sets the pinned message, unless another request was started since.
    pub fn set_pinned_message(&self, request: u64, pin: Option<PinnedChatMessage>) {
        {
            let mut state = self.state();
            if state.pin_request != request {
                return;
            }
            state.pin = pin.map(Arc::new);
        }
        self.shared.emit(TwitchChannelEvent::PinnedMessageChanged);
    }

    /// Nothing is pinned any more.
    pub fn clear_pinned_message(&self) {
        if self.state().pin.take().is_some() {
            self.shared.emit(TwitchChannelEvent::PinnedMessageChanged);
        }
    }
}

/// Whether Twitch would take a message for a command that doesn't exist.
pub fn is_unknown_command(text: &str) -> bool {
    let rest = if let Some(rest) = text.strip_prefix('.') {
        // Dots alone and `..` are only text.
        if rest.is_empty() || rest.starts_with('.') {
            return false;
        }
        rest
    } else if let Some(rest) = text.strip_prefix('/') {
        rest
    } else {
        return false;
    };
    let word = rest.split(char::is_whitespace).next().unwrap_or_default();
    !rest.starts_with(char::is_whitespace) && !word.eq_ignore_ascii_case("me")
}

#[cfg(test)]
mod tests {
    use chat_model::message_sink::TimeoutStackStyle;

    use super::*;
    use crate::system_messages::Moderation;

    struct Backend;

    impl TwitchChannelBackend for Backend {
        fn user_name(&self) -> String {
            "me".to_owned()
        }

        fn send_message(&self, _channel: &str, _message: &str) {}

        fn reconnect(&self) {}

        fn channel_closed(&self, _channel: &str) {}
    }

    type TestChannel = TwitchChannel<(), ()>;

    fn channel(name: &str) -> TestChannel {
        let messages = Moderation {
            style: TimeoutStackStyle::default(),
            time_of_day: |_| TimeOfDay::default(),
        };
        TwitchChannel::new(name, 100, Arc::new(messages), Arc::new(Backend), None)
    }

    /// `TwitchChannel.LiveUpdateGrouping`
    #[test]
    fn emote_changes_are_grouped() {
        let channel = channel("testchannel");
        let time = unix_seconds("1984-04-20T21:37:00Z").unwrap() * 1000;
        let add = |name: &str, now: i64| {
            channel.add_emote_change(true, "BTTV", "", name, now, TimeOfDay::default());
        };
        add("FirstEmote", time);
        assert_eq!(channel.count_messages(), 1);
        let first = channel.last_message().unwrap();
        assert_eq!(first.timestamp_ms, time);

        // Grouping considers the date, not only the time.
        let next_day = time + 24 * 60 * 60 * 1000;
        add("SecondEmote", next_day);
        assert_eq!(channel.count_messages(), 2);
        assert!(Arc::ptr_eq(&channel.message_snapshot()[0], &first));
        assert!(!first.message_text.contains("SecondEmote"));

        // An update less than 5 seconds later joins the group.
        add("ThirdEmote", next_day + 4000);
        assert_eq!(channel.count_messages(), 2);
        let grouped = channel.last_message().unwrap();
        assert!(grouped.message_text.contains("SecondEmote"));
        assert!(grouped.message_text.contains("ThirdEmote"));
        assert_eq!(grouped.timestamp_ms, next_day + 4000);

        // Updates more than five seconds apart start a new group.
        add("FourthEmote", next_day + 10_000);
        assert_eq!(channel.count_messages(), 3);
    }

    /// `TwitchChannelDetail_isUnknownCommand`
    #[test]
    fn unknown_commands() {
        let known = [
            "/me hello",
            ".me hello",
            "/ hello",
            ". hello",
            "/ /hello",
            ". .hello",
            "/ .hello",
            ". /hello",
            ".",
            "/me",
            ".me",
            "..",
            "...",
            "....",
            "",
            "foo",
            "a",
            "!",
            ". .",
            ". ..",
            ".. ..",
            ".. .",
            "/ /",
            "/ .",
            ". /",
            ". ./",
            ".. /",
            ".. me",
            ". me",
        ];
        for text in known {
            assert!(!is_unknown_command(text), "{text}");
        }
        let unknown = [
            "/badcommand",
            ".badcommand",
            "/badcommand hello",
            ".badcommand hello",
            "/@badcommand hello",
            ".@badcommand hello",
            "/bann username ban reason",
            "/bann username",
            "//",
            "./",
            "./me",
            "./w",
            "/.",
            "/.me",
            "/.w",
            "/,me",
        ];
        for text in unknown {
            assert!(is_unknown_command(text), "{text}");
        }
    }

    #[test]
    fn repeated_messages_differ() {
        let prepare = |name: &str, text: &str| {
            let channel = channel(name);
            channel.set_last_sent_message(text.to_owned());
            channel.prepare_message(text, true)
        };
        assert_eq!(prepare("c", "a b c"), "a  b c");
        assert_eq!(prepare("c", "a"), "a \u{34f}");
        assert_eq!(prepare("c", "/me a b"), "/me a  b");
        assert_eq!(prepare("c", "/me a"), "/me a \u{34f}");
        assert_eq!(prepare("me", "a b"), "a b");
        assert_eq!(channel("c").prepare_message("  a \n b ", true), "a b");
    }

    #[test]
    fn names_in_another_script() {
        let channel = channel("test");
        channel.set_display_name("TEST");
        assert_eq!(channel.localized_name(), "TEST");
        channel.set_display_name("테스트");
        assert_eq!(channel.display_name(), "test");
        assert_eq!(channel.localized_name(), "test(테스트)");
    }

    #[test]
    fn a_reward_wakes_the_messages_that_wait_for_it() {
        let channel = channel("c");
        let message = |text: &str| IrcMessage::parse(&format!("PRIVMSG #c :{text}")).unwrap();
        for index in 0..=MAX_WAITING_REWARDS {
            let id = if index % 2 == 0 { "even" } else { "odd" };
            channel.await_reward(id.to_owned(), message(&index.to_string()));
        }
        let reward = |id: &str| ChannelPointReward {
            id: id.to_owned(),
            channel_id: String::new(),
            title: String::new(),
            cost: 1,
            image: (),
            is_user_input_required: true,
            is_bits: false,
            emote_id: String::new(),
            emote_name: String::new(),
            user: Default::default(),
        };
        let texts = |messages: Vec<IrcMessage>| -> Vec<String> {
            let texts = messages.iter().map(|message| message.content().to_owned());
            texts.collect()
        };
        let ready = texts(channel.add_reward(reward("even")));
        // The very first message no longer fits.
        assert_eq!(ready, ["2", "4", "6", "8", "10", "12", "14", "16"]);
        assert!(channel.add_reward(reward("even")).is_empty());
        assert_eq!(channel.add_reward(reward("odd")).len(), 8);
    }

    #[test]
    fn shared_chat() {
        let channel = channel("c");
        channel.set_room_id("1", 0);
        let ids = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert!(channel.should_probe_shared_chat());
        assert!(!channel.should_probe_shared_chat());
        assert!(channel.check_shared_chat(&ids(&["1", "2"])));
        let user = |id: &str| MinimalUser {
            id: id.to_owned(),
            ..MinimalUser::default()
        };
        channel.set_shared_chat([user("1"), user("2")]);
        assert_eq!(channel.shared_chat(), [user("2")]);
        assert!(!channel.check_shared_chat(&ids(&["2", "1"])));
        assert!(channel.check_shared_chat(&ids(&["1", "3"])));
        assert!(!channel.check_shared_chat(&[]));
        assert!(channel.shared_chat().is_empty() && channel.should_probe_shared_chat());
    }

    #[test]
    fn room_modes_keep_what_a_line_leaves_out() {
        let channel = channel("c");
        let update = |tags: &str| {
            let irc = IrcMessage::parse(&format!("@{tags} ROOMSTATE #c")).unwrap();
            channel.update_room_modes(&irc.tags);
            channel.room_modes()
        };
        let modes = update("emote-only=0;followers-only=10;r9k=1;slow=30;subs-only=1");
        assert_eq!(modes.follower_only, 10);
        channel.set_send_wait(30);
        assert!(!channel.send_wait().is_empty());
        let modes = update("slow=0");
        assert!(modes.r9k && modes.subscribers_only && modes.slow_mode == 0);
        assert!(channel.send_wait().is_empty());
    }
}
