// SPDX-License-Identifier: MIT
//! The destiny.gg chat window: the live chat in a [`ChannelView`] above an input box.
//!
//! First part of WP-204. The chat server runs on its own thread with a Tokio runtime and
//! talks to the window over two queues. A timer drives the animations and redoes the layout when
//! images arrive. A bar above the chat shows a lost connection, with a button to reconnect.
//! The pinned message is shown there too, until dismissed, and so is a running poll: a click on
//! an option votes. A bar counts its time down.
//! Hotkeys are those of `/hotkeys` in the settings, or the C++ defaults.
//!
//! The header shows the stream and has buttons for the pin, the viewer list and the split's menu.
//! Beside the input box are the emote list and send buttons. A click in either list
//! puts the name into the input box. Both lists and the settings open in windows of their own.
//!
//! Pausing is off by default, as in the C++, and set on the General page of the settings.
//!
//! For the performance check, `DGG_PERF=1` shows paint times in that bar, and `DGG_STRESS=200`
//! also repeats recent messages 200 times a second. With `DGG_STRESS_TEXT` as well, the load is
//! that text in made-up messages instead (see `live/stress.rs`). The bar also counts what the
//! window was drawn for, by name or by the line of code that asked. The figures are logged too.

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod account_menu;
mod alerts;
mod change_channel;
mod chrome;
mod complete;
mod confirm;
mod debug;
mod dialogs;
mod display;
mod editors;
mod embeds;
mod filters;
mod followed;
mod general_rows;
mod general_tips;
mod geometry;
mod highlights;
mod history_search;
mod hotkeys;
mod kick_account;
mod kick_card;
mod kick_chat;
mod kick_moderation;
mod kick_prediction;
mod lists;
mod login;
mod menus;
mod moderation;
mod multi;
mod multi_dialog;
mod notifications;
mod overlay;
mod pages;
mod panes;
mod parts;
mod popup;
mod replies;
mod resize;
mod ripple;
mod search;
mod settings;
mod spelling;
mod splits;
mod stream_tip;
mod streamlink;
mod stress;
mod surfaces;
mod switcher;
mod tab_look;
mod tables;
mod tabs;
mod twitch;
mod twitch_card;
mod twitch_lists;
mod twitch_menu;
mod twitch_names;
mod twitch_pin;
#[cfg(test)]
mod ui_tests;
mod update;
mod upload;
mod user_card;

pub(crate) use tabs::LAYOUT_FILE;

use complete::{Name, NameList, Names};
use embeds::{EmbedMenu, EmbedsView};
use history_search::HistorySearch;
use lists::EmoteTab;
use menus::MenuKind;
use popup::PopupKind;
use settings::{Page, Snapshot};
use stream_tip::StreamFacts;
use switcher::Switcher;
use tables::Cell;

use crate::appearance::TabPosition;
use app_core::closed_splits::ClosedSplits;
use app_core::completion::{Cycle, NameKind, Options as CompletionOptions};
use app_core::input_history::InputHistory;
use app_core::notebook::{Notebook, TabId};
use app_core::split_tree::SplitSelection;
use app_core::window_layout::TabDescriptor;
use chat_images::{
    AnimationClock, FRAME_LENGTH_MS, ImagePtr, ImageSet,
    image::{IMAGE_POOL_CLEANUP_INTERVAL, advance_animations, free_old_images},
};
use chat_layout::message_layout::HideSettings;
use chat_layout::time_format::format_time;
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
use chat_rules::{
    builtins::{self, Builtin},
    commands::Variables,
    filters::Subject,
    highlights::{Highlights, Line},
    nicknames::nickname_for,
    notifications::NotificationController,
};
use dgg::{
    AccountManager, DggAccount, DggAccountData, DggChatHost, DggChatServer, DggLiveEmbed, DggPin,
    DggPoll, DggProfile, DggStreamInfo, DggUser, VERIFY_TIMEOUT,
    builder::chat::{ChatHost, Highlight, HighlightAlert, HighlightArgs},
    channel::{DggChannel, DggChannelEvent},
    socket::DggWebSocketConfig,
    verify_login_key,
};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyWindowHandle, App, ClickEvent, ClipboardItem, Context, Div, Entity,
    FocusHandle, FontWeight, KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    QuitMode, ScrollHandle, Stateful, Subscription, Task, TitlebarOptions, Window,
    WindowAppearance, WindowBounds, WindowHandle, WindowOptions, div, px, relative, rgb, rgba, svg,
};
use platform::sound::SoundPlayer;
use tokio::sync::{
    broadcast::error::RecvError,
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
};

use crate::{
    appearance::{Appearance, HeaderParts, Saved},
    channel_view::{ChannelView, MenuCommands, MessageCommand, UserOf, ViewEvent, color},
    emotes::{self, Factory},
    fonts::PX_PER_POINT,
    icons::Icons,
    images::{ImageSetSource, RenderCache},
    input, owned,
    poll_banner::{self, PollState, all_votes, votes_text},
    restore::{self, Start},
    saved::{Rules, dismissed_pin, rules, save_dismissed_pin},
    topmost,
    twitch::{Chat, Twitch},
};

/// Messages kept in the channel and in the view.
/// How many messages the splits and the user card keep, as saved when the program started.
static SCROLLBACK_LIMITS: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();

fn scrollback() -> usize {
    SCROLLBACK_LIMITS.get().map_or(1000, |limits| limits.0)
}

fn card_scrollback() -> usize {
    SCROLLBACK_LIMITS.get().map_or(1000, |limits| limits.1)
}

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

/// What the chat thread sees at a check. It tells the window only of changes from `shown`.
fn connection_now(open: bool, given_up: bool, shown: Connection) -> Connection {
    if open {
        Connection::Connected
    } else if given_up {
        Connection::Refused
    } else if shown == Connection::Connecting {
        Connection::Connecting
    } else {
        Connection::Lost
    }
}

