// SPDX-License-Identifier: MIT
//! The connection to the destiny.gg chat websocket. Port of `DggWebSocket.*`.
//!
//! The socket runs as a supervisor task on the Tokio runtime: it connects, answers `PING` with
//! `PONG`, parses frames off the consumer's thread (the large `NAMES` and `HISTORY` frames must not
//! block a UI), reports everything as [`DggEvent`]s on a channel, and reconnects with jittered
//! exponential backoff until it is stopped (or dropped) or the server refuses the connection for
//! good (banned, too many connections).

use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chat_net::{
    HeartbeatPolicy, WebSocketHandle, WebSocketListener, WebSocketOptions, WebSocketPool,
};
use serde_json::{Map, Value};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use url::Url;

use crate::frame::{DggFrame, expand_history, parse_frame};
use crate::site::static_url;

/// The browser sends this `Origin`, and the server may check it.
pub(crate) const ORIGIN: &str = "https://www.destiny.gg";

/// A connection must stay open this long to count as healthy. The server completes the handshake
/// before it authenticates, so a rejected connection still opens first.
const STABLE_CONNECTION: Duration = Duration::from_secs(5);

const RETRY_WINDOW_MS: u64 = 3000;
const RETRY_WINDOW_CAP_MS: u64 = 60_000;
const RETRY_MIN_MS: u64 = 500;

/// What a [`DggWebSocket`] reports.
#[derive(Debug, Clone, PartialEq)]
pub enum DggEvent {
    /// The handshake completed.
    Opened,
    /// A frame arrived (a `HISTORY` is already expanded into its entries, marked as backlog). For
    /// `NAMES`, the payload is `{"connectioncount": N, "usercount": M, "users": [...]}`.
    Frame(DggFrame),
    /// The connection closed. `retry_in` is how long until the next attempt, or `None` if no retry
    /// is scheduled (stopped, banned or too many connections).
    Closed {
        /// Time until the next attempt.
        retry_in: Option<Duration>,
    },
    /// The user explicitly requested a restart. The consumer should clear session state and show
    /// a reconnecting notice before the next `Opened` event.
    Restarting,
}

/// How long to wait before the next reconnect attempt, after `attempts` failed ones: jittered
/// exponential backoff, shared by the sockets to destiny.gg.
#[must_use]
pub fn reconnect_delay(attempts: u32) -> Duration {
    reconnect_delay_with(attempts, RandomState::new().hash_one(0u8))
}

/// [`reconnect_delay`] with the random number given (for deterministic callers).
///
/// Full jitter over a window that doubles with every failed attempt. The jitter matters as much as
/// the backoff, because a server restart disconnects every client at once.
#[must_use]
pub fn reconnect_delay_with(attempts: u32, random: u64) -> Duration {
    let shift = attempts.min(5);
    let window = RETRY_WINDOW_CAP_MS.min(RETRY_WINDOW_MS << shift);
    let jitter = random % (window - RETRY_MIN_MS);
    Duration::from_millis(RETRY_MIN_MS + jitter)
}

/// Whether `key` can be sent as a cookie value as is: not empty, and no spaces, control characters,
/// `;`, `,`, `"` or `\`. A real login key is 64 letters and digits; this only keeps a pasted
/// mistake from breaking the header.
#[must_use]
pub fn is_plausible_login_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 256
        && key.chars().all(|c| {
            let u = u32::from(c);
            u > 0x20 && u < 0x7F && !matches!(c, ';' | ',' | '"' | '\\')
        })
}

/// What to connect to, and as whom.
#[derive(Clone)]
pub struct DggWebSocketConfig {
    /// The websocket address.
    pub url: Url,
    auth_token: Option<String>,
    allow_custom_auth_host: bool,
}

