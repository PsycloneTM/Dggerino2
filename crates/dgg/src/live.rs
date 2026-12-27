// SPDX-License-Identifier: MIT
//! The connection to the websocket the destiny.gg site uses for its bigscreen page
//! (`wss://live.destiny.gg/`). Port of `DggLiveSocket.*`.
//!
//! The server pushes its frames as soon as the connection opens, and nothing is sent to it. It is
//! private to the site and undocumented, so it may change without notice. Only the embeds and the
//! stream info are read here. The connection is anonymous: neither a login key nor any other
//! credential is sent.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chat_net::{WebSocketListener, WebSocketOptions, WebSocketPool};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use url::Url;

use crate::json::{I64_LIMIT, bool_of, clamped_i64, str_of};
use crate::site::static_url;
use crate::socket::{ORIGIN, reconnect_delay};
use crate::stream::{DggStreamInfo, parse_stream_info_frame};

const STABLE_CONNECTION: Duration = Duration::from_secs(5);

/// One entry of `dggApi:embeds`: an embed that chat is watching and the site lists in the bar of
/// the bigscreen page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggLiveEmbed {
    /// `kick`, `angelthump`, `youtube`, ...
    pub platform: String,
    /// The channel or video id, as in the bigscreen link.
    pub id: String,
    /// How many people watch it, as the site counts them.
    pub count: i64,
    /// From the entry's `mediaItem.metadata`; empty if the site sent none.
    pub display_name: String,
    /// The title.
    pub title: String,
    /// A picture of the stream, as the site shows it.
    pub preview_url: String,
    /// Live right now.
    pub live: bool,
    /// Viewers on the platform, if the site knows.
    pub viewers: Option<i64>,
}

/// Reads one frame of the live socket:
/// `{"type": "dggApi:embeds", "data": [{"platform": ..., "id": ..., "count": ...,
/// "mediaItem": {"metadata": {...}}}]}`.
///
/// `None` if the frame is of another type or has no list. An empty list is a real answer: nothing
/// is shown on the site.
#[must_use]
pub fn parse_live_embeds(message: &Value) -> Option<Vec<DggLiveEmbed>> {
    if message.get("type").and_then(Value::as_str) != Some("dggApi:embeds") {
        return None;
    }
    let data = message.get("data")?.as_array()?;

    let mut out = Vec::with_capacity(data.len());
    for entry in data {
        let platform = str_of(entry, "platform");
        let id = str_of(entry, "id");
        if platform.is_empty() || id.is_empty() {
            continue;
        }
        let metadata = entry
            .get("mediaItem")
            .and_then(|m| m.get("metadata"))
            .cloned()
            .unwrap_or(Value::Null);
        out.push(DggLiveEmbed {
            platform,
            id,
            count: clamped_i64(
                entry.get("count").and_then(Value::as_f64).unwrap_or(0.0),
                I64_LIMIT,
            ),
            display_name: str_of(&metadata, "displayName"),
            title: str_of(&metadata, "title"),
            preview_url: str_of(&metadata, "previewUrl"),
            live: bool_of(&metadata, "live"),
            // `null` when the platform doesn't tell
            viewers: metadata
                .get("viewers")
                .and_then(Value::as_f64)
                .map(|v| clamped_i64(v, I64_LIMIT)),
        });
    }
    Some(out)
}

/// What a [`DggLiveSocket`] reports.
#[derive(Debug, Clone, PartialEq)]
pub enum DggLiveEvent {
    /// The handshake completed.
    Opened,
    /// The connection closed. `retry_in` is how long until the next attempt, or `None` if none is
    /// scheduled (stopped).
    Closed {
        /// Time until the next attempt.
        retry_in: Option<Duration>,
    },
    /// The site sent its list of embeds. Also available as [`DggLiveSocket::embeds`].
    Embeds(Vec<DggLiveEmbed>),
    /// The site told whether the broadcast is live. Also available as
    /// [`DggLiveSocket::stream_info`].
    StreamInfo(DggStreamInfo),
}

/// `wss://live.destiny.gg/`
#[must_use]
pub fn default_live_url() -> Url {
    static_url("wss://live.destiny.gg/")
}

enum ConnEvent {
    Open,
    Message(LiveMessage),
    Close,
}

enum LiveMessage {
    Embeds(Vec<DggLiveEmbed>),
    StreamInfo(DggStreamInfo),
}

struct Listener {
    tx: mpsc::UnboundedSender<ConnEvent>,
}

impl WebSocketListener for Listener {
    fn on_open(&self) {
        let _ = self.tx.send(ConnEvent::Open);
    }

    fn on_text_message(&self, data: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(data) else {
            return;
        };
        if !value.is_object() {
            return;
        }
        // Everything else (VODs, hosting, events, ...) is of no use here.
        let message = if let Some(embeds) = parse_live_embeds(&value) {
            LiveMessage::Embeds(embeds)
        } else if let Some(info) = parse_stream_info_frame(&value) {
            LiveMessage::StreamInfo(info)
        } else {
            return;
        };
        let _ = self.tx.send(ConnEvent::Message(message));
    }

