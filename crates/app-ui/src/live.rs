// SPDX-License-Identifier: MIT
//! The destiny.gg chat window: the live chat in a [`ChannelView`] above an input box.
//!
//! First part of WP-204. The chat server runs on its own thread with a Tokio runtime and
//! talks to the window over two queues. A timer drives the animations and redoes the layout when
//! images arrive. A bar above the chat shows a lost connection, with a button to reconnect.
//! The pinned message is shown there too, until dismissed, and so is a running poll: a click on
//! an option votes. A bar counts its time down.
//! PageUp and PageDown scroll the chat.
//!
//! Pausing is off by default, as in the C++. Until there are settings, `DGG_PAUSE_HOVER=2`
//! pauses for 2 seconds after a mouse move (`-1`: while the pointer is over the chat) and
//! `DGG_PAUSE_KEY=ctrl` (or `shift`, `alt`) pauses while that key is held.
//!
//! For the performance check, `DGG_PERF=1` shows paint times in that bar, and `DGG_STRESS=200`
//! also repeats recent messages 200 times a second.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chat_images::{
    AnimationClock, FRAME_LENGTH_MS, ImagePtr, ImageSet,
    image::{IMAGE_POOL_CLEANUP_INTERVAL, advance_animations, free_old_images},
};
use chat_model::{
    channel::{ChannelEvent, ChannelMessages},
    color::MessageColor,
    element::{MessageElement, TimeOfDay},
    element_flags::MessageElementFlags as Flags,
    font_style::FontStyle,
    message::Message,
    message_sink::{ModerationMessages, TimeoutStackStyle},
};
use chat_net::NetworkClient;
use dgg::{
    DggAccount, DggChatHost, DggChatServer, DggPin, DggPoll, VERIFY_TIMEOUT,
    builder::chat::{ChatHost, Highlight, HighlightArgs},
    channel::DggChannelEvent,
    socket::DggWebSocketConfig,
    verify_login_key,
};
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Entity, KeyDownEvent, Modifiers, ModifiersChangedEvent,
    TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, div, px, relative, rgb,
    size, svg,
};
use tokio::sync::{
    broadcast::error::RecvError,
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
};

use crate::{
    appearance::{Appearance, Saved},
    channel_view::{ChannelView, ViewEvent, color},
    emotes::{self, Factory},
    fonts::PX_PER_POINT,
    icons::Icons,
    images::ImageSetSource,
    input,
    poll_banner::{PollState, all_votes},
    saved::{dismissed_pin, save_dismissed_pin},
    topmost,
};

/// Messages kept in the channel and in the view.
const SCROLLBACK: usize = 1000;

type ChatMessage = Arc<Message<ImagePtr, ImageSet>>;

/// How often the chat thread looks at the connection.
const CONNECTION_CHECK: Duration = Duration::from_millis(500);
/// Messages kept to be repeated by the stress mode.
const STRESS_SAMPLE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Connection {
    Connecting,
    Connected,
    Lost,
    /// Refused for good: only an explicit reconnect tries again.
    Refused,
}

/// The performance check, on if `DGG_PERF` or `DGG_STRESS` is set.
struct Perf {
    /// Messages repeated a second.
    stress: f64,
    /// Messages still to repeat, fractions included.
    due: f64,
    recent: VecDeque<ChatMessage>,
    next: usize,
    received: u32,
    since: Instant,
    ticked: Instant,
    report: String,
}

impl Perf {
    fn from_env() -> Option<Self> {
        let stress = std::env::var("DGG_STRESS")
            .ok()
            .and_then(|rate| rate.parse::<f64>().ok())
            .filter(|rate| *rate > 0.0);
        if stress.is_none() && std::env::var_os("DGG_PERF").is_none() {
            return None;
        }
        Some(Self {
            stress: stress.unwrap_or(0.0).min(5000.0),
            due: 0.0,
            recent: VecDeque::new(),
            next: 0,
            received: 0,
            since: Instant::now(),
            ticked: Instant::now(),
            report: "Measuring...".to_owned(),
        })
    }

