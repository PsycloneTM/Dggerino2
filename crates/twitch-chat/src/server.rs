// SPDX-License-Identifier: MIT
//! The connection to Twitch and its open channels. Ported from
//! `src/providers/twitch/TwitchIrcServer.cpp`, with the parts of `TwitchChannel.cpp`,
//! `TwitchAccountManager.cpp` and `controllers/twitch/LiveController.cpp` that talk to Twitch.
//!
//! All network work runs on the Tokio runtime that the server was started on. Methods can be called
//! from any thread.

mod chatters;
pub mod commands;
mod events;
mod lines;
mod providers;
mod requests;
mod sending;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use chat_model::channel::{Channel, ChannelMessages, ChannelType};
use chat_model::color::Rgba;
use chat_model::emote::EmotePtr;
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_sink::MessageContext;
use chat_net::{NetworkClient, StreamConnector, WebSocketPool};
use chat_util::helpers::now_ms;
use emote_providers::EmoteProviders;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use twitch_eventsub::EventSub;
use twitch_helix::Helix;
use twitch_irc::connection::{
    ConnectionEvent, ConnectionSettings, ConnectionTiming, ConnectionType, IrcConnection, IrcLogin,
    IrcServerAddress,
};
use twitch_irc::pool::{
    ChannelsChange, JoinLimits, PoolEvent, ReadConnectionMode, ReadConnectionPool,
};
use url::Url;

use crate::accounts::{AccountManager, TwitchAccount};
use crate::badges::TwitchBadges;
use crate::blocks::Blocks;
use crate::channel::{TwitchChannel, TwitchChannelBackend, UserState};
use crate::emotes::{AccountEmotes, TwitchEmotes};
use crate::host::{TwitchHost, TwitchSettings};
use crate::names::clean_channel_name;
use crate::pubsub::{self, PubSub};
use crate::users::TwitchUsers;
pub use chatters::ChatterLine;
use events::HelixSubscriptions;
use sending::SendLimits;

/// How often the server looks for channels whose stream isn't known yet.
const TICK: Duration = Duration::from_secs(1);
/// Ticks between checks of all streams.
const STREAM_CHECK_TICKS: u64 = 30;
/// Ticks between updates of the chatters.
const CLEANUP_TICKS: u64 = 5 * 60;

/// Where and how to connect.
#[derive(Debug, Clone)]
pub struct ServerOptions {
    /// The IRC server.
    pub address: IrcServerAddress,
    /// `twitchReadConnectionMode`
    pub read_mode: ReadConnectionMode,
    /// Opens the connections.
    pub connector: StreamConnector,
    /// Delays of the connections.
    pub timing: ConnectionTiming,
    /// Limits for joining channels.
    pub limits: JoinLimits,
    /// The version of the application.
    pub version: String,
    /// Where EventSub is, or `None` to go without its events.
    pub event_sub: Option<(WebSocketPool, Url)>,
    /// Where PubSub is, or `None` to go without its events.
    pub pub_sub: Option<(WebSocketPool, String)>,
}

impl ServerOptions {
    /// The usual ones.
    pub fn new(connector: StreamConnector, read_mode: ReadConnectionMode, version: &str) -> Self {
        Self {
            address: IrcServerAddress::default(),
            read_mode,
            connector,
            timing: ConnectionTiming::default(),
            limits: JoinLimits::default(),
            version: version.to_owned(),
            event_sub: Url::parse(twitch_eventsub::controller::URL)
                .ok()
                .map(|url| (WebSocketPool::new("eventsub"), url)),
            pub_sub: Some((WebSocketPool::new("pubsub"), pubsub::URL.to_owned())),
        }
    }
}

struct Connections {
    read: ReadConnectionPool,
    write: IrcConnection,
    event_sub: Option<EventSub>,
    pub_sub: Option<PubSub>,
    address: IrcServerAddress,
    read_mode: ReadConnectionMode,
    runtime: Handle,
}

/// The channels that aren't on Twitch.
#[derive(Debug)]
pub struct SpecialChannels<Img, Set> {
    /// `/whispers`
    pub whispers: Arc<Channel<Img, Set>>,
    /// `/mentions`
    pub mentions: Arc<Channel<Img, Set>>,
    /// `/live`
    pub live: Arc<Channel<Img, Set>>,
    /// `/automod`
    pub automod: Arc<Channel<Img, Set>>,
}

impl<Img, Set> SpecialChannels<Img, Set> {
    fn all(&self) -> [&Arc<Channel<Img, Set>>; 4] {
        [&self.whispers, &self.mentions, &self.live, &self.automod]
    }
}

