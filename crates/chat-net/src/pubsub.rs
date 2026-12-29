// SPDX-License-Identifier: MIT
//! Live-update pub/sub plumbing over WebSocket.
//! Ported from `providers/liveupdates/BasicPubSubClient.hpp` and
//! `providers/liveupdates/BasicPubSubManager.hpp`.
//!
//! [`PubSubManager`] pools WebSocket connections. Each connection holds at
//! most `max_subscriptions` topics. Subscriptions that do not fit on an open
//! connection wait in a pending queue; a new connection is opened for them and
//! the queue is drained when that connection opens. If a connection that was
//! open closes, its topics are re-subscribed elsewhere. If a connection fails
//! before opening, its topics go back to the pending queue and a new attempt is
//! made after an exponential backoff.
//!
//! # Runtime
//!
//! `subscribe` and the reconnect logic spawn tasks, so they must be called from
//! within a Tokio runtime.
//!
//! # Differences from the C++ implementation
//!
//! * `unsubscribe` also removes the topic from the pending queue (C++ would
//!   subscribe it as soon as a connection opened).
//! * After a failed connection attempt no retry is scheduled if there is
//!   nothing left to subscribe (C++ retries unconditionally).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use chat_util::backoff::ExponentialBackoff;
use tokio::runtime::Handle;
use tokio::time::Instant;

use crate::types::NetworkError;
use crate::websocket::{
    SendError, WebSocketHandle, WebSocketListener, WebSocketOptions, WebSocketPool,
};

/// Default maximum number of subscriptions per connection (C++
/// `BasicPubSubClient::maxSubscriptions`).
pub const DEFAULT_MAX_SUBSCRIPTIONS: usize = 100;

/// Default delay before the first reconnect attempt after a failed connection.
pub const DEFAULT_RECONNECT_DELAY: Duration = Duration::from_millis(1000);

/// A subscription topic that can be encoded for transmission over WebSocket.
pub trait Subscription:
    Send + Sync + Clone + PartialEq + Eq + std::hash::Hash + std::fmt::Debug + 'static
{
    /// Encodes this subscription as a WebSocket text message payload.
    fn encode_subscribe(&self) -> Vec<u8>;

    /// Encodes an unsubscription for this topic as a WebSocket text message payload. Nothing is
    /// sent if it is empty.
    fn encode_unsubscribe(&self) -> Vec<u8>;
}

/// What a message means for the connection that it came from. `()` stands for [`Self::Nothing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AfterMessage {
    /// It goes on.
    #[default]
    Nothing,
    /// It is closed, and its topics are subscribed on another one.
    Reconnect,
    /// It is closed once nothing came for this long.
    SilenceLimit(Duration),
}

impl From<()> for AfterMessage {
    fn from((): ()) -> Self {
        Self::Nothing
    }
}

type MessageHandler = Arc<dyn Fn(&[u8]) -> AfterMessage + Send + Sync>;

/// A message sent to the server at an interval.
#[derive(Clone)]
struct Ping {
    message: Arc<[u8]>,
    interval: Duration,
}

/// One pooled connection (C++ `BasicPubSubClient`).
struct Client<S> {
    handle: WebSocketHandle,
    subscriptions: HashSet<S>,
    open: bool,
    last_message: Instant,
    silence_limit: Option<Duration>,
    /// The number of the [`keep_alive`] task that looks after it.
    watcher: u32,
}

impl<S: Subscription> Client<S> {
    /// Subscribes unless the connection is full. Returns `true` if the topic is
    /// subscribed on this client afterwards (also when it already was).
    fn subscribe(&mut self, sub: &S, max: usize) -> bool {
        if self.subscriptions.len() >= max {
            return false;
        }
        if !self.subscriptions.insert(sub.clone()) {
            return true;
        }
        tracing::debug!(target: "chat-net::pubsub", "subscribing to {sub:?}");
        // Commands sent before the handshake finishes are queued by the handle.
        match self.handle.send_text(&sub.encode_subscribe()) {
            Ok(()) => true,
            // A closing connection re-subscribes its topics from `on_close`,
            // so keep the topic here.
            Err(SendError::Closed) => true,
            // The queue is bounded (and far larger than the per-connection
            // subscription limit); if it is ever full, let another connection
            // take the topic rather than silently dropping the command.
            Err(SendError::QueueFull) => {
                tracing::warn!(target: "chat-net::pubsub", "send queue full, not subscribing to {sub:?}");
                self.subscriptions.remove(sub);
                false
            }
        }
    }

