// SPDX-License-Identifier: MIT
//! Joins channels on one or more read connections. Ported from
//! `src/providers/twitch/TwitchReadConnectionPool.{hpp,cpp}`.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use chat_net::StreamConnector;
use chat_util::ratelimit::{Dispatch, RatelimitBucket};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::IrcMessage;
use crate::connection::{
    ConnectionEvent, ConnectionSettings, ConnectionTiming, ConnectionType, IrcConnection, IrcLogin,
    IrcServerAddress,
};

/// How channels are read (`twitchReadConnectionMode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReadConnectionMode {
    /// One connection with the user's account.
    #[default]
    Authenticated,
    /// One connection without an account.
    Anonymous,
    /// Several connections without an account. Twitch limits joins per user, or per connection if
    /// anonymous, so this joins many channels faster.
    AnonymousParallel,
}

/// Limits for joining channels. Twitch allows 20 joins in 10 seconds; the defaults stay below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinLimits {
    /// Joins that a single connection may send at once.
    pub budget: i32,
    /// When a used join is given back.
    pub cooldown: Duration,
    /// Channels per connection with [`ReadConnectionMode::AnonymousParallel`].
    pub channels_per_connection: usize,
}

impl Default for JoinLimits {
    fn default() -> Self {
        Self {
            budget: 18,
            cooldown: Duration::from_millis(12_500),
            channels_per_connection: 18,
        }
    }
}

/// What happened to the connection of some channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelsChange {
    /// Connected. The channels are being joined.
    Connected,
    /// No longer connected.
    Disconnected,
    /// The server stopped answering. The pool reconnects.
    TimedOut,
    /// Twitch asked for a reconnect. The pool does so.
    ReconnectRequested,
    /// The connection still works.
    Healthy,
}

/// Something that happened in the pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolEvent {
    /// The connection of these channels changed.
    Channels {
        /// Channel names, without `#`.
        names: Vec<String>,
        /// What happened.
        change: ChannelsChange,
    },
    /// Twitch sent a message.
    Message(IrcMessage),
}

/// Whether a channel is visible, so that it is joined before others.
pub type IsVisible = Box<dyn Fn(&str) -> bool + Send>;

enum Command {
    Join(String),
    Part(String),
    Reconnect(IrcServerAddress, IrcLogin),
    Close,
}

/// Handle to the pool task. Dropping it closes all connections.
#[derive(Debug)]
pub struct ReadConnectionPool {
    commands: mpsc::UnboundedSender<Command>,
}

impl ReadConnectionPool {
    /// Starts the pool, which connects on the first [`ReadConnectionPool::reconnect`]. Needs a
    /// Tokio runtime.
    pub fn spawn(
        mode: ReadConnectionMode,
        limits: JoinLimits,
        connector: StreamConnector,
        timing: ConnectionTiming,
        version: &str,
        is_visible: IsVisible,
    ) -> (Self, mpsc::UnboundedReceiver<PoolEvent>) {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        let pool = Pool {
            mode,
            limits,
            connector,
            timing,
            version: version.to_owned(),
            is_visible,
            events,
            settings: None,
            connections: Vec::new(),
            next_id: 1,
            joins: Joins::new(limits),
        };
        tokio::spawn(pool.run(command_rx));
        (Self { commands }, event_rx)
    }

    /// Adds a channel (without `#`) and joins it as soon as possible.
    pub fn join(&self, channel: impl Into<String>) {
        // Sending fails only if the runtime is shutting down.
        let _ = self.commands.send(Command::Join(channel.into()));
    }

    /// Leaves and forgets a channel.
    pub fn part(&self, channel: impl Into<String>) {
        let _ = self.commands.send(Command::Part(channel.into()));
    }

    /// Connects, or closes all connections and connects again. `login` is used only with
    /// [`ReadConnectionMode::Authenticated`].
    pub fn reconnect(&self, server: IrcServerAddress, login: IrcLogin) {
        let _ = self.commands.send(Command::Reconnect(server, login));
    }