impl std::fmt::Debug for DggWebSocketConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The login key must never reach a log.
        f.debug_struct("DggWebSocketConfig")
            .field("url", &self.url)
            .field(
                "auth_token",
                &self.auth_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl Default for DggWebSocketConfig {
    fn default() -> Self {
        Self::new(default_url())
    }
}

/// `wss://chat.destiny.gg/ws`
#[must_use]
pub fn default_url() -> Url {
    static_url("wss://chat.destiny.gg/ws")
}

impl DggWebSocketConfig {
    /// A guest connection to `url`.
    #[must_use]
    pub fn new(url: Url) -> Self {
        Self {
            url,
            auth_token: None,
            allow_custom_auth_host: false,
        }
    }

    /// Explicitly permits sending the login cookie to a custom `wss://` host.
    ///
    /// By default, credentials are sent only to `wss://chat.destiny.gg`. This opt-in is intended
    /// for a trusted self-hosted DGG-compatible server. It never permits an unencrypted `ws://`
    /// connection or a URL containing user information.
    #[must_use]
    pub fn allow_custom_auth_host(mut self) -> Self {
        self.allow_custom_auth_host = true;
        self
    }

    /// The login key to connect with, or empty to connect as a guest. It is sent as the
    /// `authtoken` cookie. A value that can't safely go in a header is ignored (guest). Never log
    /// it.
    #[must_use]
    pub fn auth_token(mut self, key: &str) -> Self {
        let key = key.trim();
        if key.is_empty() {
            self.auth_token = None;
        } else if is_plausible_login_key(key) {
            self.auth_token = Some(key.to_owned());
        } else {
            // Not the key itself: it must never reach a log.
            tracing::warn!(target: "dgg", "the login key has characters that can't be sent; connecting as a guest");
            self.auth_token = None;
        }
        self
    }

    fn headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![("Origin".to_owned(), ORIGIN.to_owned())];
        if let Some(token) = &self.auth_token {
            let secure = self.url.scheme() == "wss"
                && self.url.username().is_empty()
                && self.url.password().is_none();
            let trusted_host = self.url.host_str() == Some("chat.destiny.gg");
            if secure && (trusted_host || self.allow_custom_auth_host) {
                headers.push(("Cookie".to_owned(), format!("authtoken={token}")));
            } else {
                tracing::warn!(
                    target: "dgg",
                    "not sending DGG login cookie to an untrusted websocket destination"
                );
            }
        }
        headers
    }
}

#[derive(Debug)]
enum ConnEvent {
    Open,
    Frames(Vec<DggFrame>),
    Close,
}

/// Parses on the websocket task and hands the result to the supervisor.
struct Listener {
    tx: mpsc::UnboundedSender<ConnEvent>,
}

impl WebSocketListener for Listener {
    fn on_open(&self) {
        let _ = self.tx.send(ConnEvent::Open);
    }

    fn on_text_message(&self, data: &[u8]) {
        let Some(mut frame) = parse_frame(data) else {
            return;
        };

        let mut frames = Vec::new();
        match frame.name.as_str() {
            "HISTORY" => expand_history(&frame.payload, &mut frames),
            "NAMES" => {
                // ~1500 user objects. They are forwarded with the counts: the channel remembers
                // their nicks (for clickable names and the user card).
                let users = frame
                    .payload
                    .get("users")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let mut out = Map::new();
                out.insert(
                    "connectioncount".to_owned(),
                    frame
                        .payload
                        .get("connectioncount")
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                out.insert("usercount".to_owned(), Value::from(users.len()));
                out.insert("users".to_owned(), Value::Array(users));
                frame.payload = Value::Object(out);
                frames.push(frame);
            }
            _ => frames.push(frame),
        }

        if !frames.is_empty() {
            let _ = self.tx.send(ConnEvent::Frames(frames));
        }
    }

    fn on_binary_message(&self, _data: &[u8]) {
        // DGG only sends text frames.
    }

    fn on_close(&self) {
        let _ = self.tx.send(ConnEvent::Close);
    }
}

#[derive(Default)]
struct Shared {
    open: AtomicBool,
    given_up: AtomicBool,
    handle: Mutex<Option<WebSocketHandle>>,
    reconnect_sender: Mutex<Option<mpsc::UnboundedSender<()>>>,
}

impl Shared {
    fn set_handle(&self, handle: Option<WebSocketHandle>) {
        *self.handle.lock().unwrap_or_else(PoisonError::into_inner) = handle;
    }

