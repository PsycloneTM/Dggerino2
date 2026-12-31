// SPDX-License-Identifier: MIT
//! The Kick chats that splits show. One thread holds the connection (`kick::client`); what it
//! reports is made into lines here. Sending is in `kick_account`.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use app_core::completion::NameKind;
use chat_model::color::Rgba;
use chat_model::element::TimeOfDay;
use chat_model::emote::EmotePtr;
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_similarity::set_similarity_flags;
use chat_model::message_sink::MessageContext;
use chat_rules::{filters::Subject, highlights::Highlights, highlights::Line};
use chat_util::{helpers::grouped, link_parser};
use dgg::stream::format_uptime;
use emote_providers::{ChannelSubscriptions, EmoteProviders, seventv::Platform};
use gpui::{AnyWindowHandle, Context, Task, Window};
use kick::account::Account;
use kick::api::{ChannelInfo, RoomModes};
use kick::builder::{KickHost, Piece, Said, ban_message, chat_message};
use kick::client::{self, Event};
use kick::events::event_lines;
use kick::prediction::Prediction;
use kick::send_limit::{Limits, SendLimit};
use kick::{moderation, worker};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::complete::{Name, Names};
use super::kick_moderation::{SendWait, clear_message};
use super::lists::EmoteEntry;
use super::panes::Source;
use super::twitch::mark_for;
use super::{ChannelMessages, ChatMessage, ChatWindow, Command, HighlightAlert, Messages};
use super::{NetworkClient, kick_prediction, local_time, scrollback, stream_tip, tabs};
use crate::{emotes, more_settings as more};
use chat_images::emoji::{EmojiPart, Emojis};
use chat_images::{ImagePtr, ImageSet};

#[derive(Default)]
struct KickChat {
    backlog: VecDeque<ChatMessage>,
    /// `None` until the site has described the channel.
    info: Option<ChannelInfo>,
    prediction: kick_prediction::Shown,
    thumbnail: stream_tip::HeaderThumbnail,
    /// Set while the signed-in user is timed out here.
    wait: SendWait,
    limit: SendLimit,
    elevated: Option<Elevated>,
    /// Brings the 7TV paints of those who chat here, while the chat is open.
    cosmetics: Option<ChannelSubscriptions>,
}

/// The account whose latest message had a moderator's or VIP's badge.
#[derive(PartialEq)]
struct Elevated {
    name: String,
    /// It was a moderator's.
    moderates: bool,
}

/// The chats, and the connection that feeds them once a split has asked for one.
#[derive(Default)]
pub(super) struct KickChats {
    chats: HashMap<String, KickChat>,
    /// The emotes that everybody may use, as id and name.
    emotes: Vec<(String, String)>,
    connection: Option<(UnboundedSender<client::Command>, Task<()>)>,
    /// Built from the rules for the user of this name, and again when either changes.
    highlights: Option<(u64, Option<String>, Highlights)>,
}

impl KickChats {
    pub(super) fn backlog(&self, slug: &str) -> Option<&VecDeque<ChatMessage>> {
        self.chats.get(slug).map(|chat| &chat.backlog)
    }

    pub(super) fn prediction(&self, slug: &str) -> Option<&kick_prediction::Shown> {
        self.chats.get(slug).map(|chat| &chat.prediction)
    }

    pub(super) fn prediction_mut(&mut self, slug: &str) -> Option<&mut kick_prediction::Shown> {
        self.chats.get_mut(slug).map(|chat| &mut chat.prediction)
    }

    /// Takes a fetched picture of a stream.
    pub(super) fn thumbnail_arrived(&mut self, url: &str, data: Option<&[u8]>) {
        for chat in self.chats.values_mut() {
            chat.thumbnail.arrived(url, data);
        }
    }

    /// The thread that fetches the pictures was replaced.
    pub(super) fn thumbnails_reconnected(&mut self) {
        for chat in self.chats.values_mut() {
            chat.thumbnail.reconnected();
        }
    }