    /// The messages to repeat now.
    fn repeats(&mut self, now: Instant) -> Vec<ChatMessage> {
        // A stalled window must not answer with a flood.
        let passed = now.duration_since(self.ticked).as_secs_f64().min(0.1);
        self.ticked = now;
        if self.recent.is_empty() {
            return Vec::new();
        }
        self.due += self.stress * passed;
        let mut out = Vec::new();
        while self.due >= 1.0 {
            self.due -= 1.0;
            self.next = (self.next + 1) % self.recent.len();
            out.extend(self.recent.get(self.next).cloned());
        }
        out
    }
}

/// What the chat thread tells the window.
enum Update {
    Add(ChatMessage),
    Replace {
        previous: ChatMessage,
        replacement: ChatMessage,
    },
    OpenUrl(String),
    Connection(Connection),
    /// The pinned message changed.
    Pinned(Option<PinnedBanner>),
    Poll(Option<DggPoll>),
    /// The question and the numbered options of a new poll, ready to draw.
    PollTexts(Vec<ChatMessage>),
    Quit,
}

/// What the pinned message banner shows.
struct PinnedBanner {
    uuid: String,
    /// Tells one pin from the next: the uuid, or the text of a pin without one.
    id: String,
    nick: String,
    message: ChatMessage,
}

/// The pause settings from the environment.
fn pause_settings() -> (f32, Option<Modifiers>) {
    let hover = std::env::var("DGG_PAUSE_HOVER")
        .ok()
        .and_then(|seconds| seconds.parse::<f32>().ok())
        .filter(|seconds| seconds.is_finite())
        .unwrap_or(0.0);
    let none = Modifiers::default();
    let key = match std::env::var("DGG_PAUSE_KEY").as_deref() {
        Ok("ctrl") => Some(Modifiers {
            control: true,
            ..none
        }),
        Ok("shift") => Some(Modifiers {
            shift: true,
            ..none
        }),
        Ok("alt") => Some(Modifiers { alt: true, ..none }),
        _ => None,
    };
    (hover, key)
}

type BannerView = ChannelView<ImagePtr, ImageSet>;

/// A view for one line of banner text.
fn banner_view(appearance: &Appearance, text_factor: f32) -> BannerView {
    let theme = appearance.theme.clone();
    let mut view = BannerView::new(1, theme, Box::new(ImageSetSource));
    view.set_fonts(appearance.fonts.clone(), appearance.scale * text_factor);
    view.set_flags(Flags::TEXT | Flags::EMOTE_IMAGE | Flags::EMOJI_TEXT | Flags::ALWAYS_SHOW);
    view.set_banner();
    view
}

/// The text of a banner, as tall as it is.
fn banner_text(view: &Entity<BannerView>, cx: &App) -> impl IntoElement + use<> {
    // Room for the first paint, which finds the real height.
    let height = (view.read(cx).content_height() as f32).max(20.0);
    div().h(px(height)).overflow_hidden().child(view.clone())
}

struct Messages;

impl ModerationMessages<ImagePtr, ImageSet> for Messages {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStackBeyondUserMessage
    }

    fn timeout_message(
        &self,
        original: &Message<ImagePtr, ImageSet>,
        _count: u32,
    ) -> Message<ImagePtr, ImageSet> {
        self.system_message(&original.message_text)
    }

    fn clear_chat_message(
        &self,
        original: &Message<ImagePtr, ImageSet>,
        _count: u32,
    ) -> Message<ImagePtr, ImageSet> {
        self.system_message(&original.message_text)
    }
}

impl ChannelMessages<ImagePtr, ImageSet> for Messages {
    fn system_message(&self, contents: &str) -> Message<ImagePtr, ImageSet> {
        let mut message = Message::new();
        message.message_text = contents.to_owned();
        message.elements.push(MessageElement::text(
            contents,
            Flags::TEXT,
            MessageColor::System,
            FontStyle::ChatMedium,
        ));
        message
    }
}

struct Host {
    updates: UnboundedSender<Update>,
}

impl ChatHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        let Ok(timestamp) = jiff::Timestamp::from_millisecond(timestamp_ms) else {
            return TimeOfDay::default();
        };
        let local = timestamp.to_zoned(jiff::tz::TimeZone::system());
        TimeOfDay {
            hour: local.hour().unsigned_abs(),
            minute: local.minute().unsigned_abs(),
            second: local.second().unsigned_abs(),
        }
    }

    fn nickname(&self, _nick: &str) -> Option<String> {
        None
    }

    fn check_highlights(
        &self,
        _message: &Message<ImagePtr, ImageSet>,
        _args: HighlightArgs,
    ) -> Option<Highlight> {
        None
    }
}