    fn set_reconnect_sender(&self, sender: mpsc::UnboundedSender<()>) {
        *self
            .reconnect_sender
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(sender);
    }

    fn send_raw(&self, data: &[u8]) -> bool {
        self.handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|h| h.send_text(data).is_ok())
    }
}

/// A cloneable sender/control handle for a running DGG websocket.
///
/// Unlike [`DggWebSocket`], dropping this handle does not stop the connection. It lets the
/// channel backend send frames and request a reconnect while the application retains ownership
/// of the socket supervisor.
#[derive(Clone)]
pub struct DggWebSocketControl {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for DggWebSocketControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggWebSocketControl")
            .field("open", &self.shared.open.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

/// `value` with every object's keys sorted, as Qt's `QJsonObject` writes them. `serde_json` only
/// does this itself without its `preserve_order` feature, which GPUI turns on.
fn sorted_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<_, _> = map.iter().collect();
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(key, value)| (key.clone(), sorted_keys(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_keys).collect()),
        other => other.clone(),
    }
}

impl DggWebSocketControl {
    /// Sends `NAME {json}`. Returns false if the connection isn't open or the send queue is full.
    #[must_use]
    pub fn send(&self, name: &str, payload: &Value) -> bool {
        if !self.shared.open.load(Ordering::Acquire) {
            return false;
        }
        let Ok(json) = serde_json::to_string(&sorted_keys(payload)) else {
            return false;
        };
        self.shared.send_raw(format!("{name} {json}").as_bytes())
    }

    /// Requests an immediate reconnect, including after a permanent server refusal. The
    /// supervisor notifies consumers with [`DggEvent::Restarting`] before opening the new socket.
    pub fn reconnect(&self) {
        // The supervisor remains alive after permanent server errors (e.g. a ban) so an explicit
        // user reconnect can start a fresh transport even after the old handle has been cleared.
        let requested = self
            .shared
            .reconnect_sender
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|sender| sender.send(()).is_ok());
        if !requested
            && let Some(handle) = self
                .shared
                .handle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
        {
            handle.close();
        }
    }

    /// Whether the websocket handshake is currently open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::Acquire)
    }
}