    /// Whether what a banner or a countdown shows has changed with the time.
    pub(super) fn tick_timers(&mut self) -> bool {
        let now = jiff::Timestamp::now().as_millisecond();
        self.chats.values_mut().fold(false, |changed, chat| {
            chat.prediction.tick(now) | chat.wait.tick(now) | changed
        })
    }

    /// The countdown to show in the box of a split on `slug`.
    pub(super) fn send_wait(&self, slug: &str) -> Option<&str> {
        self.chats.get(slug).and_then(|chat| chat.wait.shown())
    }

    pub(super) fn set_line(&mut self, slug: &str, index: usize, line: ChatMessage) {
        let chat = self.chats.get_mut(slug);
        if let Some(old) = chat.and_then(|chat| chat.backlog.get_mut(index)) {
            *old = line;
        }
    }

    /// What only the chat of `slug` has for Tab, `:` and `@`: Kick's emotes, or who has written
    /// there.
    pub(super) fn names(&self, slug: &str, kind: NameKind) -> Names {
        match kind {
            NameKind::Emote => {
                let emotes = self.emotes.iter();
                emotes
                    .map(|(id, name)| Name::kick(name.clone(), emotes::kick_emote(id, name)))
                    .collect()
            }
            NameKind::User => {
                let lines = self.backlog(slug).into_iter().flatten();
                // by the name in lower case
                let names: BTreeMap<&str, &str> = lines
                    .filter(|line| !line.user_id.is_empty())
                    .map(|line| (line.login_name.as_str(), line.display_name.as_str()))
                    .collect();
                let names = names.into_values().map(str::to_owned);
                names.map(Name::user).collect()
            }
        }
    }

    /// Finds out about `user` for the card with this number, which is about the chat of `slug`.
    pub(super) fn describe(&self, card: u64, user: &str, slug: &str) {
        if let Some((commands, _)) = &self.connection {
            // Fails only if the connection's thread is gone.
            let _ = commands.send(client::Command::Describe {
                card,
                user: user.to_owned(),
                slug: slug.to_owned(),
            });
        }
    }

    /// Whether `word` is an emote of Kick or somebody who has written in the chat of `slug`.
    pub(super) fn knows(&self, slug: &str, word: &str) -> bool {
        let mut lines = self.backlog(slug).into_iter().flatten();
        self.emotes.iter().any(|(_, name)| name == word)
            || lines.any(|line| {
                !line.user_id.is_empty() && line.display_name.eq_ignore_ascii_case(word)
            })
    }

    /// The name of the channel as the streamer writes it.
    pub(super) fn display_name(&self, slug: &str) -> String {
        let info = self.chats.get(slug).and_then(|chat| chat.info.as_ref());
        info.map_or(slug, |info| info.username.as_str()).to_owned()
    }

    pub(super) fn emote_entries(&self) -> Vec<EmoteEntry> {
        let emotes = self.emotes.iter();
        emotes
            .map(|(id, name)| EmoteEntry {
                name: name.clone(),
                emote: emotes::kick_emote(id, name),
                access: dgg::assets::EmoteAccess::Everyone,
            })
            .collect()
    }

    /// `line` with the emotes written as Kick wants them (`KickChannel::prepareMessage`).
    fn with_emotes(&self, line: &str) -> String {
        let words = line.split_whitespace().map(|word| {
            match self.emotes.iter().find(|(_, name)| name == word) {
                Some((id, name)) => format!("[emote:{id}:{name}]"),
                None => word.to_owned(),
            }
        });
        words.collect::<Vec<_>>().join(" ")
    }
}

/// What lines are made with, and the chat they are for.
struct Host<'a> {
    chat: &'a KickChat,
    emojis: &'a Emojis,
    /// The emotes of FrankerFaceZ, BetterTTV and 7TV.
    others: Option<&'a EmoteProviders<ImageSet>>,
    layers_emotes: bool,
}