impl DggChatHost<ImagePtr, ImageSet> for Host {
    fn open_url(&self, url: &str) {
        // The window is gone only while shutting down.
        let _ = self.updates.send(Update::OpenUrl(url.to_owned()));
    }

    fn quit(&self) {
        let _ = self.updates.send(Update::Quit);
    }
}

fn notice(updates: &UnboundedSender<Update>, text: &str) {
    let _ = updates.send(Update::Add(Arc::new(Messages.system_message(text))));
}

/// The account of `DGG_LOGIN_KEY`, or the guest if there is none or it doesn't work.
async fn account(updates: &UnboundedSender<Update>) -> DggAccount {
    let key = std::env::var("DGG_LOGIN_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        notice(updates, "Reading as a guest. Set DGG_LOGIN_KEY to send.");
        return DggAccount::anonymous();
    }
    match verify_login_key(DggWebSocketConfig::default(), &key, VERIFY_TIMEOUT).await {
        Ok(data) => DggAccount::new(&data),
        Err(error) => {
            notice(updates, &format!("{error} Reading as a guest."));
            DggAccount::anonymous()
        }
    }
}

/// Runs the chat server until the window drops its end of `typed`.
async fn serve(
    mut typed: UnboundedReceiver<String>,
    updates: UnboundedSender<Update>,
    emoji_set: String,
) {
    let network = match NetworkClient::new() {
        Ok(network) => network,
        Err(error) => {
            notice(&updates, &format!("Could not set up HTTP: {error}"));
            return;
        }
    };
    let server = DggChatServer::new(
        SCROLLBACK,
        Arc::new(Messages),
        Arc::new(account(&updates).await),
        network,
        Arc::new(Factory::new(&emoji_set)),
        Arc::new(Host {
            updates: updates.clone(),
        }),
    );
    let added = updates.clone();
    server.channel().channel().subscribe(move |event| {
        let update = match event {
            ChannelEvent::MessageAppended { message, .. } => Update::Add(message.clone()),
            ChannelEvent::MessageReplaced {
                previous,
                replacement,
                ..
            } => Update::Replace {
                previous: previous.clone(),
                replacement: replacement.clone(),
            },
            _ => return,
        };
        let _ = added.send(update);
    });
    // Before the connection starts, so that the first pin isn't missed.
    let mut events = server.channel().subscribe();
    let mut watching = true;
    // The poll whose texts the window has.
    let mut texts_of = String::new();
    let (socket, live_socket) = server.start();
    let mut check = tokio::time::interval(CONNECTION_CHECK);
    let mut connection = Connection::Connecting;
    loop {
        tokio::select! {
            line = typed.recv() => {
                let Some(line) = line else {
                    break;
                };
                if line.trim() == "/reconnect" {
                    server.channel().reconnect();
                } else {
                    server.channel().send_message(&line);
                }
            }
            event = events.recv(), if watching => {
                // After missing events both may have changed.
                let (pin_changed, poll_changed) = match event {
                    Ok(DggChannelEvent::PinnedMessageChanged) => (true, false),
                    Ok(DggChannelEvent::PollChanged) => (false, true),
                    Err(RecvError::Lagged(_)) => (true, true),
                    Ok(_) => (false, false),
                    Err(RecvError::Closed) => {
                        watching = false;
                        (false, false)
                    }
                };
                if pin_changed {
                    let pin = server.channel().pinned_message().map(|pin| PinnedBanner {
                        message: Arc::new(server.pin_banner_message(&pin)),
                        id: if pin.uuid.is_empty() {
                            pin.text.clone()
                        } else {
                            pin.uuid.clone()
                        },
                        uuid: pin.uuid,
                        nick: pin.user.nick,
                    });
                    let _ = updates.send(Update::Pinned(pin));
                }
                if poll_changed {
                    let poll = server.channel().poll();
                    // Votes come often: the texts are built only for a new poll.
                    if let Some(poll) = poll.as_ref().filter(|poll| poll.id != texts_of) {
                        texts_of.clone_from(&poll.id);
                        let options = poll.options.iter().enumerate();
                        let texts = std::iter::once(poll.question.clone())
                            .chain(options.map(|(index, option)| format!("{} {option}", index + 1)))
                            .map(|text| {
                                let pin = DggPin {
                                    text,
                                    ..DggPin::default()
                                };
                                Arc::new(server.pin_banner_message(&pin))
                            })
                            .collect();
                        let _ = updates.send(Update::PollTexts(texts));
                    }
                    let _ = updates.send(Update::Poll(poll));
                }
            }
            _ = check.tick() => {
                let now = if socket.is_open() {
                    Connection::Connected
                } else if socket.has_given_up() {
                    Connection::Refused
                } else if connection == Connection::Connecting {
                    Connection::Connecting
                } else {
                    Connection::Lost
                };
                if now != connection {
                    connection = now;
                    let _ = updates.send(Update::Connection(now));
                }
            }
        }
    }
    socket.stop();
    live_socket.stop();
}

