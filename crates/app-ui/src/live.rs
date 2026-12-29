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
//! that text in made-up messages instead (see `live/stress.rs`). The figures are logged too.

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
mod dialogs;
mod display;
mod editors;
mod embeds;
mod filters;
mod general_rows;
mod general_tips;
mod geometry;
mod highlights;
mod history_search;
mod hotkeys;
mod lists;
mod login;
mod menus;
mod pages;
mod panes;
mod popup;
mod reply;
mod resize;
mod ripple;
mod search;
mod settings;
mod spelling;
mod splits;
mod stream_tip;
mod stress;
mod surfaces;
mod switcher;
mod tab_look;
mod tables;
mod tabs;
mod twitch_chats;
#[cfg(test)]
mod ui_tests;
mod update;
mod upload;
mod user_card;

pub(crate) use tabs::LAYOUT_FILE;

use complete::{NameList, Names};
use embeds::{EmbedMenu, EmbedsView};
use history_search::HistorySearch;
use lists::EmoteTab;
use menus::MenuKind;
use popup::PopupKind;
use settings::{Page, Snapshot};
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
};
use dgg::{
    AccountManager, DggAccount, DggAccountData, DggChatHost, DggChatServer, DggLiveEmbed, DggPin,
    DggPoll, DggProfile, DggStreamInfo, DggUser, VERIFY_TIMEOUT,
    builder::chat::{ChatHost, Highlight, HighlightAlert, HighlightArgs},
    channel::DggChannelEvent,
    socket::DggWebSocketConfig,
    verify_login_key,
};
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, ClickEvent, ClipboardItem, Context, Div, Entity, FocusHandle, FontWeight,
    KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, QuitMode, ScrollHandle,
    Stateful, Subscription, Task, TitlebarOptions, Window, WindowAppearance, WindowBounds,
    WindowHandle, WindowOptions, div, px, relative, rgb, svg,
};
use platform::sound::SoundPlayer;
use tokio::sync::{
    broadcast::error::RecvError,
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
};
use twitch_chat::accounts::AccountManager as TwitchAccounts;

