// SPDX-License-Identifier: MIT
//! `DggChatServer`: the destiny.gg chat server. Port of `DggChatServer` (`providers/dgg/DggChatServer.{hpp,cpp}`).
//!
//! The server owns the chat websocket, live socket, DGG channel, asset manifests, and event
//! handlers. Application-specific rendering and highlight behavior are injected through
//! [`DggRenderFactory`] and [`DggChatHost`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use chat_model::message::Message;
use chat_net::types::NetworkError;
use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use url::Url;

use crate::account::DggAccount;
use crate::assets::{DggAssets, EmoteAccess, MenuEmote, fetch_assets};
use crate::builder::chat::{ChatContext, ChatHost, HighlightAlert, make_chat_message};
use crate::builder::combo::{DggComboLine, ImageFactory, make_combo_message};
use crate::builder::death::make_death_message;
use crate::builder::system::{LineTime, make_reconnect_line};
use crate::builder::words::{EmoteFactory, WordContext};
use crate::builder::{
    make_broadcast_message, make_event_message, make_moderation_line, make_system_line,
    make_vestaboard_message, make_xpost_message,
};
use crate::channel::{DggChannel, DggChannelBackend};
use crate::combo::{combo_step, strip_slash_command};
use crate::frame::DggFrame;
use crate::links::{convert_to_hash_link, hash_link_url};
use crate::live::{DggLiveEvent, DggLiveSocket, default_live_url};
use crate::message::{
    DggChatMessage, DggPin, DggSiteEvent, DggVestaboard, error_text, message_hash, moderation_text,
    parse_chat_message, parse_death, parse_pin, parse_poll_start, parse_poll_stop, parse_poll_vote,
    parse_site_event, parse_vestaboard, parse_whisper, parse_xpost, sub_only_text, timestamp_ms,
};
use crate::site_images::SiteImages;
use crate::socket::{DggWebSocket, DggWebSocketConfig, DggWebSocketControl};
use crate::stream::{DggStreamInfo, parse_stream_info, stream_info_url};
use crate::time::{now_millis, now_seconds};
use crate::user::{DggProfile, DggUser, parse_user_info};

/// How many history entries to buffer while waiting for manifests and site images.
const MAX_PENDING_FRAMES: usize = 5000;
/// The maximum length of a message, in Unicode scalar values.
const MAX_MESSAGE_LENGTH: usize = 512;
/// A request for the chat page or a stylesheet. History is held back until they are done.
const SITE_TIMEOUT_MS: u64 = 10_000;
/// How long the page and its stylesheets may take together. Chat waits for them.
const SITE_DEADLINE: Duration = Duration::from_secs(15);
/// How long the live socket has for its first stream info before the site is asked for it.
const STREAM_SOCKET_GRACE: Duration = Duration::from_secs(3);
/// How often the site is asked, while the live socket doesn't tell.
const STREAM_POLL_INTERVAL: Duration = Duration::from_secs(60);
/// How long what the live socket told is taken to be current.
const STREAM_SOCKET_FRESH: Duration = Duration::from_secs(5 * 60);
/// How long the splatter behind a completed x10+ combo stays red.
const COMBO_GREY_AFTER: Duration = Duration::from_secs(3);
/// Which links `/embed` and `/postembed` take.
const EMBED_LINKS: &str = "(Valid links: Twitch streams, VODs, clips, Youtube, Rumble, Kick \
    streams, AngelThump streams, Linkers streams)";

/// Application-side conversion of DGG emote, badge, emoji, and line-image descriptions into the
/// concrete image types used by the chat model.
pub trait DggRenderFactory<Img, Set>: EmoteFactory<Set> + ImageFactory<Img> + Send + Sync {}

impl<Img, Set, T> DggRenderFactory<Img, Set> for T where
    T: EmoteFactory<Set> + ImageFactory<Img> + Send + Sync
{
}

/// Application hooks needed by the DGG message builders and user actions.
pub trait DggChatHost<Img, Set>: ChatHost<Img, Set> + Send + Sync {
    /// Plays a sound or flashes the window when a non-backlog highlight matched.
    fn trigger_highlights(&self, _alert: &HighlightAlert) {}

    /// Opens a URL requested by `/embed`.
    fn open_url(&self, url: &str);

    /// Closes the application after `/quit`.
    fn quit(&self);

    /// The site accepted the login and spells the user's name like this.
    fn name_confirmed(&self, _name: &str) {}
}

/// What the chat server reports to the caller.
#[derive(Debug, Clone)]
pub enum DggChatServerEvent {
    /// The chat websocket opened.
    Opened,
    /// The chat websocket closed. `retry_in` is the delay until the next attempt, or `None`.
    Closed {
        /// Time until the next attempt.
        retry_in: Option<Duration>,
    },
    /// The channel raised an event (pin, poll, online users, ...).
    ChannelChanged(crate::channel::DggChannelEvent),
}

/// What a typed line asks the server to do.
#[derive(Debug, Clone)]
pub enum OutgoingAction {
    /// Nothing (empty line).
    Ignore,
    /// Quit the client.
    Quit,
    /// Tell the user something locally, one system line each; nothing is sent.
    Say(Vec<String>),
    /// Open a URL in the application's browser.
    OpenUrl(String),
    /// Send a frame.
    Send {
        /// The frame's event name.
        name: &'static str,
        /// Its payload.
        data: Value,
    },
    /// Send a whisper, and show it once the socket has taken it (the server doesn't echo it).
    Whisper {
        /// Who it goes to, as typed.
        nick: String,
        /// The message.
        text: String,
    },
}

/// Where a [`DggChatServer`] connects. [`DggChatServer::start`] uses the real site; tests and
/// self-hosted servers give their own.
#[derive(Debug, Clone)]
pub struct DggEndpoints {
    /// The chat websocket. The account's login key is added to it.
    pub chat: DggWebSocketConfig,
    /// The live (stream status) websocket.
    pub live: Url,
    /// Where to ask for the stream status while the live socket doesn't tell. `None` to not ask.
    pub stream_info: Option<Url>,
    /// Whether to fetch the manifests and site images from the site. If not, frames are shown as
    /// they arrive, without emotes and flairs.
    pub load_assets: bool,
}

struct ComboState<Img, Set> {
    text: String,
    shown: Arc<Message<Img, Set>>,
    first_timestamp_ms: i64,
    first_id: String,
    count: i32,
    backlog: bool,
    is_combo: bool,
}

/// The channel backend holds only a weak reference to the server. The server owns the channel,
/// so giving the channel a strong `Arc<DggChatServer>` would create a permanent reference cycle.
struct DggServerBackend<Img: 'static + Send + Sync, Set: 'static + Send + Sync> {
    server: Weak<DggChatServer<Img, Set>>,
}

impl<Img: 'static + Send + Sync, Set: 'static + Send + Sync> DggChannelBackend
    for DggServerBackend<Img, Set>
{
    fn is_logged_in(&self) -> bool {
        self.server
            .upgrade()
            .is_some_and(|server| server.is_logged_in())
    }

    fn send_chat_message(&self, message: &str) {
        if let Some(server) = self.server.upgrade() {
            server.send_chat_message(message);
        }
    }

    fn reconnect(&self) {
        if let Some(server) = self.server.upgrade() {
            server.reconnect();
        }
    }
}

/// The chat server: websocket, live socket, channel, assets, and all event handlers.
pub struct DggChatServer<Img: 'static + Send + Sync, Set: 'static + Send + Sync> {
    channel: OnceLock<DggChannel<Img, Set>>,
    account: Arc<DggAccount>,
    network: NetworkClient,
    renderer: Arc<dyn DggRenderFactory<Img, Set>>,
    host: Arc<dyn DggChatHost<Img, Set>>,
    assets: Arc<Mutex<DggAssets>>,
    site_images: Arc<Mutex<SiteImages>>,
    manifests_loaded: AtomicBool,
    site_images_loaded: AtomicBool,
    /// Every frame received while manifests/site images are not yet loaded, in arrival order.
    pending_frames: Mutex<VecDeque<DggFrame>>,
    /// A non-owning control handle; the caller still owns the socket supervisor.
    socket_control: Mutex<Option<DggWebSocketControl>>,
    /// The last nick reported by `ME`, for self-detection and whispers.
    my_nick: Mutex<Option<String>>,
    /// The current repeated-message combo, if any.
    combo: Mutex<Option<ComboState<Img, Set>>>,
    /// This server, for work that runs later.
    this: Weak<Self>,
}