fn connect(typed: UnboundedReceiver<String>, updates: UnboundedSender<Update>, emoji_set: String) {
    std::thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(serve(typed, updates, emoji_set)),
            Err(error) => notice(&updates, &format!("Could not start the chat: {error}")),
        }
    });
}

fn input_style(appearance: &Appearance) -> input::InputStyle {
    let themed = |path| color(appearance.theme.color(path));
    input::InputStyle {
        text: themed("splits.input.text"),
        background: themed("splits.input.background"),
        caret: themed("messages.textColors.caret"),
        placeholder: themed("messages.textColors.chatPlaceholder"),
        scale: appearance.scale,
    }
}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

struct ChatWindow {
    appearance: Appearance,
    /// Where a dismissed pin is remembered.
    settings_file: Option<PathBuf>,
    view: Entity<ChannelView<ImagePtr, ImageSet>>,
    input: Entity<input::TextInput>,
    typed: UnboundedSender<String>,
    clock: Arc<AnimationClock>,
    /// Set by the image runtime when an image arrived.
    dirty: Arc<AtomicBool>,
    cleaned: Instant,
    connection: Connection,
    perf: Option<Perf>,
    pin: Option<PinnedBanner>,
    /// The pin that was dismissed, not shown again until another replaces it.
    dismissed_pin: String,
    /// The banner of the current pin is closed; the pin button opens it again.
    pin_closed: bool,
    pin_view: Entity<ChannelView<ImagePtr, ImageSet>>,
    poll: PollState,
    /// The question, then the options.
    poll_views: Vec<Entity<BannerView>>,
}