    fn on_binary_message(&self, _data: &[u8]) {
        // the site only sends text frames
    }

    fn on_close(&self) {
        let _ = self.tx.send(ConnEvent::Close);
    }
}

#[derive(Default)]
struct Shared {
    open: AtomicBool,
    /// Connections and attempts that have ended.
    closes: AtomicU64,
    embeds: Mutex<Option<Vec<DggLiveEmbed>>>,
    stream_info: Mutex<Option<DggStreamInfo>>,
}

/// The connection to `wss://live.destiny.gg/`. Dropping it (or calling [`Self::stop`])
/// disconnects and stops retrying.
pub struct DggLiveSocket {
    shared: Arc<Shared>,
    stop: watch::Sender<bool>,
}

impl std::fmt::Debug for DggLiveSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggLiveSocket")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl DggLiveSocket {
    /// Connects, and keeps reconnecting until stopped. Must be called inside a Tokio runtime.
    #[must_use]
    pub fn start(url: Url) -> (Self, mpsc::UnboundedReceiver<DggLiveEvent>) {
        let shared = Arc::new(Shared::default());
        let (stop, stop_rx) = watch::channel(false);
        let (events, events_rx) = mpsc::unbounded_channel();
        tokio::spawn(supervise(url, Arc::clone(&shared), events, stop_rx));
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

    /// How many connections and attempts to connect have ended.
    #[must_use]
    pub fn closes(&self) -> u64 {
        self.shared.closes.load(Ordering::Acquire)
    }

    /// The last list of embeds the site sent, if it sent one on this run. Kept across reconnects,
    /// so a window opened later has something to show at once.
    #[must_use]
    pub fn embeds(&self) -> Option<Vec<DggLiveEmbed>> {
        self.shared
            .embeds
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The last stream info the site sent, if any.
    #[must_use]
    pub fn stream_info(&self) -> Option<DggStreamInfo> {
        self.shared
            .stream_info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for DggLiveSocket {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn supervise(
    url: Url,
    shared: Arc<Shared>,
    events: mpsc::UnboundedSender<DggLiveEvent>,
    mut stop: watch::Receiver<bool>,
) {
    let pool = WebSocketPool::new("dgg-live").with_heartbeat(chat_net::HeartbeatPolicy::default());
    let mut attempts: u32 = 0;

    loop {
        if *stop.borrow() {
            return;
        }
        attempts += 1;
        tracing::debug!(target: "dgg", "connecting to {url} (live) attempt {attempts}");

        let (conn_tx, mut conn_rx) = mpsc::unbounded_channel();
        // Nothing but the Origin is sent: no cookie, no login key.
        let handle = pool.create_socket(
            WebSocketOptions {
                url: url.clone(),
                headers: vec![("Origin".to_owned(), ORIGIN.to_owned())],
            },
            Arc::new(Listener { tx: conn_tx }),
        );

        let mut opened_at: Option<Instant> = None;
        let stopped = 'conn: loop {
            tokio::select! {
                _ = stop.changed() => {
                    handle.close();
                    break 'conn true;
                }
                event = conn_rx.recv() => match event {
                    None | Some(ConnEvent::Close) => break 'conn false,
                    Some(ConnEvent::Open) => {
                        opened_at = Some(Instant::now());
                        shared.open.store(true, Ordering::Release);
                        let _ = events.send(DggLiveEvent::Opened);
                    }
                    Some(ConnEvent::Message(LiveMessage::Embeds(embeds))) => {
                        *shared.embeds.lock().unwrap_or_else(PoisonError::into_inner) = Some(embeds.clone());
                        if events.send(DggLiveEvent::Embeds(embeds)).is_err() {
                            handle.close();
                            break 'conn true;
                        }
                    }
                    Some(ConnEvent::Message(LiveMessage::StreamInfo(info))) => {
                        *shared.stream_info.lock().unwrap_or_else(PoisonError::into_inner) = Some(info.clone());
                        if events.send(DggLiveEvent::StreamInfo(info)).is_err() {
                            handle.close();
                            break 'conn true;
                        }
                    }
                }
            }
        };

        shared.open.store(false, Ordering::Release);
        if stopped {
            let _ = events.send(DggLiveEvent::Closed { retry_in: None });
            return;
        }
        shared.closes.fetch_add(1, Ordering::Release);
        if opened_at.is_some_and(|t| t.elapsed() >= STABLE_CONNECTION) {
            attempts = 0;
        }

        let delay = reconnect_delay(attempts);
        tracing::debug!(target: "dgg", "live connection closed, retrying in {} ms", delay.as_millis());
        let _ = events.send(DggLiveEvent::Closed {
            retry_in: Some(delay),
        });
        tokio::select! {
            () = tokio::time::sleep(delay) => {}
            _ = stop.changed() => return,
        }
    }
}