impl<Img: 'static + Send + Sync, Set: 'static + Send + Sync> DggChatServer<Img, Set> {
    /// Creates the server. The renderer and host are application services: the renderer must
    /// produce real emote/badge/image values (not placeholders), and the host supplies local time,
    /// nicknames, highlights, and URL opening. Connections begin when [`Self::start`] is called.
    pub fn new(
        scrollback_limit: usize,
        builder: Arc<dyn chat_model::channel::ChannelMessages<Img, Set>>,
        account: Arc<DggAccount>,
        network: NetworkClient,
        renderer: Arc<dyn DggRenderFactory<Img, Set>>,
        host: Arc<dyn DggChatHost<Img, Set>>,
    ) -> Arc<Self> {
        let server = Arc::new_cyclic(|this| Self {
            channel: OnceLock::new(),
            account,
            network,
            renderer,
            host,
            assets: Arc::new(Mutex::new(DggAssets::new())),
            site_images: Arc::new(Mutex::new(SiteImages::default())),
            manifests_loaded: AtomicBool::new(false),
            site_images_loaded: AtomicBool::new(false),
            pending_frames: Mutex::new(VecDeque::new()),
            socket_control: Mutex::new(None),
            my_nick: Mutex::new(None),
            combo: Mutex::new(None),
            this: this.clone(),
        });

        let backend: Arc<dyn DggChannelBackend> = Arc::new(DggServerBackend {
            server: Arc::downgrade(&server),
        });
        let channel = DggChannel::new(scrollback_limit, builder, backend);
        // OnceLock is written exactly once in this constructor.
        if server.channel.set(channel).is_err() {
            tracing::error!(target: "dgg", "DGG channel was initialized more than once");
        }
        server
    }

    /// The DGG channel. The caller subscribes to its events and renders its messages.
    #[allow(clippy::expect_used)] // Written exactly once in `new` before the server is returned.
    pub fn channel(&self) -> &DggChannel<Img, Set> {
        self.channel.get().expect("channel is initialized by new")
    }

    /// The logged-in (or anonymous) account.
    pub fn account(&self) -> &DggAccount {
        &self.account
    }

    /// Whether a real account is active (not a guest).
    pub fn is_logged_in(&self) -> bool {
        !self.account.is_anonymous()
    }

    /// Whether the emote/flair manifests have loaded. History is held back until both manifests
    /// and site image names have been attempted.
    pub fn manifests_loaded(&self) -> bool {
        self.manifests_loaded.load(Ordering::Acquire)
    }

    /// Tells the server the manifests have loaded. Buffered history is flushed once site images
    /// have also finished loading.
    pub fn set_manifests_loaded(&self, loaded: bool) {
        self.manifests_loaded.store(loaded, Ordering::Release);
        self.flush_if_ready();
    }

    fn set_site_images_loaded(&self) {
        self.site_images_loaded.store(true, Ordering::Release);
        self.flush_if_ready();
    }

    fn assets_ready(&self) -> bool {
        self.manifests_loaded.load(Ordering::Acquire)
            && self.site_images_loaded.load(Ordering::Acquire)
    }

    fn flush_if_ready(&self) {
        if self.assets_ready() {
            self.flush_history();
        }
    }

    /// Connects the websocket and live socket and starts processing events. Must be called inside
    /// a Tokio runtime. The server loads manifests and site image names before replaying history.
    #[must_use]
    pub fn start(self: &Arc<Self>) -> (DggWebSocket, DggLiveSocket) {
        self.start_with(DggEndpoints {
            chat: DggWebSocketConfig::default(),
            live: default_live_url(),
            stream_info: Some(stream_info_url()),
            load_assets: true,
        })
    }

    /// [`Self::start`] with other endpoints.
    #[must_use]
    pub fn start_with(self: &Arc<Self>, endpoints: DggEndpoints) -> (DggWebSocket, DggLiveSocket) {
        let server = Arc::clone(self);

        let mut config = endpoints.chat;
        if !self.account.login_key().is_empty() {
            config = config.auth_token(self.account.login_key());
        }
        let (socket, events_rx) = DggWebSocket::start(config);
        *server
            .socket_control
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(socket.control());
        server.add_system_line(
            now_millis(),
            "Connecting to destiny.gg chat...",
            false,
            false,
        );

        // Load the DGG manifests and hashed site images concurrently. A failed site-page fetch is
        // not fatal: the history can still be rendered without the optional death/combo sprites.
        if endpoints.load_assets {
            let asset_server = Arc::clone(&server);
            tokio::spawn(async move {
                asset_server.load_initial_assets().await;
            });
        } else {
            server.set_manifests_loaded(true);
            server.set_site_images_loaded();
        }

        let (live_socket, live_events_rx) = DggLiveSocket::start(endpoints.live);
        tokio::spawn(Arc::clone(&server).follow_stream(live_events_rx, endpoints.stream_info));

        let chat_server = Arc::clone(&server);
        tokio::spawn(async move {
            chat_server.run(events_rx).await;
        });

        (socket, live_socket)
    }

