// SPDX-License-Identifier: MIT
//! The single destiny.gg chat room. Port of `DggChannel` (`providers/dgg/DggChannel.{hpp,cpp}`).
//!
//! DGG only has one room, so unlike a Kick channel there is no per-channel lookup. Whether the
//! broadcast is live is polled from the site by the chat server ([`DggChannel::set_stream_info`]).
//! Sending needs a destiny.gg account; without one the channel can be read but not written to.
//!
//! The C++ subclasses `Channel`; here [`DggChannel`] wraps a [`Channel`] and plugs into its
//! [`ChannelHooks`]. The C++ signals become [`DggChannelEvent`]s on a broadcast channel
//! ([`DggChannel::subscribe`]), sent after the state change and outside the lock. What the C++ reads from
//! the application singletons (the DGG account and the chat server) is behind
//! [`DggChannelBackend`], which the chat server implements.

use std::collections::{HashMap, HashSet, VecDeque};
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chat_model::channel::{Channel, ChannelHooks, ChannelMessages, ChannelType};
use chat_model::flags::MessageFlags;
use tokio::sync::broadcast;

use crate::message::{DggPin, DggPoll, DggPollEnd};
use crate::stream::DggStreamInfo;
use crate::user::DggUser;

/// The name that identifies the DGG channel in layouts and logs.
pub const CHANNEL_NAME: &str = "destiny.gg";

/// The users remembered at most (a cache: whoever speaks again is back).
const MAX_USERS: usize = 40_000;
/// The event keys remembered at most.
const MAX_SEEN_KEYS: usize = 2000;
/// Events a slow subscriber may fall behind before it misses some.
const EVENT_BACKLOG: usize = 64;

/// What the C++ signals of `DggChannel` say, as events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DggChannelEvent {
    /// `aboutToClose`: the channel is being dropped, so the server can drop the connection once no
    /// split shows DGG chat anymore.
    AboutToClose,
    /// `streamDataChanged`: the stream info changed in any way (viewers, title, ...).
    StreamDataChanged,
    /// `liveStatusChanged`: the broadcast went live or offline.
    LiveStatusChanged,
    /// `onlineChanged`: the set of connected users changed (`NAMES`, `JOIN`, `QUIT`, `USERSDELTA`).
    OnlineChanged,
    /// `pinnedMessageChanged`: the pinned message was set, replaced or removed.
    PinnedMessageChanged,
    /// `pollChanged`: a poll started, got votes or ended.
    PollChanged,
}

/// What the channel needs from the rest of the application (the C++ reads the DGG account and
/// the chat server from `getApp()`).
pub trait DggChannelBackend: Send + Sync {
    /// Whether a DGG account is logged in (`AccountController::dgg.isLoggedIn()`).
    fn is_logged_in(&self) -> bool;

    /// Sends the message as the logged-in user, or tells the user in the chat why it wasn't sent
    /// (`DggChatServer::sendChatMessage`). The message is shown when the server echoes it.
    fn send_chat_message(&self, message: &str);

    /// Reconnects the chat connection (`DggChatServer::reconnect`).
    fn reconnect(&self);
}

#[derive(Default)]
struct State {
    /// Lower-case nick -> user.
    users: HashMap<String, DggUser>,
    /// Lower-case nick -> user, for the users connected right now. Unlike `users` this is an
    /// exact set: it shrinks on `QUIT`.
    online: HashMap<String, DggUser>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    pin: Option<DggPin>,
    poll: Option<DggPoll>,
    stream_info: DggStreamInfo,
}

struct Shared {
    state: Mutex<State>,
    events: broadcast::Sender<DggChannelEvent>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: DggChannelEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }
}

/// The overrides of the virtual methods `DggChannel` has.
struct Hooks<Img, Set> {
    shared: Arc<Shared>,
    backend: Arc<dyn DggChannelBackend>,
    _types: PhantomData<fn() -> (Img, Set)>,
}

impl<Img, Set> ChannelHooks<Img, Set> for Hooks<Img, Set> {
    fn can_send_message(&self) -> bool {
        self.backend.is_logged_in()
    }

    fn is_writable(&self, _ty: ChannelType) -> bool {
        self.backend.is_logged_in()
    }

    fn send_message(&self, message: &str) {
        self.backend.send_chat_message(message);
    }

    /// Whether the broadcast is live on any platform. False until the site was asked.
    fn is_live(&self) -> bool {
        self.shared.state().stream_info.is_live
    }