    /// Returns `true` if this client was subscribed and now is not.
    fn unsubscribe(&mut self, sub: &S) -> bool {
        if !self.subscriptions.remove(sub) {
            return false;
        }
        tracing::debug!(target: "chat-net::pubsub", "unsubscribing from {sub:?}");
        let message = sub.encode_unsubscribe();
        if message.is_empty() {
            return true;
        }
        if let Err(e) = self.handle.send_text(&message) {
            tracing::warn!(target: "chat-net::pubsub", "could not send unsubscribe for {sub:?}: {e}");
        }
        true
    }
}

struct Inner<S> {
    pool: WebSocketPool,
    url: url::Url,
    max_subscriptions: usize,
    on_message: MessageHandler,
    ping: Option<Ping>,
    silence_limit: Option<Duration>,
    clients: BTreeMap<usize, Client<S>>,
    pending: Vec<S>,
    next_id: usize,
    /// Id of the connection that is currently being established, if any. Only
    /// that connection's open/close may clear it: an older connection closing
    /// must not allow a second attempt to start while this one is pending.
    connecting: Option<usize>,
    /// A delayed reconnect is pending; no other path may open a connection
    /// until it fires, or the backoff would be bypassed.
    reconnect_scheduled: bool,
    stopping: bool,
    connect_backoff: ExponentialBackoff<5>,
}

type Shared<S> = Arc<Mutex<Inner<S>>>;

fn lock<S>(m: &Mutex<Inner<S>>) -> MutexGuard<'_, Inner<S>> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Subscription> Inner<S> {
    fn is_subscribed(&self, sub: &S) -> bool {
        self.clients.values().any(|c| c.subscriptions.contains(sub)) || self.pending.contains(sub)
    }

    fn try_subscribe(&mut self, sub: &S) -> bool {
        let max = self.max_subscriptions;
        self.clients.values_mut().any(|c| c.subscribe(sub, max))
    }

    fn subscribe(&mut self, shared: &Shared<S>, sub: S) {
        if self.stopping {
            return; // a stopped manager must not queue topics nobody will send
        }
        if self.is_subscribed(&sub) || self.try_subscribe(&sub) {
            return;
        }
        self.add_client(shared);
        self.pending.push(sub);
    }

    fn add_client(&mut self, shared: &Shared<S>) {
        if self.connecting.is_some() || self.reconnect_scheduled || self.stopping {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.connecting = Some(id);
        let listener = Arc::new(PubSubListener {
            shared: Arc::downgrade(shared),
            id,
            on_message: self.on_message.clone(),
        });
        let handle = self.pool.create_socket(
            WebSocketOptions {
                url: self.url.clone(),
                headers: Vec::new(),
            },
            listener,
        );
        self.clients.insert(
            id,
            Client {
                handle,
                subscriptions: HashSet::new(),
                open: false,
                last_message: Instant::now(),
                silence_limit: self.silence_limit,
                watcher: 0,
            },
        );
    }
}

/// Sends pings on connection `id`, and closes it when the server is silent for too long.
async fn keep_alive<S: Subscription>(shared: Weak<Mutex<Inner<S>>>, id: usize, number: u32) {
    loop {
        let wait = {
            let Some(shared) = shared.upgrade() else {
                return;
            };
            let g = lock(&shared);
            let Some(client) = g.clients.get(&id).filter(|c| c.watcher == number) else {
                return;
            };
            let interval = g.ping.as_ref().map(|ping| ping.interval);
            let limit = client.silence_limit.map(|limit| limit / 3);
            interval.or(limit)
        };
        let Some(wait) = wait else { return };
        tokio::time::sleep(wait.max(Duration::from_millis(10))).await;

        let Some(shared) = shared.upgrade() else {
            return;
        };
        let g = lock(&shared);
        let Some(client) = g.clients.get(&id).filter(|c| c.watcher == number) else {
            return;
        };
        if client
            .silence_limit
            .is_some_and(|limit| client.last_message.elapsed() > limit)
        {
            tracing::debug!(target: "chat-net::pubsub", "connection {id} is silent, closing it");
            client.handle.close();
            return;
        }
        if let Some(ping) = &g.ping
            && let Err(e) = client.handle.send_text(&ping.message)
        {
            tracing::debug!(target: "chat-net::pubsub", "could not send a ping: {e}");
        }
    }
}