/// The connection to the destiny.gg chat websocket. Dropping it (or calling [`Self::stop`])
/// disconnects and stops retrying. A permanent server refusal pauses retries until the control
/// handle explicitly requests a reconnect.
#[derive(Debug)]
pub struct DggWebSocket {
    shared: Arc<Shared>,
    stop: watch::Sender<bool>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("open", &self.open.load(Ordering::Relaxed))
            .field("given_up", &self.given_up.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl DggWebSocket {
    /// Connects, and keeps reconnecting until stopped. Must be called inside a Tokio runtime.
    /// Events arrive on the returned channel, which ends when the socket stops for good.
    #[must_use]
    pub fn start(config: DggWebSocketConfig) -> (Self, mpsc::UnboundedReceiver<DggEvent>) {
        Self::start_with_pool(
            config,
            WebSocketPool::new("dgg").with_heartbeat(HeartbeatPolicy::default()),
        )
    }

    /// [`Self::start`] with a caller-configured pool (private CA, timeouts, ...).
    #[must_use]
    pub fn start_with_pool(
        config: DggWebSocketConfig,
        pool: WebSocketPool,
    ) -> (Self, mpsc::UnboundedReceiver<DggEvent>) {
        let shared = Arc::new(Shared::default());
        let (stop, stop_rx) = watch::channel(false);
        let (events, events_rx) = mpsc::unbounded_channel();
        let (reconnect_tx, reconnect_rx) = mpsc::unbounded_channel();
        shared.set_reconnect_sender(reconnect_tx);
        tokio::spawn(supervise(
            config,
            pool,
            Arc::clone(&shared),
            events,
            stop_rx,
            reconnect_rx,
        ));
        (Self { shared, stop }, events_rx)
    }

    /// Disconnects and stops retrying.
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// The handshake completed and the connection hasn't closed since.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::Acquire)
    }

    /// The server refused the connection for good (banned, too many connections), so automatic
    /// retries are paused until [`DggWebSocketControl::reconnect`] is requested.
    #[must_use]
    pub fn has_given_up(&self) -> bool {
        self.shared.given_up.load(Ordering::Acquire)
    }

    /// Returns a cloneable handle for sending messages and requesting reconnects.
    #[must_use]
    pub fn control(&self) -> DggWebSocketControl {
        DggWebSocketControl {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Sends `NAME {json}`. Returns false if the connection isn't open or the send queue is full
    /// (the frame is dropped, not queued).
    #[must_use]
    pub fn send(&self, name: &str, payload: &Value) -> bool {
        self.control().send(name, payload)
    }
}

impl Drop for DggWebSocket {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn supervise(
    config: DggWebSocketConfig,
    pool: WebSocketPool,
    shared: Arc<Shared>,
    events: mpsc::UnboundedSender<DggEvent>,
    mut stop: watch::Receiver<bool>,
    mut reconnect: mpsc::UnboundedReceiver<()>,
) {
    let mut attempts: u32 = 0;

    loop {
        if *stop.borrow() {
            return;
        }
        attempts += 1;
        tracing::debug!(
            target: "dgg",
            "connecting to {} attempt {attempts} as {}",
            config.url,
            if config.auth_token.is_some() { "a logged-in user" } else { "a guest" }
        );

        let (conn_tx, mut conn_rx) = mpsc::unbounded_channel();
        let handle = pool.create_socket(
            WebSocketOptions {
                url: config.url.clone(),
                headers: config.headers(),
            },
            Arc::new(Listener { tx: conn_tx }),
        );
        shared.set_handle(Some(handle.clone()));

        let mut opened_at: Option<Instant> = None;
        let mut retry_enabled = true;
        let mut manually_requested = false;

        let stopped = 'conn: loop {
            tokio::select! {
                _ = stop.changed() => {
                    handle.close();
                    break 'conn true;
                }
                Some(()) = reconnect.recv() => {
                    manually_requested = true;
                    handle.close();
                    break 'conn false;
                }
                event = conn_rx.recv() => match event {
                    None | Some(ConnEvent::Close) => break 'conn false,
                    Some(ConnEvent::Open) => {
                        tracing::debug!(target: "dgg", "connection opened");
                        opened_at = Some(Instant::now());
                        shared.open.store(true, Ordering::Release);
                        let _ = events.send(DggEvent::Opened);
                    }
                    Some(ConnEvent::Frames(frames)) => {
                        for frame in frames {
                            if frame.name == "PING" {
                                // chat-gui answers with the same data
                                let pong = match &frame.payload {
                                    Value::Object(_) => {
                                        format!("PONG {}", sorted_keys(&frame.payload))
                                    }
                                    _ => "PONG".to_owned(),
                                };
                                let _ = shared.send_raw(pong.as_bytes());
                                continue;
                            }
                            if frame.name == "ERR" {
                                let desc = frame.payload.get("description").and_then(Value::as_str).unwrap_or_default();
                                tracing::debug!(target: "dgg", "ERR {desc}");
                                if desc == "banned" || desc == "toomanyconnections" {
                                    retry_enabled = false;
                                    shared.given_up.store(true, Ordering::Release);
                                }
                            }
                            if events.send(DggEvent::Frame(frame)).is_err() {
                                // Nobody is listening any more.
                                handle.close();
                                break 'conn true;
                            }
                        }
                    }
                }
            }
        };

        shared.open.store(false, Ordering::Release);
        shared.set_handle(None);

        if stopped {
            let _ = events.send(DggEvent::Closed { retry_in: None });
            return;
        }

        if opened_at.is_some_and(|t| t.elapsed() >= STABLE_CONNECTION) {
            attempts = 0;
        }

        if !retry_enabled {
            tracing::debug!(target: "dgg", "connection closed, waiting for an explicit reconnect");
            let _ = events.send(DggEvent::Closed { retry_in: None });
            if !manually_requested {
                tokio::select! {
                    Some(()) = reconnect.recv() => {}
                    _ = stop.changed() => return,
                }
            }
            shared.given_up.store(false, Ordering::Release);
            attempts = 0;
            let _ = events.send(DggEvent::Restarting);
            continue;
        }

        if manually_requested {
            // A user-initiated reconnect should not pay the automatic backoff delay.
            attempts = 0;
            let _ = events.send(DggEvent::Restarting);
            continue;
        }

        let delay = reconnect_delay(attempts);
        tracing::debug!(target: "dgg", "connection closed, retrying in {} ms", delay.as_millis());
        let _ = events.send(DggEvent::Closed {
            retry_in: Some(delay),
        });

        let manually_restarted = tokio::select! {
            () = tokio::time::sleep(delay) => false,
            Some(()) = reconnect.recv() => true,
            _ = stop.changed() => return,
        };
        if manually_restarted {
            attempts = 0;
            let _ = events.send(DggEvent::Restarting);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DggWebSocketConfig, is_plausible_login_key};
    use url::Url;

    fn config(url: &str) -> DggWebSocketConfig {
        DggWebSocketConfig::new(Url::parse(url).expect("test URL")).auth_token("0123456789abcdef")
    }

    #[test]
    fn login_key_is_sent_only_to_the_default_secure_chat_host() {
        let headers = config("wss://chat.destiny.gg/ws").headers();
        assert!(
            headers
                .iter()
                .any(|(name, value)| { name == "Cookie" && value == "authtoken=0123456789abcdef" })
        );
    }

    #[test]
    fn login_key_is_not_sent_to_lookalike_or_insecure_hosts() {
        for url in [
            "wss://chat.destiny.gg.attacker.example/ws",
            "wss://attacker.example/ws",
            "ws://chat.destiny.gg/ws",
            "wss://user@chat.destiny.gg/ws",
        ] {
            assert!(
                config(url)
                    .headers()
                    .iter()
                    .all(|(name, _)| name != "Cookie")
            );
        }
    }

    #[test]
    fn control_reconnect_requests_a_supervisor_restart_even_without_a_live_handle() {
        let shared = std::sync::Arc::new(super::Shared::default());
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        shared.set_reconnect_sender(sender);
        let control = super::DggWebSocketControl { shared };

        control.reconnect();
        assert!(receiver.try_recv().is_ok());
    }

    #[test]
    fn custom_host_requires_explicit_secure_opt_in() {
        let without_opt_in = config("wss://localhost:9443/ws");
        assert!(
            without_opt_in
                .headers()
                .iter()
                .all(|(name, _)| name != "Cookie")
        );

        let with_opt_in = without_opt_in.allow_custom_auth_host();
        assert!(
            with_opt_in
                .headers()
                .iter()
                .any(|(name, value)| { name == "Cookie" && value == "authtoken=0123456789abcdef" })
        );

        let insecure = config("ws://localhost:9443/ws").allow_custom_auth_host();
        assert!(insecure.headers().iter().all(|(name, _)| name != "Cookie"));
    }

    #[test]
    fn login_key_validation_rejects_header_injection() {
        assert!(is_plausible_login_key("abc123"));
        for key in [
            "",
            "abc def",
            "abc;admin=true",
            "abc\\r\\nCookie: x",
            "a\u{007f}",
        ] {
            assert!(!is_plausible_login_key(key), "{key:?}");
        }
    }
}