impl KickHost<ImagePtr, ImageSet> for Host<'_> {
    fn user_color(&self, name: &str) -> Option<Rgba> {
        let name = name.to_lowercase();
        let mut lines = self.chat.backlog.iter().rev();
        lines.find_map(|line| {
            line.username_color
                .filter(|_| line.login_name == name && !line.user_id.is_empty())
        })
    }

    fn said(&self, id: &str) -> Option<Said> {
        let mut lines = self.chat.backlog.iter().rev();
        let line = lines.find(|line| line.id == id && !id.is_empty())?;
        Some(Said {
            name: line.display_name.clone(),
            text: line.message_text.clone(),
        })
    }

    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        local_time(timestamp_ms)
    }

    fn emote(&self, id: &str, name: &str) -> EmotePtr<ImageSet> {
        emotes::kick_emote(id, name)
    }

    fn other_emote(&self, word: &str) -> Option<EmotePtr<ImageSet>> {
        self.others?.global_emote(word)
    }

    fn layers_emotes(&self) -> bool {
        self.layers_emotes
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<Piece<'a, ImageSet>> {
        let parts = self.emojis.parse(text).into_iter();
        parts
            .map(|part| match part {
                EmojiPart::Emote(emoji) => Piece::Emoji(emoji),
                EmojiPart::Text(text) => Piece::Text(text),
            })
            .collect()
    }

    fn badge(&self, url: &str, title: &str) -> EmotePtr<ImageSet> {
        emotes::kick_badge(url, title)
    }

    fn site_badge(&self, file: &str, title: &str) -> EmotePtr<ImageSet> {
        emotes::kick_site_badge(file, title)
    }
}

fn system(text: &str) -> ChatMessage {
    let message: Message<ImagePtr, ImageSet> = Messages.system_message(text);
    let flags = MessageFlags::SYSTEM | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION;
    message.flags.insert(flags);
    Arc::new(message)
}

/// Starts the thread that holds the connection. The interaction tests never go online.
fn connect(
    main: AnyWindowHandle,
    cx: &mut Context<ChatWindow>,
) -> (UnboundedSender<client::Command>, Task<()>) {
    let (commands, received) = unbounded_channel();
    let (report, mut events) = unbounded_channel();
    if !cfg!(test) {
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let (Ok(runtime), Ok(network), Ok(config)) =
                (runtime, NetworkClient::new(), client::Config::kick())
            else {
                tracing::warn!("could not start the Kick connection");
                return;
            };
            runtime.block_on(client::run(config, network, received, move |event| {
                // fails only once the window is gone
                let _ = report.send(event);
            }));
        });
    }
    let task = cx.spawn(async move |this, cx| {
        while let Some(event) = events.recv().await {
            // in the main window, which highlights may flash
            let applied = main.update(cx, |_, window, cx| {
                this.update(cx, |this: &mut ChatWindow, cx| {
                    this.kick_event(event, window, cx);
                })
            });
            if !matches!(applied, Ok(Ok(()))) {
                break;
            }
        }
    });
    (commands, task)
}

/// The `words` of a built-in command in the Kick chat of `slug`, with that channel where the
/// command would take one of Twitch (`builtin/Misc.cpp`).
pub(super) fn words_on_kick(words: &[&str], slug: &str) -> Vec<String> {
    let mut found: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
    match words {
        ["/streamlink", rest @ ..] => {
            let target = rest.first().map_or(slug, |target| {
                let target = target.strip_prefix(['@', '#']).unwrap_or(target);
                target.strip_suffix(',').unwrap_or(target)
            });
            let is_link = link_parser::parse(target).is_some();
            found.truncate(1);
            found.push(if is_link {
                target.to_owned()
            } else {
                format!("kick.com/{target}")
            });
        }
        ["/user", _] => found.push(slug.to_owned()),
        _ => {}
    }
    found
}