impl ChatWindow {
    /// The system switched between light and dark.
    fn system_appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.appearance.follow_system(is_dark(window.appearance())) {
            return;
        }
        let banners = std::iter::once(&self.pin_view).chain(&self.poll_views);
        for view in std::iter::once(&self.view).chain(banners) {
            let theme = self.appearance.theme.clone();
            view.update(cx, |view, cx| view.set_theme(theme, cx));
        }
        let style = input_style(&self.appearance);
        self.input
            .update(cx, |input, cx| input.set_style(style, cx));
        cx.notify();
    }

    /// `value` pixels at the UI scale.
    fn scaled(&self, value: f32) -> gpui::Pixels {
        px(value * self.appearance.scale)
    }

    /// The theme's colour at `path`.
    fn color(&self, path: &str) -> gpui::Rgba {
        color(self.appearance.theme.color(path))
    }

    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Add(message) => {
                if let Some(perf) = &mut self.perf {
                    perf.received += 1;
                    if perf.stress > 0.0 {
                        if perf.recent.len() == STRESS_SAMPLE {
                            perf.recent.pop_front();
                        }
                        perf.recent.push_back(message.clone());
                    }
                }
                self.view.update(cx, |view, cx| view.push(message, cx));
            }
            Update::Replace {
                previous,
                replacement,
            } => self
                .view
                .update(cx, |view, cx| view.replace(&previous, replacement, cx)),
            Update::OpenUrl(url) => {
                if url.starts_with("https://") {
                    cx.open_url(&url);
                }
            }
            Update::Connection(connection) => {
                self.connection = connection;
                cx.notify();
            }
            Update::Pinned(pin) => {
                if let Some(pin) = &pin {
                    let message = pin.message.clone();
                    // The view holds one message.
                    self.pin_view.update(cx, |view, cx| view.push(message, cx));
                    // Another pin: what was done with the last one doesn't apply.
                    if self.pin.as_ref().is_none_or(|old| old.id != pin.id) {
                        self.pin_closed = !pin.uuid.is_empty() && pin.uuid == self.dismissed_pin;
                    }
                }
                self.pin = pin;
                cx.notify();
            }
            Update::PollTexts(texts) => {
                self.poll_views = texts
                    .into_iter()
                    .enumerate()
                    .map(|(index, message)| {
                        let factor = self.appearance.poll_size.metrics().text_factor;
                        let view = cx.new(|_| banner_view(&self.appearance, factor));
                        view.update(cx, |view, cx| {
                            // A click on an option is a vote.
                            if index > 0 {
                                view.set_passive();
                            }
                            view.push(message, cx);
                        });
                        view
                    })
                    .collect();
            }
            Update::Poll(poll) => {
                self.poll.set(poll, Instant::now());
                cx.notify();
            }
            Update::Quit => cx.quit(),
        }
    }

    /// One step of the animation clock.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        advance_animations(self.clock.tick(now));
        self.view.update(cx, |view, cx| view.expire_pauses(now, cx));
        if self.dirty.swap(false, Ordering::Relaxed) {
            self.view.update(cx, |view, cx| view.relayout(cx));
            for view in std::iter::once(&self.pin_view).chain(&self.poll_views) {
                view.update(cx, |view, cx| view.relayout(cx));
            }
        } else {
            let banners = std::iter::once(&self.pin_view).chain(&self.poll_views);
            for view in std::iter::once(&self.view).chain(banners) {
                if view.read(cx).is_animating() {
                    view.update(cx, |_, cx| cx.notify());
                }
            }
        }
        for view in std::iter::once(&self.pin_view).chain(&self.poll_views) {
            if view.update(cx, |view, _| view.take_resized()) {
                cx.notify();
            }
        }
        if self.poll.tick(now) {
            cx.notify();
        }
        if now.duration_since(self.cleaned) >= IMAGE_POOL_CLEANUP_INTERVAL {
            self.cleaned = now;
            free_old_images();
        }
        self.measure(now, cx);
    }

    /// The stress messages and, once a second, the report of the performance check.
    fn measure(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(perf) = &mut self.perf else {
            return;
        };
        let repeats = perf.repeats(now);
        perf.received += u32::try_from(repeats.len()).unwrap_or(u32::MAX);
        self.view.update(cx, |view, cx| {
            for message in repeats {
                view.push(message, cx);
            }
        });
        let seconds = now.duration_since(perf.since).as_secs_f64();
        if seconds < 1.0 {
            return;
        }
        let stats = self.view.update(cx, |view, _| view.take_paint_stats());
        let average = stats.total.as_secs_f64() * 1000.0 / f64::from(stats.frames.max(1));
        perf.report = format!(
            "{:.0} msg/s · {:.0} paints/s · {average:.1} ms average · {:.1} ms slowest",
            f64::from(perf.received) / seconds,
            f64::from(stats.frames) / seconds,
            stats.slowest.as_secs_f64() * 1000.0,
        );
        perf.received = 0;
        perf.since = now;
        cx.notify();
    }

    fn view_event(&mut self, event: &ViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ViewEvent::Insert(text) => {
                let focus = self.input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.input
                    .update(cx, |input, cx| input.insert(text, window, cx));
            }
            ViewEvent::Reconnect => self.request_reconnect(cx),
        }
    }

    fn reconnect(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.request_reconnect(cx);
    }

    fn request_reconnect(&mut self, cx: &mut Context<Self>) {
        // Fails only if the chat thread is gone.
        if self.typed.send("/reconnect".to_owned()).is_ok() {
            self.connection = Connection::Connecting;
            cx.notify();
        }
    }

    /// The bar above the chat, if there is something to say.
    fn status_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let state = match self.connection {
            Connection::Connecting => Some("Connecting..."),
            Connection::Connected => None,
            Connection::Lost => Some("Disconnected, retrying..."),
            Connection::Refused => Some("Disconnected"),
        };
        let report = self.perf.as_ref().map(|perf| perf.report.clone());
        if state.is_none() && report.is_none() {
            return None;
        }
        let offer = matches!(self.connection, Connection::Lost | Connection::Refused);
        Some(
            div()
                .px(self.scaled(8.0))
                .py(self.scaled(4.0))
                .flex()
                .justify_between()
                .border_b_1()
                .border_color(self.color("splits.messageSeperator"))
                .child(div().children(state).children(report))
                .when(offer, |bar| {
                    bar.child(
                        div()
                            .id("reconnect")
                            .cursor_pointer()
                            .text_color(self.color("messages.textColors.link"))
                            .child("Reconnect")
                            .on_click(cx.listener(Self::reconnect)),
                    )
                }),
        )
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view
            .update(cx, |view, cx| view.modifiers_changed(event.modifiers, cx));
    }

    fn dismiss_pin(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.close_pin(cx);
    }

    /// Closes the pin's banner, and remembers that for the next start.
    fn close_pin(&mut self, cx: &mut Context<Self>) {
        let Some(uuid) = self.pin.as_ref().map(|pin| pin.uuid.clone()) else {
            return;
        };
        self.pin_closed = true;
        // A pin without an id is shown again anyway.
        if let Some(file) = self.settings_file.as_ref().filter(|_| !uuid.is_empty()) {
            save_dismissed_pin(file, &uuid);
        }
        self.dismissed_pin = uuid;
        cx.notify();
    }

    /// `toggleUserPinned`.
    fn toggle_pin(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.pin_closed {
            self.close_pin(cx);
            return;
        }
        self.pin_closed = false;
        let dismissed = self
            .pin
            .as_ref()
            .is_some_and(|pin| !pin.uuid.is_empty() && pin.uuid == self.dismissed_pin);
        if dismissed {
            // Opened again: it stays open after a restart too.
            if let Some(file) = &self.settings_file {
                save_dismissed_pin(file, "");
            }
            self.dismissed_pin.clear();
        }
        cx.notify();
    }

    /// The header's pin button, there while something is pinned (`updatePinButton`).
    fn pin_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.pin.as_ref()?;
        let tint = if !self.pin_closed {
            self.color("accent")
        } else if self.appearance.theme.is_light() {
            rgb(0x42_42_42)
        } else {
            rgb(0xc0_c0_c0)
        };
        Some(
            div()
                .flex()
                .justify_end()
                .px(self.scaled(8.0))
                .py(self.scaled(2.0))
                .child(
                    div()
                        .id("toggle-pin")
                        .cursor_pointer()
                        .on_click(cx.listener(Self::toggle_pin))
                        .child(
                            svg()
                                .path("buttons/pinnedMessage-chat.svg")
                                .size(self.scaled(16.0))
                                .text_color(tint),
                        ),
                ),
        )
    }

    /// The pinned message above the chat.
    fn pin_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pin = self.pin.as_ref().filter(|_| !self.pin_closed)?;
        let title = if pin.nick.is_empty() {
            "Pinned".to_owned()
        } else {
            format!("Pinned by {}", pin.nick)
        };
        Some(
            div()
                .px(self.scaled(8.0))
                .py(self.scaled(4.0))
                .border_b_1()
                .border_color(self.color("splits.messageSeperator"))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_color(self.color("messages.textColors.system"))
                        .child(title)
                        .child(
                            div()
                                .id("dismiss-pin")
                                .cursor_pointer()
                                .text_color(self.color("messages.textColors.link"))
                                .child("Dismiss")
                                .on_click(cx.listener(Self::dismiss_pin)),
                        ),
                )
                .child(banner_text(&self.pin_view, cx)),
        )
    }

    fn toggle_poll(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.poll.collapsed = !self.poll.collapsed;
        cx.notify();
    }

    /// Typing an option's number votes, so a click sends the same.
    fn vote(&mut self, option: usize, cx: &mut Context<Self>) {
        let open = self
            .poll
            .shown()
            .is_some_and(|poll| !poll.ended && poll.can_vote);
        // Fails only if the chat thread is gone.
        if open && self.typed.send(option.to_string()).is_ok() {
            cx.notify();
        }
    }

    /// The running poll, or the result of the one that just ended.
    fn poll_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let poll = self.poll.shown()?;
        let metrics = self.appearance.poll_size.metrics();
        let scale = self.appearance.scale;
        let header = px(metrics.header_points * PX_PER_POINT * scale);
        let all = all_votes(poll);
        let best = poll.totals.iter().copied().max().unwrap_or(0);
        let mut kind = if poll.weighted {
            "sub-weighted poll"
        } else {
            "poll"
        }
        .to_owned();
        if poll.hidden {
            kind = format!("hidden {kind}");
        }
        let status = if poll.ended {
            format!("Poll ended · {} votes", poll.votes_cast)
        } else {
            let seconds = self.poll.seconds();
            format!(
                "{} votes · {}:{:02}",
                poll.votes_cast,
                seconds / 60,
                seconds % 60
            )
        };
        let rows: Vec<_> = if self.poll.collapsed {
            Vec::new()
        } else {
            poll.options
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let number = index + 1;
                    let votes = poll.totals.get(index).copied().unwrap_or(0);
                    let share = if all > 0 {
                        votes as f64 / all as f64
                    } else {
                        0.0
                    };
                    let shown = if poll.hidden {
                        "?".to_owned()
                    } else {
                        format!("{:.0}% ({votes})", share * 100.0)
                    };
                    let leads = poll.ended && best > 0 && votes == best;
                    let mine = usize::try_from(poll.my_vote).is_ok_and(|mine| mine == number);
                    let width = if poll.hidden { 0.0 } else { share as f32 };
                    div()
                        .id(("poll-option", index))
                        .relative()
                        .mt(px(metrics.gap * scale))
                        .border_1()
                        .border_color(self.color(if mine {
                            "accent"
                        } else {
                            "splits.messageSeperator"
                        }))
                        .when(!poll.ended && poll.can_vote, |row| row.cursor_pointer())
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .h_full()
                                .w(relative(width.clamp(0.0, 1.0)))
                                // See-through, so the text stays readable on a light theme.
                                .bg(gpui::Rgba {
                                    a: if leads { 0.55 } else { 0.3 },
                                    ..self.color("accent")
                                }),
                        )
                        .child(
                            div()
                                .relative()
                                .px(px(metrics.text_padding * scale))
                                .py(px(metrics.row_padding * scale))
                                .text_size(px(metrics.option_points * PX_PER_POINT * scale))
                                .flex()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div().flex_1().children(
                                        self.poll_views
                                            .get(number)
                                            .map(|view| banner_text(view, cx)),
                                    ),
                                )
                                .child(shown),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.vote(number, cx);
                        }))
                })
                .collect()
        };
        Some(
            div()
                .px(self.scaled(8.0))
                .py(self.scaled(4.0))
                .border_b_1()
                .border_color(self.color("splits.messageSeperator"))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_color(self.color("messages.textColors.system"))
                        .text_size(header)
                        .child(format!("{kind} by {}", poll.nick))
                        .child(status)
                        .child(
                            div()
                                .id("toggle-poll")
                                .cursor_pointer()
                                .text_color(self.color("messages.textColors.link"))
                                .child(if self.poll.collapsed { "Show" } else { "Hide" })
                                .on_click(cx.listener(Self::toggle_poll)),
                        ),
                )
                .children(self.poll_views.first().map(|view| banner_text(view, cx)))
                .children(rows)
                .when(!poll.ended, |banner| {
                    banner.child(
                        div()
                            .mt(self.scaled(3.0))
                            .h(self.scaled(3.0))
                            .w(relative(self.poll.remaining()))
                            .bg(self.color("accent")),
                    )
                }),
        )
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // From the input box too, which has the focus most of the time.
        let key = event.keystroke.key.as_str();
        if key == "pageup" || key == "pagedown" {
            self.view
                .update(cx, |view, cx| view.scroll_page(key == "pageup", cx));
            return;
        }
        if key != "enter" {
            return;
        }
        let text = self.input.read(cx).content.clone();
        // Kept in the box if the chat thread is gone.
        if !text.is_empty() && self.typed.send(text.to_string()).is_ok() {
            self.input.update(cx, |input, cx| input.reset(window, cx));
        }
    }
}