use crate::{
    appearance::{Appearance, HeaderParts, Saved},
    channel_view::{ChannelView, MenuCommands, MessageCommand, ViewEvent, color},
    emotes::{self, Factory},
    fonts::PX_PER_POINT,
    icons::Icons,
    images::{ImageSetSource, RenderCache},
    input, owned,
    poll_banner::{self, PollState, all_votes, votes_text},
    restore::{self, Start},
    saved::{Rules, dismissed_pin, rules, save_dismissed_pin},
    topmost,
    twitch::{self, TwitchChats, TwitchUpdate},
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
    /// What a Twitch channel tells; the channel's name is empty for news of no channel.
    Twitch(String, TwitchUpdate),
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

/// What the window asks of the chat thread.
enum Command {
    /// What chat knows of this user, for the user card.
    UserCard(String),
    /// An image POST, with a reply for the originating input box.
    Upload(Box<upload::Request>),
    /// A line from the input box.
    Say(String),
    /// The Twitch channels that splits show now.
    TwitchShow(Vec<String>),
    /// A line from the input box of a Twitch split: a command or a message.
    TwitchSay {
        channel: String,
        line: String,
    },
    /// Send back the emotes of a Twitch channel for the emote list.
    TwitchEmotes(String),
    /// [`Command::Names`] for a Twitch channel.
    TwitchNames {
        channel: String,
        kind: NameKind,
    },
    /// [`Command::Complete`] for a Twitch channel.
    TwitchComplete {
        channel: String,
        text: String,
        cursor: usize,
    },
    /// The Twitch accounts changed; `/accounts` as it is saved.
    TwitchAccounts(serde_json::Value),
    /// [`Command::TwitchSay`], in answer to a message.
    TwitchReply {
        channel: String,
        line: String,
        id: String,
    },
    /// Send this to a Twitch chat, as it is.
    TwitchSend {
        channel: String,
        line: String,
    },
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
fn local_time(timestamp_ms: i64) -> TimeOfDay {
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
    twitch: twitch::Setup,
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
    let mut twitch = TwitchChats::new(
        twitch,
        network.clone(),
        rules.clone(),
        updates.clone(),
        Update::Twitch,
    );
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
                    Some(Command::Reconnect) => server.channel().reconnect(),
                    Some(Command::Say(line)) if line.trim() == "/reconnect" => {
                        server.channel().reconnect();
                    }
                    Some(Command::Say(line)) => server.channel().send_message(&line),
                    Some(Command::TwitchShow(names)) => twitch.show(&names),
                    Some(Command::TwitchAccounts(accounts)) => twitch.set_accounts(accounts),
                    Some(Command::TwitchReply { channel, line, id }) => {
                        twitch.reply(&channel, &line, &id);
                    }
                    Some(Command::TwitchEmotes(channel)) => {
                        let (emotes, access) = twitch
                            .emotes(&channel)
                            .into_iter()
                            .map(|(name, emote, own)| {
                                // the list's first page is for what not everybody has
                                let access = if own {
                                    dgg::EmoteAccess::Tier(1)
                                } else {
                                    dgg::EmoteAccess::Everyone
                                };
                                ((name, emote), access)
                            })
                            .unzip();
                        let _ = updates.send(Update::Emotes(emotes, access));
                    }
                    Some(Command::TwitchNames { channel, kind }) => {
                        let names: Names = match kind {
                            NameKind::Emote => twitch
                                .emotes(&channel)
                                .into_iter()
                                .map(|(name, emote, _)| (name, Some(emote)))
                                .collect(),
                            NameKind::User => {
                                let mut nicks = twitch.nicks(&channel);
                                nicks.sort_by_cached_key(|nick| nick.to_lowercase());
                                nicks.into_iter().map(|nick| (nick, None)).collect()
                            }
                        };
                        let _ = updates.send(Update::Names(kind, names));
                    }
                    Some(Command::TwitchComplete { channel, text, cursor }) => {
                        let emotes = twitch.emotes(&channel).into_iter();
                        let _ = updates.send(Update::Completion {
                            text,
                            cursor,
                            emotes: emotes.map(|(name, ..)| name).collect(),
                            nicks: twitch.nicks(&channel),
                        });
                    }
                    Some(Command::TwitchSay { channel, line }) => twitch.say(&channel, &line),
                    Some(Command::TwitchSend { channel, line }) => twitch.send(&channel, &line),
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
                                .map(|(name, emote)| (name, Some(emote)))
                                .collect(),
                            NameKind::User => {
                                let mut nicks = server.channel().nicks();
                                nicks.sort_by_cached_key(|nick| nick.to_lowercase());
                                nicks.into_iter().map(|nick| (nick, None)).collect()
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
    if let Some((socket, live_socket)) = sockets {
        socket.stop();
        live_socket.stop();
    }
}

fn connect(
    typed: UnboundedReceiver<Command>,
    updates: UnboundedSender<Update>,
    emoji_set: String,
    account: Option<DggAccountData>,
    rules: Arc<Rules>,
    chat_shown: bool,
    twitch: twitch::Setup,
) {
    std::thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => {
                runtime.block_on(serve(
                    typed, updates, emoji_set, account, rules, chat_shown, twitch,
                ));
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
        scale: appearance.scale,
        size: 14.0 * appearance.scale,
        limit: None,
    }
}

/// The search boxes of the emote menu and of the chatter list, in the font of the interface. The
/// first is a plain `QLineEdit`, dark like those of the settings unless the theme is light.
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
    input::InputStyle {
        // only "Highlight" does anything here; "Prevent" is for Twitch chats in C++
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
    /// What is known of the Twitch channels that splits show.
    twitch: HashMap<String, twitch_chats::Shown>,
    /// The channels the chat thread was last told of.
    twitch_told: Vec<String>,
    /// The Twitch accounts.
    twitch_accounts: TwitchAccounts,
    /// The window's tabs.
    tabs: Notebook<TabDescriptor>,
    closed_splits: ClosedSplits,
    /// Where the window was last seen to be; `None` until it moves or is resized.
    placement: Option<geometry::Placement>,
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
    /// Sorting, selection, pictures and connection state of the embeds window.
    embeds_view: EmbedsView,
    header_thumbnail: stream_tip::HeaderThumbnail,
    /// The chat's window, where account changes have to happen.
    main: AnyWindowHandle,
    emote_view: Entity<BannerView>,
    user_list: lists::UserList,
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
    /// Loaded when first needed.
    emojis: Option<std::rc::Rc<chat_images::emoji::Emojis>>,
    users: Vec<DggUser>,
    /// Who the user card shows.
    user_card: Option<user_card::UserCard>,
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
    /// The "Change channel" dialog.
    channel: change_channel::Dialog,
    /// The split header under the pointer, which shows the stream's tooltip.
    header_hovered: Option<gpui::EntityId>,
    timeouts: editors::TimeoutButtons,
    /// Which window the fields below belong to for now (see `surfaces`).
    current: u64,
    /// The state of the other chat windows.
    parked: Vec<surfaces::Surface>,
    /// Popup chat windows that have not been drawn yet.
    unopened: Vec<surfaces::Unopened>,
    /// The other windows. No handle yet while one is opening.
    popups: Vec<(PopupKind, Option<WindowHandle<popup::Popup>>)>,
    accounts: AccountManager,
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
        for input in [&self.search_input, &self.note_input] {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        self.embeds_search.update(cx, |input, cx| {
            input.set_style(embeds_input_style(&self.appearance), cx);
        });
        // each window has its own history search box
        let parked = self.parked.iter().map(|surface| &surface.history_search);
        for input in std::iter::once(&self.history_search).chain(parked) {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        let [emotes, users] = list_input_styles(&self.appearance);
        self.emote_search
            .update(cx, |input, cx| input.set_style(emotes, cx));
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
        let setup = self.twitch_setup();
        (self.typed, self._updates) =
            session(emoji_set, Some(account), rules, shown, setup, window, cx);
        self.forget_twitch(cx);
        self.login.interrupted();
        self.forget_chat(cx);
    }

    /// Whether a split of any window shows the chat.
    fn any_window_shows_chat(&self) -> bool {
        self.count_chats() > 0
    }

    /// How many splits of all windows show the chat.
    fn count_chats(&self) -> usize {
        let parked = self.parked.iter().map(|surface| &surface.tabs);
        let unopened = self.unopened.iter().map(|popup| &popup.tabs);
        std::iter::once(&self.tabs)
            .chain(parked)
            .chain(unopened)
            .map(tabs::count_chats)
            .sum()
    }

    /// Has the chat connected while a split shows it, and only then. For after the splits change.
    fn update_chat_shown(&mut self) {
        self.send_twitch_channels();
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
                self.mark_tabs(None, &message, cx);
                self.push_message(message, cx);
            }
            Update::Replace {
                previous,
                replacement,
            } => self.replace_message(&previous, replacement, cx),
            Update::Alert(alert) => {
                let channel = dgg::channel::DggChannel::<ImagePtr, ImageSet>::channel_name();
                self.alert(channel, &alert, window, cx);
            }
            Update::Twitch(channel, update) => self.apply_twitch(&channel, update, window, cx),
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
                self.embeds_view.thumbnail_arrived(&url, data);
                cx.notify();
            }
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
                if self.popup_open(list, cx) {
                    // fails only if the chat thread is gone
                    let _ = self.typed.send(Command::List(PanelKind::Viewers));
                }
            }
            Update::Users(users) => {
                self.users = users;
                self.fill_users(cx);
            }
            Update::Account(name) => {
                for input in self.chat_inputs() {
                    let hint = panes::placeholder(&name);
                    input.update(cx, |input, cx| input.set_placeholder(hint, cx));
                }
                self.user_name = name;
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

    /// One step of the animation clock.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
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
                } else if view.needs_paint(animate) {
                    cx.notify();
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
                if view.read(cx).needs_paint(animate) {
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
            "{:.0} msg/s · {:.0} paints/s · {average:.1} ms average · {:.1} ms slowest · \
             {} over 16.7 ms · {} animated",
            f64::from(perf.received) / seconds,
            f64::from(stats.frames) / seconds,
            stats.slowest.as_secs_f64() * 1000.0,
            stats.slow,
            stats.animated,
        );
        tracing::info!(target: "perf", "{}", perf.report);
        perf.received = 0;
        perf.since = now;
        cx.notify();
    }

    fn view_event(&mut self, event: &ViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // only a split's own chat takes it, where it subscribes
            ViewEvent::Pressed => {}
            ViewEvent::Insert(text) => {
                let focus = self.input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.input
                    .update(cx, |input, cx| input.insert(text, window, cx));
            }
            ViewEvent::Reconnect => self.request_reconnect(cx),
            ViewEvent::UserCard(nick) => self.open_user_card(nick, cx),
            ViewEvent::MessageCommand(run) => self.run_message_command(run, cx),
            ViewEvent::Favourite(link, add) => self.set_favourite(link, *add, cx),
            ViewEvent::GoToMessage(key) => self.go_to_message(*key, window, cx),
            ViewEvent::Reply(target) => self.set_reply(Some(target.clone()), window, cx),
        }
    }

    /// A command chosen in the menu of a message (`addCommandExecutionContextMenuItems`): its
    /// words are its name and then the text, and what it gives is sent.
    fn run_message_command(&mut self, run: &MessageCommand, cx: &mut Context<Self>) {
        let value = {
            let account = self.accounts.current();
            let input = self.input.read(cx).content.clone();
            let line = format!("{} {}", run.command.name, run.text);
            // Empty words are kept, as in the C++.
            let words: Vec<&str> = line.split(' ').collect();
            let variables = Variables {
                channel: "destiny.gg",
                my_name: (!account.is_anonymous()).then(|| account.username()),
                user_name: Some(&run.user_name),
                message_id: Some(&run.message_id),
                message_text: Some(&run.message_text),
                context: &[("element.copytext", &run.element_copy_text)],
                input_text: Some(&input),
                ..Default::default()
            };
            self.commands()
                .expand(&words, &run.command.func, &variables)
        };
        if let Some(line) = self.execute(&value, cx)
            && !line.is_empty()
            && self.typed.send(Command::Say(line)).is_err()
        {
            tracing::warn!("could not send the command: the chat thread is gone");
        }
    }

    fn reconnect(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.request_reconnect(cx);
    }

    fn request_reconnect(&mut self, cx: &mut Context<Self>) {
        // Fails only if the chat thread is gone.
        if self.typed.send(Command::Reconnect).is_ok() {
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

    /// A line in the chat from the window itself.
    fn notice(&mut self, text: &str, cx: &mut Context<Self>) {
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
        let command = match self.selected_twitch() {
            Some(channel) if kind == PanelKind::Emotes => Command::TwitchEmotes(channel),
            _ => Command::List(kind),
        };
        // Fails only if the chat thread is gone.
        let _ = self.typed.send(command);
        if kind == PanelKind::Emotes && !self.popup_open(PopupKind::List(kind), cx) {
            self.reset_emotes(cx);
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
    fn stream_tip(&self) -> stream_tip::StreamTip {
        stream_tip::StreamTip {
            stream: self.stream.clone(),
            size: self.appearance.stream_thumbnails,
            picture: self.header_thumbnail.image(),
            hide_counts: self.streaming && self.appearance.streamer.hide_viewers,
        }
    }

    /// The bar with the stream's state and the buttons.
    fn header(
        &self,
        selected: bool,
        filtered: bool,
        key: gpui::EntityId,
        twitch: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tint = self.icon_tint();
        let mut title = match twitch {
            Some(channel) => self.twitch_title(channel),
            None => header_title(&self.stream, self.appearance.header),
        };
        if filtered {
            title.push_str(" - filtered");
        }
        let dgg = twitch.is_none();
        let pin = self.pin.as_ref().filter(|_| dgg).map(|_| {
            let tint = if self.pin_closed {
                tint
            } else {
                self.color("accent")
            };
            self.sized_icon_button(
                "toggle-pin",
                "buttons/pinnedMessage-chat.svg",
                "Pinned message",
                tint,
                18.0,
            )
            .p(self.scaled(2.0))
        });
        let viewers = self
            .sized_icon_button(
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
            .p(self.scaled(1.0));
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
            .children(pin.map(|pin| {
                self.header_button("header-pin", pin, (2.0, 2.0), 2.0)
                    .on_click(cx.listener(Self::toggle_pin))
            }))
            .children(dgg.then(|| {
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
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.add_split(window, cx);
            }));
        // centred under the header, as `SplitHeader::enterEvent` places it
        let tip = (dgg && self.header_hovered == Some(key)).then(|| {
            let tip = self.stream_tip();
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
            .child(add)
    }

    /// A split's input box with the emote and send buttons.
    fn input_row(&self, pane: &panes::Pane, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = self.searching.as_ref().filter(|_| pane.input == self.input);
        let emote_view = pane.view.clone();
        let emote_input = pane.input.clone();
        let emotes = self
            .sized_icon_button(
                "emotes",
                self.themed_icon("buttons/emote.svg", "buttons/emoteDark.svg"),
                "Emotes",
                if self.appearance.theme.is_light() {
                    self.icon_tint()
                } else {
                    rgb(0xff_ff_ff)
                },
                12.0,
            )
            .relative()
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
            .text_color(self.color("messages.textColors.link"))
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
                    this.activate(menu_view.clone(), menu_input.clone(), window, cx);
                    this.prepare_suggestions(event.position, cx);
                    let mut can = this.input.read(cx).editable();
                    can.paste = cx.read_from_clipboard().is_some_and(|item| {
                        item.text().is_some()
                            || (this.upload_enabled() && upload::clipboard(item).is_some())
                    });
                    this.open_menu(menus::MenuKind::Input(can), event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .pl(self.scaled(4.0))
            .pr(self.scaled(3.0))
            .pt(self.scaled(3.0))
            .pb(self.scaled(13.0))
            .min_h(self.scaled(37.0))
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
                    .children(counter)
                    .child(emotes),
            );
        // A hidden box stays in the window, without height, so that typing still reaches it.
        div()
            .flex_none()
            .when(hidden, |frame| frame.h(px(0.0)).overflow_hidden())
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
        let under = if self.appearance.theme.is_light() {
            self.color("splits.messageSeperator")
        } else {
            rgb(0x28_28_28)
        };
        let tip_background = self.color("splits.background");
        let tip_foreground = self.color("messages.textColors.regular");
        let content = div()
            .flex()
            .flex_col()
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
                    .child(
                        div()
                            .id("dismiss-pin")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(self.scaled(28.0))
                            .cursor_pointer()
                            // drawn, as text would get coloured fringes
                            .child(cross(
                                self.scaled(9.0),
                                self.color("messages.textColors.regular"),
                            ))
                            .tooltip(move |_, cx| {
                                cx.new(|_| Tip {
                                    text: "Hide the pinned message".into(),
                                    background: tip_background,
                                    foreground: tip_foreground,
                                })
                                .into()
                            })
                            .on_click(cx.listener(Self::dismiss_pin)),
                    ),
            )
            .child(banner_text(&self.pin_view, cx))
            .when(self.appearance.timestamps, |content| {
                content.child(
                    div()
                        .pt(self.scaled(1.0))
                        .text_size(self.scaled(12.0))
                        .text_color(rgb(0xad_ad_b8))
                        .child(footer),
                )
            });
        // the two lines have different colours, so only one can be a border
        Some(
            div()
                .border_t_1()
                .border_color(self.color("splits.header.border"))
                .bg(self.color("splits.header.background"))
                .child(content)
                .child(div().h(px(1.0)).bg(under)),
        )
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

    /// Tab in the input box: the next candidate, or else asks the chat thread for names.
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
                // Fails only if the chat thread is gone.
                let command = match self.selected_twitch() {
                    Some(channel) => Command::TwitchComplete {
                        channel,
                        text,
                        cursor,
                    },
                    None => Command::Complete { text, cursor },
                };
                let _ = self.typed.send(command);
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
        if !own && let Some(builtin) = builtins::run(&words, None) {
            self.run_builtin(builtin, cx);
            return None;
        }
        let line = self.expanded(text);
        // The user's command may stand for a built-in.
        let line = if own { self.with_emojis(&line) } else { line };
        if own {
            let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
            if let Some(builtin) = builtins::run(&words, None) {
                self.run_builtin(builtin, cx);
                return None;
            }
        }
        Some(line)
    }

    fn run_builtin(&mut self, builtin: Builtin, cx: &mut Context<Self>) {
        match builtin {
            Builtin::Notice(text) => self.notice(&text, cx),
            Builtin::Streamlink(target) => {
                let target = target.strip_prefix(['#', '@']).unwrap_or(&target);
                let target = target.strip_suffix(',').unwrap_or(target);
                let url = if chat_util::link_parser::parse(target).is_some() {
                    target.to_owned()
                } else {
                    format!("https://www.twitch.tv/{target}")
                };
                if let Ok(url) = url::Url::parse(&url) {
                    self.open_streamlink(&url, cx);
                }
            }
            Builtin::OpenUrl(url) => cx.open_url(&url),
            Builtin::OpenAddress { url, private } => match private {
                Some(private) => crate::links::open_as(&url, private, cx),
                None => crate::links::open(&url, cx),
            },
            Builtin::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Builtin::PopupSplit => self.popup_split(cx),
            Builtin::PopupChannel => self.popup_channel(cx),
            Builtin::ClearMessages => self.view.update(cx, |view, cx| view.clear_messages(cx)),
            Builtin::UserCard(nick) => self.open_user_card(&nick, cx),
            Builtin::Nothing => {}
        }
    }

    /// `text` with the user's own command filled in, if it starts with one.
    fn expanded(&self, text: &str) -> String {
        self.expanded_in("destiny.gg", text)
    }

    /// The same, written in `channel`.
    fn expanded_in(&self, channel: &str, text: &str) -> String {
        let account = self.accounts.current();
        let variables = Variables {
            channel,
            my_name: (!account.is_anonymous()).then(|| account.username()),
            ..Default::default()
        };
        self.commands()
            .run(text, &variables)
            .unwrap_or_else(|| text.to_owned())
    }

    /// Sends what is in the input box, and empties it unless `keep`.
    fn send(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.end_history_search(window, cx);
        // Line breaks are sent as spaces (`SplitInput::handleSendMessage`).
        let text = self.input.read(cx).content.replace('\n', " ");
        if text.is_empty() {
            return;
        }
        let reply = self.reply_of_selected();
        // Kept in the box if the chat thread is gone.
        let sent = match self.selected_twitch() {
            Some(channel) if reply.is_some() => reply.is_some_and(|reply| {
                let line = reply::without_prefix(&text, &reply.name);
                self.reply_in_twitch(channel, &line, reply.id)
            }),
            Some(channel) => self.say_in_twitch(channel, &text),
            None => match self.execute(&text, cx) {
                Some(line) => self.typed.send(Command::Say(line)).is_ok(),
                None => true,
            },
        };
        if sent {
            self.history.add(&text);
            if !keep {
                self.set_reply(None, window, cx);
                self.input.update(cx, |input, cx| input.reset(window, cx));
            }
        }
    }
}

/// `formatTitle`: the channel, and for a live stream the parts chosen in the settings.
fn header_title(stream: &DggStreamInfo, parts: HeaderParts) -> String {
    if !stream.is_live {
        return "destiny.gg".to_owned();
    }
    header_parts_title(
        "destiny.gg (live)",
        parts,
        [
            stream.uptime(),
            grouped(stream.viewers),
            stream.game.clone(),
            stream.title.clone(),
        ],
    )
}

/// `name` and, of the uptime, viewers, game and title of a stream, those that `parts` chooses.
fn header_parts_title(name: &str, parts: HeaderParts, values: [String; 4]) -> String {
    let [uptime, viewers, game, title] = values;
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chosen = [
        parts.uptime.then_some(uptime),
        parts.viewers.then_some(viewers),
        parts.game.then_some(game),
        parts.title.then(|| words(&title)),
    ];
    let mut text = name.to_owned();
    for part in chosen.into_iter().flatten() {
        text.push_str(" - ");
        text.push_str(&part);
    }
    text
}

/// `4995` as `4,995`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The chat's own view, and the window's ear on it.
fn chat_view(
    appearance: &Appearance,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (Entity<BannerView>, Subscription) {
    let view = cx.new(|cx| {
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
    });
    let events = cx.subscribe_in(
        &view,
        window,
        |this: &mut ChatWindow, view, event, window, cx| {
            this.select_view(view, window, cx);
            if *event == ViewEvent::Pressed && *view == this.view {
                let typing = this.input.read(cx).focus_handle.clone();
                window.focus(&typing, cx);
            }
            this.view_event(event, window, cx);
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
    twitch: twitch::Setup,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (UnboundedSender<Command>, Task<()>) {
    let (typed, typed_lines) = unbounded_channel();
    let (updates, mut received) = unbounded_channel();
    // the interaction tests never go online: they play the chat thread's part themselves
    if !cfg!(test) {
        connect(
            typed_lines,
            updates,
            emoji_set,
            account,
            rules,
            chat_shown,
            twitch,
        );
    }
    let task = cx.spawn_in(window, async move |this, cx| {
        while let Some(update) = received.recv().await {
            let applied = this.update_in(cx, |this: &mut ChatWindow, window, cx| {
                this.apply(update, window, cx);
            });
            if applied.is_err() {
                break;
            }
        }
    });
    (typed, task)
}

impl ChatWindow {
    /// The tabs, at the chosen edge, and what the selected one holds.
    fn notebook(&self, handles: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let position = self.appearance.tabs.position;
        let page = div()
            .debug_selector(|| "page".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.split_area(handles, cx));
        let tabs = self.tab_strip(window, cx);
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
        self.native_window = owned::native_handle(window);
        self.main_bounds = Some(window.bounds());
        let before = self.current;
        self.enter(surfaces::MAIN);
        let title_bar = self.title_bar(window, cx).into_any_element();
        let content = self.window_content(Some(title_bar), window, cx);
        self.enter(before);
        content
    }
}

impl ChatWindow {
    /// The current window below its title bar: tabs, splits and what is over them.
    fn window_content(
        &mut self,
        title_bar: Option<gpui::AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = self.current;
        self.window_active = owned::is_active(window);
        crate::tooltip::window_drawn(window, cx);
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
            .font_family(self.appearance.fonts.family.clone())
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
            .children(title_bar)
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
            .child(self.notebook(handles, window, cx))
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
pub fn run_chat(start: Start, safe_mode: bool) {
    SAFE_MODE.store(safe_mode, std::sync::atomic::Ordering::Relaxed);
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
    let twitch_accounts = saved
        .as_ref()
        .and_then(|saved| saved.settings.value("/accounts"))
        .map(|accounts| TwitchAccounts::load(&accounts))
        .unwrap_or_default();
    let theme_name = match saved
        .as_ref()
        .and_then(|saved| saved.settings.value("/appearance/theme/name"))
    {
        Some(serde_json::Value::String(name)) => name,
        _ => "Dark".to_owned(),
    };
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
    let settings_file = saved.and_then(|saved| saved.file);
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
    let (bounds, display_id, out_of_bounds) = geometry::opening(placement, cx);
    // Opens the chat window with the given bounds, and then closes `replaced`. Split off
    // because gpui cannot move a window after it has opened: when the saved place is on no
    // display, the question that `WindowManager.cpp` asks before `window.show()` has to be
    // answered first.
    let open_window = move |bounds: WindowBounds, cx: &mut App| {
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(window_title().into()),
                // The window draws its own title bar (Windows and macOS).
                appears_transparent: true,
                ..Default::default()
            }),
            window_bounds: Some(bounds),
            display_id,
            // Linux finds the icon through the desktop file of this name.
            app_id: Some("com.chatterino.chatterino".to_owned()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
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
                    } else {
                        this.mark_last_read(surfaces::MAIN, cx);
                        this.in_window(surfaces::MAIN, |this| this.close_menus_later(cx));
                    }
                })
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
                    twitch::Setup {
                        settings_file: settings_file.clone(),
                        cache_directory: cache_directory.clone(),
                        emoji_set: appearance.emoji_set.clone(),
                        scrollback: scrollback(),
                    },
                    window,
                    cx,
                );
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
                let search_input =
                    input::new("", "Search messages...", "Search messages...", style, cx);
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
                let own = list_input_styles(&appearance);
                for (input, style) in [&emote_search, &user_search].into_iter().zip(own) {
                    input.update(cx, |input, cx| input.set_style(style, cx));
                }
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
                    marks: HashMap::new(),
                    tab_wheel_delta: 0.0,
                    placement: None,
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
                    twitch: HashMap::new(),
                    twitch_told: Vec::new(),
                    twitch_accounts,
                    input,
                    typed,
                    chat_shown,
                    chats,
                    stream: DggStreamInfo::default(),
                    embeds: None,
                    embeds_search,
                    embeds_query: String::new(),
                    embed_menu: None,
                    embeds_view: EmbedsView::default(),
                    header_thumbnail: stream_tip::HeaderThumbnail::default(),
                    main: window.window_handle(),
                    emote_view,
                    user_list: lists::UserList::default(),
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
                    emojis: None,
                    users: Vec::new(),
                    user_card: None,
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
                    channel: change_channel::Dialog::new(cx),
                    header_hovered: None,
                    timeouts: editors::TimeoutButtons::new(cx),
                    current: surfaces::MAIN,
                    parked: Vec::new(),
                    unopened: popups,
                    popups: Vec::new(),
                    accounts,
                    user_name: "anonymous".to_owned(),
                    theme_name,
                    menu: None,
                    _updates: updates,
                    clock,
                    dirty,
                    cleaned: Instant::now(),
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