/// Called from the socket task when connection `id` got a message.
fn on_connection_message<S: Subscription>(shared: &Shared<S>, id: usize, after: AfterMessage) {
    let mut g = lock(shared);
    let Some(client) = g.clients.get_mut(&id) else {
        return;
    };
    client.last_message = Instant::now();
    match after {
        AfterMessage::Nothing => {}
        AfterMessage::Reconnect => client.handle.close(),
        AfterMessage::SilenceLimit(limit) => {
            if client.silence_limit.replace(limit) != Some(limit) {
                // The task may sleep for longer than the new limit.
                client.watcher = client.watcher.wrapping_add(1);
                tokio::spawn(keep_alive(Arc::downgrade(shared), id, client.watcher));
            }
        }
    }
}

/// Called from the socket task when connection `id` has opened.
fn on_connection_open<S: Subscription>(shared: &Shared<S>, id: usize) {
    let mut g = lock(shared);
    if g.connecting == Some(id) {
        g.connecting = None;
    }
    g.connect_backoff.reset();

    let max = g.max_subscriptions;
    // Take the client out so we can look at all other clients while filling it.
    let Some(mut client) = g.clients.remove(&id) else {
        return;
    };
    client.open = true;
    client.last_message = Instant::now();
    if g.ping.is_some() || client.silence_limit.is_some() {
        tokio::spawn(keep_alive(Arc::downgrade(shared), id, client.watcher));
    }

    let mut take = g.pending.len().min(max);
    while take > 0 {
        let Some(sub) = g.pending.pop() else { break };
        if client.subscriptions.contains(&sub) || g.is_subscribed(&sub) {
            // Subscribed in the meantime.
            continue;
        }
        if !client.subscribe(&sub, max) {
            g.pending.push(sub);
            break;
        }
        take -= 1;
    }
    g.clients.insert(id, client);

    if !g.pending.is_empty() {
        g.add_client(shared);
    }
}

/// Called from the socket task when connection `id` has ended.
fn on_connection_close<S: Subscription>(shared: &Shared<S>, id: usize) {
    let mut g = lock(shared);
    let Some(client) = g.clients.remove(&id) else {
        return; // already removed (e.g. by `stop`)
    };
    if g.connecting == Some(id) {
        g.connecting = None;
    }
    if g.stopping {
        return;
    }

    if !client.open {
        tracing::warn!(target: "chat-net::pubsub", "connection {id} failed before opening");
        g.pending.extend(client.subscriptions);
        if g.pending.is_empty() {
            return;
        }
        if g.reconnect_scheduled {
            return; // the pending retry will pick these topics up
        }
        g.reconnect_scheduled = true;
        let delay = g.connect_backoff.next_delay();
        drop(g);
        let weak = Arc::downgrade(shared);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(shared) = weak.upgrade() {
                let mut g = lock(&shared);
                g.reconnect_scheduled = false;
                // Topics may have been unsubscribed or stopped meanwhile: do
                // not open a connection with nothing to subscribe.
                if !g.stopping && !g.pending.is_empty() {
                    g.add_client(&shared);
                }
            }
        });
        return;
    }

    for sub in client.subscriptions {
        g.subscribe(shared, sub);
    }
}

struct PubSubListener<S> {
    shared: Weak<Mutex<Inner<S>>>,
    id: usize,
    on_message: MessageHandler,
}

impl<S: Subscription> PubSubListener<S> {
    fn on_message(&self, data: &[u8]) {
        let after = (self.on_message)(data);
        if let Some(shared) = self.shared.upgrade() {
            on_connection_message(&shared, self.id, after);
        }
    }
}

impl<S: Subscription> WebSocketListener for PubSubListener<S> {
    fn on_open(&self) {
        if let Some(shared) = self.shared.upgrade() {
            on_connection_open(&shared, self.id);
        }
    }

    fn on_text_message(&self, data: &[u8]) {
        self.on_message(data);
    }

    fn on_binary_message(&self, data: &[u8]) {
        self.on_message(data);
    }

    fn on_close(&self) {
        if let Some(shared) = self.shared.upgrade() {
            on_connection_close(&shared, self.id);
        }
    }
}

/// Manages a pool of pub/sub connections to one host.
///
/// Dropping the manager closes all connections.
pub struct PubSubManager<S: Subscription> {
    shared: Shared<S>,
}

