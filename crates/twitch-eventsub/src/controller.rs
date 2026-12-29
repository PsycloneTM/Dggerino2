// SPDX-License-Identifier: MIT
//! The connections to EventSub and what they are subscribed to. Ported from
//! `src/providers/twitch/eventsub/Controller.cpp` and the session of `lib/twitch-eventsub-ws`.
//!
//! One task owns everything, so nothing has to be locked. A connection belongs to the account whose
//! subscriptions it has.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chat_net::{WebSocketHandle, WebSocketListener, WebSocketOptions, WebSocketPool};
use chat_util::backoff::ExponentialBackoff;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;
use url::Url;

use crate::events::Event;

/// Where Twitch sends events.
pub const URL: &str = "wss://eventsub.wss.twitch.tv/ws";
/// How long after a missed keepalive a connection is given up.
const KEEPALIVE_MARGIN: Duration = Duration::from_secs(5);
/// How long Twitch may take for its first message.
const WELCOME_TIMEOUT: Duration = Duration::from_secs(20);

/// What to be told about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SubscriptionRequest {
    /// Such as `channel.moderate`.
    pub kind: String,
    /// The version of that.
    pub version: String,
    /// The ID of the user that asks.
    pub owner_id: String,
    /// Such as `broadcaster_user_id` and an ID.
    pub conditions: Vec<(String, String)>,
}

/// Why a subscription wasn't made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscribeError {
    /// It could work later.
    Retry,
    /// Trying again is of no use.
    Failed,
}

/// Makes and ends subscriptions with Twitch's API.
pub trait SubscriptionApi: Send + Sync + 'static {
    /// Subscribes the session. Gives the subscription's ID.
    fn create(
        &self,
        request: &SubscriptionRequest,
        session_id: &str,
    ) -> impl Future<Output = Result<String, SubscribeError>> + Send;

    /// Ends a subscription.
    fn delete(&self, id: &str) -> impl Future<Output = ()> + Send;
}

/// An event and when Twitch sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// The event.
    pub event: Event,
    /// In milliseconds since the Unix epoch.
    pub time_ms: i64,
}

impl Notification {
    /// Reads a message of the type `notification`.
    pub fn parse(message: &Value) -> Option<Self> {
        let metadata = &message["metadata"];
        let kind = metadata["subscription_type"].as_str()?;
        Some(Self {
            event: Event::parse(kind, &message["payload"]["event"])?,
            time_ms: chat_util::helpers::unix_ms(metadata["message_timestamp"].as_str()?)?,
        })
    }
}

type SessionKey = u64;

enum Command {
    Subscribe(SubscriptionRequest),
    Unsubscribe(SubscriptionRequest),
    Retry(SubscriptionRequest),
    Created(
        SubscriptionRequest,
        SessionKey,
        Result<String, SubscribeError>,
    ),
    Deleted(SubscriptionRequest),
    Text(SessionKey, Vec<u8>),
    Closed(SessionKey),
    Log,
}

/// Keeps a subscription until it is dropped.
pub struct SubscriptionHandle {
    request: SubscriptionRequest,
    commands: mpsc::UnboundedSender<Command>,
}

impl std::fmt::Debug for SubscriptionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SubscriptionHandle")
            .field(&self.request)
            .finish()
    }
}

impl SubscriptionHandle {
    /// What it is for.
    pub fn request(&self) -> &SubscriptionRequest {
        &self.request
    }
}

impl Drop for SubscriptionHandle {
    fn drop(&mut self) {
        let _ = self
            .commands
            .send(Command::Unsubscribe(self.request.clone()));
    }
}

/// Receives events from Twitch. Everything ends when it and all handles are dropped.
pub struct EventSub {
    commands: mpsc::UnboundedSender<Command>,
}

impl std::fmt::Debug for EventSub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventSub").finish_non_exhaustive()
    }
}