    /// Disconnects until the next [`ReadConnectionPool::reconnect`]. Channels are kept.
    pub fn close(&self) {
        let _ = self.commands.send(Command::Close);
    }
}

struct Connection {
    id: u64,
    irc: IrcConnection,
    events: mpsc::UnboundedReceiver<ConnectionEvent>,
    /// Follows the events, not [`IrcConnection::is_connected`], which may already be ahead of them.
    connected: bool,
    channels: Vec<String>,
}

/// The join limit of a single connection.
struct Joins {
    bucket: RatelimitBucket<String>,
    /// Channels in the bucket.
    waiting: Vec<String>,
    /// When used joins are given back, soonest first.
    cooldowns: VecDeque<Instant>,
}

impl Joins {
    fn new(limits: JoinLimits) -> Self {
        Self {
            bucket: RatelimitBucket::new(limits.budget, limits.cooldown),
            waiting: Vec::new(),
            cooldowns: VecDeque::new(),
        }
    }

    /// Queues a join. Returns a channel to join now.
    fn add(&mut self, channel: &str) -> Option<String> {
        if self.waiting.iter().any(|name| name == channel) {
            return None;
        }
        self.waiting.push(channel.to_owned());
        let dispatch = self.bucket.send(channel.to_owned());
        self.started(dispatch)
    }

    /// Waits for a cooldown to end. Returns a channel to join now.
    async fn next(&mut self) -> Option<String> {
        match self.cooldowns.front() {
            Some(end) => tokio::time::sleep_until(*end).await,
            None => std::future::pending().await,
        }
        self.cooldowns.pop_front();
        let dispatch = self.bucket.cooldown_elapsed();
        self.started(dispatch)
    }

    fn started(&mut self, dispatch: Option<Dispatch<String>>) -> Option<String> {
        let Dispatch { item, cooldown } = dispatch?;
        self.waiting.retain(|name| *name != item);
        self.cooldowns.push_back(Instant::now() + cooldown);
        Some(item)
    }
}

struct Pool {
    mode: ReadConnectionMode,
    limits: JoinLimits,
    connector: StreamConnector,
    timing: ConnectionTiming,
    version: String,
    is_visible: IsVisible,
    events: mpsc::UnboundedSender<PoolEvent>,
    /// `None` while the pool should be disconnected.
    settings: Option<ConnectionSettings>,
    connections: Vec<Connection>,
    next_id: u64,
    joins: Joins,
}