/// How long without a frame means that the window has none for now.
const FRAMES_STOPPED: Duration = Duration::from_millis(100);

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
        gpui::record_draw_reasons();
        Some(Self {
            // A made-up load comes from the chat thread, so nothing is repeated here.
            stress: match stress::Load::from_env() {
                Some(_) => 0.0,
                None => stress.unwrap_or(0.0).min(5000.0),
            },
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
    /// What chat knows of the user the card was asked for.
    UserCard {
        nick: String,
        user: Option<DggUser>,
        /// The address of their picture.
        photo: Option<String>,
    },
    /// What the site answered about that user.
    UserProfile {
        nick: String,
        profile: Result<Box<DggProfile>, Option<u16>>,
        photo: Option<String>,
    },
    Add(ChatMessage),
    Replace {
        previous: ChatMessage,
        replacement: ChatMessage,
    },
    OpenUrl(String),
    /// A new message asks for a sound or a window alert.
    Alert(HighlightAlert),
    Connection(Connection),
    /// The last split with the chat is gone, and the connection with it.
    ChatClosed,
    /// The pinned message changed.
    Pinned(Option<PinnedBanner>),
    Poll(Option<DggPoll>),
    /// The question and the numbered options of a new poll, ready to draw.
    PollTexts(Vec<ChatMessage>),
    /// What Tab can complete to, with the box as it was when asked.
    Completion {
        text: String,
        cursor: usize,
        emotes: Vec<String>,
        nicks: Vec<String>,
    },
    /// The names a list opened with `:` or `@` picks from.
    Names(NameKind, Names),
    Stream(DggStreamInfo),
    /// The active embeds reported by the site's anonymous live socket.
    Embeds(Vec<DggLiveEmbed>),
    /// Whether the live socket is connected, and how many of its connections have ended.
    LiveSocket {
        open: bool,
        closes: u64,
    },
    /// The picture asked for with [`Command::Thumbnail`]; `None` if it could not be fetched.
    Thumbnail {
        url: String,
        data: Option<Vec<u8>>,
    },
    /// The name the chat is connected as.
    Account(String),
    /// The user's name as the site spells it.
    NameConfirmed(String),
    /// What the site said about the key of [`Command::Login`].
    Login {
        attempt: u64,
        answer: Result<DggAccountData, String>,
    },
    Emotes(
        Vec<(String, chat_model::emote::EmotePtr<ImageSet>)>,
        Vec<dgg::EmoteAccess>,
    ),
    Users(Vec<DggUser>),
    /// Somebody joined or left since the last one.
    UsersChanged,
    Quit,
}

/// `PIN_EMOTE_HEIGHT`
const PIN_EMOTE_HEIGHT: f32 = 32.0;

/// A thin `✕`, `size` wide and high.
fn cross(size: gpui::Pixels, color: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            for (from, to) in [
                (bounds.origin, bounds.bottom_right()),
                (bounds.top_right(), bounds.bottom_left()),
            ] {
                let mut path = gpui::PathBuilder::stroke(px(1.0));
                path.move_to(from);
                path.line_to(to);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(size)
}

/// A `+` of two lines one pixel thick, `size` wide and high.
fn plus(size: gpui::Pixels, color: gpui::Rgba) -> Div {
    let middle = ((size - px(1.0)) / 2.0).floor();
    let line = || div().absolute().bg(color);
    div()
        .relative()
        .flex_none()
        .size(size)
        .child(line().left_0().top(middle).w(size).h(px(1.0)))
        .child(line().top_0().left(middle).w(px(1.0)).h(size))
}

/// What the pinned message banner shows.
struct PinnedBanner {
    uuid: String,
    /// Tells one pin from the next: the uuid, or the text of a pin without one.
    id: String,
    nick: String,
    timestamp_ms: i64,
    message: ChatMessage,
}

type BannerView = ChannelView<ImagePtr, ImageSet>;

/// A view for one line of banner text.
fn banner_view(appearance: &Appearance, text_factor: f32) -> BannerView {
    let theme = appearance.theme.clone();
    let mut view = BannerView::new(1, theme, Box::new(ImageSetSource));
    view.set_fonts(appearance.fonts.clone(), appearance.scale * text_factor);
    view.set_elements(appearance.elements.clone());
    view.set_flags(banner_flags(appearance));
    view.set_banner();
    view
}

/// What a banner shows: emotes as pictures or names, as the chat has them.
fn banner_flags(appearance: &Appearance) -> Flags {
    let emotes = match appearance.emote_images {
        true => Flags::EMOTE_IMAGE,
        false => Flags::EMOTE_TEXT,
    };
    Flags::TEXT | emotes | Flags::EMOJI_TEXT | Flags::ALWAYS_SHOW
}

/// The text of a banner, as tall as it is.
fn banner_text(view: &Entity<BannerView>, cx: &App) -> impl IntoElement + use<> {
    // Room for the first paint, which finds the real height.
    let height = (view.read(cx).content_height() as f32).max(20.0);
    div().h(px(height)).overflow_hidden().child(view.clone())
}

/// What the window asks of the chat thread.
enum Command {
    /// What chat knows of this user, for the user card.
    UserCard(String),
    /// An image POST, with a reply for the originating input box.
    Upload(Box<upload::Request>),
    /// A line from the input box.
    Say(String),
    /// A vote for this option (from 1) of the running poll.
    Vote(usize),
    Reconnect,
    /// Whether any split shows the chat now. It is connected only while one does.
    ChatShown(bool),
    /// Fetch the preview picture of an embed.
    Thumbnail(String),
    /// Check a login key with the site.
    Login {
        key: String,
        attempt: u64,
    },
    /// Send back the rows of this list.
    List(PanelKind),
    /// Send back the names of one list.
    Names(NameKind),
    /// Send back the names that Tab can complete to, for this text and cursor.
    Complete {
        text: String,
        cursor: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelKind {
    Emotes,
    Viewers,
}

/// Rows a list can hold.
const PANEL_ROWS: usize = 20_000;

/// The text shown when the pointer rests on a button.
struct Tip {
    text: gpui::SharedString,
    background: gpui::Rgba,
    foreground: gpui::Rgba,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "button-tip".to_owned())
            .px_2()
            .py_1()
            .border_1()
            .border_color(self.foreground)
            .bg(self.background)
            .text_color(self.foreground)
            .text_size(px(12.0))
            .child(self.text.clone())
    }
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

/// The local time of day of a Unix time in milliseconds.
pub(crate) fn local_time(timestamp_ms: i64) -> TimeOfDay {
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

/// The window's end for one chat. Says nothing more once that chat is closed, so that what was
/// still on its way doesn't show up in the next one.
#[derive(Clone)]
struct ChatUpdates {
    updates: UnboundedSender<Update>,
    closed: Arc<AtomicBool>,
}

impl ChatUpdates {
    fn new(updates: UnboundedSender<Update>) -> Self {
        Self {
            updates,
            closed: Arc::default(),
        }
    }

    fn send(&self, update: Update) {
        if !self.closed.load(Ordering::Acquire) {
            // The window is gone only while shutting down.
            let _ = self.updates.send(update);
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

struct Host {
    updates: ChatUpdates,
    rules: Arc<Rules>,
    /// The account's name; `None` for a guest.
    username: Option<String>,
    /// Built from the rules, and again when the settings change them.
    highlights: Mutex<(u64, Highlights)>,
}

impl ChatHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        local_time(timestamp_ms)
    }

    fn nickname(&self, nick: &str) -> Option<String> {
        let nicknames = self.rules.nicknames.read();
        nickname_for(&nicknames.unwrap_or_else(PoisonError::into_inner), nick)
    }

    fn check_highlights(
        &self,
        message: &Message<ImagePtr, ImageSet>,
        args: HighlightArgs,
    ) -> Option<Highlight> {
        if self
            .rules
            .blocks(&message.login_name, &message.message_text)
        {
            return None;
        }
        let mut highlights = self
            .highlights
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let revision = self.rules.revision();
        if highlights.0 != revision {
            *highlights = (revision, self.rules.highlighter(self.username.as_deref()));
        }
        let found = highlights.1.check(&Line {
            sender: &message.login_name,
            text: &message.message_text,
            flags: message.flags.get(),
            is_self: args.is_self,
            received_whisper: args.received_whisper,
            badges: &message.twitch_badges,
            announcement_color: message.announcement_color,
            subject: Subject::of(message),
        })?;
        Some(Highlight {
            color: found.color,
            show_in_mentions: found.show_in_mentions,
            alert: HighlightAlert {
                sound: found.sound,
                window_alert: found.alert,
            },
        })
    }
}

impl DggChatHost<ImagePtr, ImageSet> for Host {
    fn trigger_highlights(&self, alert: &HighlightAlert) {
        if *alert != HighlightAlert::default() {
            self.updates.send(Update::Alert(alert.clone()));
        }
    }

    fn open_url(&self, url: &str) {
        self.updates.send(Update::OpenUrl(url.to_owned()));
    }

    fn quit(&self) {
        self.updates.send(Update::Quit);
    }

    fn name_confirmed(&self, name: &str) {
        self.updates.send(Update::NameConfirmed(name.to_owned()));
    }
}

fn notice(updates: &UnboundedSender<Update>, text: &str) {
    let _ = updates.send(Update::Add(Arc::new(Messages.system_message(text))));
}

/// The account of `DGG_LOGIN_KEY`, or the guest if there is none or it doesn't work, and what to
/// say about that in the chat.
async fn account() -> (DggAccount, Option<String>) {
    let key = std::env::var("DGG_LOGIN_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        let text = "Reading as a guest. Add an account from the name menu to send.";
        return (DggAccount::anonymous(), Some(text.to_owned()));
    }
    match verify_login_key(DggWebSocketConfig::default(), &key, VERIFY_TIMEOUT).await {
        Ok(data) => (DggAccount::new(&data), None),
        Err(error) => (
            DggAccount::anonymous(),
            Some(format!("{error} Reading as a guest.")),
        ),
    }
}

/// A chat that isn't connected yet, with an empty history.
fn new_chat(
    account: &Arc<DggAccount>,
    network: &NetworkClient,
    emoji_set: &str,
    rules: &Arc<Rules>,
    updates: &UnboundedSender<Update>,
) -> (Arc<DggChatServer<ImagePtr, ImageSet>>, ChatUpdates) {
    let updates = ChatUpdates::new(updates.clone());
    let username = (!account.is_anonymous()).then(|| account.username().to_owned());
    let highlights = Mutex::new((rules.revision(), rules.highlighter(username.as_deref())));
    let server = DggChatServer::new(
        scrollback(),
        Arc::new(Messages),
        account.clone(),
        network.clone(),
        Arc::new(Factory::new(emoji_set)),
        Arc::new(Host {
            updates: updates.clone(),
            rules: rules.clone(),
            username,
            highlights,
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
        added.send(update);
    });
    (server, updates)
}

/// Runs the chat server until the window drops its end of `typed`. As in C++, nothing is asked of
/// destiny.gg until a split shows the chat (`DggChatServer::getOrCreate`), and the connection ends
/// with the last such split.
async fn serve(
    mut typed: UnboundedReceiver<Command>,
    updates: UnboundedSender<Update>,
    emoji_set: String,
    chosen: Option<DggAccountData>,
    rules: Arc<Rules>,
    mut chat_shown: bool,
) {
    let network = match NetworkClient::new() {
        Ok(network) => network,
        Err(error) => {
            notice(&updates, &format!("Could not set up HTTP: {error}"));
            return;
        }
    };
    let (account, greeting) = match chosen {
        Some(data) => (DggAccount::new(&data), None),
        None => account().await,
    };
    let account = Arc::new(account);
    let name = if account.is_anonymous() {
        "anonymous".to_owned()
    } else {
        account.display_name().to_owned()
    };
    let _ = updates.send(Update::Account(name));
    // Starts looking for broadcasting software before the first highlight needs to know.
    let _ = rules.mutes_for_streaming();
    let next_chat = || new_chat(&account, &network, &emoji_set, &rules, &updates);
    let (mut server, mut chat_updates) = next_chat();
    // Before the connection starts, so that the first pin isn't missed.
    let mut events = server.channel().subscribe();
    let mut watching = true;
    let mut users_changed = false;
    // The poll whose texts the window has.
    let mut texts_of = String::new();
    // The chat's and the live socket, while a split shows the chat.
    let mut sockets = None;
    // The live socket retains the last list across reconnects, so changes are polled for alongside
    // the connection state below.
    let mut embeds = None;
    let mut check = tokio::time::interval(CONNECTION_CHECK);
    let mut live_state = (false, 0);
    let mut connection = Connection::Connecting;
    let mut load = stress::Load::from_env();
    let mut load_tick = tokio::time::interval(stress::TICK);
    load_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if chat_shown && sockets.is_none() {
            if let Some(text) = &greeting {
                notice(&updates, text);
            }
            sockets = Some(server.start());
        } else if !chat_shown && let Some((socket, live_socket)) = sockets.take() {
            socket.stop();
            live_socket.stop();
            chat_updates.close();
            // The next split starts with a new chat, as the C++ channel is gone with its last split.
            (server, chat_updates) = next_chat();
            events = server.channel().subscribe();
            watching = true;
            users_changed = false;
            texts_of.clear();
            embeds = None;
            live_state = (false, 0);
            connection = Connection::Connecting;
            let _ = updates.send(Update::ChatClosed);
        }
        tokio::select! {
            _ = load_tick.tick(), if load.is_some() => {
                // Not before the emotes are known, or they would queue up as text.
                if let Some(load) = load.as_mut().filter(|_| server.manifests_loaded()) {
                    for frame in load.frames(jiff::Timestamp::now().as_millisecond()) {
                        server.receive(frame.as_bytes());
                    }
                }
            }
            command = typed.recv() => {
                match command {
                    None => break,
                    Some(Command::ChatShown(shown)) => chat_shown = shown,
                    Some(Command::Reconnect) => {
                        server.channel().reconnect();
                        connection = reconnecting(&updates);
                    }
                    Some(Command::Say(line)) if line.trim() == "/reconnect" => {
                        server.channel().reconnect();
                        connection = reconnecting(&updates);
                    }
                    Some(Command::Say(line)) => server.channel().send_message(&line),
                    Some(Command::Vote(option)) => server.cast_poll_vote(option),
                    Some(Command::Upload(request)) => {
                        tokio::spawn(request.send(network.clone()));
                    }
                    Some(Command::Thumbnail(url)) => {
                        let network = network.clone();
                        let updates = updates.clone();
                        tokio::spawn(async move {
                            let data = match network.get(&url).await {
                                Ok(result) if result.is_success() => {
                                    Some(result.get_data().to_vec())
                                }
                                _ => None,
                            };
                            let _ = updates.send(Update::Thumbnail { url, data });
                        });
                    }
                    Some(Command::Login { key, attempt }) => {
                        // apart, so that nothing typed or received waits for the site
                        let updates = updates.clone();
                        tokio::spawn(async move {
                            let config = DggWebSocketConfig::default();
                            let answer = verify_login_key(config, &key, VERIFY_TIMEOUT).await;
                            let _ = updates.send(Update::Login { attempt, answer });
                        });
                    }
                    Some(Command::List(kind)) => {
                        let _ = updates.send(match kind {
                            PanelKind::Emotes => Update::Emotes(
                                server.emote_menu(),
                                server.emote_access(),
                            ),
                            PanelKind::Viewers => Update::Users(server.channel().online_users()),
                        });
                    }
                    Some(Command::Names(kind)) => {
                        let names: Names = match kind {
                            NameKind::Emote => server
                                .emote_menu()
                                .into_iter()
                                .map(Name::dgg)
                                .collect(),
                            NameKind::User => {
                                let mut nicks = server.channel().nicks();
                                nicks.sort_by_cached_key(|nick| nick.to_lowercase());
                                nicks.into_iter().map(Name::user).collect()
                            }
                        };
                        let _ = updates.send(Update::Names(kind, names));
                    }
                    Some(Command::UserCard(nick)) => {
                        let user = server.channel().find_user(&nick);
                        let photo = user
                            .as_ref()
                            .and_then(|user| server.photo_url(&user.photo))
                            .map(String::from);
                        let _ = updates.send(Update::UserCard {
                            photo,
                            nick: nick.clone(),
                            user,
                        });
                        // apart, so that nothing typed or received waits for the site
                        let server = server.clone();
                        let updates = updates.clone();
                        tokio::spawn(async move {
                            let profile = server.fetch_user_info(&nick).await;
                            let photo = profile
                                .as_ref()
                                .ok()
                                .and_then(|profile| server.photo_url(&profile.user.photo))
                                .map(String::from);
                            let profile = profile.map(Box::new);
                            let _ = updates.send(Update::UserProfile {
                                photo,
                                nick,
                                profile,
                            });
                        });
                    }
                    Some(Command::Complete { text, cursor }) => {
                        let _ = updates.send(Update::Completion {
                            text,
                            cursor,
                            emotes: server.emote_menu().into_iter().map(|(name, _)| name).collect(),
                            nicks: server.channel().nicks(),
                        });
                    }
                }
            }
            event = events.recv(), if watching => {
                if matches!(
                    &event,
                    Ok(DggChannelEvent::StreamDataChanged) | Err(RecvError::Lagged(_))
                ) {
                    let _ = updates.send(Update::Stream(server.channel().stream_info()));
                }
                users_changed |= matches!(
                    &event,
                    Ok(DggChannelEvent::OnlineChanged) | Err(RecvError::Lagged(_))
                );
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
                        timestamp_ms: pin.timestamp_ms,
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
                let Some((socket, live_socket)) = &sockets else {
                    continue;
                };
                if std::mem::take(&mut users_changed) {
                    let _ = updates.send(Update::UsersChanged);
                }
                let state = (live_socket.is_open(), live_socket.closes());
                if state != live_state {
                    live_state = state;
                    let (open, closes) = state;
                    let _ = updates.send(Update::LiveSocket { open, closes });
                }
                let latest_embeds = live_socket.embeds();
                if latest_embeds != embeds {
                    embeds.clone_from(&latest_embeds);
                    if let Some(current) = latest_embeds {
                        let _ = updates.send(Update::Embeds(current));
                    }
                }
                let now = connection_now(socket.is_open(), socket.has_given_up(), connection);
                if now != connection {
                    connection = now;
                    let _ = updates.send(Update::Connection(now));
                }
            }
        }
    }
    if let Some((socket, live_socket)) = sockets {
        socket.stop();
        live_socket.stop();
    }
}

/// The window counts the chat as connecting from a reconnect on. The thread has to remember
/// that: a new connection can be refused or open before the next check, and without this it saw
/// no change and the window never heard of it.
fn reconnecting(updates: &UnboundedSender<Update>) -> Connection {
    let _ = updates.send(Update::Connection(Connection::Connecting));
    Connection::Connecting
}

fn connect(
    typed: UnboundedReceiver<Command>,
    updates: UnboundedSender<Update>,
    emoji_set: String,
    account: Option<DggAccountData>,
    rules: Arc<Rules>,
    chat_shown: bool,
) {
    std::thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => {
                runtime.block_on(serve(typed, updates, emoji_set, account, rules, chat_shown));
            }
            Err(error) => notice(&updates, &format!("Could not start the chat: {error}")),
        }
    });
}

/// The theme path of a split header's `part` (`SplitHeader::paintEvent`, `themeChangedEvent`).
fn header_color(selected: bool, part: &str) -> &'static str {
    match (selected, part) {
        (true, "background") => "splits.header.focusedBackground",
        (true, "border") => "splits.header.focusedBorder",
        (true, _) => "splits.header.focusedText",
        (false, "background") => "splits.header.background",
        (false, "border") => "splits.header.border",
        (false, _) => "splits.header.text",
    }
}

fn input_style(appearance: &Appearance) -> input::InputStyle {
    let themed = |path| color(appearance.theme.color(path));
    input::InputStyle {
        text: themed("splits.input.text"),
        background: themed("splits.input.background"),
        caret: themed("messages.textColors.caret"),
        placeholder: themed("messages.textColors.chatPlaceholder"),
        selection: rgba(0x3311ff30),
        scale: appearance.scale,
        size: 14.0 * appearance.scale,
        limit: None,
    }
}

/// The search boxes of the emote menu and of the chatter list, in the font of the interface. The
/// first, which the search window has too, is a plain `QLineEdit`, dark like those of the settings unless the theme is light.
fn list_input_styles(appearance: &Appearance) -> [input::InputStyle; 2] {
    let size = 12.0 * appearance.scale;
    let themed = input_style(appearance);
    let emotes = if appearance.theme.is_light() {
        themed
    } else {
        settings_input_style()
    };
    [emotes, themed].map(|style| input::InputStyle {
        size,
        scale: appearance.scale,
        placeholder: rgb(0x99_99_99),
        ..style
    })
}

/// The search box of the embeds window, which Qt draws dark whatever the theme.
fn embeds_input_style(appearance: &Appearance) -> input::InputStyle {
    input::InputStyle {
        size: 12.0 * appearance.scale,
        scale: appearance.scale,
        ..settings_input_style()
    }
}

/// The boxes of the settings window, which is dark whatever the theme.
fn settings_input_style() -> input::InputStyle {
    input::InputStyle {
        text: rgb(0xff_ff_ff),
        background: rgb(0x33_33_33),
        caret: rgb(0xff_ff_ff),
        placeholder: rgb(0x88_88_88),
        selection: rgba(0x3311ff30),
        // the settings window doesn't zoom
        size: 14.0,
        scale: 1.0,
        limit: None,
    }
}

/// `TWITCH_MESSAGE_LIMIT`: a longer message is counted in red.
const MESSAGE_LIMIT: usize = 500;

/// The message box is written in the chat font, as in C++.
fn chat_input_style(appearance: &Appearance) -> input::InputStyle {
    let (_, size) = appearance.fonts.resolve(
        chat_model::font_style::FontStyle::ChatMedium,
        appearance.scale,
    );
    // `SplitInput::updateTextEditPalette`
    let selection = if appearance.theme.is_light() {
        rgb(0x68_b1_ff)
    } else {
        color(appearance.theme.color("tabs.selected.backgrounds.regular"))
    };
    input::InputStyle {
        selection,
        // "Prevent" is for Twitch chats only, see `limit_input`
        limit: (appearance.message_overflow == 0).then_some(MESSAGE_LIMIT),
        size,
        ..input_style(appearance)
    }
}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// A chat that a command can run in.
#[derive(Clone)]
enum Place {
    Dgg,
    Twitch(Chat),
    /// The Kick channel with this name in its address.
    Kick(String),
}

struct ChatWindow {
    appearance: Appearance,
    /// Whether streamer mode was on when the chats were last told.
    streaming: bool,
    /// The tab each window showed when it was last drawn.
    shown_tabs: HashMap<u64, TabId>,
    /// Whether the window had the keyboard when it was last drawn.
    window_active: bool,
    /// Where a dismissed pin is remembered.
    uploader: upload::State,
    spelling: spelling::State,
    settings_file: Option<PathBuf>,
    /// The update that the title bar has a button for.
    update_state: Option<update::UpdateState>,
    /// Where images are cached, shown in the settings.
    cache_directory: Option<PathBuf>,
    /// Kept for the chat thread of the next account.
    rules: Arc<Rules>,
    /// Plays highlight sounds; `None` if its thread could not be started.
    sounds: Option<SoundPlayer>,
    /// The list opened with `:` or `@`.
    names: Option<NameList>,
    /// The box's text and cursor when the list was last brought up to date.
    names_for: (String, usize),
    /// The completion that further Tabs go through.
    cycle: Option<Cycle>,
    completion: CompletionOptions,
    /// What was sent from the input box, for Up and Down.
    history: InputHistory,
    history_search: Entity<input::TextInput>,
    /// Set while the quick switcher is open.
    switcher: Option<Switcher>,
    /// "Hide all tabs", which isn't saved.
    tabs_hidden: bool,
    /// Whether the main window draws its own title bar. Elsewhere the desktop's is above it,
    /// and the buttons are in the tab row (`BaseWindow::supportsCustomWindowFrame`).
    own_bar: bool,
    /// What the settings window searches for once it opens.
    settings_wanted: Option<&'static str>,
    /// The system's handle of the main window, which owns the popups.
    native_window: Option<isize>,
    /// Where the main window is, for the dialogs that open over it.
    main_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    /// The windows of the open menu (see `menus`).
    menu_windows: Vec<menus::MenuWindow>,
    /// The menu that windows were last asked for, so that drawing again asks for no more.
    menu_asked: std::cell::Cell<Option<menus::Asked>>,
    /// Cleared if a window for a menu can't be opened, and the menu is drawn in the window.
    menu_native_ok: bool,
    /// The open page of the account menu.
    account_tab: account_menu::AccountTab,
    /// Set while the input history is being searched.
    searching: Option<HistorySearch>,
    view: Entity<ChannelView<ImagePtr, ImageSet>>,
    /// The view and input box of each split, in the order of the tab's splits.
    panes: HashMap<TabId, Vec<Option<panes::Pane>>>,
    /// The latest messages, for splits added later.
    backlog: VecDeque<ChatMessage>,
    /// The window's tabs.
    tabs: Notebook<TabDescriptor>,
    closed_splits: ClosedSplits,
    /// Where the window was last seen to be; `None` until it moves or is resized.
    placement: Option<geometry::Placement>,
    /// Where the emote menu is or was, once it was opened.
    emote_place: Option<app_core::window_layout::Rect>,
    /// The wait before that is saved.
    placement_save: Option<Task<()>>,
    /// Whether each split shows the buttons that add one beside it.
    adding: bool,
    /// The tabs that got messages since they were last open.
    marks: HashMap<TabId, tabs::TabMark>,
    /// Partial precise wheel movement while this window's tab strip is active.
    tab_wheel_delta: f32,
    /// Set from when a split is dragged until it is let go.
    moving_split: bool,
    /// The split whose header is being drawn, and the one at the top right, which alone has a
    /// `+` (`getTopRightSplit`).
    drawn_split: std::cell::Cell<usize>,
    plus_split: std::cell::Cell<usize>,
    /// The split divider being dragged.
    resizing: Option<resize::Drag>,
    /// Where the cells of the split rows and columns are.
    cells: resize::Cells,
    /// The selected split of each tab.
    selections: HashMap<TabId, SplitSelection>,
    /// Focused while there is no input box.
    focus: FocusHandle,
    input: Entity<input::TextInput>,
    typed: UnboundedSender<Command>,
    /// Whether the chat thread was told that a split shows the chat.
    chat_shown: bool,
    stream: DggStreamInfo,
    /// The site's list of embeds for the DGG embeds window. `None` until it has sent one.
    embeds: Option<Vec<DggLiveEmbed>>,
    embeds_search: Entity<input::TextInput>,
    embeds_query: String,
    embed_menu: Option<EmbedMenu>,
    followed: followed::FollowedView,
    streamlink: streamlink::StreamlinkDialogs,
    /// When the time to wait was last looked at, and whether there was any.
    wait_tick: (Instant, bool),
    /// Reads the theme again and again, for its author.
    theme_reload: Option<Task<()>>,
    /// Sorting, selection, pictures and connection state of the embeds window.
    embeds_view: EmbedsView,
    header_thumbnail: stream_tip::HeaderThumbnail,
    /// The chat's window, where account changes have to happen.
    main: AnyWindowHandle,
    emote_view: Entity<BannerView>,
    user_list: lists::UserList,
    /// How many lists of chatters were asked of Twitch.
    chatter_lists: u64,
    /// The chat of Twitch that the emote menu is for, if it is one's.
    emote_chat: Option<Chat>,
    /// The lower edge of the header of the split in use.
    header_bottom: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    _list_events: [Subscription; 3],
    /// The latest messages of the user card's user.
    card_view: Entity<BannerView>,
    /// What the search popup found.
    search_view: Entity<BannerView>,
    search_input: Entity<input::TextInput>,
    search_query: String,
    /// The view of the split the search was opened from.
    search_sources: Vec<Entity<BannerView>>,
    /// The search is of every split, not only the selected one.
    search_everywhere: bool,
    /// What the filter window is choosing, while it is open.
    filter_pick: Option<filters::FilterPick>,
    emotes: Vec<lists::EmoteEntry>,
    /// The Kick channel that the emote menu is for, if it is one's.
    emotes_of: Option<String>,
    /// Loaded when first needed.
    emojis: Option<std::rc::Rc<chat_images::emoji::Emojis>>,
    users: Vec<DggUser>,
    /// Who the user card shows.
    user_card: Option<user_card::UserCard>,
    /// How many cards of Twitch users were opened.
    cards: u64,
    /// The chat that a command runs in if it isn't that of the split in use.
    acting_in: Option<Place>,
    /// The box the user card's notes are written in.
    note_input: Entity<input::TextInput>,
    /// The user card stays open when another window gets the keyboard.
    card_pinned: bool,
    /// GPUI's copy of the user card's picture.
    card_images: std::cell::RefCell<RenderCache>,
    emote_tab: EmoteTab,
    emote_search: Entity<input::TextInput>,
    emote_query: String,
    user_search: Entity<input::TextInput>,
    user_query: String,
    settings_search: Entity<input::TextInput>,
    settings_query: String,
    /// How far the General page of the settings is scrolled.
    settings_scroll: ScrollHandle,
    /// Of the table on the open page of the settings.
    table_scroll: ScrollHandle,
    table_drag: std::rc::Rc<std::cell::Cell<Option<gpui::Pixels>>>,
    /// The text box of the table cell being edited.
    cell_input: Entity<input::TextInput>,
    cell: Option<Cell>,
    /// What the table pages of the settings edit, by settings path.
    tables: HashMap<&'static str, serde_json::Value>,
    /// The selected row and tab of a table page.
    table_row: Option<usize>,
    settings_tab: usize,
    settings_page: Page,
    dropdown: Option<&'static str>,
    /// The row of the open dropdown that the mouse was last over.
    dropdown_hover: Option<usize>,
    /// Whether Windows starts the app at sign-in, read when the settings open.
    start_with_windows: bool,
    /// Where the settings scrollbar's thumb is held while it is dragged.
    settings_drag: std::rc::Rc<std::cell::Cell<Option<gpui::Pixels>>>,
    /// The zoom box of the settings, and the text of it that was last applied.
    zoom_input: Entity<input::TextInput>,
    zoom_text: String,
    zoom_focused: bool,
    zoom_scroll: ScrollHandle,
    zoom_drag: std::rc::Rc<std::cell::Cell<Option<gpui::Pixels>>>,
    /// Where the zoom box's arrow was last drawn.
    zoom_arrow: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    /// Set while the settings are drawn, which the zoom leaves alone, as in C++.
    unscaled: std::cell::Cell<bool>,
    /// The settings as they were when their window opened, for Cancel.
    before: Option<Snapshot>,
    /// The font and colour dialogs of the settings.
    dialogs: dialogs::Dialogs,
    /// The window that adds an account.
    login: login::Login,
    highlight_editor: highlights::HighlightEditor,
    hotkey_editor: editors::HotkeyEditor,
    filter_creator: editors::FilterCreator,
    rename: tabs::Rename,
    mode_question: moderation::ModeQuestion,
    /// The channels that the user is told about when they go live.
    notifications: NotificationController,
    /// Asks every minute which of them are live.
    _live_checks: Task<()>,
    channel_dialog: change_channel::ChannelDialog,
    /// The Kick chats that splits show.
    kick: kick_chat::KickChats,
    kick_accounts: kick_account::KickAccounts,
    /// The split header under the pointer, which shows the stream's tooltip.
    header_hovered: Option<gpui::EntityId>,
    timeouts: editors::TimeoutButtons,
    /// Which window the fields below belong to for now (see `surfaces`).
    current: u64,
    /// Raised by every change the parts around the messages could show.
    revision: u64,
    /// What the parts of each window were built for.
    built: HashMap<u64, parts::Built>,
    /// The window being drawn keeps its parts.
    parts_kept: bool,
    parts: std::cell::RefCell<HashMap<parts::Key, Entity<parts::PartView>>>,
    /// The state of the other chat windows.
    parked: Vec<surfaces::Surface>,
    /// Popup chat windows that have not been drawn yet.
    unopened: Vec<surfaces::Unopened>,
    /// The other windows. No handle yet while one is opening.
    popups: Vec<(PopupKind, Option<WindowHandle<popup::Popup>>)>,
    /// The windows of reply threads.
    threads: Vec<panes::Pane>,
    unopened_threads: Vec<replies::UnopenedThread>,
    /// The open overlays, and the number of the last one opened.
    overlays: Vec<overlay::Overlay>,
    last_overlay: u64,
    accounts: AccountManager,
    /// `None` if it could not start.
    twitch: Option<Twitch>,
    /// The Twitch account whose login expired last.
    expired_login: Option<twitch_chat::accounts::TwitchAccount>,
    /// Applies what Twitch tells.
    _twitch_updates: Task<()>,
    /// Who the chat is connected as, for the title bar.
    user_name: String,
    theme_name: String,
    menu: Option<chrome::Menu>,
    /// Applies what the chat thread sends. Dropped with the connection it belongs to.
    _updates: Task<()>,
    clock: Arc<AnimationClock>,
    /// Set by the image runtime when an image arrived.
    dirty: Arc<AtomicBool>,
    cleaned: Instant,
    /// When a frame last took a step of the clock, if the next one will too.
    framed: Option<Instant>,
    connection: Connection,
    perf: Option<Perf>,
    pin: Option<PinnedBanner>,
    /// The pin that was dismissed, not shown again until another replaces it.
    dismissed_pin: String,
    /// The banner of the current pin is closed; the pin button opens it again.
    pin_closed: bool,
    pin_view: Entity<ChannelView<ImagePtr, ImageSet>>,
    poll: PollState,
    /// The option of a poll that the open menu copies.
    poll_option: String,
    /// How many splits showed the chat when last counted.
    chats: usize,
    /// The question, then the options.
    poll_views: Vec<Entity<BannerView>>,
}

impl ChatWindow {
    /// The system switched between light and dark.
    fn system_appearance_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.appearance.follow_system(is_dark(window.appearance())) {
            return;
        }
        self.apply_theme(cx);
    }

    /// Gives every part of the window the current theme.
    fn apply_theme(&mut self, cx: &mut Context<Self>) {
        let chats = self.chat_views();
        let banners = std::iter::once(&self.pin_view).chain(&self.poll_views);
        for view in chats.iter().chain(banners) {
            let theme = self.appearance.theme.clone();
            view.update(cx, |view, cx| view.set_theme(theme, cx));
        }
        for view in [&self.emote_view, &self.search_view, &self.card_view] {
            let theme = self.appearance.theme.clone();
            view.update(cx, |view, cx| view.set_theme(theme, cx));
        }
        self.style_inputs(cx);
        cx.notify();
    }

    fn style_inputs(&self, cx: &mut Context<Self>) {
        let style = input_style(&self.appearance);
        self.note_input
            .update(cx, |input, cx| input.set_style(style, cx));
        self.embeds_search.update(cx, |input, cx| {
            input.set_style(embeds_input_style(&self.appearance), cx);
        });
        self.followed.search().update(cx, |input, cx| {
            input.set_style(embeds_input_style(&self.appearance), cx);
        });
        // each window has its own history search box
        let parked = self.parked.iter().map(|surface| &surface.history_search);
        for input in std::iter::once(&self.history_search).chain(parked) {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        let [emotes, users] = list_input_styles(&self.appearance);
        for input in [&self.emote_search, &self.search_input] {
            input.update(cx, |input, cx| input.set_style(emotes, cx));
        }
        self.user_search
            .update(cx, |input, cx| input.set_style(users, cx));
        let dark = settings_input_style();
        for input in [&self.settings_search, &self.cell_input, &self.zoom_input] {
            input.update(cx, |input, cx| input.set_style(dark, cx));
        }
        let chat_style = chat_input_style(&self.appearance);
        for input in self.chat_inputs() {
            input.update(cx, |input, cx| input.set_style(chat_style, cx));
        }
    }

    /// Gives every part of the window the current UI scale.
    fn apply_scale(&mut self, cx: &mut Context<Self>) {
        let fonts = self.appearance.fonts.clone();
        let scale = self.appearance.scale;
        let factor = self.appearance.poll_size.metrics().text_factor;
        let chats = self.chat_views();
        let views = [
            &self.pin_view,
            &self.emote_view,
            &self.search_view,
            &self.card_view,
        ];
        let polls = self.poll_views.iter().map(|view| (view, scale * factor));
        let views = chats.iter().chain(views).map(|view| (view, scale));
        for (view, scale) in views.chain(polls) {
            view.update(cx, |view, cx| {
                view.set_fonts(fonts.clone(), scale);
                view.relayout(cx);
            });
        }
        self.style_inputs(cx);
        cx.notify();
    }

    /// Drops the connection and starts again as `account`, with an empty chat.
    fn restart(&mut self, account: DggAccountData, window: &mut Window, cx: &mut Context<Self>) {
        // Dropping the old sender ends the old chat thread.
        let emoji_set = self.appearance.emoji_set.clone();
        let rules = self.rules.clone();
        self.chat_shown = self.any_window_shows_chat();
        let shown = self.chat_shown;
        (self.typed, self._updates) = session(emoji_set, Some(account), rules, shown, window, cx);
        self.login.interrupted();
        self.forget_chat(cx);
    }

    /// Whether a split of any window shows the chat.
    fn any_window_shows_chat(&self) -> bool {
        self.count_chats() > 0
    }

    /// How many splits and overlays of all windows show the chat of destiny.gg.
    fn count_chats(&self) -> usize {
        let parked = self.parked.iter().map(|surface| &surface.tabs);
        let unopened = self.unopened.iter().map(|popup| &popup.tabs);
        std::iter::once(&self.tabs)
            .chain(parked)
            .chain(unopened)
            .map(tabs::count_chats)
            .sum::<usize>()
            + self
                .overlays
                .iter()
                .filter(|overlay| overlay.source.receives(&panes::Source::dgg()))
                .count()
    }

    /// Has the chat connected while a split shows it, and only then. For after the splits change.
    fn update_chat_shown(&mut self, cx: &mut Context<Self>) {
        self.sync_kick(cx);
        let chats = self.count_chats();
        let added = chats > std::mem::replace(&mut self.chats, chats);
        let shown = chats > 0;
        // A chat that gave up (banned, too many connections) is tried again for a new split.
        if added && self.chat_shown && self.connection == Connection::Refused {
            self.connection = Connection::Connecting;
            // Fails only if the chat thread is gone.
            let _ = self.typed.send(Command::Reconnect);
        }
        if shown != self.chat_shown {
            self.chat_shown = shown;
            // Fails only if the chat thread is gone.
            let _ = self.typed.send(Command::ChatShown(shown));
        }
    }

    /// Empties what came from the chat, for a new connection.
    fn forget_chat(&mut self, cx: &mut Context<Self>) {
        for view in self.dgg_views() {
            view.update(cx, |view, cx| view.clear_messages(cx));
        }
        self.backlog.clear();
        self.search_view
            .update(cx, |view, cx| view.clear_messages(cx));
        self.clear_card_messages(cx);
        self.connection = Connection::Connecting;
        self.embeds_view.reconnected();
        self.header_thumbnail.reconnected();
        self.kick.thumbnails_reconnected();
        self.pin = None;
        self.poll = PollState::default();
        self.poll_views.clear();
        self.close_lists(cx);
        self.emotes.clear();
        self.users.clear();
        self.names = None;
        cx.notify();
    }

    /// `value` pixels at the UI scale.
    fn scaled(&self, value: f32) -> gpui::Pixels {
        let scale = if self.unscaled.get() {
            1.0
        } else {
            self.appearance.scale
        };
        px(value * scale)
    }

    /// The theme's colour at `path`.
    fn color(&self, path: &str) -> gpui::Rgba {
        color(self.appearance.theme.color(path))
    }

    fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Add(message) => {
                if self
                    .rules
                    .blocks(&message.login_name, &message.message_text)
                {
                    return;
                }
                if let Some(perf) = &mut self.perf {
                    perf.received += 1;
                    if perf.stress > 0.0 {
                        if perf.recent.len() == STRESS_SAMPLE {
                            perf.recent.pop_front();
                        }
                        perf.recent.push_back(message.clone());
                    }
                }
                self.mark_dgg_tabs(&message, cx);
                self.push_message(message, cx);
            }
            Update::Replace {
                previous,
                replacement,
            } => self.replace_message(&panes::Source::dgg(), &previous, replacement, cx),
            Update::Alert(alert) => {
                let channel = DggChannel::<ImagePtr, ImageSet>::channel_name();
                let sound = alert.sound.as_deref();
                self.alert(channel, sound, alert.window_alert, window, cx);
            }
            Update::OpenUrl(url) => {
                if url.starts_with("https://") {
                    crate::links::open(&url, cx);
                }
            }
            Update::Connection(connection) => {
                self.connection = connection;
                cx.notify();
            }
            Update::ChatClosed => {
                self.forget_chat(cx);
                self.apply(Update::Stream(DggStreamInfo::default()), window, cx);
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
            Update::Stream(stream) => {
                let changed = self.appearance.live != stream.is_live;
                self.appearance.live = stream.is_live;
                self.stream = stream;
                if self.stream.is_live && self.header_thumbnail.wants(&self.stream.thumbnail_url) {
                    let url = self.stream.thumbnail_url.clone();
                    // Fails only if the chat thread is gone.
                    let _ = self.typed.send(Command::Thumbnail(url));
                }
                if changed && self.appearance.hide_live_timestamps {
                    self.apply_display(cx);
                }
                cx.notify();
            }
            Update::Embeds(embeds) => {
                self.embeds = Some(embeds);
                self.load_thumbnails();
                cx.notify();
            }
            Update::LiveSocket { open, closes } => {
                self.embeds_view.socket_changed(open, closes);
                cx.notify();
            }
            Update::Thumbnail { url, data } => {
                self.header_thumbnail.arrived(&url, data.as_deref());
                for pane in self.panes.values_mut().flatten().flatten() {
                    if let Some(twitch) = &mut pane.twitch {
                        twitch.thumbnail.arrived(&url, data.as_deref());
                    }
                }
                self.kick.thumbnail_arrived(&url, data.as_deref());
                self.embeds_view.thumbnail_arrived(&url, data);
                cx.notify();
            }
            // the menu may be on a Kick channel by now
            Update::Emotes(..) if self.emotes_of.is_some() => {}
            Update::Emotes(emotes, access) => {
                self.emotes = emotes
                    .into_iter()
                    .zip(access)
                    .map(|((name, emote), access)| lists::EmoteEntry {
                        name,
                        emote,
                        access,
                    })
                    .collect();
                self.fill_emotes(cx);
            }
            Update::Completion {
                text,
                cursor,
                emotes,
                nicks,
            } => self.start_completion(&text, cursor, &emotes, &nicks, window, cx),
            Update::Names(kind, names) => self.names_arrived(kind, names, cx),
            Update::UserCard { nick, user, photo } => {
                self.user_card_arrived(&nick, user, cx);
                self.user_avatar_arrived(&nick, photo, cx);
            }
            Update::UserProfile {
                nick,
                profile,
                photo,
            } => {
                self.user_profile_arrived(&nick, profile, cx);
                self.user_avatar_arrived(&nick, photo, cx);
            }
            Update::UsersChanged => {
                let list = PopupKind::List(PanelKind::Viewers);
                if self.user_list.chatters.is_none() && self.popup_open(list, cx) {
                    // fails only if the chat thread is gone
                    let _ = self.typed.send(Command::List(PanelKind::Viewers));
                }
            }
            Update::Users(users) => {
                self.users = users;
                self.fill_users(cx);
            }
            Update::Account(name) => {
                for input in self.inputs_of(|pane| pane.is_dgg() && pane.multi.is_none()) {
                    let hint = panes::placeholder(&name);
                    input.update(cx, |input, cx| input.set_placeholder(hint, cx));
                }
                self.user_name = name;
                self.hint_combined(cx);
                // whose messages the filters let through depends on it
                self.refresh_filters(cx);
            }
            Update::NameConfirmed(name) => {
                // the account only knows the name in lower case until now
                if self.accounts.set_current_display_name(&name) {
                    if let Some(file) = &self.settings_file {
                        crate::saved::save_accounts(file, &self.accounts);
                    }
                    self.apply(Update::Account(name), window, cx);
                }
            }
            Update::Login { attempt, answer } => {
                self.login_answered(attempt, answer, window, cx);
            }
            Update::Quit => cx.quit(),
        }
    }

    /// The timer's step of the animation clock. Returns how long to wait for the next one.
    ///
    /// While no window of ours is active, GPUI shows fewer frames than the timer has steps. So
    /// then the frames themselves take the steps, and the timer only looks whether they still do:
    /// a minimized window has none.
    fn timer_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Duration {
        if cx.active_window().is_none() {
            match self.framed {
                Some(at) if at.elapsed() < FRAMES_STOPPED => return FRAMES_STOPPED,
                Some(_) => {}
                None => {
                    self.framed = Some(Instant::now());
                    cx.on_next_frame(window, Self::frame_tick);
                }
            }
        }
        // The views need the window to themselves.
        let chat = cx.entity();
        cx.defer(move |cx| chat.update(cx, Self::tick));
        Duration::from_millis(FRAME_LENGTH_MS)
    }

    /// The step of the animation clock right before a frame, which then shows it.
    fn frame_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.active_window().is_some() {
            self.framed = None;
            return;
        }
        self.framed = Some(Instant::now());
        cx.on_next_frame(window, Self::frame_tick);
        let chat = cx.entity();
        cx.defer(move |cx| chat.update(cx, Self::tick));
    }

    /// One step of the animation clock.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if now.duration_since(self.wait_tick.0) >= Duration::from_secs(1) {
            // once more when it is over, so that it goes away
            let waits = self
                .all_panes()
                .any(|pane| self.twitch_wait(pane).is_some());
            if waits || self.wait_tick.1 {
                cx.notify();
            }
            self.wait_tick = (now, waits);
        }
        // the clock follows wall time whether or not emotes move
        let step = self.clock.tick(now);
        // no window of ours is active while another application is in front
        let focused = !self.appearance.animate_focused_only || cx.active_window().is_some();
        let animate = self.appearance.animate && focused;
        if animate {
            advance_animations(step);
        }
        // streaming software can start or stop at any time
        if self.streaming != self.rules.is_streaming() {
            self.apply_streaming(cx);
        }
        let chats = self.chat_views();
        for view in &chats {
            view.update(cx, |view, cx| view.expire_pauses(now, cx));
        }
        let dirty = self.dirty.swap(false, Ordering::Relaxed);
        // The card's picture is not in a view that would be laid out again.
        if dirty && self.has_card_avatar() {
            cx.notify();
        }
        for view in [&self.emote_view, &self.search_view, &self.card_view] {
            view.update(cx, |view, cx| {
                if dirty {
                    view.relayout(cx);
                } else {
                    view.step(animate, cx);
                }
            });
        }
        if dirty {
            for view in chats
                .iter()
                .chain(std::iter::once(&self.pin_view))
                .chain(&self.poll_views)
            {
                view.update(cx, |view, cx| view.relayout(cx));
            }
        } else {
            let banners = std::iter::once(&self.pin_view).chain(&self.poll_views);
            for view in chats.iter().chain(banners) {
                view.update(cx, |view, cx| view.step(animate, cx));
            }
        }
        for view in std::iter::once(&self.pin_view).chain(&self.poll_views) {
            if view.update(cx, |view, _| view.take_resized()) {
                cx.notify();
            }
        }
        if self.poll.tick(now) | self.kick.tick_timers() {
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
        for message in repeats {
            self.push_message(message, cx);
        }
        let Some(perf) = &mut self.perf else {
            return;
        };
        let seconds = now.duration_since(perf.since).as_secs_f64();
        if seconds < 1.0 {
            return;
        }
        let stats = self.view.update(cx, |view, _| view.take_paint_stats());
        let average = stats.total.as_secs_f64() * 1000.0 / f64::from(stats.frames.max(1));
        perf.report = format!(
            "{:.0} msg/s · {:.0} paints/s · {:.0} touch-ups/s · {average:.1} ms average · {:.1} ms slowest · \
             {} over 16.7 ms · {} animated",
            f64::from(perf.received) / seconds,
            f64::from(stats.frames) / seconds,
            f64::from(stats.touch_ups) / seconds,
            stats.slowest.as_secs_f64() * 1000.0,
            stats.slow,
            stats.animated,
        );
        let mut reasons = gpui::take_draw_reasons();
        reasons.sort_by_key(|(_, draws)| std::cmp::Reverse(*draws));
        for (index, (why, draws)) in reasons.iter().enumerate() {
            let why: Vec<_> = why.iter().map(ToString::to_string).collect();
            let why = match &why[..] {
                [] => "system".to_owned(),
                why => why.join(" + "),
            };
            let start = if index == 0 {
                "\nWindow drawn for: "
            } else {
                ", "
            };
            perf.report.push_str(&format!("{start}{draws} {why}"));
        }
        tracing::info!(target: "perf", "{}", perf.report);
        perf.received = 0;
        perf.since = now;
        gpui::with_draw_reason("this line", || cx.notify());
    }

    fn view_event(
        &mut self,
        view: &Entity<BannerView>,
        event: &ViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.acting_in.clone();
        self.act_where_clicked(view, event, window, cx);
        match event {
            // taken where a split's own chat or an overlay subscribes
            ViewEvent::Pressed | ViewEvent::Zoom(_) => {}
            ViewEvent::Insert(text) => {
                let focus = self.input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.click_input()
                    .update(cx, |input, cx| input.insert(text, window, cx));
            }
            ViewEvent::Mention(name) => {
                let focus = self.input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.mention(name, window, cx);
            }
            ViewEvent::Reply { message, to_root } => {
                self.reply_to(*message, *to_root, window, cx);
            }
            ViewEvent::ViewThread(message) => self.view_thread(*message, window, cx),
            ViewEvent::Follow(link, message) => self.follow_link(link, *message, cx),
            // the button is destiny.gg's
            ViewEvent::Reconnect if self.is_kick_view(view) => {}
            ViewEvent::Reconnect => self.request_reconnect(cx),
            ViewEvent::UserCard { name, of } => match of {
                UserOf::Dgg => self.open_user_card(name, cx),
                UserOf::Twitch(channel) => {
                    self.open_twitch_card(name, channel, view.entity_id(), cx);
                }
                UserOf::Kick(channel) => {
                    self.open_kick_card(name, channel, view.entity_id(), cx);
                }
            },
            ViewEvent::MessageCommand(run) => self.run_message_command(run, cx),
            ViewEvent::Favourite(link, add) => self.set_favourite(link, *add, cx),
            ViewEvent::GoToMessage(key) => self.go_to_message(*key, window, cx),
        }
        self.acting_in = before;
    }

    fn is_kick_view(&self, view: &Entity<BannerView>) -> bool {
        let pane = self.pane_of(view.entity_id());
        pane.is_some_and(|pane| pane.source.kick_slug().is_some())
    }

    /// A command chosen in the menu of a message (`addCommandExecutionContextMenuItems`): its
    /// words are its name and then the text, and what it gives is sent.
    fn run_message_command(&mut self, run: &MessageCommand, cx: &mut Context<Self>) {
        let value = {
            let input = self.input.read(cx).content.clone();
            let line = format!("{} {}", run.command.name, run.text);
            // Empty words are kept, as in the C++.
            let words: Vec<&str> = line.split(' ').collect();
            self.with_variables(|variables| {
                let variables = Variables {
                    user_name: Some(&run.user_name),
                    message_id: Some(&run.message_id),
                    message_text: Some(&run.message_text),
                    context: &[("element.copytext", &run.element_copy_text)],
                    input_text: Some(&input),
                    ..variables
                };
                self.commands()
                    .expand(&words, &run.command.func, &variables)
            })
        };
        if let Some(line) = self.execute(&value, cx)
            && !line.is_empty()
            && !self.say(line, None, cx)
            && self.active_kick().is_none()
        {
            tracing::warn!("could not send the command: the chat thread is gone");
        }
    }

    fn request_reconnect(&mut self, cx: &mut Context<Self>) {
        // Fails only if the chat thread is gone.
        if self.typed.send(Command::Reconnect).is_ok() {
            self.connection = Connection::Connecting;
            cx.notify();
        }
    }

    /// The bar above the chat with the figures of a performance check. What the connection does
    /// is told by the lines in the chat, as in C++.
    fn perf_bar(&self) -> Option<impl IntoElement + use<>> {
        let report = self.perf.as_ref()?.report.clone();
        Some(
            div()
                .px(self.scaled(8.0))
                .py(self.scaled(4.0))
                .border_b_1()
                .border_color(self.color("splits.messageSeperator"))
                .child(report),
        )
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for view in self.chat_views() {
            view.update(cx, |view, cx| view.modifiers_changed(event.modifiers, cx));
        }
        // letting go of the key ends a drag, as in C++
        if !resize::shows_handles(event.modifiers, cx) {
            self.finish_resize(cx);
        }
        // the split handles come and go with the key
        cx.notify();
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

    /// A line in the split's chat from the window itself.
    fn notice(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.active_twitch() {
            chat.channel().add_system_message(text);
        } else if let Some(slug) = self.active_kick() {
            self.kick_notice(&slug, text, cx);
        } else {
            self.dgg_notice(text, cx);
        }
    }

    /// The same in the chat of destiny.gg.
    fn dgg_notice(&mut self, text: &str, cx: &mut Context<Self>) {
        let message = Arc::new(Messages.system_message(text));
        self.push_message(message, cx);
    }

    /// The colour of a button's icon.
    fn icon_tint(&self) -> gpui::Rgba {
        if self.appearance.theme.is_light() {
            rgb(0x42_42_42)
        } else {
            rgb(0xc0_c0_c0)
        }
    }

    /// The path of the icon that suits the theme.
    fn themed_icon(&self, dark: &'static str, light: &'static str) -> &'static str {
        if self.appearance.theme.is_light() {
            light
        } else {
            dark
        }
    }

    /// An icon `size` wide and high with a tooltip. The caller adds what a click does.
    fn sized_icon_button(
        &self,
        id: &'static str,
        path: &'static str,
        tip: &'static str,
        tint: gpui::Rgba,
        size: f32,
    ) -> Stateful<Div> {
        let background = self.color("splits.background");
        let foreground = self.color("messages.textColors.regular");
        div()
            .id(id)
            .flex_none()
            .cursor_pointer()
            .p(self.scaled(3.0))
            .child(svg().path(path).size(self.scaled(size)).text_color(tint))
            .when(!tip.is_empty(), |button| {
                button.tooltip(move |_, cx| {
                    cx.new(|_| Tip {
                        text: tip.into(),
                        background,
                        foreground,
                    })
                    .into()
                })
            })
    }

    /// Opens the list's window and asks for fresh rows.
    fn open_list(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        let twitch = self.active_twitch();
        let kick = self.active_kick();
        if kick.is_some() && kind == PanelKind::Viewers {
            // Kick tells nobody who is there
            return;
        }
        if twitch.is_none() && kick.is_none() {
            // Fails only if the chat thread is gone.
            let _ = self.typed.send(Command::List(kind));
        }
        match (kind, twitch) {
            (PanelKind::Emotes, twitch) => {
                let name = |chat: &Option<Chat>| {
                    let chat = chat.as_ref();
                    chat.map(|chat| chat.channel().name().to_owned())
                };
                let other = name(&twitch) != name(&self.emote_chat);
                self.emote_chat = twitch;
                self.emotes_of = kick;
                if !self.popup_open(PopupKind::List(kind), cx) {
                    self.reset_emotes(cx);
                } else if other {
                    self.fill_emotes(cx);
                }
                if self.emotes_of.is_some() {
                    self.emotes = self.kick.emote_entries();
                    // the only page with Kick's emotes so far
                    self.open_emote_tab(lists::EmoteTab::Global, cx);
                }
            }
            (PanelKind::Viewers, Some(Chat::Twitch(channel))) => {
                self.ask_for_chatters(channel, cx);
            }
            // nobody is listed in `/mentions` and the like
            (PanelKind::Viewers, Some(Chat::Special(_))) => return,
            (PanelKind::Viewers, None) => {
                self.user_list.chatters = None;
                self.fill_users(cx);
            }
        }
        self.open_popup(PopupKind::List(kind), cx);
    }

    /// What lights up a header button under the pointer.
    fn hover_fill(&self) -> gpui::Rgba {
        if self.appearance.theme.is_light() {
            gpui::rgba(0x00_00_00_24)
        } else {
            gpui::rgba(0xff_ff_ff_28)
        }
    }

    /// What its drawn icon turns to.
    fn hover_ink(&self) -> gpui::Rgba {
        if self.appearance.theme.is_light() {
            rgb(0x00_00_00)
        } else {
            rgb(0xff_ff_ff)
        }
    }

    /// A header button's whole area, which lights up under the pointer and takes its clicks:
    /// `before` and `after` beyond the icon on each side and over the header's borders. `gap`
    /// is left after the icon.
    fn header_button(
        &self,
        group: &'static str,
        button: impl IntoElement,
        (before, after): (f32, f32),
        gap: f32,
    ) -> Stateful<Div> {
        let hover = self.hover_fill();
        div()
            .id(group)
            .group(group)
            .flex_none()
            .self_stretch()
            .flex()
            .items_center()
            .cursor_pointer()
            .ml(-self.scaled(before))
            .pl(self.scaled(before))
            .pr(self.scaled(after))
            .mr(self.scaled(gap - after))
            .mt(-(self.scaled(2.0) + px(1.0)))
            .pt(self.scaled(2.0) + px(1.0))
            .mb(-(self.scaled(1.0) + px(2.0)))
            .pb(self.scaled(1.0) + px(2.0))
            .hover(move |style| style.bg(hover))
            .relative()
            .child(button)
            .child(ripple::ripple(self.appearance.theme.is_light()))
    }

    /// Makes the tooltip of a split's title.
    fn stream_tip(&self, pane: &panes::Pane) -> stream_tip::StreamTip {
        if let Some(slug) = pane.source.kick_slug() {
            return self.kick_tip(slug);
        }
        let size = self.appearance.stream_thumbnails;
        let twitch = pane.twitch.as_ref();
        stream_tip::StreamTip {
            stream: if pane.is_dgg() {
                stream_tip::StreamFacts::from(&self.stream)
            } else {
                self.twitch_stream(pane)
            },
            size,
            // Twitch makes them in the size that is asked for
            height: twitch.map(|_| twitch::thumbnail_height(size)),
            picture: match twitch {
                Some(twitch) => twitch.thumbnail.image(),
                None => self.header_thumbnail.image(),
            },
            hide_counts: self.streaming && self.appearance.streamer.hide_viewers,
        }
    }

    /// The bar with the stream's state and the buttons.
    fn header(
        &self,
        selected: bool,
        pane: &panes::Pane,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = pane.view.entity_id();
        let tint = self.icon_tint();
        let kick = pane.source.kick_slug();
        let modes = kick.map(|slug| self.kick_modes(slug));
        let mut title = if pane.is_dgg() {
            let stream = stream_tip::StreamFacts::from(&self.stream);
            header_title("destiny.gg", &stream, self.appearance.header)
        } else if let Some(slug) = kick {
            self.kick_title(slug)
        } else {
            self.twitch_title(pane, self.appearance.header)
        };
        if pane.filters.is_active() {
            title.push_str(" - filtered");
        }
        let pin_shown = if pane.is_dgg() {
            self.pin.as_ref().map(|_| !self.pin_closed)
        } else {
            pane.pinned().map(|_| pane.shows_pin())
        };
        let pin = pin_shown.map(|shown| {
            let tint = if shown { self.color("accent") } else { tint };
            self.sized_icon_button(
                "toggle-pin",
                "buttons/pinnedMessage-chat.svg",
                if pane.is_dgg() {
                    "Pinned message"
                } else {
                    "Toggle pinned message"
                },
                tint,
                18.0,
            )
            .p(self.scaled(2.0))
        });
        // Twitch tells only moderators
        let lists_chatters = match pane.twitch.as_ref().map(|twitch| &twitch.chat) {
            Some(Chat::Twitch(channel)) => channel.has_mod_rights(),
            Some(Chat::Special(_)) => false,
            None => pane.is_dgg(),
        };
        let viewers = lists_chatters.then(|| {
            self.sized_icon_button(
                "viewers",
                self.themed_icon(
                    "buttons/chatters-darkMode.svg",
                    "buttons/chatters-lightMode.svg",
                ),
                // the header's tooltip shows over its buttons too
                "",
                tint,
                20.0,
            )
            .p(self.scaled(1.0))
        });
        // where the three dots were drawn last, for the menu under them
        let button = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let place = button.clone();
        let menu = div()
            .id("split-menu")
            .flex_none()
            .cursor_pointer()
            .w(self.scaled(16.0))
            .pl(self.scaled(2.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(self.scaled(2.0))
            .children((0..3).map(|_| {
                let white = self.hover_ink();
                div()
                    .size(self.scaled(2.0))
                    .bg(tint)
                    .group_hover("header-menu", move |style| style.bg(white))
            }));
        // `SplitHeader::paintEvent` borders the whole header, but the `+` covers the right end, so
        // there is no right edge. The padding on that side makes up for the missing pixel. The
        // edges are lines under the buttons, whose highlight covers them as in C++.
        let edge = || {
            div()
                .absolute()
                .bg(self.color(header_color(selected, "border")))
        };
        let bar = div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(self.scaled(4.0))
            .pl(self.scaled(6.0) + px(1.0))
            .pr(self.scaled(6.0) + px(1.0))
            .pt(self.scaled(2.0) + px(1.0))
            .pb(self.scaled(1.0) + px(1.0))
            // a row of the background shows under the border
            .mb(self.scaled(1.0))
            .child(edge().top_0().left_0().right_0().h(px(1.0)))
            .child(edge().bottom_0().left_0().right_0().h(px(1.0)))
            .child(edge().top_0().bottom_0().left_0().w(px(1.0)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _: &MouseDownEvent, _, cx| this.open_in_browser(cx)),
            )
            // `SplitHeader::mousePressEvent` opens the split's menu with the right button too
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_menu(MenuKind::Split, event.position, window, cx);
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr(self.scaled(7.0))
                    .truncate()
                    .text_center()
                    .child(title)
                    .id(("split-title", key))
                    // `SplitHeader::mouseDoubleClickEvent`
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        if event.click_count() == 2 {
                            this.change_channel(cx);
                        }
                    })),
            )
            .children(self.room_modes(pane, cx))
            .children(modes.filter(|modes| !modes.is_empty()).map(|modes| {
                div()
                    .debug_selector(|| "header-modes".to_owned())
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .children(modes.lines().map(str::to_owned))
            }))
            .children(pin.map(|pin| {
                let twitch = !pane.is_dgg();
                self.header_button("header-pin", pin, (2.0, 2.0), 2.0)
                    .debug_selector(|| "header-pin".to_owned())
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if twitch {
                            this.toggle_twitch_pin(key, cx);
                        } else {
                            this.toggle_pin(event, window, cx);
                        }
                    }))
            }))
            .children(kick.and_then(|slug| self.prediction_button(slug, cx)))
            .children(self.moderation_button(pane, cx))
            .children(viewers.map(|viewers| {
                self.header_button("header-viewers", viewers, (3.0, 3.0), 4.0)
                    .debug_selector(|| "header-viewers".to_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_list(PanelKind::Viewers, cx);
                    }))
            }))
            // more to the right, which centres it on the dots
            .child(
                self.header_button("header-menu", menu, (5.0, 7.0), 0.0)
                    .debug_selector(|| "header-menu".to_owned())
                    .relative()
                    .child(
                        gpui::canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
                            .absolute()
                            .inset_0(),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_menu_under(MenuKind::Split, button.get(), window, cx);
                    })),
            );
        let add = div()
            .id("split-add")
            .debug_selector(|| "split-add".to_owned())
            .flex()
            .flex_none()
            .items_start()
            .w(self.scaled(16.0))
            .pl(self.scaled(4.0))
            .pt(self.scaled(9.0))
            .cursor_pointer()
            // `themeChangedEvent`: the `+` keeps the unfocused background in a focused split
            .bg(self.color("splits.header.background"))
            .relative()
            .group("header-add")
            // lit and brightened under the pointer, as the buttons beside it
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .group_hover("header-add", {
                        let hover = self.hover_fill();
                        move |style| style.bg(hover)
                    }),
            )
            .child(
                div()
                    .relative()
                    .child(plus(
                        self.scaled(9.0),
                        self.color("messages.textColors.system"),
                    ))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .invisible()
                            .group_hover("header-add", |style| style.visible())
                            .child(plus(self.scaled(9.0), self.hover_ink())),
                    ),
            )
            .child(ripple::ripple(self.appearance.theme.is_light()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_new_split(cx)));
        // centred under the header, as `SplitHeader::enterEvent` places it
        let tip = (self.header_hovered == Some(key)).then(|| {
            let tip = self.stream_tip(pane);
            gpui::deferred(
                div()
                    .absolute()
                    .top_full()
                    .left_0()
                    .right_0()
                    .mt(px(1.0))
                    .flex()
                    .justify_center()
                    .child(cx.new(|_| tip)),
            )
        });
        div()
            .id(("split-header", key))
            .relative()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.header_hovered = Some(key);
                } else if this.header_hovered == Some(key) {
                    this.header_hovered = None;
                }
                cx.notify();
            }))
            .children(tip)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_menu(MenuKind::Split, event.position, window, cx);
                }),
            )
            .flex()
            .bg(self.color(header_color(selected, "background")))
            .text_color(self.color(header_color(selected, "text")))
            .child(bar)
            .children((self.drawn_split.get() == self.plus_split.get()).then_some(add))
    }

    /// A split's input box with the emote and send buttons.
    fn input_row(&self, pane: &panes::Pane, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = self.searching.as_ref().filter(|_| pane.input == self.input);
        let emote_view = pane.view.clone();
        let emote_input = pane.input.clone();
        let emote_hover = self.hover_fill();
        let emotes = self
            .sized_icon_button(
                "emotes",
                self.themed_icon("buttons/emote.svg", "buttons/emoteDark.svg"),
                "",
                if self.appearance.theme.is_light() {
                    self.icon_tint()
                } else {
                    rgb(0xff_ff_ff)
                },
                12.0,
            )
            .relative()
            // SplitInput uses a 24 × 18 button around the 12-pixel icon.
            .px(self.scaled(6.0))
            .hover(move |style| style.bg(emote_hover))
            .child(ripple::ripple(self.appearance.theme.is_light()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.activate(emote_view.clone(), emote_input.clone(), window, cx);
                this.open_list(PanelKind::Emotes, cx);
            }));
        let send_view = pane.view.clone();
        let send_input = pane.input.clone();
        let send = div()
            .id("send")
            .flex_none()
            .cursor_pointer()
            .text_color(self.color("messages.textColors.regular"))
            .child("SEND")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.activate(send_view.clone(), send_input.clone(), window, cx);
                this.send(false, window, cx);
            }));
        let input_view = pane.view.clone();
        let input_entity = pane.input.clone();
        let menu_view = pane.view.clone();
        let menu_input = pane.input.clone();
        let paste_input = pane.input.clone();
        // As long as the C++ counts it, in UTF-16 units.
        let length = pane.input.read(cx).content.encode_utf16().count();
        let hidden = !self.appearance.show_empty_input && length == 0 && searching.is_none();
        let counter = (self.appearance.show_message_length && length > 0).then(|| {
            div()
                .when(length > MESSAGE_LIMIT, |count| {
                    count.text_color(rgb(0xff_00_00))
                })
                .child(length.to_string())
        });
        let wait = self
            .send_wait(pane)
            .map(|left| div().debug_selector(|| "send-wait".to_owned()).child(left));
        let pulse = pane
            .pulse
            .filter(|(_, start)| start.elapsed() < PULSE_LENGTH);
        let pulse = pulse.map(|(count, _)| {
            div()
                .absolute()
                .size_full()
                .top_0()
                .left_0()
                .bg(self.color("splits.input.backgroundPulse"))
                .with_animation(
                    ("input-pulse", count),
                    Animation::new(PULSE_LENGTH),
                    |pulse, along| pulse.opacity(pulse_strength(along)),
                )
        });
        let in_thread = pane.thread.is_some();
        let row = div()
            .debug_selector(|| "input-row".to_owned())
            .capture_action(cx.listener(move |this, _: &input::Paste, window, cx| {
                if this.upload_enabled()
                    && paste_input.read(cx).focus_handle.is_focused(window)
                    && let Some(source) = cx.read_from_clipboard().and_then(upload::clipboard)
                {
                    cx.stop_propagation();
                    this.upload_images(&paste_input, source, window, cx);
                }
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    // the window of a thread draws no menus
                    if in_thread {
                        return;
                    }
                    this.activate(menu_view.clone(), menu_input.clone(), window, cx);
                    this.prepare_suggestions(event.position, cx);
                    let mut can = this.input.read(cx).editable();
                    // as `canInsertFromMimeData`: a picture counts with the uploader off too
                    can.paste = cx.read_from_clipboard().is_some_and(|item| {
                        item.text().is_some()
                            || item
                                .entries()
                                .iter()
                                .any(|entry| matches!(entry, gpui::ClipboardEntry::Image(_)))
                            || (this.upload_enabled() && upload::clipboard(item).is_some())
                    });
                    this.open_menu(menus::MenuKind::Input(can), event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .relative()
            .children(pulse)
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .pl(self.scaled(4.0))
            .pr(self.scaled(3.0))
            .pt(self.scaled(3.0))
            .pb(self.scaled(13.0))
            .min_h(self.scaled(37.0))
            // inside the split's own background, as the C++ input has its margins
            .m(self.scaled(2.0))
            .bg(self.color("splits.input.background"))
            .border_1()
            .border_color(if self.appearance.theme.is_light() {
                rgb(0xcc_cc_cc)
            } else {
                rgb(0x33_33_33)
            })
            .on_key_down(cx.listener(move |this, event, window, cx| {
                // Detached tab windows share the ChatWindow entity with the main window. The
                // main window may have activated another pane since this input was rendered,
                // so restore this pane before handling its keys.
                this.activate(input_view.clone(), input_entity.clone(), window, cx);
                this.update_names(cx);
                this.key_down(event, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .children(searching.map(|search| {
                        div()
                            .flex()
                            .gap(self.scaled(6.0))
                            .child(div().flex_1().min_w_0().child(self.history_search.clone()))
                            .child(search.status.clone())
                    }))
                    .child(pane.input.clone()),
            )
            .children(self.appearance.send_button.then_some(send))
            .child(
                div()
                    .flex_none()
                    .self_end()
                    .mb(self.scaled(-13.0))
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(
                        div()
                            .flex()
                            .gap(self.scaled(6.0))
                            .children(counter)
                            .children(wait),
                    )
                    .child(emotes),
            );
        // A hidden box stays in the window, without height, so that typing still reaches it.
        div()
            .flex_none()
            .when(hidden, |frame| frame.h(px(0.0)).overflow_hidden())
            .children(self.reply_box(pane, cx))
            .child(row)
    }

    /// The pinned message above the chat.
    fn pin_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pin = self.pin.as_ref().filter(|_| !self.pin_closed)?;
        let title = if pin.nick.is_empty() {
            div().child("Pinned message")
        } else {
            div()
                .flex()
                .gap(self.scaled(3.0))
                .child("Pinned by")
                .child(div().font_weight(FontWeight::BOLD).child(pin.nick.clone()))
        };
        let footer = format!(
            "Pinned {}",
            format_time(
                local_time(pin.timestamp_ms),
                &self.appearance.elements.timestamp_format,
            )
        );
        let footer = self.appearance.timestamps.then(|| {
            div()
                .pt(self.scaled(1.0))
                .text_size(self.scaled(12.0))
                .text_color(rgb(0xad_ad_b8))
                .child(footer)
        });
        // drawn, as text would get coloured fringes
        let dismiss = self
            .explained_button("dismiss-pin", "Hide the pinned message")
            .child(cross(
                self.scaled(9.0),
                self.color("messages.textColors.regular"),
            ))
            .on_click(cx.listener(Self::dismiss_pin))
            .into_any_element();
        let text = banner_text(&self.pin_view, cx);
        Some(self.banner_frame(title, Some(dismiss), text, footer))
    }

    /// A button at the right of a banner's title.
    fn explained_button(&self, id: &'static str, tip: &'static str) -> Stateful<Div> {
        let background = self.color("splits.background");
        let foreground = self.color("messages.textColors.regular");
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(self.scaled(28.0))
            .cursor_pointer()
            .tooltip(move |_, cx| {
                cx.new(|_| Tip {
                    text: tip.into(),
                    background,
                    foreground,
                })
                .into()
            })
    }

    /// The banner of a pinned message (`SplitBanner`).
    fn banner_frame(
        &self,
        title: Div,
        button: Option<gpui::AnyElement>,
        text: impl IntoElement,
        footer: Option<Div>,
    ) -> Div {
        let under = if self.appearance.theme.is_light() {
            self.color("splits.messageSeperator")
        } else {
            rgb(0x28_28_28)
        };
        let content = div()
            .flex()
            .flex_col()
            .font_family(crate::fonts::control_family())
            .gap(self.scaled(3.0))
            .px(self.scaled(8.0))
            .py(self.scaled(5.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(self.scaled(13.0))
                    .child(title)
                    .children(button),
            )
            .child(text)
            .children(footer);
        // the two lines have different colours, so only one can be a border
        div()
            .border_t_1()
            .border_color(self.color("splits.header.border"))
            .bg(self.color("splits.header.background"))
            .child(content)
            .child(div().h(px(1.0)).bg(under))
    }

    fn toggle_poll(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.poll.collapsed = !self.poll.collapsed;
        cx.notify();
    }

    /// Votes for an option. The chat says so if the user can't.
    fn vote(&self, option: usize) {
        // Fails only if the chat thread is gone.
        let _ = self.typed.send(Command::Vote(option));
    }

    /// The running poll, or the result of the one that just ended, laid out as
    /// `DggPollBanner` is.
    fn poll_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let poll = self.poll.shown()?;
        let metrics = self.appearance.poll_size.metrics();
        let scale = self.appearance.scale;
        let all = all_votes(poll);
        let best = poll.totals.iter().copied().max().unwrap_or(0);
        let (bars, sliding) = self.poll.bars(Instant::now());
        let status = if poll.ended {
            format!("Poll ended · {}", votes_text(poll.votes_cast))
        } else {
            let seconds = self.poll.seconds();
            format!(
                "{} · {}:{:02}",
                votes_text(poll.votes_cast),
                seconds / 60,
                seconds % 60
            )
        };
        let accent = self.color("accent");
        let text = self.color("splits.header.text");
        let tinted = |color: gpui::Rgba, alpha: u8| gpui::Rgba {
            a: f32::from(alpha) / 255.0,
            ..color
        };
        // In whole pixels, as C++ has them.
        let gap = (metrics.gap * scale).trunc().max(1.0);
        let padding_x = (metrics.text_padding * scale).trunc();
        // C++ counts the gaps around a bar as part of its row's padding.
        let padding_y = (((metrics.row_padding * scale).trunc() - 2.0 * gap) / 2.0).max(0.0);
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
                        format!("{:.0}% ({})", (share * 100.0).round(), votes_text(votes))
                    };
                    let leads = poll.ended && best > 0 && votes == best;
                    let mine = usize::try_from(poll.my_vote).is_ok_and(|mine| mine == number);
                    let width = bars.get(index).copied().unwrap_or(0.0) as f32;
                    // While a hidden poll runs every bar is faintly full, so none reads as zero.
                    let alpha = match (poll.hidden, leads) {
                        (true, _) => 40,
                        (false, true) => 200,
                        (false, false) => 110,
                    };
                    let bar = || {
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .rounded(px(3.0))
                            .bg(tinted(accent, alpha))
                    };
                    let option = div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(padding_x))
                        .px(px(padding_x))
                        .py(px(padding_y))
                        .rounded(px(3.0))
                        .bg(tinted(text, 24))
                        .when(poll.hidden, |option| option.child(bar().w_full()))
                        .when(width > 0.0, |option| {
                            option.child(bar().w(relative(width.min(1.0))).min_w(px(1.0)))
                        })
                        .when(mine, |option| {
                            option.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .rounded(px(3.0))
                                    .border_1()
                                    .border_color(accent),
                            )
                        })
                        .child(
                            div().relative().flex_1().min_w_0().children(
                                self.poll_views
                                    .get(number)
                                    .map(|view| banner_text(view, cx)),
                            ),
                        )
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .text_size(px(metrics.option_points * PX_PER_POINT * scale))
                                .child(shown),
                        );
                    // The gaps belong to the row, so a click there votes too.
                    div()
                        .id(("poll-option", index))
                        .debug_selector(|| format!("poll-option-{index}"))
                        .py(px(gap))
                        .when(!poll.ended && poll.can_vote, |row| row.cursor_pointer())
                        .child(option)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                            this.vote(number);
                        }))
                        // A left click votes, so the text is copied from a menu.
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                let option = this
                                    .poll
                                    .shown()
                                    .and_then(|poll| poll.options.get(index))
                                    .map(|option| option.replace(['\n', '\r'], " "));
                                if let Some(option) = option {
                                    this.poll_option = option;
                                    let kind = menus::MenuKind::PollOption;
                                    this.open_menu(kind, event.position, window, cx);
                                }
                            }),
                        )
                })
                .collect()
        };
        let collapsed = self.poll.collapsed;
        let tip_background = self.color("splits.background");
        let tip_foreground = self.color("messages.textColors.regular");
        let header = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(self.scaled(metrics.close_size))
            .text_size(px(metrics.header_points * PX_PER_POINT * scale))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(self.scaled(3.0))
                    .child(poll_banner::title(poll))
                    .child(div().font_weight(FontWeight::BOLD).child(poll.nick.clone())),
            )
            .child(div().text_color(rgb(0xad_ad_b8)).child(status))
            .child(
                div()
                    .id("toggle-poll")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(self.scaled(metrics.close_size))
                    .cursor_pointer()
                    .child(if collapsed { "▾" } else { "▴" })
                    .tooltip(move |_, cx| {
                        cx.new(|_| Tip {
                            text: if collapsed {
                                "Show the options"
                            } else {
                                "Collapse the poll"
                            }
                            .into(),
                            background: tip_background,
                            foreground: tip_foreground,
                        })
                        .into()
                    })
                    .on_click(cx.listener(Self::toggle_poll)),
            );
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(3.0))
                // with the 1 px borders: 8, 6, 8 and 9 px, the room at the bottom for the countdown
                .px(px(8.0))
                .pt(px(5.0))
                .pb(px(8.0))
                .border_t_1()
                .border_b_1()
                .border_color(self.color("splits.header.border"))
                .bg(self.color("splits.header.background"))
                .text_color(text)
                .child(header)
                .children(self.poll_views.first().map(|view| banner_text(view, cx)))
                .when(!rows.is_empty(), |banner| {
                    banner.child(div().children(rows)).when(sliding, |banner| {
                        banner.child(
                            gpui::canvas(
                                |_, _, _| (),
                                |_, (), window, _| window.request_animation_frame(),
                            )
                            .absolute()
                            .size_0(),
                        )
                    })
                })
                .when(!poll.ended, |banner| {
                    banner.child(
                        div()
                            .absolute()
                            .left_0()
                            .bottom_0()
                            .h(px((3.0 * scale).trunc().max(2.0)))
                            .w(relative(self.poll.remaining()))
                            .bg(accent),
                    )
                }),
        )
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // From the input box too, which has the focus most of the time.
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let modified = modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift;
        // Enter and Escape end a history search without sending.
        if !modified && matches!(key, "enter" | "escape") && self.searching.is_some() {
            cx.stop_propagation();
            self.end_history_search(window, cx);
            return;
        }
        if !modified && self.names_key(key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if key == "tab" && !modifiers.control && !modifiers.alt && !modifiers.platform {
            cx.stop_propagation();
            self.complete(modifiers.shift, window, cx);
            return;
        }
        // Anything else goes on to the split's and the window's hotkeys.
        if self.input_hotkey(&event.keystroke, window, cx) {
            cx.stop_propagation();
            return;
        }
        // Shift+Enter starts a new line, unless it is bound to something else.
        if key == "enter"
            && modifiers.shift
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
        {
            cx.stop_propagation();
            self.end_history_search(window, cx);
            self.input.update(cx, |input, cx| input.newline(window, cx));
        }
    }

    /// Window hotkeys, from whatever has the focus.
    fn window_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.window_key(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Keys only arrive along the path to what has the focus. A tab without the chat has no
    /// input box, so the window takes the focus there, and gives it back with the box.
    fn place_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.is_some() {
            return;
        }
        if !self.shows_chat() {
            window.focus(&self.focus, cx);
        } else if self.focus.is_focused(window) {
            let typing = self.input.read(cx).focus_handle.clone();
            window.focus(&typing, cx);
        }
    }

    /// Tab in the input box: the next candidate, or else asks the chat thread for names.
    fn complete(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let Some(cursor) = input.cursor() else {
            return;
        };
        let text = input.content.to_string();
        match &mut self.cycle {
            Some(cycle) if cycle.continues(&text, cursor) => {
                cycle.step(backwards);
                self.apply_completion(window, cx);
            }
            _ => {
                self.cycle = None;
                if let Some(chat) = self.active_twitch() {
                    let names = |kind| self.twitch_names(kind, &chat);
                    self.cycle = self.chat_cycle(names, &text, cursor);
                    self.apply_completion(window, cx);
                } else if let Some(slug) = self.active_kick() {
                    let names = |kind| self.kick_names(kind, &slug);
                    self.cycle = self.chat_cycle(names, &text, cursor);
                    self.apply_completion(window, cx);
                } else {
                    // Fails only if the chat thread is gone.
                    let _ = self.typed.send(Command::Complete { text, cursor });
                }
            }
        }
    }

    /// The names have arrived. Ignored if the box has changed since Tab was pressed.
    fn start_completion(
        &mut self,
        text: &str,
        cursor: usize,
        emotes: &[String],
        nicks: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.input.read(cx);
        if input.cursor() != Some(cursor) || input.content.as_ref() != text {
            return;
        }
        let emotes: Vec<&str> = emotes.iter().map(String::as_str).collect();
        let nicks: Vec<&str> = nicks.iter().map(String::as_str).collect();
        self.cycle = Cycle::start(text, cursor, &emotes, &nicks, self.completion);
        // The first candidate, whether Tab or Shift+Tab asked.
        self.apply_completion(window, cx);
    }

    fn apply_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cycle) = &mut self.cycle {
            let (range, word) = cycle.apply();
            self.input
                .update(cx, |input, cx| input.replace(range, &word, window, cx));
        }
    }

    /// Up and Down in the input box: an older or newer sent message.
    fn recall(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).content.clone();
        let recalled = if older {
            self.history.previous(&text)
        } else {
            self.history.next(&text)
        };
        if let Some(recalled) = recalled {
            self.cycle = None;
            self.input
                .update(cx, |input, cx| input.set_text(recalled, window, cx));
        }
    }

    /// Runs the command that `text` starts with, if it is the user's or built in
    /// (`execCommand`). Returns what is left to send.
    fn execute(&mut self, text: &str, cx: &mut Context<Self>) -> Option<String> {
        let text = &self.with_emojis(text);
        let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
        // A command of the user's goes before a built-in of the same name.
        let own = words
            .first()
            .is_some_and(|name| self.commands().defines(name));
        if !own && self.run_words(&words, cx) {
            return None;
        }
        let line = self.expanded(text);
        // The user's command may stand for a built-in.
        let line = if own { self.with_emojis(&line) } else { line };
        if own {
            let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
            if self.run_words(&words, cx) {
                return None;
            }
        }
        Some(line)
    }

    /// Runs `words` if they are a built-in command. Returns whether they are.
    fn run_words(&mut self, words: &[&str], cx: &mut Context<Self>) -> bool {
        if let Some(chat) = self.active_twitch() {
            return self.run_in_twitch(&chat, words, cx);
        }
        let builtin = match self.active_kick() {
            Some(slug) => {
                let words = kick_chat::words_on_kick(words, &slug);
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                builtins::run(&words, None)
            }
            None => builtins::run(words, None),
        };
        let Some(builtin) = builtin else {
            return false;
        };
        self.run_builtin(builtin, cx);
        true
    }

    fn run_builtin(&mut self, builtin: Builtin, cx: &mut Context<Self>) {
        match builtin {
            Builtin::Notice(text) => self.notice(&text, cx),
            Builtin::OpenUrl(url) => cx.open_url(&url),
            Builtin::OpenAddress { url, private } => match private {
                Some(private) => crate::links::open_as(&url, private, cx),
                None => crate::links::open(&url, cx),
            },
            Builtin::Copy(text) => crate::clipboard::write(cx, ClipboardItem::new_string(text)),
            Builtin::Streamlink(target) => self.open_streamlink(&target, cx),
            Builtin::PopupSplit => self.popup_split(cx),
            Builtin::PopupChannel(name) => {
                let split = change_channel::named_split(&name);
                self.popup_channel(split, cx);
            }
            Builtin::ClearMessages => match self.active_twitch() {
                Some(chat) => chat.channel().clear_messages(),
                None => self.view.update(cx, |view, cx| view.clear_messages(cx)),
            },
            Builtin::UserCard { user, channel } => {
                self.run_user_card(&user, channel.as_deref(), cx);
                if let Some(card) = &mut self.user_card {
                    card.typed = true;
                }
            }
            Builtin::Debug(name, words) => self.run_debug(name, &words, cx),
            Builtin::Nothing => {}
        }
    }

    /// `text` with the user's own command filled in, if it starts with one.
    fn expanded(&self, text: &str) -> String {
        self.with_variables(|variables| self.commands().run(text, &variables))
            .unwrap_or_else(|| text.to_owned())
    }

    /// Sends a line to the split's chat. Returns false if it could not be sent.
    fn say(&mut self, line: String, reply_to: Option<&str>, cx: &mut Context<Self>) -> bool {
        // a combined split without channels has nowhere to send to
        if self.acting_in.is_none() && self.split_pane().is_some_and(|pane| pane.source.is_multi())
        {
            return false;
        }
        if let Some(slug) = self.active_kick() {
            return self.say_on_kick(slug, &line, cx);
        }
        let Some(chat) = self.active_twitch() else {
            return self.typed.send(Command::Say(line)).is_ok();
        };
        // nothing can be sent to the other ones
        if let (Chat::Twitch(channel), Some(twitch)) = (chat, &self.twitch) {
            twitch.server.send_message(channel.name(), &line, reply_to);
        }
        true
    }

    /// Sends what is in the input box, and empties it unless `keep`.
    fn send(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.end_history_search(window, cx);
        // Line breaks are sent as spaces (`SplitInput::handleSendMessage`).
        let reply = self.reply().cloned();
        let text = self.input.read(cx).content.replace('\n', " ");
        let text = reply
            .as_ref()
            .map_or(text.as_str(), |reply| reply.body(&text));
        let text = text.to_owned();
        if text.is_empty() && reply.is_none() {
            return;
        }
        // Kept in the box if the chat thread is gone.
        let sent = match self.execute(&text, cx) {
            Some(line) => self.say(line, reply.as_ref().map(replies::Reply::id), cx),
            None => true,
        };
        if sent {
            self.history.add(&text);
            if !keep {
                self.input.update(cx, |input, cx| input.reset(window, cx));
            }
        }
    }
}