/// The connection to Twitch, its channels and the user's accounts.
pub struct TwitchServer<Img: Send + Sync + 'static, Set: Send + Sync + 'static> {
    this: Weak<Self>,
    host: Arc<dyn TwitchHost<Img, Set>>,
    builder: Arc<dyn ChannelMessages<Img, Set>>,
    network: NetworkClient,
    helix: Helix,
    providers: Arc<EmoteProviders<Set>>,
    /// The ID of the current account at 7TV, or empty.
    seventv_user_id: Mutex<String>,
    settings: RwLock<Arc<TwitchSettings>>,
    accounts: Mutex<AccountManager>,
    /// The current account.
    user: RwLock<Arc<TwitchAccount>>,
    own_color: Mutex<Option<Rgba>>,
    blocks: Blocks,
    users: TwitchUsers,
    emotes: TwitchEmotes<Set>,
    account_emotes: RwLock<Arc<AccountEmotes<Set>>>,
    global_badges: RwLock<Arc<TwitchBadges<Set>>>,
    channels: Mutex<HashMap<String, Weak<TwitchChannel<Img, Set>>>>,
    special: SpecialChannels<Img, Set>,
    moderated: Mutex<HashSet<String>>,
    last_whisperer: Mutex<String>,
    whisper_users: Mutex<HashSet<String>>,
    /// When `/debug-seventv-presence` was last used.
    last_presence: Mutex<Option<Instant>>,
    send_limits: Mutex<SendLimits>,
    /// The IDs of channels whose stream should be checked at the next tick.
    unchecked_streams: Mutex<Vec<String>>,
    connections: OnceLock<Connections>,
    /// What is being loaded for the current account.
    account_tasks: Mutex<Vec<AbortHandle>>,
}

impl<Img: Send + Sync, Set: Send + Sync> std::fmt::Debug for TwitchServer<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TwitchServer")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn get<T>(shared: &RwLock<Arc<T>>) -> Arc<T> {
    shared
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn set<T>(shared: &RwLock<Arc<T>>, value: T) {
    *shared.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(value);
}