impl<S: Subscription> PubSubManager<S> {
    /// Creates a manager for the WebSocket URL `host` (`ws://` or `wss://`).
    ///
    /// No connection is opened until the first subscription.
    pub fn new(pool: WebSocketPool, host: impl AsRef<str>) -> Result<Self, NetworkError> {
        let url = url::Url::parse(host.as_ref())
            .map_err(|e| NetworkError::ConnectionError(format!("invalid pubsub host URL: {e}")))?;
        Ok(Self {
            shared: Arc::new(Mutex::new(Inner {
                pool,
                url,
                max_subscriptions: DEFAULT_MAX_SUBSCRIPTIONS,
                on_message: Arc::new(|_| AfterMessage::Nothing),
                ping: None,
                silence_limit: None,
                clients: BTreeMap::new(),
                pending: Vec::new(),
                next_id: 0,
                connecting: None,
                reconnect_scheduled: false,
                stopping: false,
                connect_backoff: ExponentialBackoff::new(DEFAULT_RECONNECT_DELAY),
            })),
        })
    }

    /// Sets the maximum number of topics per connection (minimum 1). Call
    /// before subscribing.
    #[must_use]
    pub fn with_max_subscriptions(self, max: usize) -> Self {
        lock(&self.shared).max_subscriptions = max.max(1);
        self
    }

    /// Sets the delay before the first reconnect attempt after a failed
    /// connection; it doubles on every further failure. Call before subscribing.
    #[must_use]
    pub fn with_reconnect_delay(self, start: Duration) -> Self {
        lock(&self.shared).connect_backoff = ExponentialBackoff::new(start);
        self
    }

    /// Sets the callback that receives every text/binary message from any
    /// connection. It runs on the socket's task and must not block. Call before
    /// subscribing.
    #[must_use]
    pub fn with_message_handler<R: Into<AfterMessage>>(
        self,
        f: impl Fn(&[u8]) -> R + Send + Sync + 'static,
    ) -> Self {
        lock(&self.shared).on_message = Arc::new(move |data| f(data).into());
        self
    }

    /// Sends `message` at an interval on every connection, and closes those where the server sent
    /// nothing for one and a half intervals. Call before subscribing.
    #[must_use]
    pub fn with_ping(self, message: &[u8], interval: Duration) -> Self {
        {
            let mut g = lock(&self.shared);
            g.ping = Some(Ping {
                message: message.into(),
                interval,
            });
            g.silence_limit = Some(interval * 3 / 2);
        }
        self
    }

    /// Closes connections where the server sent nothing for this long, unless
    /// [`AfterMessage::SilenceLimit`] says otherwise. Call before subscribing.
    #[must_use]
    pub fn with_silence_limit(self, limit: Duration) -> Self {
        lock(&self.shared).silence_limit = Some(limit);
        self
    }

    /// Sends a message on one of the connections. Returns `false` if there is none.
    pub fn send_on_any(&self, message: &[u8]) -> bool {
        let g = lock(&self.shared);
        let client = g.clients.values().next();
        client.is_some_and(|client| client.handle.send_text(message).is_ok())
    }

    /// Subscribes to a topic. Does nothing if it is already subscribed or
    /// pending.
    pub fn subscribe(&self, sub: S) {
        lock(&self.shared).subscribe(&self.shared, sub);
    }

    /// Unsubscribes from a topic, whether it is active or still pending.
    pub fn unsubscribe(&self, sub: &S) {
        let mut g = lock(&self.shared);
        g.pending.retain(|p| p != sub);
        for client in g.clients.values_mut() {
            if client.unsubscribe(sub) {
                return;
            }
        }
    }

    /// Closes the connections, or only one if `one` is set. Others take over their topics.
    pub fn reconnect(&self, one: bool) {
        let g = lock(&self.shared);
        let count = if one { 1 } else { g.clients.len() };
        for client in g.clients.values().take(count) {
            client.handle.close();
        }
    }

    /// Returns `true` if the topic is subscribed on a connection or pending.
    pub fn is_subscribed(&self, sub: &S) -> bool {
        lock(&self.shared).is_subscribed(sub)
    }

    /// Returns the number of connections (open or still connecting).
    pub fn client_count(&self) -> usize {
        lock(&self.shared).clients.len()
    }