/// `formatTitle`: the channel, and for a live stream the parts chosen in the settings.
fn header_title(channel: &str, stream: &StreamFacts, parts: HeaderParts) -> String {
    let mut title = channel.to_owned();
    if !stream.is_live {
        return title;
    }
    title.push_str(&format!(" ({})", stream.state));
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chosen = [
        parts.uptime.then(|| stream.uptime.clone()),
        parts
            .viewers
            .then(|| chat_util::helpers::grouped(stream.viewers)),
        (parts.game && !stream.game.is_empty()).then(|| stream.game.clone()),
        (parts.title && !stream.title.is_empty()).then(|| words(&stream.title)),
    ];
    for part in chosen.into_iter().flatten() {
        title.push_str(" - ");
        title.push_str(&part);
    }
    title
}

/// An empty chat view with the window's settings.
fn styled_view(appearance: &Appearance, cx: &mut Context<BannerView>) -> BannerView {
    let mut view = BannerView::new(
        scrollback(),
        appearance.theme.clone(),
        Box::new(ImageSetSource),
    );
    view.set_fonts(appearance.fonts.clone(), appearance.scale);
    view.set_elements(appearance.elements.clone());
    view.set_scrolling(appearance.scrolling);
    view.set_flags(display::chat_flags(appearance));
    view.set_look(appearance.look, cx);
    view.set_clicks(display::chat_clicks(appearance));
    let hide = HideSettings {
        moderated: appearance.hide_deleted,
        moderation_actions: appearance.hide_moderation,
        ..HideSettings::default()
    };
    view.set_hide(hide, cx);
    view.set_pause(
        appearance.pause_on_hover,
        display::pause_modifiers(appearance),
    );
    view
}