    /// Shows the Reconnect entry of the split's menu, like Twitch does. Also works after a ban or
    /// "too many connections", where the connection doesn't retry by itself.
    fn can_reconnect(&self) -> bool {
        true
    }

    fn reconnect(&self) {
        self.backend.reconnect();
    }
}

/// The single destiny.gg chat room.
///
/// Dereferences to the [`Channel`] holding the messages.
pub struct DggChannel<Img: 'static, Set: 'static> {
    channel: Channel<Img, Set>,
    shared: Arc<Shared>,
}

impl<Img, Set> std::fmt::Debug for DggChannel<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggChannel")
            .field("channel", &self.channel)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> Deref for DggChannel<Img, Set> {
    type Target = Channel<Img, Set>;

    fn deref(&self) -> &Self::Target {
        &self.channel
    }
}

impl<Img, Set> Drop for DggChannel<Img, Set> {
    fn drop(&mut self) {
        self.shared.emit(DggChannelEvent::AboutToClose);
    }
}

impl<Img, Set> DggChannel<Img, Set> {
    /// The name used to identify the DGG channel in layouts and logs.
    #[must_use]
    pub fn channel_name() -> &'static str {
        CHANNEL_NAME
    }

    /// Creates the channel holding at most `scrollback_limit` messages.
    pub fn new(
        scrollback_limit: usize,
        builder: Arc<dyn ChannelMessages<Img, Set>>,
        backend: Arc<dyn DggChannelBackend>,
    ) -> Self {
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            events,
        });
        let hooks = Hooks {
            shared: Arc::clone(&shared),
            backend,
            _types: PhantomData,
        };
        let channel = Channel::new(CHANNEL_NAME, ChannelType::Dgg, scrollback_limit, builder)
            .with_hooks(Arc::new(hooks));
        Self { channel, shared }
    }

    /// The underlying channel with the messages.
    #[must_use]
    pub fn channel(&self) -> &Channel<Img, Set> {
        &self.channel
    }

    /// Receives the channel's events from now on.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<DggChannelEvent> {
        self.shared.events.subscribe()
    }

    /// What the site last said about the broadcast.
    #[must_use]
    pub fn stream_info(&self) -> DggStreamInfo {
        self.shared.state().stream_info.clone()
    }

    /// Stores the latest answer of the site. Sends [`DggChannelEvent::StreamDataChanged`] if
    /// anything differs, and [`DggChannelEvent::LiveStatusChanged`] if live turned on or off.
    pub fn set_stream_info(&self, info: DggStreamInfo) {
        let live_changed = {
            let mut state = self.shared.state();
            if info == state.stream_info {
                return;
            }
            let live_changed = info.is_live != state.stream_info.is_live;
            state.stream_info = info;
            live_changed
        };
        self.shared.emit(DggChannelEvent::StreamDataChanged);
        if live_changed {
            self.shared.emit(DggChannelEvent::LiveStatusChanged);
        }
    }

    /// Remembers that an event with this key was shown.
    ///
    /// Returns false if it was already seen, so the caller can skip it. This is what keeps the
    /// backlog the server replays after a reconnect from showing messages twice. Only the most
    /// recent keys are kept.
    pub fn mark_seen(&self, key: &str) -> bool {
        let mut state = self.shared.state();
        if state.seen.contains(key) {
            return false;
        }
        state.seen.insert(key.to_owned());
        state.seen_order.push_back(key.to_owned());
        while state.seen_order.len() > MAX_SEEN_KEYS {
            if let Some(oldest) = state.seen_order.pop_front() {
                state.seen.remove(&oldest);
            }
        }
        true
    }

    /// Greys out every message already in the channel from this nick, like a timeout does on
    /// Twitch (the `DISABLED` flag draws the dimmed overlay).
    ///
    /// System lines (including the mute notice itself) are left alone, and messages that arrive
    /// later aren't touched, so someone who is unmuted speaks normally again.
    pub fn disable_messages_from(&self, nick: &str) {
        let login_name = nick.to_lowercase();
        if login_name.is_empty() {
            return;
        }
        let skipped = MessageFlags::SYSTEM | MessageFlags::TIMEOUT | MessageFlags::WHISPER;
        for message in self.channel.message_snapshot() {
            if message.login_name != login_name || message.flags.get().intersects(skipped) {
                continue;
            }
            message.flags.insert(MessageFlags::DISABLED);
        }
    }

    /// Remembers a user seen in chat (a message, `NAMES`, `JOIN`), so their name can be clicked
    /// in other people's messages and the user card has their flairs.
    pub fn note_user(&self, user: &DggUser) {
        note_user(&mut self.shared.state(), user);
    }

    /// The last data seen of the user. `nick` is matched without case.
    #[must_use]
    pub fn find_user(&self, nick: &str) -> Option<DggUser> {
        self.shared.state().users.get(&nick.to_lowercase()).cloned()
    }

    /// The nick as the user spells it, if `nick` is a user seen in chat.
    #[must_use]
    pub fn canonical_nick(&self, nick: &str) -> Option<String> {
        self.shared
            .state()
            .users
            .get(&nick.to_lowercase())
            .map(|user| user.nick.clone())
    }

    /// The nick of every user seen in chat, as each spells it (for completion). In no particular
    /// order.
    #[must_use]
    pub fn nicks(&self) -> Vec<String> {
        self.shared
            .state()
            .users
            .values()
            .map(|user| user.nick.clone())
            .collect()
    }

    /// Replaces the connected users (`NAMES` lists everybody). Also remembers each of them like
    /// [`Self::note_user`].
    pub fn set_online_users(&self, users: &[DggUser]) {
        {
            let mut state = self.shared.state();
            state.online.clear();
            state.online.reserve(users.len());
            for user in users {
                if user.nick.is_empty() || user.is_system() {
                    continue;
                }
                note_user(&mut state, user);
                state.online.insert(user.nick.to_lowercase(), user.clone());
            }
        }
        self.shared.emit(DggChannelEvent::OnlineChanged);
    }

    /// Applies a batch of joins and quits at once (`USERSDELTA`), sending
    /// [`DggChannelEvent::OnlineChanged`] only once. A user that quit is found by nick and, like
    /// in chat-gui, by id (the entries of `quit` may carry only one of them).
    pub fn update_online_users(&self, joined: &[DggUser], quit: &[DggUser]) {
        {
            let mut state = self.shared.state();
            let mut quit_ids = HashSet::new();
            for user in quit {
                if !user.nick.is_empty() {
                    state.online.remove(&user.nick.to_lowercase());
                }
                if user.id > 0 {
                    quit_ids.insert(user.id);
                }
            }
            if !quit_ids.is_empty() {
                // one pass for the whole batch
                state.online.retain(|_, user| !quit_ids.contains(&user.id));
            }

            for user in joined {
                if user.nick.is_empty() || user.is_system() {
                    continue;
                }
                note_user(&mut state, user);
                state.online.insert(user.nick.to_lowercase(), user.clone());
            }
        }
        self.shared.emit(DggChannelEvent::OnlineChanged);
    }

    /// One user connected (`JOIN`).
    pub fn user_joined(&self, user: &DggUser) {
        self.update_online_users(std::slice::from_ref(user), &[]);
    }

    /// One user disconnected (`QUIT`).
    pub fn user_quit(&self, user: &DggUser) {
        self.update_online_users(&[], std::slice::from_ref(user));
    }

    /// A connected user's data changed (`UPDATEUSER`, e.g. a new flair, which moves them to
    /// another section). Like chat-gui, only a user that is in the list is replaced.
    pub fn user_updated(&self, user: &DggUser) {
        if user.nick.is_empty() || user.is_system() {
            return;
        }
        {
            let mut state = self.shared.state();
            let key = user.nick.to_lowercase();
            let mut present = state.online.contains_key(&key);
            if !present && user.id > 0 {
                // the entry is found by id, so a changed nick still replaces it
                let before = state.online.len();
                state.online.retain(|_, online| online.id != user.id);
                present = state.online.len() < before;
            }
            if !present {
                return;
            }
            note_user(&mut state, user);
            state.online.insert(key, user.clone());
        }
        self.shared.emit(DggChannelEvent::OnlineChanged);
    }

    /// Everybody connected right now, in no particular order. Each entry has whatever was last
    /// learned of the user (a message may have told more than `NAMES` did).
    #[must_use]
    pub fn online_users(&self) -> Vec<DggUser> {
        let state = self.shared.state();
        state
            .online
            .iter()
            .map(|(key, user)| {
                // prefer what messages taught (flairs, subscription) over the bare entry from NAMES
                match state.users.get(key) {
                    Some(known) if known.sub_tier > 0 && user.sub_tier == 0 => {
                        let mut merged = user.clone();
                        merged.sub_tier = known.sub_tier;
                        merged.features.clone_from(&known.features);
                        merged
                    }
                    _ => user.clone(),
                }
            })
            .collect()
    }

    /// How many users are connected right now.
    #[must_use]
    pub fn online_count(&self) -> usize {
        self.shared.state().online.len()
    }

    /// The message a moderator pinned, if there is one.
    #[must_use]
    pub fn pinned_message(&self) -> Option<DggPin> {
        self.shared.state().pin.clone()
    }

    /// Sets the pinned message, or clears it with `None`. Sends
    /// [`DggChannelEvent::PinnedMessageChanged`] (nothing if it was clear and stays so).
    pub fn set_pinned_message(&self, pin: Option<DggPin>) {
        {
            let mut state = self.shared.state();
            if pin.is_none() && state.pin.is_none() {
                return;
            }
            state.pin = pin;
        }
        self.shared.emit(DggChannelEvent::PinnedMessageChanged);
    }

    /// The poll that is running, or the one that ended last (it stays so the banner can show the
    /// result). `None` before the first poll.
    #[must_use]
    pub fn poll(&self) -> Option<DggPoll> {
        self.shared.state().poll.clone()
    }

    /// A poll started (`POLLSTART`). It replaces the one that was there; the same poll sent again
    /// (after a reconnect) just refreshes its numbers.
    pub fn start_poll(&self, poll: DggPoll) {
        self.shared.state().poll = Some(poll);
        self.shared.emit(DggChannelEvent::PollChanged);
    }

    /// Somebody voted (`VOTECAST`). `option` is 1-based and 0 if the server did not say (hidden
    /// polls): then only the number of votes grows.
    pub fn add_poll_votes(&self, option: i32, quantity: i64) {
        {
            let mut state = self.shared.state();
            let Some(poll) = state.poll.as_mut().filter(|poll| !poll.ended) else {
                return;
            };
            if quantity <= 0 {
                return;
            }
            // A hidden poll's votes arrive without the option they went to
            if !poll.hidden
                && let Ok(option) = usize::try_from(option)
                && (1..=poll.totals.len()).contains(&option)
            {
                let total = &mut poll.totals[option - 1];
                *total = total.saturating_add(quantity);
            }
            poll.votes_cast = poll.votes_cast.saturating_add(quantity);
        }
        self.shared.emit(DggChannelEvent::PollChanged);
    }

    /// The server counted the user's own vote (`VOTECOUNTED`).
    pub fn mark_poll_vote(&self, option: i32) {
        {
            let mut state = self.shared.state();
            let Some(poll) = state.poll.as_mut().filter(|poll| !poll.ended) else {
                return;
            };
            poll.can_vote = false;
            poll.my_vote = option;
        }
        self.shared.emit(DggChannelEvent::PollChanged);
    }

    /// The poll is over (`POLLSTOP`, with the final numbers) or was cut off (the connection
    /// dropped: no numbers). Returns false if there was no running poll. For a hidden poll the
    /// numbers are shown from now on.
    pub fn end_poll(&self, result: Option<&DggPollEnd>) -> bool {
        {
            let mut state = self.shared.state();
            let Some(poll) = state.poll.as_mut().filter(|poll| !poll.ended) else {
                return false;
            };
            poll.ended = true;
            if let Some(result) = result.filter(|result| result.totals.len() == poll.totals.len()) {
                // The final numbers; they also reveal a hidden poll
                poll.totals.clone_from(&result.totals);
                poll.votes_cast = result.votes_cast;
                poll.hidden = false;
            }
        }
        self.shared.emit(DggChannelEvent::PollChanged);
        true
    }
}

fn note_user(state: &mut State, user: &DggUser) {
    if user.nick.is_empty() || user.is_system() {
        return;
    }
    if state.users.len() >= MAX_USERS {
        // only a cache: everyone who speaks again is back
        state.users.clear();
    }
    let key = user.nick.to_lowercase();
    let mut merged = user.clone();
    if let Some(known) = state.users.get(&key)
        && merged.photo.is_empty()
        && merged.created.is_none()
    {
        // `JOIN` and `NAMES` don't carry the picture, the date or what the user watches: keep
        // what a message told
        merged.photo.clone_from(&known.photo);
        merged.created = known.created;
        merged
            .watching_platform
            .clone_from(&known.watching_platform);
        merged.watching_id.clone_from(&known.watching_id);
    }
    state.users.insert(key, merged);
}