struct Backend<Img: Send + Sync + 'static, Set: Send + Sync + 'static>(
    Weak<TwitchServer<Img, Set>>,
);

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchChannelBackend
    for Backend<Img, Set>
{
    fn user_name(&self) -> String {
        let server = self.0.upgrade();
        server.map_or_else(String::new, |server| server.user().username.clone())
    }

    fn send_message(&self, channel: &str, message: &str) {
        if let Some(server) = self.0.upgrade() {
            server.send_message(channel, message, None);
        }
    }

    fn reconnect(&self) {
        if let Some(server) = self.0.upgrade() {
            server.connect();
        }
    }

    fn channel_closed(&self, channel: &str) {
        if let Some(server) = self.0.upgrade() {
            server.channel_closed(channel);
        }
    }
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// A server that isn't connected yet, see [`Self::start`]. `builder` makes the system messages
    /// of its channels.
    pub fn new(
        host: Arc<dyn TwitchHost<Img, Set>>,
        builder: Arc<dyn ChannelMessages<Img, Set>>,
        network: NetworkClient,
        helix: Helix,
        providers: Arc<EmoteProviders<Set>>,
        settings: TwitchSettings,
        accounts: AccountManager,
    ) -> Arc<Self> {
        let user = accounts.current().clone();
        helix.update(&user.client_id, &user.oauth_token);
        let limit = settings.scrollback_limit;
        let special = |name: &str, kind| {
            let channel = Channel::new(name, kind, limit, builder.clone());
            Arc::new(match host.chat_logger() {
                Some(logger) => channel.with_logger(logger),
                None => channel,
            })
        };
        let special = SpecialChannels {
            whispers: special("/whispers", ChannelType::TwitchWhispers),
            mentions: special("/mentions", ChannelType::TwitchMentions),
            live: special("/live", ChannelType::TwitchLive),
            automod: special("/automod", ChannelType::TwitchAutomod),
        };
        Arc::new_cyclic(|this| Self {
            this: this.clone(),
            special,
            host,
            builder,
            network,
            helix,
            providers,
            seventv_user_id: Mutex::default(),
            settings: RwLock::new(Arc::new(settings)),
            accounts: Mutex::new(accounts),
            user: RwLock::new(Arc::new(user)),
            own_color: Mutex::default(),
            blocks: Blocks::default(),
            users: TwitchUsers::default(),
            emotes: TwitchEmotes::default(),
            account_emotes: RwLock::default(),
            global_badges: RwLock::default(),
            channels: Mutex::default(),
            moderated: Mutex::default(),
            last_whisperer: Mutex::default(),
            whisper_users: Mutex::default(),
            last_presence: Mutex::default(),
            send_limits: Mutex::default(),
            unchecked_streams: Mutex::default(),
            connections: OnceLock::new(),
            account_tasks: Mutex::default(),
        })
    }

    /// Connects, and joins the channels that are open already. Call it once, on a Tokio runtime.
    pub fn start(&self, options: ServerOptions) {
        let weak = self.this.clone();
        let is_visible = move |channel: &str| {
            let server = weak.upgrade();
            server.is_some_and(|server| server.host.is_visible(channel))
        };
        let (read, read_events) = ReadConnectionPool::spawn(
            options.read_mode,
            options.limits,
            options.connector.clone(),
            options.timing,
            &options.version,
            Box::new(is_visible),
        );
        let (write, write_events) =
            IrcConnection::spawn(options.connector, options.timing, &options.version);
        let event_sub = options.event_sub.map(|(pool, url)| {
            let api = HelixSubscriptions(self.this.clone());
            let weak = self.this.clone();
            EventSub::spawn(pool, url, api, move |event| {
                if let Some(server) = weak.upgrade() {
                    server.handle_event(&event);
                }
            })
        });
        let pub_sub = options.pub_sub.and_then(|(pool, url)| {
            let weak = self.this.clone();
            let created = PubSub::new(
                pool,
                &url,
                pubsub::PING_INTERVAL,
                &Handle::current(),
                move |event| {
                    if let Some(server) = weak.upgrade() {
                        server.handle_pubsub_event(event);
                    }
                },
            );
            created
                .inspect_err(|error| tracing::error!(target: "twitch.pubsub", "{error}"))
                .ok()
        });
        let connections = Connections {
            event_sub,
            pub_sub,
            read,
            write,
            address: options.address,
            read_mode: options.read_mode,
            runtime: Handle::current(),
        };
        if self.connections.set(connections).is_err() {
            tracing::error!(target: "twitch", "the Twitch server was started twice");
            return;
        }

        if let Some(connections) = self.connections.get() {
            for channel in self.channels() {
                connections.read.join(channel.name());
            }
        }
        tokio::spawn(Self::handle_events(
            self.this.clone(),
            read_events,
            write_events,
        ));
        tokio::spawn(Self::tick(self.this.clone()));
        self.listen_to_providers();
        self.spawn(|server| async move { server.users.run(&server.helix).await });
        self.spawn(|server| async move { server.load_global_badges().await });
        self.connect();
        self.load_account();
    }

    /// Runs `task` in the background, once the server is started.
    fn spawn<F: Future<Output = ()> + Send + 'static>(
        &self,
        task: impl FnOnce(Arc<Self>) -> F,
    ) -> Option<AbortHandle> {
        let runtime = &self.connections.get()?.runtime;
        let server = self.this.upgrade()?;
        Some(runtime.spawn(task(server)).abort_handle())
    }

    async fn handle_events(
        this: Weak<Self>,
        mut read: mpsc::UnboundedReceiver<PoolEvent>,
        mut write: mpsc::UnboundedReceiver<ConnectionEvent>,
    ) {
        loop {
            tokio::select! {
                Some(event) = read.recv() => {
                    let Some(server) = this.upgrade() else { return };
                    server.handle_read_event(event);
                }
                Some(event) = write.recv() => {
                    let Some(server) = this.upgrade() else { return };
                    match event {
                        ConnectionEvent::Message(line) => server.handle_write_line(&line),
                        ConnectionEvent::Unsent(line) => server.report_unsent(&line),
                        _ => {}
                    }
                }
                else => return,
            }
        }
    }

    async fn tick(this: Weak<Self>) {
        let mut ticks: u64 = 0;
        loop {
            tokio::time::sleep(TICK).await;
            ticks += 1;
            let Some(server) = this.upgrade() else {
                return;
            };
            let unchecked = std::mem::take(&mut *lock(&server.unchecked_streams));
            server.check_streams(unchecked);
            if ticks.is_multiple_of(STREAM_CHECK_TICKS) {
                let channels = server.channels();
                let ids = channels.iter().map(|channel| channel.room_id());
                server.check_streams(ids.filter(|id| !id.is_empty()).collect());
            }
            if ticks.is_multiple_of(CLEANUP_TICKS) {
                for channel in server.channels() {
                    channel.threads().remove_expired();
                    server.refresh_chatters(&channel);
                }
            }
        }
    }

    fn handle_read_event(&self, event: PoolEvent) {
        let (names, change) = match event {
            PoolEvent::Message(line) => return self.handle_line(&line, now_ms()),
            PoolEvent::Channels { names, change } => (names, change),
        };
        let channels: Vec<_> = names.iter().filter_map(|name| self.channel(name)).collect();
        match change {
            ChannelsChange::Connected => self.add_connected_lines(&channels),
            ChannelsChange::Disconnected => {
                let line = self.builder.system_message("disconnected");
                line.flags.insert(MessageFlags::DISCONNECTED_MESSAGE);
                let line = Arc::new(line);
                for channel in &channels {
                    channel.add_message(line.clone(), MessageContext::Original, None);
                    channel.mark_disconnected();
                }
            }
            ChannelsChange::TimedOut => {
                self.add_global_system_message("Server connection timed out, reconnecting");
            }
            ChannelsChange::ReconnectRequested => {
                self.add_global_system_message(
                    "Twitch Servers requested us to reconnect, reconnecting",
                );
                self.mark_connected(&channels);
            }
            ChannelsChange::Healthy => self.mark_connected(&channels),
        }
    }

    fn mark_connected(&self, channels: &[Arc<TwitchChannel<Img, Set>>]) {
        let now = now_ms();
        for channel in channels {
            channel.mark_connected(now);
        }
    }

    fn add_connected_lines(&self, channels: &[Arc<TwitchChannel<Img, Set>>]) {
        let line = |text: &str| {
            let line = self.builder.system_message(text);
            line.flags.insert(MessageFlags::CONNECTED_MESSAGE);
            Arc::new(line)
        };
        let (connected, reconnected) = (line("connected"), line("reconnected"));
        for channel in channels {
            let last = channel.last_message();
            let last = last.filter(|last| last.flags.contains(MessageFlags::DISCONNECTED_MESSAGE));
            if let Some(last) = last {
                channel.replace_message(&last, &reconnected);
            } else {
                channel.add_message(connected.clone(), MessageContext::Original, None);
            }
        }
    }

    /// Connects, or connects again.
    pub fn connect(&self) {
        let Some(connections) = self.connections.get() else {
            return;
        };
        self.connect_to_write();
        let login = login(&self.user());
        connections
            .read
            .reconnect(connections.address.clone(), login);
        self.spawn(|server| async move { server.load_moderated_channels().await });
    }

    fn connect_to_write(&self) {
        if let Some(connections) = self.connections.get() {
            connections.write.open(ConnectionSettings {
                server: connections.address.clone(),
                kind: ConnectionType::Write,
                login: login(&self.user()),
            });
        }
    }

    // ---- what is known ----

    /// The application.
    pub fn host(&self) -> &dyn TwitchHost<Img, Set> {
        &*self.host
    }

    /// The API.
    pub fn helix(&self) -> &Helix {
        &self.helix
    }

    /// Makes other requests.
    pub fn network(&self) -> &NetworkClient {
        &self.network
    }

    /// The settings.
    pub fn settings(&self) -> Arc<TwitchSettings> {
        get(&self.settings)
    }

    /// Uses other settings from now on.
    pub fn set_settings(&self, settings: TwitchSettings) {
        set(&self.settings, settings);
    }

    /// Users by their ID.
    pub fn users(&self) -> &TwitchUsers {
        &self.users
    }

    /// The users that the user blocked.
    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    /// The colour of the user's own name. It isn't known until the user has written something.
    pub fn own_color(&self) -> Option<Rgba> {
        *lock(&self.own_color)
    }

    /// The badges of all channels.
    pub fn global_badges(&self) -> Arc<TwitchBadges<Set>> {
        get(&self.global_badges)
    }

    /// The emotes that the user can send.
    pub fn account_emotes(&self) -> Arc<AccountEmotes<Set>> {
        get(&self.account_emotes)
    }

    /// A Twitch emote by its ID.
    pub fn twitch_emote(&self, id: &str, name: &str) -> EmotePtr<Set> {
        self.emotes
            .get(id, name, &|images| self.host.image_set(images))
    }

    /// Who whispered last.
    pub fn last_whisperer(&self) -> String {
        lock(&self.last_whisperer).clone()
    }

    // ---- accounts ----

    /// The current account.
    pub fn user(&self) -> Arc<TwitchAccount> {
        get(&self.user)
    }

    /// Whether anybody is logged in.
    pub fn is_logged_in(&self) -> bool {
        !self.user().is_anonymous()
    }

    /// Reads or changes the accounts. If another one is current afterwards, or its login changed,
    /// that is used from now on. The caller saves them.
    pub fn with_accounts<T>(&self, change: impl FnOnce(&mut AccountManager) -> T) -> T {
        let (answer, user) = {
            let mut accounts = lock(&self.accounts);
            let answer = change(&mut accounts);
            (answer, accounts.current().clone())
        };
        if *self.user() != user {
            self.helix.update(&user.client_id, &user.oauth_token);
            set(&self.user, user);
            *lock(&self.own_color) = None;
            self.account_changed();
        }
        answer
    }

    fn account_changed(&self) {
        // C++ keeps the VIP and staff state and the list of the account before.
        lock(&self.moderated).clear();
        for channel in self.channels() {
            channel.update_user_state(|user| *user = UserState::default());
            self.refresh_follower_emotes(&channel);
            self.refresh_subscriptions(&channel);
        }
        // Twitch only gives badges and cheer emotes to someone who is logged in.
        if self.is_logged_in() {
            self.spawn(|server| async move { server.load_global_badges().await });
            for channel in self.channels() {
                if !channel.room_id().is_empty() {
                    self.refresh_badges(&channel);
                    self.refresh_cheer_emotes(&channel);
                }
            }
        }
        if let Some(connections) = self.connections.get() {
            if connections.read_mode == ReadConnectionMode::Authenticated {
                self.connect();
            } else {
                self.connect_to_write();
                self.spawn(|server| async move { server.load_moderated_channels().await });
            }
        }
        self.load_account();
    }

    // ---- channels ----

    /// The channels that aren't on Twitch.
    pub fn special_channels(&self) -> &SpecialChannels<Img, Set> {
        &self.special
    }

    /// The open channels.
    pub fn channels(&self) -> Vec<Arc<TwitchChannel<Img, Set>>> {
        let channels = lock(&self.channels);
        channels.values().filter_map(Weak::upgrade).collect()
    }

    /// An open channel by its login name.
    pub fn channel(&self, name: &str) -> Option<Arc<TwitchChannel<Img, Set>>> {
        lock(&self.channels).get(name)?.upgrade()
    }

    /// An open channel by its ID.
    pub fn channel_by_id(&self, id: &str) -> Option<Arc<TwitchChannel<Img, Set>>> {
        let mut channels = self.channels().into_iter();
        channels.find(|channel| channel.room_id() == id && channel.name().matches(':').count() < 2)
    }

    /// Joins a channel, unless it is open already. It is left once nobody holds on to it.
    pub fn open_channel(&self, name: &str) -> Arc<TwitchChannel<Img, Set>> {
        let name = clean_channel_name(name);
        let channel = {
            let mut channels = lock(&self.channels);
            if let Some(channel) = channels.get(&name).and_then(Weak::upgrade) {
                return channel;
            }
            let limit = self.settings().scrollback_limit;
            let backend = Arc::new(Backend(self.this.clone()));
            let logger = self.host.chat_logger();
            let channel = TwitchChannel::new(&name, limit, self.builder.clone(), backend, logger);
            let channel = Arc::new(channel);
            channels.insert(name.clone(), Arc::downgrade(&channel));
            channel
        };
        let is_mod = lock(&self.moderated).contains(&name);
        channel.update_user_state(|user| user.is_mod = is_mod);
        if let Some(connections) = self.connections.get()
            && !name.starts_with('/')
        {
            connections.read.join(name);
        }
        channel
    }

    fn channel_closed(&self, name: &str) {
        {
            let mut channels = lock(&self.channels);
            // Somebody may have opened it again meanwhile.
            if channels.get(name).is_none_or(|one| one.strong_count() > 0) {
                return;
            }
            channels.remove(name);
        }
        if let Some(connections) = self.connections.get() {
            connections.read.part(name);
        }
    }

    /// Adds a line to all channels.
    pub fn add_global_system_message(&self, text: &str) {
        self.add_to_all(&Arc::new(self.builder.system_message(text)));
    }

    fn add_to_all(&self, line: &Arc<Message<Img, Set>>) {
        for channel in self.channels() {
            channel.add_message(line.clone(), MessageContext::Original, None);
        }
    }
}

fn login(account: &TwitchAccount) -> IrcLogin {
    if account.is_anonymous() {
        IrcLogin::anonymous()
    } else {
        IrcLogin::account(&account.username, &account.oauth_token)
    }
}