/// How long the input box is lit after a message of the user (`backgroundColorAnimation`).
const PULSE_LENGTH: Duration = Duration::from_millis(500);

/// How much the input box is lit (`highlightEasingFunction`).
fn pulse_strength(along: f32) -> f32 {
    if along <= 0.1 {
        (10.0 * along).powi(3)
    } else {
        (10.0 / 9.0 * (1.0 - along)).powi(3)
    }
}

/// The chat's own view, and the window's ear on it.
fn chat_view(
    appearance: &Appearance,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (Entity<BannerView>, Subscription) {
    let view = cx.new(|cx| styled_view(appearance, cx));
    let events = cx.subscribe_in(
        &view,
        window,
        |this: &mut ChatWindow, view, event, window, cx| {
            this.select_view(view, window, cx);
            if *event == ViewEvent::Pressed && *view == this.view {
                let typing = this.input.read(cx).focus_handle.clone();
                window.focus(&typing, cx);
            }
            this.view_event(view, event, window, cx);
        },
    );
    (view, events)
}

/// The user's commands that are marked "In message menu".
fn menu_commands(rules: Arc<Rules>) -> MenuCommands {
    Box::new(move || {
        let commands = rules.commands.read();
        let commands = commands.unwrap_or_else(std::sync::PoisonError::into_inner);
        commands
            .list()
            .iter()
            .filter(|command| command.show_in_msg_context_menu)
            .cloned()
            .collect()
    })
}

/// Starts the chat thread and applies what it sends to the window.
fn session(
    emoji_set: String,
    account: Option<DggAccountData>,
    rules: Arc<Rules>,
    chat_shown: bool,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (UnboundedSender<Command>, Task<()>) {
    let (typed, typed_lines) = unbounded_channel();
    let (updates, mut received) = unbounded_channel();
    // the interaction tests never go online: they play the chat thread's part themselves
    if !cfg!(test) {
        connect(typed_lines, updates, emoji_set, account, rules, chat_shown);
    }
    let task = cx.spawn_in(window, async move |this, cx| {
        while let Some(update) = received.recv().await {
            let applied = update_from_task(&this, cx, |this, window, cx| {
                this.apply(update, window, cx);
            });
            if applied.is_none() {
                break;
            }
        }
    });
    (typed, task)
}

/// Updates a view from a task, in the window it was last drawn in. For the chat that may be a
/// popup that has just closed, so that it has none until it is drawn again; then it is the window
/// the task started in. `update_in` alone fails there, which would end the task for good.
/// `None` once the view or that window is gone.
fn update_from_task<V: 'static, R>(
    view: &gpui::WeakEntity<V>,
    cx: &mut gpui::AsyncWindowContext,
    update: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
) -> Option<R> {
    let mut update = Some(update);
    let drawn = view.update_in(cx, |view, window, cx| {
        update.take().map(|update| update(view, window, cx))
    });
    if let Ok(Some(done)) = drawn {
        return Some(done);
    }
    let update = update?;
    cx.update(|window, cx| view.update(cx, |view, cx| update(view, window, cx)))
        .ok()?
        .ok()
}

impl ChatWindow {
    /// The tabs, at the chosen edge, and what the selected one holds.
    fn notebook(&self, handles: bool, cx: &mut Context<Self>) -> Div {
        let position = self.appearance.tabs.position;
        let page = div()
            .debug_selector(|| "page".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.split_area(handles, cx));
        let tabs = self.part(parts::Part::Tabs, cx);
        let notebook = div().flex().flex_1().min_h_0();
        match position {
            TabPosition::Top => notebook.flex_col().child(tabs).child(page),
            TabPosition::Bottom => notebook.flex_col().child(page).child(tabs),
            TabPosition::Left => notebook.child(tabs).child(page),
            TabPosition::Right => notebook.child(page).child(tabs),
        }
    }
}

impl Render for ChatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.native_window = owned::owner_handle(window);
        self.main_bounds = Some(window.bounds());
        let before = self.current;
        self.enter(surfaces::MAIN);
        let content = self.window_content(self.own_bar, window, cx);
        self.enter(before);
        content
    }
}