impl ChatWindow {
    /// Sends `line` to the channel `slug`. False if it could not be.
    pub(super) fn say_on_kick(&mut self, slug: String, line: &str, cx: &mut Context<Self>) -> bool {
        let content = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if content.is_empty() {
            return false;
        }
        if let Some(event) = content.strip_prefix("/debug-kick-raw-event") {
            self.raw_kick_event(slug, event.trim(), cx);
            return true;
        }
        let action = match moderation::parse(&content) {
            Some(Ok(action)) => Some(action),
            Some(Err(usage)) => {
                self.kick_notice(&slug, &usage, cx);
                return true;
            }
            None => None,
        };
        let Some(account) = self.kick_accounts.current().cloned() else {
            let text = "You need to log in to send messages. You can link your Kick account \
                        in the settings.";
            self.kick_notice(&slug, text, cx);
            return false;
        };
        // so that a command is not said for all to read
        if action.is_none() && content.starts_with('/') {
            let name = content.split(' ').next().unwrap_or_default();
            self.kick_notice(&slug, &format!("There is no command {name} on Kick."), cx);
            return false;
        }
        let info = self.kick.chats.get(&slug).and_then(|c| c.info.as_ref());
        let Some(broadcaster) = info.map(|info| info.user_id) else {
            self.kick_notice(&slug, "The channel isn't connected yet.", cx);
            return false;
        };
        if action.is_none() && !self.may_send_on_kick(&slug, &account, cx) {
            return false;
        }
        let account = Box::new(account);
        let command = match action {
            Some(action) => worker::Command::Moderate {
                account,
                broadcaster,
                action,
                slug,
            },
            None => worker::Command::Send {
                account,
                broadcaster,
                content: self.kick.with_emotes(&content),
                slug,
            },
        };
        self.ask_kick_account(command, cx)
    }

    /// Whether the signed-in user is a moderator of `slug` or its streamer
    /// (`KickChannel::hasModRights`).
    pub(super) fn moderates_on_kick(&self, slug: &str) -> bool {
        let (Some(account), Some(chat)) = (self.kick_accounts.current(), self.kick.chats.get(slug))
        else {
            return false;
        };
        let info = chat.info.as_ref();
        info.is_some_and(|info| info.user_id == account.user_id)
            || chat
                .elevated
                .as_ref()
                .is_some_and(|elevated| elevated.moderates && elevated.name == account.username)
    }

    /// Whether `account` may send to `slug` already. Says so in the chat if not.
    fn may_send_on_kick(&mut self, slug: &str, account: &Account, cx: &mut Context<Self>) -> bool {
        // the executor's clock, which tests can move
        let now = cx.background_executor().now();
        let Some(chat) = self.kick.chats.get_mut(slug) else {
            return false;
        };
        let info = chat.info.as_ref();
        let limits = Limits {
            elevated: chat
                .elevated
                .as_ref()
                .is_some_and(|elevated| elevated.name == account.username)
                || info.is_some_and(|info| info.user_id == account.user_id),
            slow: info.is_some_and(|info| info.modes.slow_secs.is_some()),
        };
        match chat.limit.check(now, limits) {
            Ok(()) => true,
            Err(warning) => {
                if let Some(text) = warning {
                    self.kick_notice(slug, text, cx);
                }
                false
            }
        }
    }