    /// Returns the number of subscriptions waiting for a connection.
    pub fn pending_count(&self) -> usize {
        lock(&self.shared).pending.len()
    }

    /// Closes all connections and stops reconnecting. Called on drop.
    pub fn stop(&self) {
        let mut g = lock(&self.shared);
        g.stopping = true;
        g.reconnect_scheduled = false;
        g.connecting = None;
        g.pending.clear();
        // Dropping the clients drops their handles, which closes the sockets.
        g.clients.clear();
    }
}

impl<S: Subscription> Drop for PubSubManager<S> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Keeps topics subscribed. They are unsubscribed when nobody has a guard for them any more.
#[must_use = "the topics are unsubscribed when this is dropped"]
pub struct SubscriptionGuard(Option<Box<dyn FnOnce() + Send + Sync>>);

impl std::fmt::Debug for SubscriptionGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SubscriptionGuard")
    }
}

impl Drop for SubscriptionGuard {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            release();
        }
    }
}

/// Topics that several users need, on the connections of a [`PubSubManager`].
pub struct SharedSubscriptions<S: Subscription> {
    manager: PubSubManager<S>,
    users: Mutex<HashMap<S, usize>>,
    runtime: Handle,
}

impl<S: Subscription> SharedSubscriptions<S> {
    /// Connects on `runtime`.
    pub fn new(manager: PubSubManager<S>, runtime: Handle) -> Arc<Self> {
        Arc::new(Self {
            manager,
            users: Mutex::default(),
            runtime,
        })
    }

    /// The connections.
    pub fn manager(&self) -> &PubSubManager<S> {
        &self.manager
    }

    /// Subscribes to `topics` until the guard is dropped. Can be called from any thread.
    pub fn subscribe(self: &Arc<Self>, topics: Vec<S>) -> SubscriptionGuard {
        {
            let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
            let _runtime = self.runtime.enter();
            for topic in &topics {
                let count = users.entry(topic.clone()).or_default();
                *count += 1;
                if *count == 1 {
                    self.manager.subscribe(topic.clone());
                }
            }
        }
        let shared = Arc::downgrade(self);
        SubscriptionGuard(Some(Box::new(move || {
            if let Some(shared) = shared.upgrade() {
                shared.release(&topics);
            }
        })))
    }