impl ChatWindow {
    /// The current window below its title bar: tabs, splits and what is over them.
    fn window_content(
        &mut self,
        title_bar: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = self.current;
        self.window_active = owned::is_active(window);
        if !self.keep_parts(window) {
            crate::tooltip::window_drawn(window, cx);
        }
        self.clear_marks();
        self.sync_panes(window, cx);
        self.mark_left_tab(cx);
        self.place_focus(window, cx);
        let handles = resize::shows_handles(window.modifiers(), cx);
        self.moving_split &= cx.has_active_drag();
        // stays up while a split is being dragged, as those buttons are where it is dropped
        self.adding = resize::shows_add_buttons(window.modifiers(), cx) || self.moving_split;
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::window_key_down))
            .on_action(cx.listener(|this, _: &input::Copy, window, cx| {
                this.view
                    .update(cx, |view, cx| view.copy_selection(window, cx));
            }))
            // what is typed or clicked here acts on this window's tabs
            .capture_key_down(cx.listener(move |this, _: &KeyDownEvent, _, _| this.enter(id)))
            .capture_any_mouse_down(
                cx.listener(move |this, _: &gpui::MouseDownEvent, _, _| this.enter(id)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(self.color("splits.background"))
            .text_color(self.color("messages.textColors.regular"))
            .font_family(crate::fonts::drawing_family(crate::fonts::DEFAULT_FAMILY))
            .text_size(px(self
                .appearance
                .fonts
                .resolve(
                    chat_model::font_style::FontStyle::UiMedium,
                    self.appearance.scale,
                )
                .1))
            .line_height(px(18.0 * self.appearance.scale))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .children(title_bar.then(|| self.part(parts::Part::TitleBar, cx)))
            // GPUI 0.3 translates FileDrop into mouse movement only *after* updating
            // keyboard modality. Restore hover for a drop immediately after typing.
            .on_drag_move::<gpui::ExternalPaths>(|event, window, cx| {
                if window.last_input_was_keyboard() {
                    let movement = event.event.clone();
                    window.defer(cx, move |window, cx| {
                        if cx.has_active_drag() && window.last_input_was_keyboard() {
                            window.dispatch_event(gpui::PlatformInput::MouseMove(movement), cx);
                        }
                    });
                }
            })
            .child(self.notebook(handles, cx))
            .children(self.menu_layer(window, cx))
            .children(self.switcher_layer(cx))
            .children(self.resize_tracker(cx))
    }
}