    /// `/debug-kick-raw-event`: takes an event's name and data as if Kick had sent them.
    fn raw_kick_event(&mut self, slug: String, event: &str, cx: &mut Context<Self>) {
        let Some((name, data)) = event.split_once(' ') else {
            let usage = "Usage: /debug-kick-raw-event <event-name> <event-data>";
            self.kick_notice(&slug, usage, cx);
            return;
        };
        let data: Value = match serde_json::from_str(data) {
            Ok(data) => data,
            Err(error) => {
                self.kick_notice(&slug, &format!("Failed to parse JSON: {error}"), cx);
                return;
            }
        };
        let (main, name) = (self.main, name.to_owned());
        let this = cx.weak_entity();
        // the window is in use until this is over
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    if !this.kick_chat_event(&slug, &name, &data, window, cx) {
                        this.kick_notice(&slug, "Unhandled event.", cx);
                    }
                })
            });
        });
    }

    /// A line of the window's own in the chat of `slug`.
    pub(super) fn kick_notice(&mut self, slug: &str, text: &str, cx: &mut Context<Self>) {
        self.kick_line(slug, system(text), cx);
    }

    /// Joins the channels that splits show and leaves the rest.
    pub(super) fn sync_kick(&mut self, cx: &mut Context<Self>) {
        let parked = self.parked.iter().map(|surface| &surface.tabs);
        let unopened = self.unopened.iter().map(|popup| &popup.tabs);
        let wanted: BTreeSet<String> = std::iter::once(&self.tabs)
            .chain(parked)
            .chain(unopened)
            .flat_map(|book| book.tabs())
            .flat_map(|tab| tabs::indexed(tab.content.root.clone()).1)
            .map(|split| Source::of(&split))
            // an overlay keeps its chat after its split has gone
            .chain(self.overlays.iter().map(|overlay| overlay.source.clone()))
            // a combined chat has its channels
            .flat_map(|source| [vec![source.clone()], source.parts].concat())
            .filter_map(|source| source.kick_slug().map(str::to_owned))
            .collect();
        let left: Vec<String> = self
            .kick
            .chats
            .keys()
            .filter(|slug| !wanted.contains(*slug))
            .cloned()
            .collect();
        for slug in left {
            self.kick.chats.remove(&slug);
            if let Some((commands, _)) = &self.kick.connection {
                let _ = commands.send(client::Command::Leave(slug));
            }
        }
        for slug in wanted {
            if self.kick.chats.contains_key(&slug) {
                continue;
            }
            self.kick.chats.insert(slug.clone(), KickChat::default());
            let main = self.main;
            let (commands, _) = self
                .kick
                .connection
                .get_or_insert_with(|| connect(main, cx));
            let _ = commands.send(client::Command::Join(slug));
        }
    }

    /// The title of a split that shows `slug`.
    pub(super) fn kick_title(&self, slug: &str) -> String {
        let info = self
            .kick
            .chats
            .get(slug)
            .and_then(|chat| chat.info.as_ref());
        let mut title = format!("{slug} (Kick)");
        let Some(stream) = info.and_then(|info| info.stream.as_ref()) else {
            return title;
        };
        title.push_str(" (live)");
        let parts = self.appearance.header;
        let now = jiff::Timestamp::now().as_millisecond();
        let chosen = [
            stream
                .started_at_ms
                .filter(|_| parts.uptime)
                .map(|at| format_uptime((now - at) / 1000)),
            parts.viewers.then(|| grouped(stream.viewers)),
            parts.game.then(|| stream.category.clone()),
            parts.title.then(|| {
                stream
                    .title
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        ];
        for part in chosen.into_iter().flatten().filter(|part| !part.is_empty()) {
            title.push_str(" - ");
            title.push_str(&part);
        }
        title
    }

    /// Who may write in `slug`, for its header. Empty if anybody.
    pub(super) fn kick_modes(&self, slug: &str) -> String {
        let info = self.kick.chats.get(slug).and_then(|c| c.info.as_ref());
        info.map(|info| info.modes.text()).unwrap_or_default()
    }

    /// Makes the tooltip of the title of a split that shows `slug`.
    pub(super) fn kick_tip(&self, slug: &str) -> stream_tip::StreamTip {
        let chat = self.kick.chats.get(slug);
        let stream = chat
            .and_then(|chat| chat.info.as_ref())
            .and_then(|info| info.stream.clone());
        let now = jiff::Timestamp::now().as_millisecond();
        let live = stream.is_some();
        let stream = stream.unwrap_or_default();
        let facts = stream_tip::StreamFacts {
            is_live: live,
            state: "live".to_owned(),
            is_rerun: false,
            uptime: stream
                .started_at_ms
                .map_or_else(String::new, |at| format_uptime((now - at) / 1000)),
            title: stream.title,
            game: stream.category,
            viewers: stream.viewers,
        };
        stream_tip::StreamTip {
            stream: facts,
            size: self.appearance.stream_thumbnails,
            height: None,
            picture: chat.and_then(|chat| chat.thumbnail.image()),
            hide_counts: self.streaming && self.appearance.streamer.hide_viewers,
        }
    }

    pub(super) fn kick_line(&mut self, slug: &str, message: ChatMessage, cx: &mut Context<Self>) {
        let Some(chat) = self.kick.chats.get_mut(slug) else {
            return;
        };
        if chat.backlog.len() >= scrollback() {
            chat.backlog.pop_front();
        }
        chat.backlog.push_back(message.clone());
        let source = Source::kick(slug);
        self.show_message(&source, &message, cx);
        if self.card_is_in(&source) {
            self.add_card_message(&message, cx);
        }
        if let Some(mark) = mark_for(message.flags.get(), true) {
            self.mark_tabs(&source, &message, mark, cx);
        }
    }

    /// Greys out the lines of `slug` that `of` picks, marking them with `flags`.
    fn kick_disable(
        &mut self,
        slug: &str,
        flags: MessageFlags,
        of: impl Fn(&Message<ImagePtr, ImageSet>) -> bool,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.kick.chats.get(slug) else {
            return;
        };
        for message in chat.backlog.iter().filter(|message| of(message)) {
            message.flags.insert(flags);
        }
        for view in self.chat_views().iter().chain([&self.card_view]) {
            view.update(cx, |view, cx| view.relayout(cx));
        }
    }

    pub(super) fn kick_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::User { card, fact } => self.kick_card_fact(card, fact, cx),
            Event::Found { slug, info } => {
                let Some(chat) = self.kick.chats.get_mut(&slug) else {
                    return;
                };
                let was_live = chat.info.as_ref().map(|info| info.stream.is_some());
                let is_live = info.stream.is_some();
                let name = info.username.clone();
                let title = info.stream.as_ref().map(|stream| stream.title.clone());
                if let Some(stream) = &info.stream
                    && chat.thumbnail.wants(&stream.thumbnail)
                {
                    // Fails only if the chat thread is gone.
                    let _ = self
                        .typed
                        .send(Command::Thumbnail(stream.thumbnail.clone()));
                }
                if chat.cosmetics.is_none()
                    && let Some(twitch) = &self.twitch
                {
                    let id = info.user_id.to_string();
                    let providers = twitch.server.providers();
                    chat.cosmetics = Some(providers.subscribe_channel(Platform::Kick, &id, ""));
                }
                chat.info = Some(info);
                // the header shows the stream
                cx.notify();
                // as the C++, a stream found on at the first look is announced too
                if was_live.unwrap_or(false) != is_live {
                    let text = match title {
                        Some(title) if self.appearance.more.is_on(more::LIVE_TITLE) => {
                            format!("{name} is live: {title}")
                        }
                        Some(_) => format!("{name} is live!"),
                        None => format!("{name} is now offline."),
                    };
                    self.kick_line(&slug, system(&text), cx);
                }
            }
            Event::Emotes(emotes) => self.kick.emotes = emotes,
            Event::Joined { slug } => self.kick_line(&slug, system("connected"), cx),
            Event::Refused { slug, retrying } => {
                let text = if retrying {
                    "Kick refused the chat connection. Trying again..."
                } else {
                    "Kick refused the chat connection."
                };
                self.kick_line(&slug, system(text), cx);
            }
            Event::NotFound { slug, reason } => self.kick_line(&slug, system(&reason), cx),
            Event::Lost => {
                let slugs: Vec<String> = self.kick.chats.keys().cloned().collect();
                for slug in slugs {
                    self.kick_line(&slug, system("disconnected"), cx);
                }
            }
            Event::Chat { slug, name, data } => {
                if !self.kick_chat_event(&slug, &name, &data, window, cx) {
                    tracing::debug!(name, "a Kick event that isn't shown");
                }
            }
        }
    }

    /// Shows what happened in `slug`. False if the event is not one that is shown.
    fn kick_chat_event(
        &mut self,
        slug: &str,
        name: &str,
        data: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let emojis = self.emoji_table();
        let Some(chat) = self.kick.chats.get_mut(slug) else {
            return true;
        };
        let Some(info) = &chat.info else {
            return true;
        };
        let now = jiff::Timestamp::now().as_millisecond();
        let twitch = self.twitch.as_ref();
        let others = twitch.map(|twitch| twitch.server.providers().as_ref());
        let layers_emotes = self.appearance.more.is_on(more::ZERO_WIDTH);
        let host = |chat| Host {
            chat,
            emojis: &emojis,
            others,
            layers_emotes,
        };
        match name {
            "ChatMessageEvent" => {
                let Some(message) = chat_message(data, info, &host(chat)) else {
                    return true;
                };
                let account = self.kick_accounts.current();
                if account.is_some_and(|account| account.username == message.login_name) {
                    let badges = data["sender"]["identity"]["badges"].as_array();
                    let has = |kind: &str| {
                        let mut badges = badges.into_iter().flatten();
                        badges.any(|badge| badge["type"].as_str() == Some(kind))
                    };
                    let moderates = has("moderator");
                    let elevated = (moderates || has("vip")).then(|| Elevated {
                        name: message.login_name.clone(),
                        moderates,
                    });
                    if chat.elevated != elevated {
                        chat.elevated = elevated;
                        // an open user card gets its buttons, or loses them
                        cx.notify();
                    }
                }
                if self
                    .rules
                    .blocks(&message.login_name, &message.message_text)
                {
                    return true;
                }
                let message = Arc::new(message);
                self.kick_similarity(slug, &message);
                let similar = message.flags.get().contains(MessageFlags::SIMILAR);
                // not yet in any view, so nothing else holds it
                let Some(message) = Arc::into_inner(message) else {
                    return true;
                };
                let (message, alert) = self.kick_highlighted(message);
                // a repeat is coloured all the same, but keeps quiet unless asked not to
                let settings = &self.appearance.more;
                let quiet = similar
                    && (settings.is_on(more::HIDE_SIMILAR)
                        || !settings.is_on(more::SIMILAR_HIGHLIGHTS));
                if let Some(alert) = alert.filter(|_| !quiet) {
                    self.alert(slug, alert.sound.as_deref(), alert.window_alert, window, cx);
                }
                let message = Arc::new(message);
                let mention = MessageFlags::HIGHLIGHTED | MessageFlags::SHOW_IN_MENTIONS;
                if message.flags.get().contains(mention)
                    && let Some(twitch) = &self.twitch
                {
                    let mentions = &twitch.server.special_channels().mentions;
                    mentions.add_message(message.clone(), MessageContext::Original, None);
                }
                self.kick_line(slug, message, cx);
            }
            "UserBannedEvent" => {
                if let Some(message) = ban_message(data, now, &host(chat)) {
                    self.kick_merge(slug, Arc::new(message), now, cx);
                }
                // `duration` is in minutes
                if let Some(minutes) = data["duration"].as_i64().filter(|&minutes| minutes > 0)
                    && self.is_kick_user(&data["user"]["id"])
                    && let Some(chat) = self.kick.chats.get_mut(slug)
                {
                    let until = now.saturating_add(minutes.saturating_mul(60_000));
                    chat.wait.set(Some(until), now);
                    cx.notify();
                }
            }
            "PredictionCreated" | "PredictionUpdated" => {
                if let Some(prediction) = Prediction::from_event(data) {
                    chat.prediction.set(prediction, now);
                    cx.notify();
                }
            }
            "ChatroomClearEvent" => {
                let kept = MessageFlags::SYSTEM | MessageFlags::TIMEOUT | MessageFlags::WHISPER;
                let cleared =
                    |line: &Message<ImagePtr, ImageSet>| !line.flags.get().intersects(kept);
                self.kick_disable(slug, MessageFlags::DISABLED, cleared, cx);
                self.kick_merge(slug, clear_message(now), now, cx);
            }
            _ => {
                let Some(lines) = event_lines(name, data, info, now, &host(chat)) else {
                    return false;
                };
                if name == "ChatroomUpdatedEvent"
                    && let Some(info) = &mut chat.info
                {
                    info.modes = RoomModes::from_event(data);
                    // the header shows them
                    cx.notify();
                }
                if let Some(id) = data["message"]["id"].as_str()
                    && name == "MessageDeletedEvent"
                {
                    let flags = MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET;
                    self.kick_disable(slug, flags, |line| line.id == id, cx);
                    if self.appearance.more.is_on(more::HIDE_DELETIONS) {
                        return true;
                    }
                }
                if name == "UserUnbannedEvent"
                    && self.is_kick_user(&data["user"]["id"])
                    && let Some(chat) = self.kick.chats.get_mut(slug)
                {
                    chat.wait.set(None, now);
                    cx.notify();
                }
                for mut line in lines {
                    let flags = line.flags.get();
                    // what a subscriber wrote along with it
                    if flags.contains(MessageFlags::SUBSCRIPTION)
                        && !flags.contains(MessageFlags::SYSTEM)
                    {
                        let (message, alert) = self.kick_highlighted(line);
                        line = message;
                        if let Some(alert) = alert {
                            let sound = alert.sound.as_deref();
                            self.alert(slug, sound, alert.window_alert, window, cx);
                        }
                    }
                    self.kick_line(slug, Arc::new(line), cx);
                }
            }
        }
        true
    }

    /// Whether `id` is the signed-in user's number.
    fn is_kick_user(&self, id: &Value) -> bool {
        let account = self.kick_accounts.current();
        account.is_some_and(|account| id.as_u64() == Some(account.user_id))
    }

    /// Marks `message` if it repeats a recent one of `slug` (`applySimilarityFilters`).
    fn kick_similarity(&self, slug: &str, message: &ChatMessage) {
        let config = &self.appearance.more.similarity();
        let Some(backlog) = self.kick.backlog(slug).filter(|_| config.enabled) else {
            return;
        };
        // the newest ones are all that is looked at
        let skipped = backlog.len().saturating_sub(config.max_messages_to_check);
        let history: Vec<ChatMessage> = backlog.iter().skip(skipped).cloned().collect();
        let account = self.kick_accounts.current();
        let user = account.map_or("", |account| account.username.as_str());
        let mut flags = message.flags.get();
        set_similarity_flags(&mut flags, message, &history, config, user);
        message.flags.set(flags);
    }

    /// The message coloured as the user's highlights say, and what they ask to be played.
    fn kick_highlighted(
        &mut self,
        mut message: Message<ImagePtr, ImageSet>,
    ) -> (Message<ImagePtr, ImageSet>, Option<HighlightAlert>) {
        let revision = self.rules.revision();
        let account = self.kick_accounts.current();
        let user = account.map(|account| account.username.as_str());
        if self
            .kick
            .highlights
            .as_ref()
            .is_none_or(|(built, of, _)| *built != revision || of.as_deref() != user)
        {
            let highlights = self.rules.highlighter(user);
            self.kick.highlights = Some((revision, user.map(str::to_owned), highlights));
        }
        let is_self = account.is_some_and(|account| account.username == message.login_name);
        let found = self
            .kick
            .highlights
            .as_ref()
            .and_then(|(_, _, highlights)| {
                highlights.check(&Line {
                    sender: &message.login_name,
                    text: &message.message_text,
                    flags: message.flags.get(),
                    is_self,
                    received_whisper: false,
                    // those are Twitch's
                    badges: &[],
                    announcement_color: Default::default(),
                    subject: Subject::of(&message),
                })
            });
        let Some(found) = found else {
            return (message, None);
        };
        message.flags.insert(MessageFlags::HIGHLIGHTED);
        if found.show_in_mentions {
            message.flags.insert(MessageFlags::SHOW_IN_MENTIONS);
        }
        message.highlight_color = found.color;
        let alert = HighlightAlert {
            sound: found.sound,
            window_alert: found.alert,
        };
        (message, Some(alert))
    }
}

#[cfg(test)]
mod tests {
    use super::words_on_kick;

    #[test]
    fn commands_for_a_channel_take_that_of_kick() {
        let words = |line: &str| {
            let words: Vec<&str> = line.split(' ').collect();
            words_on_kick(&words, "streamer").join(" ")
        };
        assert_eq!(words("/streamlink"), "/streamlink kick.com/streamer");
        assert_eq!(words("/streamlink @other,"), "/streamlink kick.com/other");
        let link = "/streamlink https://www.twitch.tv/forsen";
        assert_eq!(words(link), link);
        assert_eq!(words("/user someone"), "/user someone streamer");
        assert_eq!(words("/user someone other"), "/user someone other");
        assert_eq!(words("/copy text"), "/copy text");
    }
}