    /// Keeps the stream info current until the live socket is stopped. The socket tells as soon
    /// as something changes; `fallback` is asked only while it is down or silent.
    async fn follow_stream(
        self: Arc<Self>,
        mut events: mpsc::UnboundedReceiver<DggLiveEvent>,
        fallback: Option<Url>,
    ) {
        let started = Instant::now();
        let mut ask_at = started + STREAM_SOCKET_GRACE;
        let mut open = false;
        let mut told: Option<Instant> = None;
        // At most one request. It ends with this function.
        let mut asking = JoinSet::new();
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    None => return,
                    Some(DggLiveEvent::StreamInfo(info)) => {
                        told = Some(Instant::now());
                        self.channel().set_stream_info(info);
                    }
                    Some(DggLiveEvent::Opened) => open = true,
                    Some(DggLiveEvent::Closed { .. }) => open = false,
                    Some(DggLiveEvent::Embeds(_)) => {}
                },
                Some(answer) = asking.join_next() => {
                    // Nothing for a bad answer, so that a hiccup of the site isn't "offline".
                    let Ok((asked, Some(info))) = answer else {
                        continue;
                    };
                    // unless the socket told something newer meanwhile
                    if told.is_none_or(|told| told <= asked) {
                        self.channel().set_stream_info(info);
                    }
                }
                () = tokio::time::sleep_until(ask_at), if fallback.is_some() => {
                    let now = Instant::now();
                    ask_at = if ask_at < started + STREAM_POLL_INTERVAL {
                        started + STREAM_POLL_INTERVAL
                    } else {
                        now + STREAM_POLL_INTERVAL
                    };
                    let fresh = open
                        && told.is_some_and(|told| now.duration_since(told) < STREAM_SOCKET_FRESH);
                    if let Some(url) = fallback.clone().filter(|_| !fresh && asking.is_empty()) {
                        let server = Arc::clone(&self);
                        asking.spawn(async move { (now, server.ask_stream_info(&url).await) });
                    }
                }
            }
        }
    }

    async fn ask_stream_info(&self, url: &Url) -> Option<DggStreamInfo> {
        let result = self.fetch_site(url.as_str()).await.ok()?;
        let answer = result.parse_json().filter(|_| result.is_success())?;
        parse_stream_info(&answer)
    }

    async fn load_initial_assets(self: Arc<Self>) {
        let now = now_seconds();
        let (fetched, site_images) =
            tokio::join!(fetch_assets(&self.network, now), self.load_site_images(),);
        self.assets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .apply(&fetched);
        *self.site_images.lock().unwrap_or_else(|e| e.into_inner()) = site_images;
        self.set_manifests_loaded(true);
        self.set_site_images_loaded();
    }

    /// Loads the image names declared by the embedded chat page and its linked stylesheets.
    /// The site keeps the `icons` and `emote-splat` filenames hashed, so parsing the page alone is
    /// insufficient: their names are normally declared in one of the CSS files.
    async fn load_site_images(self: &Arc<Self>) -> SiteImages {
        let deadline = tokio::time::Instant::now() + SITE_DEADLINE;
        let page_url = crate::site::chat_page_url();
        let mut site = SiteImages::default();
        let page = match self.fetch_site(page_url.as_str()).await {
            Ok(page) if page.is_success() => page,
            Ok(page) => {
                tracing::warn!(target: "dgg", "failed to load DGG chat page: {}", page.format_error());
                return site;
            }
            Err(error) => {
                tracing::warn!(target: "dgg", "failed to load DGG chat page: {error}");
                return site;
            }
        };

        let count = site.learn(page.get_data(), &page_url);
        let stylesheets = SiteImages::stylesheet_urls(page.get_data(), &page_url);
        let mut learned = count;
        // Fetched side by side, but read in the page's order: a bare file name takes the path of
        // the images read before it.
        let fetches: Vec<_> = stylesheets
            .into_iter()
            .map(|url| {
                let server = Arc::clone(self);
                let fetch = tokio::spawn({
                    let url = url.clone();
                    async move { server.fetch_site(url.as_str()).await }
                });
                (url, fetch)
            })
            .collect();
        for (stylesheet_url, fetch) in fetches {
            let Ok(Ok(fetched)) = tokio::time::timeout_at(deadline, fetch).await else {
                tracing::debug!(target: "dgg", "gave up on DGG stylesheet {stylesheet_url}");
                continue;
            };
            match fetched {
                Ok(result) if result.is_success() => {
                    learned += site.learn(result.get_data(), &stylesheet_url);
                    if site.get("icons").is_some() && site.get("emote-splat").is_some() {
                        break;
                    }
                }
                Ok(result) => tracing::debug!(
                    target: "dgg",
                    "could not load DGG stylesheet {stylesheet_url}: {}",
                    result.format_error()
                ),
                Err(error) => tracing::debug!(
                    target: "dgg",
                    "could not load DGG stylesheet {stylesheet_url}: {error}"
                ),
            }
        }
        tracing::debug!(target: "dgg", "learned {learned} hashed DGG site images");
        site
    }

    async fn fetch_site(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.network
            .request(NetworkRequestType::Get, url)
            .timeout(SITE_TIMEOUT_MS)
            .send()
            .await
    }

    fn refresh_assets(&self) {
        let network = self.network.clone();
        let assets = Arc::clone(&self.assets);
        tokio::spawn(async move {
            let fetched = fetch_assets(&network, now_seconds()).await;
            assets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .apply(&fetched);
        });
    }

    /// Runs the event loop: reads frames from the websocket and dispatches them.
    async fn run(self: Arc<Self>, mut events_rx: mpsc::UnboundedReceiver<crate::socket::DggEvent>) {
        while let Some(event) = events_rx.recv().await {
            self.handle_socket_event(event);
        }
    }

    /// Handles a socket event and mirrors the state transitions of the C++ server.
    fn handle_socket_event(&self, event: crate::socket::DggEvent) {
        match event {
            crate::socket::DggEvent::Opened => {
                self.end_combo();
                *self.my_nick.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.channel().set_pinned_message(None);
                tracing::debug!(target: "dgg", "chat websocket opened");
            }
            crate::socket::DggEvent::Frame(frame) => self.handle_frame(&frame),
            crate::socket::DggEvent::Closed { retry_in } => {
                self.end_combo();
                *self.my_nick.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.channel().end_poll(None);
                let text = match retry_in {
                    Some(delay) => format!(
                        "Disconnected from destiny.gg chat. Reconnecting in {:.1} seconds...",
                        delay.as_secs_f64()
                    ),
                    None => "Disconnected from destiny.gg chat.".to_owned(),
                };
                self.add_system_line(now_millis(), &text, false, false);
                tracing::debug!(target: "dgg", "chat websocket closed, retry_in={retry_in:?}");
            }
            crate::socket::DggEvent::Restarting => {
                // This mirrors DggChatServer::restartSocket: stale history is discarded, any
                // combo/poll is completed, authentication is reset, and the socket reconnects
                // immediately without automatic backoff.
                self.pending_frames
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                self.end_combo();
                *self.my_nick.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.channel().end_poll(None);
                self.add_system_line(
                    now_millis(),
                    "Reconnecting to destiny.gg chat...",
                    false,
                    false,
                );
            }
        }
    }

    /// Handles `raw` as if the chat socket had received it, for the performance check's made-up
    /// load. `false` if it is not a frame.
    pub fn receive(&self, raw: &[u8]) -> bool {
        let Some(frame) = crate::frame::parse_frame(raw) else {
            return false;
        };
        self.handle_frame(&frame);
        true
    }

    /// Dispatches one frame to the right handler. The pending-frame mutex also serializes the
    /// transition from buffered history to live events, so a new frame cannot overtake the queue.
    fn handle_frame(&self, frame: &DggFrame) {
        let mut pending = self
            .pending_frames
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !self.assets_ready() || !pending.is_empty() {
            if pending.len() >= MAX_PENDING_FRAMES {
                tracing::warn!(target: "dgg", "dropping DGG frame while assets are loading: pending queue is full");
                return;
            }
            pending.push_back(frame.clone());
            if !self.assets_ready() {
                return;
            }
            while let Some(queued) = pending.pop_front() {
                self.dispatch_frame(&queued);
            }
            return;
        }
        self.dispatch_frame(frame);
    }

    /// Handles a frame after the asset gate has opened.
    fn dispatch_frame(&self, frame: &DggFrame) {
        let obj = &frame.payload;
        let now = now_millis();
        let at = timestamp_ms(obj, now);
        let backlog = frame.backlog;
        let name = frame.name.as_str();

        match name {
            "MSG" => self.handle_chat_message(obj, now, backlog),
            "PRIVMSG" => self.handle_whisper(obj, now, backlog),
            "MUTE" | "UNMUTE" | "BAN" | "UNBAN" => {
                self.handle_moderation(name, obj, at, backlog);
            }
            "SUBONLY" => {
                if !self.mark_seen(&moderation_key(name, obj, at)) {
                    return;
                }
                let text = sub_only_text(obj);
                self.end_combo();
                self.add_system_line(at, &text, backlog, true);
            }
            "ERR" => self.handle_error(obj, at),
            "DEATH" => self.handle_death(obj, now, backlog),
            "BROADCAST" => self.handle_broadcast(obj, now, backlog),
            "XPOST" => self.handle_xpost(obj, now, backlog),
            "PIN" => self.handle_pin(obj, now),
            "POLLSTART" => self.handle_poll_start(obj, now),
            "POLLSTOP" => self.handle_poll_stop(obj),
            "VOTECAST" => self.handle_poll_vote(obj),
            "VOTECOUNTED" => self.handle_poll_counted(obj),
            "REFRESHCHATASSETS" => self.refresh_assets(),
            "NAMES" => self.handle_names(obj),
            "ME" => self.handle_me(obj, at),
            "JOIN" => self.handle_join(obj),
            "QUIT" => self.handle_quit(obj),
            "USERSDELTA" => self.handle_users_delta(obj),
            "UPDATEUSER" => self.handle_update_user(obj),
            // C++ deliberately ignores PRIVMSGSENT: the local whisper was already echoed.
            "PRIVMSGSENT" => {}
            _ => {
                if let Some(event) = parse_site_event(name, obj, now) {
                    self.handle_site_event(name, &event, backlog);
                } else if let Some(board) = parse_vestaboard(name, obj, now) {
                    self.handle_vestaboard(name, &board, backlog);
                }
            }
        }
    }

    /// Flushes buffered frames into the channel in their original arrival order.
    fn flush_history(&self) {
        let mut buffer = self
            .pending_frames
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        while let Some(frame) = buffer.pop_front() {
            self.dispatch_frame(&frame);
        }
    }

    /// Remembers that an event was shown, so it is not shown twice after a reconnect.
    fn mark_seen(&self, key: &str) -> bool {
        self.channel().mark_seen(key)
    }

    fn with_chat_context<R>(&self, run: impl FnOnce(&ChatContext<'_, Img, Set>) -> R) -> R {
        let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        let context = ChatContext {
            words: WordContext {
                users: Some(self.channel()),
                assets: &assets,
            },
            account: &self.account,
            factory: self.renderer.as_ref(),
            host: self.host.as_ref(),
        };
        run(&context)
    }

    /// Every emote of the emote menu by name, with its image. Empty while the assets load.
    #[must_use]
    pub fn emote_menu(&self) -> Vec<(String, chat_model::emote::EmotePtr<Set>)> {
        let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        assets
            .menu_emotes()
            .iter()
            .map(|menu| (menu.emote.name.clone(), self.renderer.emote(&menu.emote)))
            .collect()
    }

    /// Who may use each emote of [`Self::emote_menu`], in the same order.
    #[must_use]
    pub fn emote_access(&self) -> Vec<EmoteAccess> {
        let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        assets.menu_emotes().iter().map(MenuEmote::access).collect()
    }

    /// The labels of the user's flairs, as their badges name them. Empty while the assets load.
    #[must_use]
    pub fn flair_labels(&self, user: &DggUser) -> Vec<String> {
        let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        assets
            .badges_for(user)
            .into_iter()
            .map(|badge| badge.name.clone())
            .collect()
    }

    /// Asks the site for the profile of `nick`, without the login key, as in C++. The site's
    /// answer has no subscription, so the tier and Patreon stay what chat told. The error is the
    /// HTTP status, if there was an answer.
    pub async fn fetch_user_info(&self, nick: &str) -> Result<DggProfile, Option<u16>> {
        let result = self
            .fetch_site(crate::site::user_info_url(nick).as_str())
            .await
            .map_err(|_| None)?;
        let profile = result
            .parse_json()
            .filter(|_| result.is_success())
            .and_then(|root| parse_user_info(&root));
        let Some(mut profile) = profile else {
            return Err(result.status());
        };
        if let Some(known) = self.channel().find_user(nick) {
            if profile.user.sub_tier == 0 {
                profile.user.sub_tier = known.sub_tier;
            }
            profile.user.patreon_member |= known.patreon_member;
        }
        Ok(profile)
    }

    /// The address of a profile picture, as `photo` names it. `None` without one, and for a stock
    /// picture while the site's pages are not read.
    #[must_use]
    pub fn photo_url(&self, photo: &str) -> Option<Url> {
        let site = self.site_images.lock().unwrap_or_else(|e| e.into_inner());
        site.photo_url(photo)
    }

    /// The pinned message as the banner shows it. Never added to the channel.
    #[must_use]
    pub fn pin_banner_message(&self, pin: &DggPin) -> Message<Img, Set> {
        let mut pin = pin.clone();
        // The flairs the event carries, else what the viewer list knows
        if pin.user.features.is_empty()
            && let Some(known) = self.channel().find_user(&pin.user.nick)
        {
            pin.user = known;
        }
        self.with_chat_context(|ctx| crate::builder::make_pin_banner_message(&pin, ctx))
    }

    fn add_system_line(&self, timestamp_ms: i64, text: &str, backlog: bool, moderation: bool) {
        let message = make_system_line(
            crate::builder::system::LineTime {
                timestamp_ms,
                time_of_day: self.host.time_of_day(timestamp_ms),
            },
            text,
            backlog,
            moderation,
        );
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn combo_line(&self, state: &ComboState<Img, Set>, complete: bool) -> DggComboLine<Set> {
        self.with_chat_context(|ctx| {
            let attribute_count = if state.count >= 3 || complete {
                state.count
            } else {
                0
            };
            let emote = ctx
                .words
                .assets
                .combo_emote_for(&state.text, attribute_count)
                .map(|asset| self.renderer.emote(&asset));
            DggComboLine {
                emote_name: state.text.clone(),
                emote,
                count: state.count,
                complete,
                timestamp_ms: state.first_timestamp_ms,
                id: state.first_id.clone(),
                backlog: state.backlog,
                splat_grey: if complete && state.backlog { 100 } else { 0 },
            }
        })
    }

    fn make_combo_line(&self, line: &DggComboLine<Set>) -> Message<Img, Set> {
        let site = self.site_images.lock().unwrap_or_else(|e| e.into_inner());
        make_combo_message(
            line,
            self.host.time_of_day(line.timestamp_ms),
            &site,
            self.renderer.as_ref(),
        )
    }

    fn end_combo(&self) {
        let state = self.combo.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(state) = state {
            self.finish_combo_state(state);
        }
    }

    fn handle_chat_message(&self, obj: &Value, now: i64, backlog: bool) {
        let Some(msg) = parse_chat_message(obj, now) else {
            return;
        };
        if !self.channel().mark_seen(&msg.hash) {
            return;
        }
        self.channel().note_user(&msg.user);

        let text_only = strip_slash_command(&msg.raw_text).to_owned();
        let previous = self.combo.lock().unwrap_or_else(|e| e.into_inner()).take();
        let can_join = !text_only.is_empty()
            && self.with_chat_context(|ctx| ctx.words.assets.is_emote_for(&text_only, &msg.user));
        if let Some(mut state) = previous {
            let last_is_combo = self
                .channel()
                .message_snapshot()
                .last()
                .is_some_and(|last| Arc::ptr_eq(last, &state.shown));
            if can_join && state.text == text_only && last_is_combo {
                state.count = state.count.saturating_add(1);
                state.backlog = backlog;
                state.is_combo = true;
                let line = self.combo_line(&state, false);
                let replacement = Arc::new(self.make_combo_line(&line));
                self.channel().replace_message(&state.shown, &replacement);
                state.shown = replacement;
                *self.combo.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
                return;
            }
            self.finish_combo_state(state);
        }

        let (message, alert) = self.with_chat_context(|ctx| make_chat_message(&msg, backlog, ctx));
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        let message = Arc::new(message);
        self.channel().add_message(
            Arc::clone(&message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
        *self.combo.lock().unwrap_or_else(|e| e.into_inner()) = Some(ComboState {
            text: text_only,
            shown: message,
            first_timestamp_ms: msg.timestamp_ms,
            first_id: msg.hash,
            count: 1,
            backlog,
            is_combo: false,
        });
    }

    fn finish_combo_state(&self, state: ComboState<Img, Set>) {
        if state.is_combo {
            let line = self.combo_line(&state, true);
            let replacement = Arc::new(self.make_combo_line(&line));
            self.channel().replace_message(&state.shown, &replacement);
            if !line.backlog && combo_step(line.count) >= 10 {
                self.fade_combo_splat(line, replacement);
            }
        }
    }

    /// The splatter of a combo that ended just now is red, and grey a few seconds later
    /// (`emote-greyout`). The line is rebuilt once: the fade in between is left out, as the C++
    /// app leaves it out.
    fn fade_combo_splat(&self, mut line: DggComboLine<Set>, shown: Arc<Message<Img, Set>>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let server = self.this.clone();
        runtime.spawn(async move {
            tokio::time::sleep(COMBO_GREY_AFTER).await;
            let Some(server) = server.upgrade() else {
                return;
            };
            line.splat_grey = 100;
            let replacement = Arc::new(server.make_combo_line(&line));
            server.channel().replace_message(&shown, &replacement);
        });
    }

    fn handle_whisper(&self, obj: &Value, now: i64, backlog: bool) {
        let Some(msg) = parse_whisper(obj, now) else {
            return;
        };
        if !self.channel().mark_seen(&msg.hash) {
            return;
        }
        self.end_combo();
        self.channel().note_user(&msg.user);
        let (message, alert) = self.with_chat_context(|ctx| make_chat_message(&msg, backlog, ctx));
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn handle_moderation(&self, name: &str, obj: &Value, at: i64, backlog: bool) {
        let Some(text) = moderation_text(name, obj) else {
            return;
        };
        if !self.mark_seen(&moderation_key(name, obj, at)) {
            return;
        }
        let target = obj.get("data").and_then(Value::as_str).unwrap_or_default();
        if name == "MUTE" || name == "BAN" {
            self.channel().disable_messages_from(target);
        }
        self.end_combo();
        let moderator = DggUser::from_json(obj);
        let message = make_moderation_line(
            LineTime {
                timestamp_ms: at,
                time_of_day: self.host.time_of_day(at),
            },
            &text,
            target,
            if moderator.is_system() {
                ""
            } else {
                &moderator.nick
            },
            backlog,
        );
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn handle_error(&self, obj: &Value, at: i64) {
        self.end_combo();
        let text = error_text(obj);
        let description = obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let prompt = match description {
            "banned" => Some("If you believe you have been unbanned, try reconnecting."),
            "toomanyconnections" => Some("Try reconnecting."),
            _ => None,
        };
        if let Some(prompt) = prompt {
            let message = make_reconnect_line(
                LineTime {
                    timestamp_ms: at,
                    time_of_day: self.host.time_of_day(at),
                },
                &text,
                prompt,
                self.host.link_resolver(),
            );
            self.channel().add_message(
                Arc::new(message),
                chat_model::message_sink::MessageContext::Original,
                None,
            );
        } else {
            self.add_system_line(at, &text, false, false);
        }
    }

    fn handle_death(&self, obj: &Value, now: i64, backlog: bool) {
        let Some(death) = parse_death(obj, now) else {
            return;
        };
        let key = format!(
            "DEATH|{}|{}|{}",
            death.timestamp_ms, death.user.nick, death.cause
        );
        if !self.mark_seen(&key) {
            return;
        }
        self.channel().disable_messages_from(&death.user.nick);
        self.end_combo();
        let site = self.site_images.lock().unwrap_or_else(|e| e.into_inner());
        let message = self.with_chat_context(|ctx| {
            make_death_message(&death, backlog, ctx, &site, self.renderer.as_ref())
        });
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn handle_broadcast(&self, obj: &Value, now: i64, backlog: bool) {
        let text = obj.get("data").and_then(Value::as_str).unwrap_or_default();
        if text.is_empty() {
            return;
        }
        let timestamp = timestamp_ms(obj, now);
        let uuid = obj.get("uuid").and_then(Value::as_str).unwrap_or_default();
        let key = if uuid.is_empty() {
            format!("BROADCAST|{text}|{timestamp}")
        } else {
            format!("BROADCAST|{uuid}|{timestamp}")
        };
        if !self.mark_seen(&key) {
            return;
        }
        self.end_combo();
        let user = DggUser::from_json(obj.get("user").unwrap_or(&Value::Null));
        let (message, alert) = self
            .with_chat_context(|ctx| make_broadcast_message(timestamp, &user, text, backlog, ctx));
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn handle_xpost(&self, obj: &Value, now: i64, backlog: bool) {
        let Some(post) = parse_xpost(obj, now) else {
            return;
        };
        let id = if post.uuid.is_empty() {
            format!("{}|{}", post.timestamp_ms, post.url)
        } else {
            post.uuid.clone()
        };
        if !self.mark_seen(&format!("XPOST|{id}")) {
            return;
        }
        self.end_combo();
        let (message, alert) =
            self.with_chat_context(|ctx| make_xpost_message(&post, backlog, ctx));
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    fn handle_pin(&self, obj: &Value, now: i64) {
        let pin = parse_pin(obj, now);
        let current = self.channel().pinned_message();
        if pin.is_removal() {
            if current.is_some() {
                self.channel().set_pinned_message(None);
            }
            return;
        }
        if current
            .as_ref()
            .is_some_and(|old| !pin.uuid.is_empty() && old.uuid == pin.uuid)
        {
            return;
        }
        self.channel().set_pinned_message(Some(pin));
    }

    fn handle_poll_start(&self, obj: &Value, now: i64) {
        let Some(poll) = parse_poll_start(obj, now) else {
            return;
        };
        // Polls are banner state, never chat timeline messages.
        self.channel().start_poll(poll);
    }

    fn handle_poll_stop(&self, obj: &Value) {
        let result = parse_poll_stop(obj);
        self.channel().end_poll(result.as_ref());
    }

    fn handle_poll_vote(&self, obj: &Value) {
        let vote = parse_poll_vote(obj);
        self.channel().add_poll_votes(vote.option, vote.quantity);
    }

    fn handle_poll_counted(&self, obj: &Value) {
        let vote = parse_poll_vote(obj);
        self.channel().mark_poll_vote(vote.option);
    }

    fn handle_names(&self, obj: &Value) {
        self.end_combo();
        let users = parse_names_users(obj);
        self.channel().set_online_users(&users);
        let connections = obj
            .get("connectioncount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let count = obj
            .get("usercount")
            .and_then(Value::as_i64)
            .unwrap_or(users.len() as i64);
        self.add_system_line(
            now_millis(),
            &format!("Serving {connections} connections and {count} users."),
            false,
            false,
        );
    }

    fn handle_me(&self, obj: &Value, at: i64) {
        self.end_combo();
        let nick = obj.get("nick").and_then(Value::as_str).unwrap_or_default();
        if !nick.is_empty() {
            *self.my_nick.lock().unwrap_or_else(|e| e.into_inner()) = Some(nick.to_owned());
            // the account only knows the name in lower case until now
            self.host.name_confirmed(nick);
        }
        let text = match &*self.my_nick.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(nick) => format!("Connected to destiny.gg chat as {nick}."),
            None if self.is_logged_in() => {
                "destiny.gg did not accept the saved login key, so you are connected as Guest. \
                 Add a new key under Settings > Accounts > Add new account > Dgg."
                    .to_owned()
            }
            None => "Connected to destiny.gg chat as Guest.".to_owned(),
        };
        self.add_system_line(at, &text, false, false);
    }

    fn handle_join(&self, obj: &Value) {
        self.channel().user_joined(&DggUser::from_json(obj));
    }

    fn handle_quit(&self, obj: &Value) {
        self.channel().user_quit(&DggUser::from_json(obj));
    }

    fn handle_users_delta(&self, obj: &Value) {
        let (joined, removed) = parse_users_delta(obj);
        self.channel().update_online_users(&joined, &removed);
    }

    fn handle_update_user(&self, obj: &Value) {
        self.channel().user_updated(&DggUser::from_json(obj));
    }

    fn handle_site_event(&self, name: &str, event: &DggSiteEvent, backlog: bool) {
        let id = if event.uuid.is_empty() {
            format!("{}|{}|{}", event.timestamp_ms, event.user.nick, event.text)
        } else {
            event.uuid.clone()
        };
        if !self.mark_seen(&format!("EVENT|{name}|{id}")) {
            return;
        }
        self.end_combo();

        let mut shown = event.clone();
        let original = if event.kind == crate::message::DggSiteEventKind::Spotlight
            && !event.message_key.is_empty()
        {
            self.channel()
                .find_message_by_id(&event.message_key)
                .filter(|message| message.login_name == event.user.nick.to_lowercase())
        } else {
            None
        };
        if let Some(original) = &original {
            shown.timestamp_ms = original.timestamp_ms;
        }
        let (mut message, alert) =
            self.with_chat_context(|ctx| make_event_message(&shown, backlog, ctx));
        if event.kind == crate::message::DggSiteEventKind::Spotlight {
            // Future spotlights of this same chat message replace this event, too.
            message.id.clone_from(&event.message_key);
        }
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        let message = Arc::new(message);
        if let Some(original) = original {
            self.channel().replace_message(&original, &message);
        } else {
            self.channel().add_message(
                message,
                chat_model::message_sink::MessageContext::Original,
                None,
            );
        }
    }

    fn handle_vestaboard(&self, name: &str, board: &DggVestaboard, backlog: bool) {
        let id = if board.uuid.is_empty() {
            format!(
                "{}|{}|{}",
                board.timestamp_ms, board.submitter, board.total_cents
            )
        } else {
            board.uuid.clone()
        };
        if !self.mark_seen(&format!("VESTABOARD|{name}|{id}")) {
            return;
        }
        self.end_combo();
        let (message, alert) = self.with_chat_context(|ctx| {
            make_vestaboard_message(board, backlog, ctx, self.renderer.as_ref())
        });
        if !backlog {
            self.host.trigger_highlights(&alert);
        }
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }
}

// ---- DggChannelBackend ----

impl<Img: 'static + Send + Sync, Set: 'static + Send + Sync> DggChannelBackend
    for DggChatServer<Img, Set>
{
    fn is_logged_in(&self) -> bool {
        !self.account.is_anonymous()
    }

    fn send_chat_message(&self, message: &str) {
        self.execute_action(self.action(message));
    }

    fn reconnect(&self) {
        let control = self
            .socket_control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(control) = control {
            control.reconnect();
        }
    }
}

// ---- Outgoing message handling (sending, whispers, polls) ----

impl<Img: 'static + Send + Sync, Set: 'static + Send + Sync> DggChatServer<Img, Set> {
    /// Decides what a typed line does, in the order `DggChatServer::sendChatMessage` does.
    #[must_use]
    pub fn action(&self, typed: &str) -> OutgoingAction {
        let text = typed.trim();
        if text.is_empty() {
            return OutgoingAction::Ignore;
        }
        if text == "/quit" {
            return OutgoingAction::Quit;
        }
        if !self.is_logged_in() {
            return site_error("needlogin");
        }

        // While a poll runs, an option's number votes instead of chatting.
        if text.bytes().all(|b| b.is_ascii_digit())
            && let Ok(option) = text.parse::<usize>()
            && let Some(vote) = self.vote(option)
        {
            return vote;
        }

        // Before the slash check, so a whisper can never be said in public chat.
        if let Some((nick, message)) = whisper_args(text) {
            return self.whisper(nick, message);
        }

        let (word, rest) = split_first_word(text);
        match word.to_ascii_lowercase().as_str() {
            "/mentions" | "/m" => {
                say("/mentions is disabled: destiny.gg no longer serves it to clients.")
            }
            "/die" | "/suicide" | "/bitly" => OutgoingAction::Send {
                name: "DIE",
                data: json!({ "data": "" }),
            },
            "/embed" | "/e" => embed(rest),
            "/postembed" | "/pe" => self.post_embed(rest),
            _ => match command_name(text) {
                // never say an unknown command in public chat
                Some(command) if command != "me" => OutgoingAction::Say(vec![format!(
                    "Chatterino can only send messages and /me here for now. \"/{command}\" was not sent."
                )]),
                _ => chat(text),
            },
        }
    }

    /// A vote for the option (from 1) of the running poll. `None` if there is no such option.
    fn vote(&self, option: usize) -> Option<OutgoingAction> {
        let poll = self.channel().poll().filter(|poll| !poll.ended)?;
        if !(1..=poll.options.len()).contains(&option) {
            return None;
        }
        Some(if !self.is_logged_in() {
            site_error("needlogin")
        } else if poll.can_vote {
            OutgoingAction::Send {
                name: "CASTVOTE",
                data: json!({ "vote": option.to_string() }),
            }
        } else {
            site_error("alreadyvoted")
        })
    }

    /// Votes for an option of the running poll, as a click on it does. Says so if the user can't;
    /// does nothing without a running poll.
    pub fn cast_poll_vote(&self, option: usize) {
        if let Some(vote) = self.vote(option) {
            self.execute_action(vote);
        }
    }

    /// Executes an action returned by [`Self::action`]. URL actions are delegated to the host.
    pub fn execute_action(&self, action: OutgoingAction) {
        match action {
            OutgoingAction::Ignore => {}
            OutgoingAction::Quit => self.host.quit(),
            OutgoingAction::Say(lines) => {
                for text in lines {
                    self.add_system_line(now_millis(), &text, false, false);
                }
            }
            OutgoingAction::OpenUrl(url) => self.host.open_url(&url),
            OutgoingAction::Send { name, data } => {
                if !self.send_to_socket(name, &data) {
                    self.execute_action(site_error("notconnected"));
                }
            }
            OutgoingAction::Whisper { nick, text } => {
                if self.send_to_socket("PRIVMSG", &json!({ "nick": nick, "data": text })) {
                    self.show_sent_whisper(&nick, &text);
                } else {
                    self.execute_action(site_error("notconnected"));
                }
            }
        }
    }

    fn send_to_socket(&self, name: &str, data: &Value) -> bool {
        self.socket_control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|control| control.send(name, data))
    }

    /// The name of the logged-in user: as `ME` spelled it, else as the account has it.
    fn own_nick(&self) -> String {
        self.my_nick
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| self.account.display_name().to_owned())
    }

    /// A whisper: `/w nick message` and chat-gui's other names for it.
    fn whisper(&self, nick: &str, message: &str) -> OutgoingAction {
        if !is_nick(nick) {
            say("Invalid nick - /msg nick message")
        } else if self.own_nick().eq_ignore_ascii_case(nick) {
            say("Cannot send a message to yourself")
        } else if message.is_empty() {
            site_error("msgempty")
        } else if message.chars().count() > MAX_MESSAGE_LENGTH {
            site_error("msgtoolong")
        } else {
            OutgoingAction::Whisper {
                nick: nick.to_owned(),
                text: message.to_owned(),
            }
        }
    }

    /// Shows a whisper the user sent, from the local text. If the server refuses it, its error
    /// line follows.
    fn show_sent_whisper(&self, nick: &str, text: &str) {
        let own = self.own_nick();
        let timestamp_ms = now_millis();
        let line = DggChatMessage {
            user: self.channel().find_user(&own).unwrap_or_else(|| DggUser {
                nick: own.clone(),
                ..DggUser::default()
            }),
            raw_text: text.to_owned(),
            text: text.to_owned(),
            timestamp_ms,
            hash: message_hash(timestamp_ms, 0, &format!("pm-sent|{text}")),
            is_whisper: true,
            whisper_target: self
                .channel()
                .canonical_nick(nick)
                .unwrap_or_else(|| nick.to_owned()),
            ..DggChatMessage::default()
        };
        self.end_combo();
        let (message, _) = self.with_chat_context(|ctx| make_chat_message(&line, false, ctx));
        self.channel().add_message(
            Arc::new(message),
            chat_model::message_sink::MessageContext::Original,
            None,
        );
    }

    /// `/postembed <link> [message]`: says the link as the `#` word chat makes an embed of.
    fn post_embed(&self, args: &str) -> OutgoingAction {
        let (link, message) = split_first_word(args);
        match convert_to_hash_link(link) {
            Ok(word) if message.is_empty() => chat(&word),
            Ok(word) => chat(&format!("{word} {message}")),
            Err(error) => {
                let error = if link.is_empty() {
                    "Nothing embedded"
                } else {
                    error
                };
                OutgoingAction::Say(vec![
                    error.to_owned(),
                    format!("Usage: /postembed <link> [<message>] (Alias: /pe) {EMBED_LINKS}"),
                ])
            }
        }
    }
}

fn say(text: &str) -> OutgoingAction {
    OutgoingAction::Say(vec![text.to_owned()])
}

/// The site's text for one of its error codes.
fn site_error(code: &str) -> OutgoingAction {
    say(&error_text(&json!({ "description": code })))
}

/// A line of public chat, checked for length.
fn chat(text: &str) -> OutgoingAction {
    if text.chars().count() > MAX_MESSAGE_LENGTH {
        return site_error("msgtoolong");
    }
    OutgoingAction::Send {
        name: "MSG",
        data: json!({ "data": text }),
    }
}

/// `/embed <link>`: opens the bigscreen page of the site for the link.
fn embed(args: &str) -> OutgoingAction {
    let (link, _) = split_first_word(args);
    let page =
        convert_to_hash_link(link).and_then(|word| hash_link_url(&word).ok_or("Invalid link"));
    match page {
        Ok(url) => OutgoingAction::OpenUrl(url.to_string()),
        Err(error) => OutgoingAction::Say(vec![
            error.to_owned(),
            format!(
                "Usage: /embed <link> OR /e <link> - opens it on the bigscreen in your browser {EMBED_LINKS}"
            ),
        ]),
    }
}

/// `^\\w{3,20}$` (ASCII), chat-gui's nick check.
fn is_nick(nick: &str) -> bool {
    (3..=20).contains(&nick.len()) && nick.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `/w nick text` and chat-gui's other names for it. `None` if `text` isn't a whisper command.
fn whisper_args(text: &str) -> Option<(&str, &str)> {
    let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let command = command.strip_prefix('/')?.to_ascii_lowercase();
    if !matches!(
        command.as_str(),
        "w" | "whisper" | "msg" | "message" | "tell" | "t" | "notify"
    ) {
        return None;
    }
    let rest = rest.trim_start();
    let (nick, message) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Some((nick, message.trim()))
}

/// The first word of `text` and what follows it.
fn split_first_word(text: &str) -> (&str, &str) {
    let (first, rest) = text
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((text.trim(), ""));
    (first, rest.trim())
}

/// The name of the slash command `text` starts with, in lower case.
fn command_name(text: &str) -> Option<String> {
    let name: String = text
        .strip_prefix('/')?
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (!name.is_empty()).then_some(name)
}

/// What recognises a moderation event the server sends again with its backlog.
fn moderation_key(name: &str, obj: &Value, at: i64) -> String {
    let field = |key: &str| obj.get(key).and_then(Value::as_str).unwrap_or_default();
    format!("{name}|{at}|{}|{}", field("data"), field("nick"))
}

/// Parses the `users` array of a `NAMES` payload into `DggUser`s.
fn parse_names_users(obj: &Value) -> Vec<DggUser> {
    obj.get("users")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |arr| {
            arr.iter()
                .map(DggUser::from_json)
                .filter(|u| !u.nick.is_empty() && !u.is_system())
                .collect()
        })
}

/// Parses an array of user objects (for `USERSDELTA`'s `joined`/`quit`).
fn parse_user_array(maybe: Option<&Value>) -> Vec<DggUser> {
    maybe
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |arr| arr.iter().map(DggUser::from_json).collect())
}

/// Parses `USERSDELTA`: `users` are the users who joined; `removed` contains either nicks or
/// full user objects for users who left.
fn parse_users_delta(obj: &Value) -> (Vec<DggUser>, Vec<DggUser>) {
    let joined = parse_user_array(obj.get("users"));
    let removed = obj
        .get("removed")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .map(|entry| {
                    if let Some(nick) = entry.as_str() {
                        DggUser {
                            nick: nick.to_owned(),
                            ..DggUser::default()
                        }
                    } else {
                        DggUser::from_json(entry)
                    }
                })
                .collect()
        });
    (joined, removed)
}

// ---- Tests ----

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_nick_checks_ascii_length_3_to_20() {
        assert!(is_nick("abc"));
        assert!(is_nick("abcdefghijklmnopqrst")); // 20 chars
        assert!(!is_nick("ab"));
        assert!(!is_nick("abcdefghijklmnopqrstu")); // 21 chars
        assert!(!is_nick("bad nick"));
        assert!(!is_nick(""));
    }

    #[test]
    fn whisper_args_parses_commands() {
        assert_eq!(whisper_args("/w someone hi"), Some(("someone", "hi")));
        assert_eq!(whisper_args("/msg someone hi"), Some(("someone", "hi")));
        assert_eq!(whisper_args("/t someone hi"), Some(("someone", "hi")));
        assert_eq!(whisper_args("/notify someone hi"), Some(("someone", "hi")));
        assert_eq!(whisper_args("/w someone"), Some(("someone", "")));
        assert_eq!(whisper_args("/hello world"), None);
        assert_eq!(whisper_args("hello"), None);
    }

    use chat_model::channel::ChannelMessages;
    use chat_model::element::TimeOfDay;
    use chat_model::emote::{Emote, EmotePtr};
    use chat_model::message_sink::{ModerationMessages, TimeoutStackStyle};

    use crate::assets::{BadgeAsset, EmoteAsset, FetchedAssets};
    use crate::builder::chat::{Highlight, HighlightArgs};
    use crate::builder::combo::{ImageFactory, LineImage};
    use crate::builder::words::WordPart;

    struct TestBuilder;

    impl ModerationMessages<(), ()> for TestBuilder {
        fn timeout_stack_style(&self) -> TimeoutStackStyle {
            TimeoutStackStyle::DontStackBeyondUserMessage
        }

        fn timeout_message(&self, _original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
            Message::new()
        }

        fn clear_chat_message(&self, _original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
            Message::new()
        }
    }

    impl ChannelMessages<(), ()> for TestBuilder {
        fn system_message(&self, contents: &str) -> Message<(), ()> {
            let mut message = Message::new();
            message.message_text = contents.to_owned();
            message
        }
    }

    struct TestRenderer;

    impl EmoteFactory<()> for TestRenderer {
        fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<()> {
            Arc::new(Emote::new(asset.name.clone(), ()))
        }

        fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<()> {
            Arc::new(Emote::new(asset.name.clone(), ()))
        }

        fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ()>> {
            if text.is_empty() {
                Vec::new()
            } else {
                vec![WordPart::Text(text)]
            }
        }
    }

    impl ImageFactory<()> for TestRenderer {
        fn image(&self, _image: &LineImage) {}
    }

    struct TestHost;

    impl ChatHost<(), ()> for TestHost {
        fn time_of_day(&self, _timestamp_ms: i64) -> TimeOfDay {
            TimeOfDay::default()
        }

        fn nickname(&self, _nick: &str) -> Option<String> {
            None
        }

        fn check_highlights(
            &self,
            _message: &Message<(), ()>,
            _args: HighlightArgs,
        ) -> Option<Highlight> {
            None
        }
    }

    impl DggChatHost<(), ()> for TestHost {
        fn open_url(&self, _url: &str) {}
        fn quit(&self) {}
    }

    fn test_server() -> Arc<DggChatServer<(), ()>> {
        let server = DggChatServer::new(
            100,
            Arc::new(TestBuilder),
            Arc::new(DggAccount::anonymous()),
            NetworkClient::new_without_proxy().expect("test HTTP client"),
            Arc::new(TestRenderer),
            Arc::new(TestHost),
        );
        server.set_manifests_loaded(true);
        server.set_site_images_loaded();
        server
    }

    fn event(name: &str, payload: Value) -> DggFrame {
        DggFrame {
            name: name.to_owned(),
            payload,
            backlog: false,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_big_combo_that_ends_turns_grey_after_three_seconds() {
        let server = test_server();
        server
            .site_images
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .learn(
                b"url(/assets/emote-splat.0123abcd.png)",
                &Url::parse("https://www.destiny.gg/embed/chat").expect("test address"),
            );
        server.add_system_line(0, "the running combo", false, false);
        let shown = server.channel().message_snapshot()[0].clone();
        server.finish_combo_state(ComboState {
            text: "Kappa".to_owned(),
            count: 10,
            is_combo: true,
            first_timestamp_ms: 0,
            first_id: "first".to_owned(),
            backlog: false,
            shown,
        });
        let splats = || {
            server.channel().message_snapshot()[0]
                .elements
                .iter()
                .filter(|e| {
                    e.flags
                        .contains(chat_model::element_flags::MessageElementFlags::DGG_COMBO_SPLAT)
                })
                .count()
        };
        assert_eq!(splats(), 2, "grey under red");

        tokio::time::sleep(COMBO_GREY_AFTER + Duration::from_millis(1)).await;
        assert_eq!(splats(), 1, "grey alone");
    }

    #[test]
    fn frames_wait_for_both_asset_loads_and_flush_in_arrival_order() {
        let server = DggChatServer::new(
            100,
            Arc::new(TestBuilder),
            Arc::new(DggAccount::anonymous()),
            NetworkClient::new_without_proxy().expect("test HTTP client"),
            Arc::new(TestRenderer),
            Arc::new(TestHost),
        );
        server.handle_frame(&event("ME", json!({ "nick": "Alice" })));
        server.handle_frame(&event(
            "NAMES",
            json!({
                "connectioncount": 7,
                "usercount": 1,
                "users": [{ "nick": "Alice", "id": 42 }]
            }),
        ));
        assert!(server.channel().message_snapshot().is_empty());

        server.set_manifests_loaded(true);
        assert!(server.channel().message_snapshot().is_empty());
        server.set_site_images_loaded();

        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0]
                .message_text
                .contains("Connected to destiny.gg chat as Alice")
        );
        assert!(
            lines[1]
                .message_text
                .contains("Serving 7 connections and 1 users")
        );
    }

    #[test]
    fn pin_updates_banner_without_adding_a_timeline_line() {
        let server = test_server();
        server.handle_frame(&event(
            "PIN",
            json!({ "nick": "moderator", "id": 9, "data": "Read this", "uuid": "pin-1" }),
        ));
        assert_eq!(
            server
                .channel()
                .pinned_message()
                .as_ref()
                .map(|p| p.text.as_str()),
            Some("Read this")
        );
        assert!(server.channel().message_snapshot().is_empty());

        server.handle_frame(&event("PIN", json!({ "data": "" })));
        assert!(server.channel().pinned_message().is_none());
        assert!(server.channel().message_snapshot().is_empty());
    }

    #[test]
    fn a_name_in_the_pin_banner_is_a_plain_word() {
        use chat_model::element_flags::MessageElementFlags;
        let server = test_server();
        server.handle_frame(&event(
            "NAMES",
            json!({ "connectioncount": 1, "usercount": 1, "users": [{ "nick": "Alice", "id": 42 }] }),
        ));
        let pin = DggPin {
            text: "thanks Alice".to_owned(),
            ..DggPin::default()
        };
        let banner = server.pin_banner_message(&pin);
        assert!(!banner.elements.iter().any(|element| {
            element.flags.contains(MessageElementFlags::MENTION)
                || element.link.kind != chat_model::link::LinkType::None
        }));
    }

    /// Answers every request with the same stream info, and counts them.
    async fn stream_info_site(answer: &'static str) -> (Url, Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port");
        let address = listener.local_addr().expect("the port");
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut peer, _)) = listener.accept().await {
                let _ = peer.read(&mut [0; 2048]).await;
                counted.fetch_add(1, Ordering::SeqCst);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    answer.len()
                );
                let _ = peer.write_all(head.as_bytes()).await;
                let _ = peer.write_all(answer.as_bytes()).await;
            }
        });
        let url = Url::parse(&format!("http://{address}/")).expect("test address");
        (url, asked)
    }

    const LIVE_ANSWER: &str =
        r#"{"success":true,"data":{"streams":{"kick":{"live":true,"id":"destiny"}}}}"#;

    #[tokio::test]
    async fn the_site_is_asked_while_the_live_socket_is_silent() {
        let (url, _) = stream_info_site(LIVE_ANSWER).await;
        let server = test_server();
        let (_events, received) = mpsc::unbounded_channel();
        let following = tokio::spawn(Arc::clone(&server).follow_stream(received, Some(url)));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !server.channel().stream_info().is_live && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(server.channel().stream_info().is_live);
        following.abort();
    }

    #[tokio::test]
    async fn the_site_is_not_asked_while_the_live_socket_tells() {
        let (url, asked) = stream_info_site(LIVE_ANSWER).await;
        let server = test_server();
        let (events, received) = mpsc::unbounded_channel();
        let following = tokio::spawn(Arc::clone(&server).follow_stream(received, Some(url)));
        let told = [
            DggLiveEvent::Opened,
            DggLiveEvent::StreamInfo(DggStreamInfo::default()),
        ];
        for event in told {
            events.send(event).expect("it listens");
        }
        tokio::time::sleep(STREAM_SOCKET_GRACE + Duration::from_millis(500)).await;
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        // it ends with the socket
        drop(events);
        following.await.expect("it ended");
    }

    #[test]
    fn poll_start_votes_and_stop_only_change_poll_banner_state() {
        let server = test_server();
        server.handle_frame(&event(
            "POLLSTART",
            json!({
                "nick": "moderator",
                "question": "Choose one",
                "options": ["A", "B"],
                "totals": [0, 0],
                "canvote": true,
                "start": 1_700_000_000_000_i64,
                "now": 1_700_000_000_000_i64,
                "time": 30_000
            }),
        ));
        assert_eq!(
            server
                .channel()
                .poll()
                .as_ref()
                .map(|poll| poll.options.len()),
            Some(2)
        );

        server.handle_frame(&event("VOTECAST", json!({ "vote": "2", "quantity": 3 })));
        let poll = server.channel().poll().expect("poll started");
        assert_eq!(poll.totals, vec![0, 3]);
        assert_eq!(poll.votes_cast, 3);

        server.handle_frame(&event("VOTECOUNTED", json!({ "vote": "2" })));
        let poll = server.channel().poll().expect("poll still running");
        assert!(!poll.can_vote);
        assert_eq!(poll.my_vote, 2);

        server.handle_frame(&event(
            "POLLSTOP",
            json!({ "totals": [4, 5], "totalvotes": 9 }),
        ));
        let poll = server
            .channel()
            .poll()
            .expect("ended poll is retained for results");
        assert!(poll.ended);
        assert_eq!(poll.totals, vec![4, 5]);
        assert_eq!(poll.votes_cast, 9);
        assert!(server.channel().message_snapshot().is_empty());
    }

    #[test]
    fn explicit_restart_clears_session_state_and_reports_reconnecting() {
        let server = test_server();
        server.handle_frame(&event("ME", json!({ "nick": "Alice" })));
        server.handle_frame(&event(
            "POLLSTART",
            json!({
                "nick": "moderator",
                "question": "Choose one",
                "options": ["A", "B"],
                "totals": [0, 0],
                "canvote": true,
                "start": 1_700_000_000_000_i64,
                "now": 1_700_000_000_000_i64,
                "time": 30_000
            }),
        ));
        server
            .pending_frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(event("MSG", json!({ "data": "stale" })));

        server.handle_socket_event(crate::socket::DggEvent::Restarting);

        assert!(
            server
                .my_nick
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
        );
        assert!(server.channel().poll().is_some_and(|poll| poll.ended));
        assert!(
            server
                .pending_frames
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
        );
        assert!(server.channel().message_snapshot().iter().any(|message| {
            message
                .message_text
                .contains("Reconnecting to destiny.gg chat...")
        }));
    }

    #[test]
    fn repeated_permitted_emotes_replace_the_first_line_with_a_combo() {
        let server = test_server();
        server
            .assets
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .apply(&FetchedAssets {
                emotes: Some(vec![json!({
                    "prefix": "Kappa",
                    "image": [{ "url": "https://cdn.destiny.gg/emotes/kappa.gif" }]
                })]),
                ..FetchedAssets::default()
            });

        let first_timestamp = 1_700_000_000_000_i64;
        server.handle_frame(&event(
            "MSG",
            json!({ "id": 42, "nick": "Alice", "data": "Kappa", "timestamp": first_timestamp }),
        ));
        server.handle_frame(&event(
            "MSG",
            json!({ "id": 42, "nick": "Bob", "data": "Kappa", "timestamp": first_timestamp + 1 }),
        ));

        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].id,
            crate::message::message_hash(first_timestamp, 42, "Kappa")
        );
        assert_eq!(lines[0].message_text, "Kappa x2");

        server.handle_frame(&event(
            "MSG",
            json!({ "id": 43, "nick": "Carol", "data": "hello", "timestamp": first_timestamp + 2 }),
        ));
        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].message_text, "Kappa x2");
        assert_eq!(lines[1].message_text, "hello");
    }

    #[test]
    fn moderation_disables_prior_messages_and_uses_a_moderation_line() {
        let server = test_server();
        server.handle_frame(&event(
            "MSG",
            json!({ "id": 42, "nick": "Alice", "data": "hello", "timestamp": 1_700_000_000_000_i64 }),
        ));
        let original = server
            .channel()
            .message_snapshot()
            .pop()
            .expect("chat line");
        assert_eq!(original.login_name, "alice");

        server.handle_frame(&event(
            "MUTE",
            json!({ "id": 7, "nick": "Mod", "data": "Alice", "duration": 60, "timestamp": 1_700_000_000_001_i64 }),
        ));
        assert!(
            original
                .flags
                .contains(chat_model::flags::MessageFlags::DISABLED)
        );
        let lines = server.channel().message_snapshot();
        let moderation = lines.last().expect("moderation line");
        assert!(
            moderation
                .flags
                .contains(chat_model::flags::MessageFlags::MODERATION_ACTION)
        );
        assert!(moderation.message_text.contains("Alice"));
        assert!(moderation.message_text.contains("Mod"));
    }

    #[test]
    fn death_disables_previous_messages_and_adds_the_death_event() {
        let server = test_server();
        server.handle_frame(&event(
            "MSG",
            json!({ "id": 42, "nick": "Alice", "data": "hello", "timestamp": 1_700_000_000_000_i64 }),
        ));
        let original = server
            .channel()
            .message_snapshot()
            .pop()
            .expect("chat line");

        server.handle_frame(&event(
            "DEATH",
            json!({ "id": 42, "nick": "Alice", "data": "was slain", "timestamp": 1_700_000_000_100_i64, "duration": 30 }),
        ));
        assert!(
            original
                .flags
                .contains(chat_model::flags::MessageFlags::DISABLED)
        );
        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[1]
                .flags
                .contains(chat_model::flags::MessageFlags::MODERATION_ACTION)
        );
    }

    #[test]
    fn permanent_socket_errors_include_a_reconnect_action() {
        let server = test_server();
        server.handle_frame(&event(
            "ERR",
            json!({ "description": "banned", "message": "You are banned" }),
        ));
        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].message_text.contains("reconnecting"));
        assert!(
            lines[0]
                .elements
                .iter()
                .any(|element| { element.link.kind == chat_model::link::LinkType::Reconnect })
        );
    }

    #[test]
    fn spotlight_replaces_the_matching_authors_message() {
        let server = test_server();
        let timestamp = 1_700_000_000_000_i64;
        let key = crate::message::message_hash(timestamp, 42, "hello");
        server.handle_frame(&event(
            "MSG",
            json!({ "id": 42, "nick": "Alice", "data": "hello", "timestamp": timestamp }),
        ));
        assert_eq!(server.channel().message_snapshot().len(), 1);

        server.handle_frame(&event(
            "SPOTLIGHT",
            json!({
                "id": 9,
                "nick": "Mod",
                "user": { "id": 42, "nick": "Alice" },
                "data": "hello",
                "key": key,
                "uuid": "spotlight-1",
                "spotlightedBy": "Mod",
                "timestamp": timestamp + 10
            }),
        ));
        let lines = server.channel().message_snapshot();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, key);
        assert_eq!(lines[0].timestamp_ms, timestamp);
        assert!(
            lines[0]
                .flags
                .contains(chat_model::flags::MessageFlags::DGG_SPOTLIGHT)
        );
    }

    #[test]
    fn users_delta_uses_joined_users_and_removed_nicks_from_the_wire_format() {
        let server = test_server();
        server.channel().user_joined(&DggUser {
            nick: "Leaving".to_owned(),
            id: 11,
            ..DggUser::default()
        });
        server.handle_frame(&event(
            "USERSDELTA",
            json!({
                "users": [{ "id": 12, "nick": "Joining" }],
                "removed": ["Leaving"]
            }),
        ));
        let online = server.channel().online_users();
        assert_eq!(online.len(), 1);
        assert_eq!(online[0].nick, "Joining");
    }

    #[test]
    fn events_replayed_with_the_backlog_are_shown_once() {
        let server = test_server();
        let frames = [
            event(
                "MUTE",
                json!({ "nick": "Mod", "data": "Alice", "timestamp": 1_700_000_000_000_i64 }),
            ),
            event(
                "SUBONLY",
                json!({ "nick": "Mod", "data": "on", "timestamp": 1_700_000_000_001_i64 }),
            ),
            event(
                "DEATH",
                json!({ "nick": "Bob", "data": "fell", "timestamp": 1_700_000_000_002_i64 }),
            ),
            event(
                "BROADCAST",
                json!({ "data": "news", "timestamp": 1_700_000_000_003_i64 }),
            ),
        ];
        for frame in frames.iter().chain(&frames) {
            server.handle_frame(frame);
        }
        assert_eq!(server.channel().message_snapshot().len(), frames.len());
    }

    #[test]
    fn guests_are_told_to_log_in_and_quit_still_works() {
        let server = test_server();
        for text in ["hello", "/w someone hi", "/die"] {
            assert!(
                matches!(server.action(text), OutgoingAction::Say(_)),
                "{text}"
            );
        }
        assert!(matches!(server.action("/quit"), OutgoingAction::Quit));
    }

    fn member_server() -> Arc<DggChatServer<(), ()>> {
        let server = DggChatServer::new(
            100,
            Arc::new(TestBuilder),
            Arc::new(DggAccount::new(&crate::account::DggAccountData {
                username: "Tester".to_owned(),
                user_id: 7,
                login_key: "0123456789abcdef".to_owned(),
            })),
            NetworkClient::new_without_proxy().expect("test HTTP client"),
            Arc::new(TestRenderer),
            Arc::new(TestHost),
        );
        server.set_manifests_loaded(true);
        server.set_site_images_loaded();
        server
    }

    fn sent(server: &DggChatServer<(), ()>, typed: &str) -> Option<(&'static str, Value)> {
        match server.action(typed) {
            OutgoingAction::Send { name, data } => Some((name, data)),
            _ => None,
        }
    }

    #[test]
    fn typed_lines_become_the_right_frames() {
        let server = member_server();
        for text in ["hello", "/me waves", "/ME waves", "//not a command"] {
            assert_eq!(
                sent(&server, text),
                Some(("MSG", json!({ "data": text }))),
                "{text}"
            );
        }
        for text in ["/die", "/SUICIDE", "/bitly now"] {
            assert_eq!(
                sent(&server, text),
                Some(("DIE", json!({ "data": "" }))),
                "{text}"
            );
        }
        assert_eq!(
            sent(&server, "/pe kick.com/destiny look"),
            Some(("MSG", json!({ "data": "#kick/destiny look" })))
        );
        assert!(matches!(
            server.action("/e kick.com/destiny"),
            OutgoingAction::OpenUrl(_)
        ));
        for text in [
            "/ban someone",
            "/embed",
            "/pe x",
            "/mentions",
            "/w",
            "/w ab hi",
            "/w tester hi",
            "/w someone",
        ] {
            assert!(
                matches!(server.action(text), OutgoingAction::Say(_)),
                "{text}"
            );
        }
        assert!(matches!(
            server.action("/w someone hi"),
            OutgoingAction::Whisper { .. }
        ));
        let fits = "é".repeat(MAX_MESSAGE_LENGTH);
        assert!(sent(&server, &fits).is_some());
        assert!(sent(&server, &format!("{fits}é")).is_none());
    }

    #[test]
    fn a_number_votes_only_while_a_poll_runs() {
        let server = member_server();
        assert_eq!(sent(&server, "2").map(|s| s.0), Some("MSG"));
        server.handle_frame(&event(
            "POLLSTART",
            json!({
                "question": "Choose", "options": ["A", "B"], "totals": [0, 0], "canvote": true,
                "start": 1_700_000_000_000_i64, "now": 1_700_000_000_000_i64, "time": 30_000
            }),
        ));
        assert_eq!(
            sent(&server, "2"),
            Some(("CASTVOTE", json!({ "vote": "2" })))
        );
        assert_eq!(sent(&server, "3").map(|s| s.0), Some("MSG"));
        server.handle_frame(&event("VOTECOUNTED", json!({ "vote": "2" })));
        assert!(matches!(server.action("2"), OutgoingAction::Say(_)));
        server.handle_frame(&event(
            "POLLSTOP",
            json!({ "totals": [0, 1], "totalvotes": 1 }),
        ));
        assert_eq!(sent(&server, "2").map(|s| s.0), Some("MSG"));
    }
}