/// `--safe-mode`: the settings button is shown whatever the settings say.
static SAFE_MODE: AtomicBool = AtomicBool::new(false);

/// The title of a window with tabs (`Window::onAccountSelected`).
fn window_title() -> String {
    let safe = if SAFE_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        " (safe mode)"
    } else {
        ""
    };
    app_core::version::full_version() + safe
}

/// Opens the chat window, connects to destiny.gg and returns when the application quits.
pub fn run_chat(start: Start, safe_mode: bool, is_installed: bool) {
    SAFE_MODE.store(safe_mode, std::sync::atomic::Ordering::Relaxed);
    notifications::IS_INSTALLED.store(is_installed, std::sync::atomic::Ordering::Relaxed);
    // src/RunGui.cpp::initSignalHandler: request normal shutdown so quit observers save.
    // Keep the registrations alive through the event loop, including recovery windows.
    #[cfg(unix)]
    let (_signals, mut shutdown) = {
        use platform::unix_signal::{SIGINT, SIGTERM, register};
        let (send, receive) = tokio::sync::mpsc::unbounded_channel();
        let listeners = [SIGINT, SIGTERM].map(|signal| {
            let send = send.clone();
            register(signal, move || {
                let _ = send.send(signal);
            })
        });
        (listeners, receive)
    };
    let application = gpui_platform::application().with_assets(Icons);
    application.run(move |cx: &mut App| {
        crate::fonts::configure_rendering(cx);
        cx.set_app_identity(platform::windows::APP_ID, "Dggerino");
        #[cfg(unix)]
        cx.spawn(async move |cx| {
            if let Some(signal) = shutdown.recv().await {
                tracing::info!(signal, "received signal, requesting application quit");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        input::bind(cx);
        match start {
            Start::Chat(saved) => restore::open_with_layout(saved, None, cx),
            Start::Recover(recovery) => restore::open(recovery, cx),
        }
        // `showLastCrashDialog` in src/RunGui.cpp
        if crate::crash::take_recovered() {
            crate::crash_dialog::open(cx);
        }
        cx.activate(true);
    });
    update::restart();
}

/// Opens the chat window, and then closes `replaced`: closing it first would leave no window,
/// which quits the application.
pub(crate) fn open_chat(saved: Option<Saved>, replaced: Option<AnyWindowHandle>, cx: &mut App) {
    let dark_system = is_dark(cx.window_appearance());
    let appearance = Appearance::load(saved.as_ref(), dark_system);
    let dismissed = saved.as_ref().map(dismissed_pin).unwrap_or_default();
    let accounts = saved.as_ref().map_or_else(AccountManager::new, |saved| {
        app_core::accounts::load(&saved.settings)
    });
    let theme_name = match saved
        .as_ref()
        .and_then(|saved| saved.settings.value("/appearance/theme/name"))
    {
        Some(serde_json::Value::String(name)) => name,
        _ => "Dark".to_owned(),
    };
    let kick_saved = kick_account::load(saved.as_ref().map(|saved| &saved.settings));
    // `DGG_LOGIN_KEY` goes before the saved account.
    let start_account = (std::env::var_os("DGG_LOGIN_KEY").is_none() && accounts.is_logged_in())
        .then(|| accounts.current().to_data());
    let flag = |path: &str, default: bool| {
        saved
            .as_ref()
            .and_then(|saved| saved.settings.value(path))
            .and_then(|value| value.as_bool())
            .unwrap_or(default)
    };
    for path in [crate::links::OPEN_PRIVATE, crate::links::SEARCH_PRIVATE] {
        crate::links::configure(path, flag(path, false));
    }
    let list = |path: &str| match saved.as_ref().and_then(|saved| saved.settings.value(path)) {
        Some(serde_json::Value::Array(entries)) => entries,
        _ => Vec::new(),
    };
    crate::images::set_moderation_buttons(moderation::buttons(&list(moderation::ACTIONS)));
    let notified = notifications::controller(list(pages::CHANNELS));
    // `/sound/backend`: "Null" plays nothing.
    let silent = saved
        .as_ref()
        .and_then(|saved| saved.settings.value("/sound/backend"))
        .is_some_and(|backend| backend.as_str() == Some("Null"));
    // read once, as the settings page says a change needs a restart
    let limit = |saved: u64| usize::try_from(saved.clamp(100, 100_000)).unwrap_or(1000);
    let _ = SCROLLBACK_LIMITS.set((limit(appearance.split_limit), limit(appearance.card_limit)));
    let completion = CompletionOptions {
        prefix_only: flag("/behaviour/autocompletion/prefixOnlyCompletion", true),
        smart: flag("/experiments/useSmartEmoteCompletion", false),
        colon_popup: flag("/behaviour/autocompletion/emoteCompletionWithColon", true),
        user_popup: flag("/behaviour/autocompletion/showUsernameCompletionMenu", true),
        ..CompletionOptions::default()
    };
    let rules = Arc::new(saved.as_ref().map(rules).unwrap_or_default());
    // also for a run without saved settings
    rules.set_streaming(appearance.streamer.mode, appearance.streamer.mute_mentions);
    let tabs = tabs::load(saved.as_ref());
    let popups = surfaces::saved_popups(saved.as_ref());
    let placement = geometry::saved(saved.as_ref());
    // `/cache/path`, or the `Cache` folder beside `Themes`.
    let cache_directory =
        saved
            .as_ref()
            .and_then(|saved| match saved.settings.value("/cache/path") {
                Some(serde_json::Value::String(path)) if !path.is_empty() => {
                    Some(PathBuf::from(path))
                }
                _ => saved.themes.parent().map(|root| root.join("Cache")),
            });
    let uploader = upload::State::new(saved.as_ref());
    let upload_settings = upload::settings(saved.as_ref());
    let mut spelling = spelling::State::new(saved.as_ref());
    let settings_file = saved.as_ref().and_then(|saved| saved.file.clone());
    let sounds = (!silent)
        .then(|| SoundPlayer::start(rules.keep_sound_open))
        .and_then(|player| {
            player
                .inspect_err(|error| tracing::warn!(%error, "could not start the sound thread"))
                .ok()
        });
    // Before the chat connects, so that no image is asked for without a loader.
    let dirty = Arc::new(AtomicBool::new(false));
    let clock = emotes::start(dirty.clone(), cache_directory.clone());
    let (bounds, display_id, out_of_bounds) = geometry::opening(placement, appearance.scale, cx);
    let is_restored = placement.is_some();
    // Opens the chat window with the given bounds, and then closes `replaced`. Split off
    // because gpui cannot move a window after it has opened: when the saved place is on no
    // display, the question that `WindowManager.cpp` asks before `window.show()` has to be
    // answered first.
    let open_window = move |bounds: WindowBounds, cx: &mut App| {
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(window_title().into()),
                // The window draws its own title bar.
                appears_transparent: cfg!(windows),
                ..Default::default()
            }),
            window_bounds: Some(bounds),
            display_id,
            // Linux finds the icon through the desktop file of this name.
            app_id: Some("com.chatterino.chatterino".to_owned()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            // i3 places its windows itself, and any other place is left to the desktop
            if is_restored && std::env::var_os("I3SOCK").is_none() {
                owned::place(window, bounds.get_bounds().origin, owned::Corner::Content);
            }
            if appearance.always_on_top {
                topmost::set_on_top(window, true, cx);
            }
            let style = input_style(&appearance);
            let input = input::new(
                "",
                "Send a message",
                "Chat message",
                chat_input_style(&appearance),
                cx,
            );
            input.update(cx, |input, _| input.set_chat_draft());
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            cx.new(|cx| {
                // The other windows must not keep the application running.
                let chat = cx.weak_entity();
                window.on_window_should_close(cx, move |_, cx| {
                    // here, as the window may be gone when the quit observers run
                    let _ = chat.update(cx, |this: &mut ChatWindow, _| this.save_layout());
                    cx.quit();
                    true
                });
                // for quitting by other means
                cx.on_app_quit(|this: &mut ChatWindow, _| {
                    this.save_layout();
                    std::future::ready(())
                })
                .detach();
                cx.observe_window_bounds(window, |this: &mut ChatWindow, window, cx| {
                    this.in_window(surfaces::MAIN, |this| this.placement_changed(window, cx));
                })
                .detach();
                cx.observe_window_activation(window, |this: &mut ChatWindow, window, cx| {
                    if window.is_window_active() {
                        this.enter(surfaces::MAIN);
                        this.leave_thread();
                    } else {
                        this.mark_last_read(surfaces::MAIN, cx);
                        this.in_window(surfaces::MAIN, |this| this.close_menus_later(cx));
                    }
                })
                .detach();
                cx.observe_self(|this: &mut ChatWindow, _| this.parts_changed())
                    .detach();
                // stands in until the first split has its own
                let (view, _) = chat_view(&appearance, window, cx);
                let pin_view = cx.new(|_| {
                    let mut view = banner_view(&appearance, 1.0);
                    view.set_emote_height(PIN_EMOTE_HEIGHT);
                    view
                });
                cx.observe_window_appearance(window, ChatWindow::system_appearance_changed)
                    .detach();
                let emoji_set = appearance.emoji_set.clone();
                let chats: usize = std::iter::once(&tabs)
                    .chain(popups.iter().map(|popup| &popup.tabs))
                    .map(tabs::count_chats)
                    .sum();
                let chat_shown = chats > 0;
                let (typed, updates) = session(
                    emoji_set,
                    start_account,
                    rules.clone(),
                    chat_shown,
                    window,
                    cx,
                );
                let (twitch, twitch_updates) = twitch::start(
                    saved.as_ref(),
                    rules.clone(),
                    &appearance.emoji_set,
                    cache_directory.clone(),
                    window,
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let mut wait = Duration::from_millis(FRAME_LENGTH_MS);
                    loop {
                        cx.background_executor().timer(wait).await;
                        let next = update_from_task(&this, cx, ChatWindow::timer_tick);
                        let Some(next) = next else {
                            break;
                        };
                        wait = next;
                    }
                })
                .detach();
                let (search_view, search_events) = chat_view(&appearance, window, cx);
                // results must not be held back by a pointer over them
                search_view.update(cx, |view, _| {
                    view.set_pause(0.0, None);
                    view.set_menu_commands(menu_commands(rules.clone()));
                    view.offer_go_to();
                });
                let (card_view, card_events) = chat_view(&appearance, window, cx);
                card_view.update(cx, |view, cx| {
                    view.set_pause(0.0, None);
                    view.set_menu_commands(menu_commands(rules.clone()));
                    view.set_limit(card_scrollback(), cx);
                    view.offer_go_to();
                });
                let note_input = input::new("", "Notes", "Notes", style, cx);
                note_input.update(cx, |input, _| input.set_multiline());
                let search_input = input::new("", "Type to search", "Search messages", style, cx);
                cx.observe(&search_input, |this: &mut ChatWindow, input, cx| {
                    let text = input.read(cx).content.to_string();
                    if text != this.search_query {
                        this.search_query = text;
                        this.fill_search(cx);
                    }
                })
                .detach();
                let (emote_view, emote_events) = lists::list_view(&appearance, window, cx);
                let [emote_search, user_search, embeds_search, settings_search] = [
                    "Search all emotes...",
                    "Search User...",
                    "Search embeds",
                    if cfg!(target_os = "macos") {
                        "Find in settings... (⌘F)"
                    } else {
                        "Find in settings... (Ctrl+F)"
                    },
                ]
                .map(|hint| input::new("", hint, hint, style, cx));
                embeds_search.update(cx, |input, cx| {
                    input.set_style(embeds_input_style(&appearance), cx);
                });
                let followed = followed::FollowedView::new(&appearance, cx);
                let own = list_input_styles(&appearance);
                for (input, style) in [&emote_search, &user_search].into_iter().zip(own) {
                    input.update(cx, |input, cx| input.set_style(style, cx));
                }
                search_input.update(cx, |input, cx| input.set_style(own[0], cx));
                // The inputs also notify to blink, so compare the text.
                cx.observe(&emote_search, |this: &mut ChatWindow, input, cx| {
                    let text = input.read(cx).content.to_string();
                    if text != this.emote_query {
                        this.emote_query = text;
                        this.fill_emotes(cx);
                    }
                })
                .detach();
                cx.observe(&user_search, |this: &mut ChatWindow, input, cx| {
                    let text = input.read(cx).content.to_string();
                    if text != this.user_query {
                        this.user_query = text;
                        this.fill_users(cx);
                    }
                })
                .detach();
                cx.observe(&embeds_search, |this: &mut ChatWindow, input, cx| {
                    let text = input.read(cx).content.to_string();
                    if text != this.embeds_query {
                        this.embeds_query = text;
                        // the rows under an open menu have moved
                        this.embed_menu = None;
                        cx.notify();
                    }
                })
                .detach();
                cx.observe(&settings_search, |this: &mut ChatWindow, input, cx| {
                    let text = input.read(cx).content.to_string();
                    if text != this.settings_query {
                        this.settings_query = text;
                        cx.notify();
                    }
                })
                .detach();
                let history_search =
                    surfaces::history_search_box(surfaces::MAIN, &appearance, window, cx);
                let dark = settings_input_style();
                settings_search.update(cx, |input, cx| input.set_style(dark, cx));
                let cell_input = input::new("", "", "Table cell", dark, cx);
                cx.observe(&cell_input, |this: &mut ChatWindow, _, cx| {
                    this.cell_changed(cx)
                })
                .detach();
                let zoom_input = input::new("", "", "Zoom", dark, cx);
                cx.observe(&zoom_input, |this: &mut ChatWindow, input, cx| {
                    // also told of the cursor blinking
                    let text = input.read(cx).content.to_string();
                    if text != this.zoom_text {
                        this.zoom_text = text;
                        let scale = settings::parse_zoom_text(&this.zoom_text);
                        this.set_zoom(scale, cx);
                    }
                })
                .detach();
                spelling.refresh(cx);
                ChatWindow {
                    uploader,
                    spelling,
                    appearance,
                    streaming: false,
                    shown_tabs: HashMap::new(),
                    settings_file,
                    update_state: None,
                    cache_directory,
                    tabs,
                    closed_splits: ClosedSplits::default(),
                    adding: false,
                    moving_split: false,
                    drawn_split: std::cell::Cell::new(0),
                    plus_split: std::cell::Cell::new(0),
                    marks: HashMap::new(),
                    tab_wheel_delta: 0.0,
                    placement: None,
                    emote_place: None,
                    placement_save: None,
                    selections: HashMap::new(),
                    resizing: None,
                    cells: resize::Cells::default(),
                    focus: cx.focus_handle(),
                    rules,
                    sounds,
                    names: None,
                    names_for: (String::new(), 0),
                    cycle: None,
                    completion,
                    history: InputHistory::default(),
                    history_search,
                    switcher: None,
                    tabs_hidden: false,
                    own_bar: cfg!(windows),
                    settings_wanted: None,
                    native_window: None,
                    main_bounds: None,
                    menu_windows: Vec::new(),
                    menu_asked: std::cell::Cell::new(None),
                    menu_native_ok: true,
                    account_tab: account_menu::AccountTab::default(),
                    searching: None,
                    view,
                    panes: HashMap::new(),
                    backlog: VecDeque::new(),
                    input,
                    typed,
                    chat_shown,
                    chats,
                    stream: DggStreamInfo::default(),
                    embeds: None,
                    embeds_search,
                    embeds_query: String::new(),
                    embed_menu: None,
                    followed,
                    streamlink: streamlink::StreamlinkDialogs::default(),
                    wait_tick: (Instant::now(), false),
                    theme_reload: None,
                    embeds_view: EmbedsView::default(),
                    header_thumbnail: stream_tip::HeaderThumbnail::default(),
                    main: window.window_handle(),
                    emote_view,
                    user_list: lists::UserList::default(),
                    chatter_lists: 0,
                    emote_chat: None,
                    header_bottom: Default::default(),
                    _list_events: [emote_events, search_events, card_events],
                    card_view,
                    search_view,
                    search_input,
                    search_query: String::new(),
                    search_sources: Vec::new(),
                    search_everywhere: false,
                    filter_pick: None,
                    emotes: Vec::new(),
                    emotes_of: None,
                    emojis: None,
                    users: Vec::new(),
                    user_card: None,
                    cards: 0,
                    acting_in: None,
                    card_images: Default::default(),
                    note_input,
                    card_pinned: false,
                    emote_tab: EmoteTab::Subs,
                    emote_search,
                    emote_query: String::new(),
                    user_search,
                    user_query: String::new(),
                    settings_search,
                    settings_query: String::new(),
                    settings_scroll: ScrollHandle::new(),
                    table_scroll: ScrollHandle::new(),
                    table_drag: Default::default(),
                    cell_input,
                    cell: None,
                    tables: upload_settings,
                    table_row: None,
                    settings_tab: 0,
                    settings_page: Page::General,
                    dropdown: None,
                    dropdown_hover: None,
                    start_with_windows: false,
                    settings_drag: Default::default(),
                    zoom_input,
                    zoom_text: String::new(),
                    zoom_focused: false,
                    zoom_scroll: ScrollHandle::new(),
                    zoom_drag: Default::default(),
                    zoom_arrow: Default::default(),
                    unscaled: Default::default(),
                    before: None,
                    dialogs: dialogs::Dialogs::new(cx),
                    login: login::Login::new(cx),
                    highlight_editor: highlights::HighlightEditor::new(cx),
                    hotkey_editor: editors::HotkeyEditor::new(cx),
                    filter_creator: editors::FilterCreator::new(cx),
                    rename: tabs::Rename::new(cx),
                    mode_question: moderation::ModeQuestion::new(cx),
                    notifications: notified,
                    _live_checks: notifications::start(cx),
                    channel_dialog: change_channel::ChannelDialog::new(cx),
                    kick: kick_chat::KickChats::default(),
                    kick_accounts: kick_account::KickAccounts::new(kick_saved, cx),
                    header_hovered: None,
                    timeouts: editors::TimeoutButtons::new(cx),
                    current: surfaces::MAIN,
                    revision: 0,
                    built: HashMap::new(),
                    parts_kept: false,
                    parts: Default::default(),
                    parked: Vec::new(),
                    unopened: popups,
                    popups: Vec::new(),
                    threads: Vec::new(),
                    unopened_threads: Vec::new(),
                    overlays: Vec::new(),
                    last_overlay: 0,
                    accounts,
                    twitch,
                    expired_login: None,
                    _twitch_updates: twitch_updates,
                    user_name: "anonymous".to_owned(),
                    theme_name,
                    menu: None,
                    _updates: updates,
                    clock,
                    dirty,
                    cleaned: Instant::now(),
                    framed: None,
                    connection: Connection::Connecting,
                    perf: Perf::from_env(),
                    pin: None,
                    dismissed_pin: dismissed,
                    window_active: false,
                    pin_closed: false,
                    pin_view,
                    poll: PollState::default(),
                    poll_option: String::new(),
                    poll_views: Vec::new(),
                }
            })
        });
        cx.spawn(async move |cx| match opened.await {
            Ok(chat) => {
                // Fails only if the window was closed at once.
                let _ = chat.update(cx, |chat, _, cx| {
                    chat.restore_popups(cx);
                    // the Kick splits of the saved layout
                    chat.sync_kick(cx);
                    chat.check_for_updates(None, cx);
                });
                if let Some(replaced) = replaced {
                    // Fails only if it is closed already.
                    let _ = replaced.update(cx, |_, window, _| window.remove_window());
                }
            }
            Err(error) => {
                tracing::error!(%error, "could not open the chat window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    };

    if let Some(kept) = out_of_bounds {
        // `WindowManager.cpp`: "Some windows were detected out of bounds. Should they be
        // moved into bounds?" Only Yes moves the window into bounds; No, Escape or closing
        // the question keeps the saved place. While the question may be the only window,
        // closing it must not quit the application.
        cx.set_quit_mode(QuitMode::Explicit);
        let answer = confirm::ask_startup(
            "Windows out of bounds",
            "Some windows were detected out of bounds. Should they be moved into bounds?",
            ["Yes", "No"],
            cx,
        );
        cx.spawn(async move |cx| {
            let bounds = if matches!(answer.await, Ok(0)) {
                bounds
            } else {
                geometry::kept_bounds(kept)
            };
            cx.update(move |cx| {
                cx.set_quit_mode(QuitMode::Default);
                open_window(bounds, cx);
            });
        })
        .detach();
        return;
    }
    open_window(bounds, cx);
}

#[cfg(test)]
mod connection_tests {
    use super::{Connection, connection_now, reconnecting};

    #[test]
    fn a_reconnect_faster_than_the_check_is_still_reported() {
        let (updates, mut window) = tokio::sync::mpsc::unbounded_channel();
        let shown = reconnecting(&updates);
        assert!(window.try_recv().is_ok());
        // open again at the first check after it: a change, so the window hears of it
        let now = connection_now(true, false, shown);
        assert_eq!(now, Connection::Connected);
        assert_ne!(now, shown);
    }
}