impl Pool {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        if !self.is_parallel() {
            self.add_connection();
        }
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None => return,
                    Some(Command::Join(channel)) => self.join(channel),
                    Some(Command::Part(channel)) => self.part(&channel),
                    Some(Command::Reconnect(server, login)) => self.reconnect(server, login),
                    Some(Command::Close) => {
                        self.settings = None;
                        for connection in &self.connections {
                            connection.irc.close();
                        }
                    }
                },
                (id, event) = next_event(&mut self.connections) => self.handle(id, event),
                channel = self.joins.next() => {
                    if let Some(channel) = channel {
                        self.send_join(&channel);
                    }
                }
            }
        }
    }

    fn is_parallel(&self) -> bool {
        self.mode == ReadConnectionMode::AnonymousParallel
    }

    /// Creates a connection and returns its index.
    fn add_connection(&mut self) -> usize {
        let (irc, events) =
            IrcConnection::spawn(self.connector.clone(), self.timing, &self.version);
        if let Some(settings) = &self.settings {
            irc.open(settings.clone());
        }
        self.connections.push(Connection {
            id: self.next_id,
            irc,
            events,
            connected: false,
            channels: Vec::new(),
        });
        self.next_id += 1;
        self.connections.len() - 1
    }

    fn join(&mut self, channel: String) {
        if self
            .connections
            .iter()
            .any(|connection| connection.channels.contains(&channel))
        {
            return;
        }
        let limit = if self.is_parallel() {
            self.limits.channels_per_connection
        } else {
            usize::MAX
        };
        let index = self
            .connections
            .iter()
            .position(|connection| connection.channels.len() < limit)
            .unwrap_or_else(|| self.add_connection());
        let Some(connection) = self.connections.get_mut(index) else {
            return;
        };
        connection.channels.push(channel.clone());
        if connection.connected {
            self.request_join(&channel);
        }
    }

    fn part(&mut self, channel: &str) {
        let Some(index) = self
            .connections
            .iter()
            .position(|connection| connection.channels.iter().any(|name| name == channel))
        else {
            return;
        };
        let parallel = self.is_parallel();
        let connection = &mut self.connections[index];
        connection.channels.retain(|name| name != channel);
        connection.irc.send_raw(&format!("PART #{channel}"));
        if parallel && connection.channels.is_empty() {
            self.connections.remove(index);
        }
    }

    fn reconnect(&mut self, server: IrcServerAddress, login: IrcLogin) {
        let settings = ConnectionSettings {
            server,
            kind: ConnectionType::Read,
            login: match self.mode {
                ReadConnectionMode::Authenticated => login,
                ReadConnectionMode::Anonymous | ReadConnectionMode::AnonymousParallel => {
                    IrcLogin::anonymous()
                }
            },
        };
        for connection in &self.connections {
            connection.irc.open(settings.clone());
        }
        self.settings = Some(settings);
    }

    /// Joins a channel now, or when the join limit allows it. Parallel connections have too few
    /// channels to reach the limit.
    fn request_join(&mut self, channel: &str) {
        if self.is_parallel() {
            self.send_join(channel);
        } else if let Some(channel) = self.joins.add(channel) {
            self.send_join(&channel);
        }
    }

    fn send_join(&self, channel: &str) {
        // The channel may have been left while it waited.
        if let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.channels.iter().any(|name| name == channel))
        {
            connection.irc.send_raw(&format!("JOIN #{channel}"));
        }
    }

    fn handle(&mut self, id: u64, event: ConnectionEvent) {
        let Some(connection) = self.connections.iter_mut().find(|c| c.id == id) else {
            return;
        };
        let mut names = connection.channels.clone();
        match event {
            ConnectionEvent::Connected => {
                connection.connected = true;
                // Stable: visible channels first, otherwise in the order they were added.
                names.sort_by_key(|name| !(self.is_visible)(name));
                for name in &names {
                    self.request_join(name);
                }
                self.emit_channels(names, ChannelsChange::Connected);
            }
            ConnectionEvent::Disconnected => {
                connection.connected = false;
                self.emit_channels(names, ChannelsChange::Disconnected);
            }
            ConnectionEvent::Lost { timed_out: true } => {
                self.emit_channels(names, ChannelsChange::TimedOut);
            }
            // Channels are joined again after a reconnect.
            ConnectionEvent::Lost { timed_out: false } | ConnectionEvent::Unsent(_) => {}
            ConnectionEvent::Heartbeat => self.emit_channels(names, ChannelsChange::Healthy),
            ConnectionEvent::Message(message) if message.command == "RECONNECT" => {
                if let Some(settings) = &self.settings {
                    connection.irc.open(settings.clone());
                }
                // Nothing about the new connection yet: that comes with its `Connected`.
                self.emit_channels(names, ChannelsChange::ReconnectRequested);
            }
            ConnectionEvent::Message(message) => self.emit(PoolEvent::Message(message)),
        }
    }

    fn emit_channels(&self, names: Vec<String>, change: ChannelsChange) {
        if !names.is_empty() {
            self.emit(PoolEvent::Channels { names, change });
        }
    }

    fn emit(&self, event: PoolEvent) {
        // Nobody may be listening any more, for example while the app closes.
        let _ = self.events.send(event);
    }
}

/// The next event of any connection. Cancel safe.
async fn next_event(connections: &mut [Connection]) -> (u64, ConnectionEvent) {
    poll_fn(|context| {
        for connection in connections.iter_mut() {
            if let Poll::Ready(Some(event)) = connection.events.poll_recv(context) {
                return Poll::Ready((connection.id, event));
            }
        }
        Poll::Pending
    })
    .await
}