impl EventSub {
    /// Starts the task, which connects once there is a subscription. Needs a Tokio runtime.
    pub fn spawn(
        pool: WebSocketPool,
        url: Url,
        api: impl SubscriptionApi,
        on_event: impl Fn(Notification) + Send + 'static,
    ) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let task = Task {
            commands: commands.downgrade(),
            pool,
            url,
            api: Arc::new(api),
            on_event: Box::new(on_event),
            subscriptions: HashMap::new(),
            sessions: HashMap::new(),
            next_session: 0,
        };
        tokio::spawn(task.run(receiver));
        Self { commands }
    }

    /// Writes the subscriptions and connections to the log.
    pub fn log(&self) {
        let _ = self.commands.send(Command::Log);
    }

    /// Asks for events, until the handle is dropped. Asking for the same twice is fine.
    pub fn subscribe(&self, request: SubscriptionRequest) -> SubscriptionHandle {
        let _ = self.commands.send(Command::Subscribe(request.clone()));
        SubscriptionHandle {
            request,
            commands: self.commands.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// For a connection to be ready, or for a request to Twitch to be tried again.
    Waiting,
    /// Twitch was asked.
    Subscribing,
    Subscribed {
        id: String,
    },
    Unsubscribing,
    Failed,
}

struct Subscription {
    handles: usize,
    state: State,
    /// 500 ms to 16 s
    backoff: ExponentialBackoff<6>,
}

impl Subscription {
    fn new() -> Self {
        Self {
            handles: 0,
            state: State::Waiting,
            backoff: ExponentialBackoff::new(Duration::from_millis(500)),
        }
    }
}

struct Session {
    _socket: WebSocketHandle,
    /// The ID that Twitch gave it, once it is ready.
    id: Option<String>,
    /// The user whose subscriptions it has.
    owner: Option<String>,
    subscriptions: HashSet<SubscriptionRequest>,
    /// When it is given up, unless something arrives before.
    deadline: Instant,
    keepalive: Duration,
    /// The session that this one replaces, as Twitch asked.
    replaces: Option<SessionKey>,
}

struct Task<A> {
    /// Weak, so that the task ends when nobody can ask it for anything.
    commands: mpsc::WeakUnboundedSender<Command>,
    pool: WebSocketPool,
    url: Url,
    api: Arc<A>,
    on_event: Box<dyn Fn(Notification) + Send>,
    subscriptions: HashMap<SubscriptionRequest, Subscription>,
    sessions: HashMap<SessionKey, Session>,
    next_session: SessionKey,
}

struct Listener {
    session: SessionKey,
    commands: mpsc::WeakUnboundedSender<Command>,
}

impl Listener {
    fn send(&self, command: Command) {
        if let Some(commands) = self.commands.upgrade() {
            let _ = commands.send(command);
        }
    }
}

impl WebSocketListener for Listener {
    fn on_open(&self) {}

    fn on_text_message(&self, data: &[u8]) {
        self.send(Command::Text(self.session, data.to_vec()));
    }

    fn on_binary_message(&self, _data: &[u8]) {}

    fn on_close(&self) {
        self.send(Command::Closed(self.session));
    }
}

impl<A: SubscriptionApi> Task<A> {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        loop {
            let deadline = self.sessions.values().map(|session| session.deadline).min();
            // Without sessions there is nothing to watch.
            let deadline = deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.handle(command),
                    None => return,
                },
                () = tokio::time::sleep_until(deadline) => self.close_silent_sessions(),
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Subscribe(request) => {
                let new = Subscription::new;
                let entry = self.subscriptions.entry(request.clone());
                let subscription = entry.or_insert_with(new);
                let is_new = subscription.handles == 0 && subscription.state == State::Waiting;
                subscription.handles += 1;
                if is_new || subscription.state == State::Failed {
                    subscription.backoff.reset();
                    self.try_subscribe(&request);
                }
            }
            Command::Unsubscribe(request) => self.unsubscribe(&request),
            Command::Retry(request) => {
                let subscription = self.subscriptions.get(&request);
                if subscription.is_some_and(|s| s.state == State::Waiting) {
                    self.try_subscribe(&request);
                }
            }
            Command::Created(request, session, result) => self.created(&request, session, result),
            Command::Deleted(request) => {
                for session in self.sessions.values_mut() {
                    session.remove(&request);
                }
                let subscription = self.subscriptions.get(&request);
                if subscription.is_some_and(|s| s.state == State::Unsubscribing) {
                    // Somebody may want it again by now.
                    self.try_subscribe(&request);
                }
            }
            Command::Text(session, data) => self.receive(session, &data),
            Command::Closed(session) => self.close(session),
            Command::Log => self.log(),
        }
    }

    /// `Controller::debug`.
    fn log(&self) {
        for (request, subscription) in &self.subscriptions {
            let mut sessions = self.sessions.values();
            let session = sessions.find(|session| session.subscriptions.contains(request));
            let session = session.map_or("DEAD", |session| session.id.as_deref().unwrap_or("-"));
            tracing::info!("{request:?} ({:?}) -> {session}", subscription.state);
        }
        for session in self.sessions.values() {
            let count = session.subscriptions.len();
            tracing::info!("session {:?} has {count} subscriptions", session.id);
        }
    }

    /// Sends a command to this task after `delay`.
    fn later(&self, delay: Duration, command: Command) {
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(commands) = commands.upgrade() {
                let _ = commands.send(command);
            }
        });
    }

    fn retry_later(&mut self, request: &SubscriptionRequest) {
        if let Some(subscription) = self.subscriptions.get_mut(request) {
            subscription.state = State::Waiting;
            let delay = subscription.backoff.next_delay();
            self.later(delay, Command::Retry(request.clone()));
        }
    }

    /// Asks Twitch, if there is a connection for it. If not, the request waits for one.
    fn try_subscribe(&mut self, request: &SubscriptionRequest) {
        let Some(subscription) = self.subscriptions.get_mut(request) else {
            return;
        };
        if subscription.handles == 0 {
            self.subscriptions.remove(request);
            return;
        }
        let fits = |session: &&mut Session| {
            session
                .owner
                .as_deref()
                .is_none_or(|o| o == request.owner_id)
        };
        let mut sessions: Vec<_> = self.sessions.iter_mut().collect();
        sessions.sort_by_key(|(key, _)| **key);
        let mut has_new_session = false;
        for (&key, session) in sessions {
            let Some(id) = session.id.clone() else {
                has_new_session = true;
                continue;
            };
            if !fits(&&mut *session) {
                continue;
            }
            subscription.state = State::Subscribing;
            session.owner = Some(request.owner_id.clone());
            session.subscriptions.insert(request.clone());
            let (api, request) = (self.api.clone(), request.clone());
            let commands = self.commands.clone();
            tokio::spawn(async move {
                let result = api.create(&request, &id).await;
                if let Some(commands) = commands.upgrade() {
                    let _ = commands.send(Command::Created(request, key, result));
                }
            });
            return;
        }
        subscription.state = State::Waiting;
        if !has_new_session {
            self.connect(self.url.clone(), None);
        }
    }

    fn created(
        &mut self,
        request: &SubscriptionRequest,
        key: SessionKey,
        result: Result<String, SubscribeError>,
    ) {
        let has_session = self.sessions.contains_key(&key);
        let Some(subscription) = self.subscriptions.get_mut(request) else {
            return;
        };
        if result.is_err()
            && let Some(session) = self.sessions.get_mut(&key)
        {
            session.remove(request);
        }
        match result {
            Ok(id) if has_session => {
                subscription.state = State::Subscribed { id };
                subscription.backoff.reset();
                if subscription.handles == 0 {
                    self.delete(request);
                }
            }
            // The connection ended meanwhile.
            Ok(_) => self.try_subscribe(request),
            Err(SubscribeError::Retry) => self.retry_later(request),
            Err(SubscribeError::Failed) => {
                tracing::warn!(target: "twitch.eventsub", ?request, "the subscription failed");
                subscription.state = State::Failed;
                if subscription.handles == 0 {
                    self.subscriptions.remove(request);
                }
            }
        }
    }

    fn unsubscribe(&mut self, request: &SubscriptionRequest) {
        let Some(subscription) = self.subscriptions.get_mut(request) else {
            return;
        };
        subscription.handles = subscription.handles.saturating_sub(1);
        if subscription.handles > 0 {
            return;
        }
        match subscription.state {
            State::Subscribed { .. } => self.delete(request),
            State::Waiting | State::Failed => {
                self.subscriptions.remove(request);
            }
            // Seen to when Twitch answers.
            State::Subscribing | State::Unsubscribing => {}
        }
    }

    /// Ends a subscription at Twitch.
    fn delete(&mut self, request: &SubscriptionRequest) {
        let Some(subscription) = self.subscriptions.get_mut(request) else {
            return;
        };
        let State::Subscribed { id } =
            std::mem::replace(&mut subscription.state, State::Unsubscribing)
        else {
            return;
        };
        let (api, commands) = (self.api.clone(), self.commands.clone());
        let request = request.clone();
        tokio::spawn(async move {
            api.delete(&id).await;
            if let Some(commands) = commands.upgrade() {
                let _ = commands.send(Command::Deleted(request));
            }
        });
    }

    // ---- connections ----

    fn connect(&mut self, url: Url, replaces: Option<SessionKey>) {
        let key = self.next_session;
        self.next_session += 1;
        let listener = Listener {
            session: key,
            commands: self.commands.clone(),
        };
        let options = WebSocketOptions {
            url,
            headers: Vec::new(),
        };
        let session = Session {
            _socket: self.pool.create_socket(options, Arc::new(listener)),
            id: None,
            owner: None,
            subscriptions: HashSet::new(),
            deadline: Instant::now() + WELCOME_TIMEOUT,
            keepalive: WELCOME_TIMEOUT,
            replaces,
        };
        self.sessions.insert(key, session);
    }

    fn receive(&mut self, key: SessionKey, data: &[u8]) {
        let Some(session) = self.sessions.get_mut(&key) else {
            return;
        };
        session.deadline = Instant::now() + session.keepalive;
        let Ok(message) = serde_json::from_slice::<Value>(data) else {
            tracing::warn!(target: "twitch.eventsub", "got something that isn't JSON");
            return;
        };
        match message["metadata"]["message_type"].as_str() {
            Some("session_welcome") => self.welcome(key, &message["payload"]["session"]),
            Some("session_keepalive") => {}
            Some("session_reconnect") => {
                let url = message["payload"]["session"]["reconnect_url"].as_str();
                // Twitch keeps this connection until the new one is ready.
                match url.and_then(|url| Url::parse(url).ok()) {
                    Some(url) if ["ws", "wss"].contains(&url.scheme()) => {
                        self.connect(url, Some(key));
                    }
                    _ => self.close(key),
                }
            }
            Some("notification") => match Notification::parse(&message) {
                Some(notification) => (self.on_event)(notification),
                None => tracing::warn!(
                    target: "twitch.eventsub",
                    kind = %message["metadata"]["subscription_type"],
                    action = %message["payload"]["event"]["action"],
                    "an event isn't known"
                ),
            },
            Some("revocation") => self.revoked(key, &message["payload"]["subscription"]),
            _ => {
                tracing::debug!(target: "twitch.eventsub", "a message has an unknown type");
            }
        }
    }

    fn welcome(&mut self, key: SessionKey, info: &Value) {
        let Some(session) = self.sessions.get_mut(&key) else {
            return;
        };
        session.id = info["id"].as_str().map(str::to_owned);
        if let Some(seconds) = info["keepalive_timeout_seconds"].as_u64() {
            session.keepalive = Duration::from_secs(seconds) + KEEPALIVE_MARGIN;
        }
        session.deadline = Instant::now() + session.keepalive;
        // The subscriptions of a session that this one replaces move over by themselves.
        let replaced = session.replaces.take();
        if let Some(replaced) = replaced.and_then(|key| self.sessions.remove(&key))
            && let Some(session) = self.sessions.get_mut(&key)
        {
            session.owner = replaced.owner;
            session.subscriptions = replaced.subscriptions;
        }
        let waiting = self.subscriptions.iter();
        let waiting = waiting.filter(|(_, subscription)| subscription.state == State::Waiting);
        let waiting: Vec<_> = waiting.map(|(request, _)| request.clone()).collect();
        for request in waiting {
            self.try_subscribe(&request);
        }
    }

    /// Twitch ended a subscription, for example as the user isn't a moderator any more.
    fn revoked(&mut self, key: SessionKey, info: &Value) {
        let revoked = info["id"].as_str().unwrap_or_default();
        for (request, subscription) in &mut self.subscriptions {
            if matches!(&subscription.state, State::Subscribed { id } if id == revoked) {
                subscription.state = State::Failed;
                if let Some(session) = self.sessions.get_mut(&key) {
                    session.remove(request);
                }
            }
        }
    }

    fn close_silent_sessions(&mut self) {
        let now = Instant::now();
        let silent = self.sessions.iter().filter(|(_, s)| s.deadline <= now);
        let silent: Vec<_> = silent.map(|(key, _)| *key).collect();
        for key in silent {
            tracing::debug!(target: "twitch.eventsub", "a connection is silent");
            self.close(key);
        }
    }

    /// Forgets a connection and makes its subscriptions again.
    fn close(&mut self, key: SessionKey) {
        let Some(session) = self.sessions.remove(&key) else {
            return;
        };
        let requests: Vec<_> = if session.id.is_some() {
            session.subscriptions.into_iter().collect()
        } else {
            // It never worked, so those that waited for it wait longer.
            let waiting = self.subscriptions.iter();
            let waiting = waiting.filter(|(_, s)| s.state == State::Waiting);
            let waiting: Vec<_> = waiting.map(|(request, _)| request.clone()).collect();
            for request in waiting {
                self.retry_later(&request);
            }
            return;
        };
        for request in requests {
            let Some(subscription) = self.subscriptions.get_mut(&request) else {
                continue;
            };
            // For the others, an answer of Twitch is on its way.
            if matches!(subscription.state, State::Subscribed { .. }) {
                subscription.backoff.reset();
                self.try_subscribe(&request);
            }
        }
    }
}

impl Session {
    fn remove(&mut self, request: &SubscriptionRequest) {
        self.subscriptions.remove(request);
        if self.subscriptions.is_empty() {
            self.owner = None;
        }
    }
}