    fn release(&self, topics: &[S]) {
        let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
        let _runtime = self.runtime.enter();
        for topic in topics {
            if let Some(count) = users.get_mut(topic) {
                *count -= 1;
                if *count == 0 {
                    users.remove(topic);
                    self.manager.unsubscribe(topic);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;
    use tokio::time::timeout;
    use tokio_tungstenite::tungstenite::Message;

    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    struct Topic(&'static str);
    impl Subscription for Topic {
        fn encode_subscribe(&self) -> Vec<u8> {
            format!("sub:{}", self.0).into_bytes()
        }
        fn encode_unsubscribe(&self) -> Vec<u8> {
            format!("unsub:{}", self.0).into_bytes()
        }
    }

    /// Events seen by the mock server: (connection index, text).
    type Seen = mpsc::UnboundedReceiver<(usize, String)>;

    /// Mock server. `drop_after` closes a connection abruptly once it has
    /// received that many messages. Returns the sender for pushing a text to
    /// every client of connection 0 via `push`.
    struct Server {
        addr: std::net::SocketAddr,
        seen: Seen,
        push: mpsc::UnboundedSender<String>,
    }

    fn lock_opt(
        m: &Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    ) -> Option<mpsc::UnboundedReceiver<String>> {
        m.lock().unwrap().take()
    }

    async fn serve_on(l: TcpListener, drop_first_after: Option<usize>) -> Server {
        let addr = l.local_addr().unwrap();
        let (seen_tx, seen) = mpsc::unbounded_channel();
        let (push, push_rx) = mpsc::unbounded_channel::<String>();
        let push_rx = Arc::new(Mutex::new(Some(push_rx)));
        tokio::spawn(async move {
            let mut index = 0usize;
            while let Ok((s, _)) = l.accept().await {
                let i = index;
                index += 1;
                let seen_tx = seen_tx.clone();
                let push_rx = push_rx.clone();
                tokio::spawn(async move {
                    let Ok(mut ws) = tokio_tungstenite::accept_async(s).await else {
                        return;
                    };
                    let mut n = 0usize;
                    // Only connection 0 can be pushed to.
                    let mut push_rx = if i == 0 { lock_opt(&push_rx) } else { None };
                    loop {
                        tokio::select! {
                            m = ws.next() => match m {
                                Some(Ok(Message::Text(t))) => {
                                    n += 1;
                                    let _ = seen_tx.send((i, t.to_string()));
                                    if i == 0 && drop_first_after == Some(n) {
                                        return; // abrupt drop, no close frame
                                    }
                                }
                                Some(Ok(_)) => {}
                                _ => return,
                            },
                            p = async { push_rx.as_mut().unwrap().recv().await }, if push_rx.is_some() => {
                                if let Some(p) = p { let _ = ws.send(Message::Text(p.into())).await; }
                            }
                        }
                    }
                });
            }
        });
        Server { addr, seen, push }
    }

    async fn serve(drop_first_after: Option<usize>) -> Server {
        serve_on(
            TcpListener::bind("127.0.0.1:0").await.unwrap(),
            drop_first_after,
        )
        .await
    }

    async fn next(seen: &mut Seen) -> (usize, String) {
        timeout(Duration::from_secs(5), seen.recv())
            .await
            .expect("timed out waiting for server message")
            .expect("server gone")
    }

    /// Polls `cond` until it holds (5 s limit) instead of sleeping a guessed
    /// amount of time and hoping the state transition has happened.
    async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
        let reached = timeout(Duration::from_secs(5), async {
            while !cond() {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .is_ok();
        assert!(reached, "timed out waiting for: {what}");
    }

    async fn quiet(seen: &mut Seen) {
        let r = timeout(Duration::from_millis(250), seen.recv()).await;
        assert!(r.is_err(), "unexpected message {r:?}");
    }

    fn manager(s: &Server) -> PubSubManager<Topic> {
        PubSubManager::new(WebSocketPool::new("t"), format!("ws://{}/", s.addr))
            .unwrap()
            .with_reconnect_delay(Duration::from_millis(20))
    }

    #[test]
    fn invalid_host_is_an_error() {
        let r = PubSubManager::<Topic>::new(WebSocketPool::new("t"), "not a url");
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn pending_subscription_is_sent_once_connection_opens() {
        let mut srv = serve(None).await;
        let m = manager(&srv);
        m.subscribe(Topic("a"));
        assert!(m.is_subscribed(&Topic("a")));
        assert_eq!(m.client_count(), 1);
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        assert_eq!(m.pending_count(), 0, "pending queue must be drained");
        // Re-subscribing is a no-op.
        m.subscribe(Topic("a"));
        quiet(&mut srv.seen).await;
        // A second topic uses the open connection directly.
        m.subscribe(Topic("b"));
        assert_eq!(next(&mut srv.seen).await, (0, "sub:b".into()));
        assert_eq!(m.client_count(), 1);
    }

    #[tokio::test]
    async fn only_one_connection_is_attempted_while_connecting() {
        let mut srv = serve(None).await;
        let m = manager(&srv);
        for t in ["a", "b", "c"] {
            m.subscribe(Topic(t));
        }
        assert_eq!(m.client_count(), 1, "adding_client must gate new sockets");
        let mut got = [
            next(&mut srv.seen).await,
            next(&mut srv.seen).await,
            next(&mut srv.seen).await,
        ];
        got.sort();
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [0, 0, 0]);
    }

    #[tokio::test]
    async fn overflow_opens_another_connection() {
        let mut srv = serve(None).await;
        let m = manager(&srv).with_max_subscriptions(2);
        for t in ["a", "b", "c"] {
            m.subscribe(Topic(t));
        }
        let mut per_conn = [0usize; 2];
        for _ in 0..3 {
            per_conn[next(&mut srv.seen).await.0] += 1;
        }
        per_conn.sort_unstable();
        assert_eq!(per_conn, [1, 2]);
        assert_eq!(m.client_count(), 2);
        assert_eq!(m.pending_count(), 0);
    }

    #[tokio::test]
    async fn unsubscribe_sends_message_and_forgets_topic() {
        let mut srv = serve(None).await;
        let m = manager(&srv);
        m.subscribe(Topic("a"));
        next(&mut srv.seen).await;
        m.unsubscribe(&Topic("a"));
        assert!(!m.is_subscribed(&Topic("a")));
        assert_eq!(next(&mut srv.seen).await, (0, "unsub:a".into()));
    }

    #[tokio::test]
    async fn unsubscribe_removes_pending_topic() {
        let mut srv = serve(None).await;
        let m = manager(&srv);
        m.subscribe(Topic("a"));
        m.unsubscribe(&Topic("a"));
        assert_eq!(m.pending_count(), 0);
        quiet(&mut srv.seen).await;
    }

    #[tokio::test]
    async fn resubscribes_after_an_open_connection_drops() {
        let mut srv = serve(Some(1)).await; // drop connection 0 after its first message
        let m = manager(&srv);
        m.subscribe(Topic("a"));
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        // The manager must open connection 1 and subscribe again.
        assert_eq!(next(&mut srv.seen).await, (1, "sub:a".into()));
        assert!(m.is_subscribed(&Topic("a")));
    }

    #[tokio::test]
    async fn retries_with_backoff_after_failed_connection() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        drop(l); // nothing listening: the first attempts fail
        let m = PubSubManager::<Topic>::new(WebSocketPool::new("t"), format!("ws://{addr}/"))
            .unwrap()
            .with_reconnect_delay(Duration::from_millis(20));
        m.subscribe(Topic("a"));
        // The failed attempt removes its client; the topic goes back to pending.
        wait_until("first attempt failed", || m.client_count() == 0).await;
        assert!(m.is_subscribed(&Topic("a")), "topic must stay pending");
        let mut srv = serve_on(TcpListener::bind(addr).await.unwrap(), None).await;
        assert_eq!(next(&mut srv.seen).await.1, "sub:a");
    }

    #[tokio::test]
    async fn messages_reach_the_handler() {
        let mut srv = serve(None).await;
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let m = manager(&srv).with_message_handler(move |d| {
            let _ = tx.send(d.to_vec());
        });
        m.subscribe(Topic("a"));
        // The server only sees "sub:a" once the connection is open.
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        srv.push.send("hello".into()).unwrap();
        let got = timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(got, b"hello");
    }

    #[tokio::test]
    async fn silent_connections_are_replaced() {
        let mut srv = serve(None).await;
        let m = manager(&srv).with_ping(b"ping", Duration::from_millis(100));
        m.subscribe(Topic("a"));
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        assert_eq!(next(&mut srv.seen).await, (0, "ping".into()));
        // The server doesn't answer, so the second round closes the connection.
        assert_eq!(next(&mut srv.seen).await, (1, "sub:a".into()));
    }

    #[tokio::test]
    async fn messages_can_ask_for_a_reconnect_or_set_a_limit() {
        let mut srv = serve(None).await;
        let m = manager(&srv).with_message_handler(|data| match data {
            b"limit" => AfterMessage::SilenceLimit(Duration::from_millis(60)),
            b"reconnect" => AfterMessage::Reconnect,
            _ => AfterMessage::Nothing,
        });
        m.subscribe(Topic("a"));
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        srv.push.send("hello".into()).unwrap();
        quiet(&mut srv.seen).await;
        srv.push.send("limit".into()).unwrap();
        assert_eq!(next(&mut srv.seen).await, (1, "sub:a".into()));

        let mut srv = serve(None).await;
        let m = manager(&srv).with_message_handler(|_| AfterMessage::Reconnect);
        assert!(!m.send_on_any(b"hi"));
        m.subscribe(Topic("a"));
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        assert!(m.send_on_any(b"hi"));
        assert_eq!(next(&mut srv.seen).await, (0, "hi".into()));
        srv.push.send("reconnect".into()).unwrap();
        assert_eq!(next(&mut srv.seen).await, (1, "sub:a".into()));
    }

    #[tokio::test]
    async fn shared_topics_stay_until_nobody_needs_them() {
        let mut srv = serve(None).await;
        let shared = SharedSubscriptions::new(manager(&srv), Handle::current());
        let first = shared.subscribe(vec![Topic("a")]);
        assert_eq!(next(&mut srv.seen).await, (0, "sub:a".into()));
        let second = shared.subscribe(vec![Topic("a"), Topic("b")]);
        assert_eq!(next(&mut srv.seen).await, (0, "sub:b".into()));
        drop(first);
        assert!(shared.manager().is_subscribed(&Topic("a")));
        drop(second);
        assert_eq!(next(&mut srv.seen).await, (0, "unsub:a".into()));
        assert_eq!(next(&mut srv.seen).await, (0, "unsub:b".into()));
    }

    #[tokio::test]
    async fn stop_closes_connections_and_does_not_reconnect() {
        let mut srv = serve(None).await;
        let m = manager(&srv);
        m.subscribe(Topic("a"));
        next(&mut srv.seen).await;
        m.stop();
        assert_eq!(m.client_count(), 0);
        m.subscribe(Topic("b")); // must not resurrect a connection
        assert_eq!(m.client_count(), 0);
        quiet(&mut srv.seen).await;
    }

    #[tokio::test]
    async fn subscribe_after_stop_leaves_no_phantom_pending_topic() {
        let srv = serve(None).await;
        let m = manager(&srv);
        m.stop();
        m.subscribe(Topic("a"));
        assert!(!m.is_subscribed(&Topic("a")));
        assert_eq!(m.pending_count(), 0);
        assert_eq!(m.client_count(), 0);
    }

    #[tokio::test]
    async fn subscribe_during_reconnect_backoff_does_not_bypass_it() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        drop(l); // nothing listening: the first attempt fails
        let m = PubSubManager::<Topic>::new(WebSocketPool::new("t"), format!("ws://{addr}/"))
            .unwrap()
            .with_reconnect_delay(Duration::from_millis(400));
        m.subscribe(Topic("a"));
        // The failed attempt removes its client and arms the retry timer in the
        // same critical section, so this is the deterministic signal.
        wait_until("first attempt failed", || m.client_count() == 0).await;
        m.subscribe(Topic("b"));
        assert_eq!(
            m.client_count(),
            0,
            "a new subscription must wait for the scheduled retry"
        );
        assert_eq!(m.pending_count(), 2);

        // Once the server is up, the single retry carries both topics.
        let mut srv = serve_on(TcpListener::bind(addr).await.unwrap(), None).await;
        let mut got = [next(&mut srv.seen).await, next(&mut srv.seen).await];
        got.sort();
        assert_eq!(got[0].1, "sub:a");
        assert_eq!(got[1].1, "sub:b");
        assert_eq!(got[0].0, got[1].0, "both topics on the same connection");
        assert_eq!(m.client_count(), 1);
    }

    /// An older connection closing must not clear the "a connection is being
    /// established" state of a newer one and so allow a second attempt.
    #[tokio::test]
    async fn old_connection_closing_does_not_start_a_second_attempt() {
        use tokio::sync::oneshot;
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel::<String>();
        let (kill_tx, kill_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let mut kill_rx = Some(kill_rx);
            let mut held = Vec::new();
            let mut index = 0usize;
            while let Ok((s, _)) = l.accept().await {
                if index == 0 {
                    let seen_tx = seen_tx.clone();
                    let mut kill = kill_rx.take().unwrap();
                    tokio::spawn(async move {
                        let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
                        loop {
                            tokio::select! {
                                m = ws.next() => match m {
                                    Some(Ok(Message::Text(t))) => { let _ = seen_tx.send(t.to_string()); }
                                    Some(Ok(_)) => {}
                                    _ => return,
                                },
                                _ = &mut kill => return, // abrupt drop
                            }
                        }
                    });
                } else {
                    held.push(s); // later connections never finish their handshake
                }
                index += 1;
            }
        });

        let m = PubSubManager::<Topic>::new(WebSocketPool::new("t"), format!("ws://{addr}/"))
            .unwrap()
            .with_max_subscriptions(1);
        m.subscribe(Topic("a"));
        let first = timeout(Duration::from_secs(5), seen_rx.recv())
            .await
            .unwrap();
        assert_eq!(first.as_deref(), Some("sub:a"));
        // Connection 0 is open and full: "b" starts connection 1, which stalls.
        m.subscribe(Topic("b"));
        assert_eq!(m.client_count(), 2);
        // Connection 1 (not open yet) still accepts "c", so it is full too.
        m.subscribe(Topic("c"));
        // Now connection 0 dies. Re-subscribing "a" finds no room anywhere; it
        // must wait instead of opening connection 2 while 1 is connecting.
        kill_tx.send(()).unwrap();
        // Connection 0's close handler removes it and re-subscribes "a" within
        // one critical section, so once the count drops the decision is made.
        wait_until("connection 0 closed", || m.client_count() == 1).await;
        assert_eq!(m.client_count(), 1, "only the connecting client may remain");
        assert!(m.is_subscribed(&Topic("a")), "'a' must be pending");
    }
}