impl Render for ChatWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(self.color("splits.background"))
            .text_color(self.color("messages.textColors.regular"))
            .font_family(self.appearance.fonts.family.clone())
            .text_size(px(14.0 * self.appearance.scale))
            .line_height(px(18.0 * self.appearance.scale))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .children(self.status_bar(cx))
            .children(self.pin_button(cx))
            .children(self.pin_banner(cx))
            .children(self.poll_banner(cx))
            .child(div().flex_1().overflow_hidden().child(self.view.clone()))
            .child(
                div()
                    .px(self.scaled(8.0))
                    .py(self.scaled(4.0))
                    .border_t_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .on_key_down(cx.listener(Self::key_down))
                    .child(self.input.clone()),
            )
    }
}

/// Opens the chat window, connects to destiny.gg and returns when the application quits.
pub fn run_chat(saved: Option<Saved>) {
    let application = gpui_platform::application().with_assets(Icons);
    application.run(move |cx: &mut App| {
        input::bind(cx);
        let dark_system = is_dark(cx.window_appearance());
        let appearance = Appearance::load(saved.as_ref(), dark_system);
        let dismissed = saved.as_ref().map(dismissed_pin).unwrap_or_default();
        let settings_file = saved.and_then(|saved| saved.file);
        // Before the chat connects, so that no image is asked for without a loader.
        let dirty = Arc::new(AtomicBool::new(false));
        let clock = emotes::start(dirty.clone());
        let bounds = Bounds::centered(None, size(px(500.0), px(700.0)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Dggerino".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            if appearance.always_on_top {
                topmost::keep_on_top(window, cx);
            }
            let style = input_style(&appearance);
            let input = input::new("", "Send a message", "Chat message", style, cx);
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            cx.new(|cx| {
                let view = cx.new(|_| {
                    let mut view = ChannelView::<ImagePtr, ImageSet>::new(
                        SCROLLBACK,
                        appearance.theme.clone(),
                        Box::new(ImageSetSource),
                    );
                    view.set_fonts(appearance.fonts.clone(), appearance.scale);
                    view.set_scrolling(appearance.scrolling);
                    view.set_flags(
                        Flags::TIMESTAMP
                            | Flags::USERNAME
                            | Flags::TEXT
                            | Flags::EMOTE_IMAGE
                            | Flags::BADGE_VANITY
                            | Flags::EMOJI_TEXT
                            | Flags::ALWAYS_SHOW,
                    );
                    let (on_hover, modifiers) = pause_settings();
                    view.set_pause(on_hover, modifiers);
                    view
                });
                let pin_view = cx.new(|_| banner_view(&appearance, 1.0));
                cx.subscribe_in(
                    &view,
                    window,
                    |this: &mut ChatWindow, _, event, window, cx| {
                        this.view_event(event, window, cx);
                    },
                )
                .detach();
                cx.observe_window_appearance(window, ChatWindow::system_appearance_changed)
                    .detach();
                let (typed, typed_lines) = unbounded_channel();
                let (updates, mut received) = unbounded_channel();
                connect(typed_lines, updates, appearance.emoji_set.clone());
                cx.spawn(async move |this, cx| {
                    while let Some(update) = received.recv().await {
                        let applied = this.update(cx, |this: &mut ChatWindow, cx| {
                            this.apply(update, cx);
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(FRAME_LENGTH_MS))
                            .await;
                        let ticked = this.update(cx, |this: &mut ChatWindow, cx| this.tick(cx));
                        if ticked.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                ChatWindow {
                    appearance,
                    settings_file,
                    view,
                    input,
                    typed,
                    clock,
                    dirty,
                    cleaned: Instant::now(),
                    connection: Connection::Connecting,
                    perf: Perf::from_env(),
                    pin: None,
                    dismissed_pin: dismissed,
                    pin_closed: false,
                    pin_view,
                    poll: PollState::default(),
                    poll_views: Vec::new(),
                }
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                tracing::error!(%error, "could not open the chat window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
