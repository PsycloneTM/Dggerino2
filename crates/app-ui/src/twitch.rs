// SPDX-License-Identifier: MIT
//! The Twitch side of the chat thread: one [`TwitchServer`] for the channels that splits show.
//! It is made with the first channel, and a channel that no split shows any more is left.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use app_core::SettingsStore;
use chat_images::{
    DecodeOptions, Image, ImagePtr, ImageSet, decode_image,
    emoji::{EmojiPart, Emojis},
};
use chat_model::{
    channel::{ChannelEvent, ChannelSubscription},
    color::Rgba,
    element::TimeOfDay,
    emote::EmotePtr,
    image_url::ImageUrl,
    message_sink::TimeoutStackStyle,
};
use chat_net::{NetworkClient, StreamConnector, WebSocketPool};
use chat_rules::{highlights::Highlights, ignores::IgnorePhrase, nicknames::nickname_for};
use chat_util::aliases::Url as ImageAddress;
use emote_providers::{EmoteProviders, ProviderSettings, ProviderUrls, images::MakeImages};
use serde_json::Value;
use tokio::{
    runtime::Handle,
    sync::{broadcast::error::RecvError, mpsc::UnboundedSender},
    task::AbortHandle,
};
use twitch_chat::{
    accounts::AccountManager,
    channel::{StreamStatus, TwitchChannel},
    host::{TwitchHost, TwitchSettings},
    message_builder::{HighlightAlert, WordPart},
    server::{ServerOptions, TwitchServer, commands::Place},
    system_messages::Moderation,
};
use twitch_helix::Helix;
use twitch_irc::pool::ReadConnectionMode;

use crate::saved::Rules;

pub(crate) type ChatMessage = Arc<chat_model::message::Message<ImagePtr, ImageSet>>;

type Server = TwitchServer<ImagePtr, ImageSet>;
type Channel = TwitchChannel<ImagePtr, ImageSet>;

/// What a channel tells the window.
pub(crate) enum TwitchUpdate {
    Add(ChatMessage),
    Replace {
        previous: ChatMessage,
        replacement: ChatMessage,
    },
    /// All its messages, after some were put between others or all were removed.
    Reset(Vec<ChatMessage>),
    /// What its header shows.
    Header {
        display_name: String,
        stream: StreamStatus,
    },
    Alert(HighlightAlert),
    /// A line from the input box that no Twitch command took.
    NotACommand(String),
}

/// Sends what a channel tells to the window.
pub(crate) type Tell = Arc<dyn Fn(&str, TwitchUpdate) + Send + Sync>;

/// The application, as Twitch channels see it.
struct Host {
    rules: Arc<Rules>,
    emojis: Option<Emojis>,
    tell: Tell,
    /// The login name the highlights are built for.
    username: Mutex<Option<String>>,
    /// Built from the rules, and again when the settings change them.
    highlights: Mutex<Option<(u64, Arc<Highlights>)>>,
}

fn zoned(timestamp_ms: i64) -> jiff::Zoned {
    jiff::Timestamp::from_millisecond(timestamp_ms)
        .unwrap_or_default()
        .to_zoned(jiff::tz::TimeZone::system())
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A picture that is built into the application, shown at `scale`.
fn built_in(path: &str, scale: f64) -> ImagePtr {
    let options = DecodeOptions {
        auto_scale: None,
        ..DecodeOptions::default()
    };
    crate::icons::bytes(path)
        .and_then(|data| decode_image(data, options).ok())
        .and_then(|image| image.frames.into_iter().next())
        .map_or_else(Image::empty, |frame| {
            Image::from_bitmap(frame.bitmap, scale)
        })
}

fn image_at(image: &ImageUrl) -> ImagePtr {
    if image.url.is_empty() {
        return Image::empty();
    }
    let address = ImageAddress::from(image.url.as_str());
    Image::from_url(&address, image.scale, image.expected_size)
}

fn image_set(images: &[ImageUrl; 3]) -> ImageSet {
    let [x1, x2, x4] = images;
    ImageSet::new(image_at(x1), image_at(x2), image_at(x4))
}

impl TwitchHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        let local = zoned(timestamp_ms);
        TimeOfDay {
            hour: local.hour().unsigned_abs(),
            minute: local.minute().unsigned_abs(),
            second: local.second().unsigned_abs(),
        }
    }

    fn local_date(&self, timestamp_ms: i64) -> (i64, String) {
        let local = zoned(timestamp_ms);
        let offset_ms = i64::from(local.offset().seconds()) * 1000;
        let day = (timestamp_ms + offset_ms).div_euclid(86_400_000);
        (day, local.strftime("%A, %B %-d, %Y").to_string())
    }

    fn nickname(&self, name: &str) -> Option<String> {
        let nicknames = self.rules.nicknames.read();
        nickname_for(&nicknames.unwrap_or_else(PoisonError::into_inner), name)
    }

    fn custom_user_color(&self, _user_id: &str) -> Option<Rgba> {
        None
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<ImageSet>> {
        let Some(emojis) = &self.emojis else {
            return vec![WordPart::Text(word.to_owned())];
        };
        let parts = emojis.parse(word).into_iter();
        parts
            .map(|part| match part {
                EmojiPart::Emote(emote) => WordPart::Emoji(emote),
                EmojiPart::Text(text) => WordPart::Text(text.to_owned()),
            })
            .collect()
    }

    fn replace_short_codes(&self, text: &str) -> String {
        self.emojis.as_ref().map_or_else(
            || text.to_owned(),
            |emojis| emojis.replace_short_codes(text),
        )
    }

    fn image_set(&self, images: [ImageUrl; 3]) -> ImageSet {
        image_set(&images)
    }

    fn shared_chat_icon(&self) -> ImageSet {
        ImageSet::from_image(built_in("twitch/sharedChat.png", 0.25))
    }

    fn gif(&self, id: &str) -> ImageSet {
        let at = |height: u32, scale| {
            let address = format!("https://media4.giphy.com/media/{id}/{height}.webp");
            Image::from_url(
                &ImageAddress::from(address.as_str()),
                scale,
                Some((height, height)),
            )
        };
        ImageSet::new(at(100, 1.0), at(200, 0.5), Image::empty())
    }

    fn reply_button(&self) -> ImagePtr {
        built_in("buttons/replyDark.png", 0.15)
    }

    fn reply_thread_button(&self) -> ImagePtr {
        built_in("buttons/replyThreadDark.png", 0.15)
    }

    fn automod_icon(&self) -> ImageSet {
        ImageSet::from_image(built_in("twitch/automod.png", 0.25))
    }

    fn hides_blocked_terms(&self) -> bool {
        self.rules.is_streaming()
    }

    fn highlights(&self) -> Arc<Highlights> {
        let revision = self.rules.revision();
        let mut built = locked(&self.highlights);
        if let Some((of, highlights)) = built.as_ref()
            && *of == revision
        {
            return highlights.clone();
        }
        let username = locked(&self.username).clone();
        let highlights = Arc::new(self.rules.highlighter(username.as_deref()));
        *built = Some((revision, highlights.clone()));
        highlights
    }

    fn ignored_phrases(&self) -> Arc<[IgnorePhrase]> {
        let ignores = self.rules.ignores.read();
        ignores
            .unwrap_or_else(PoisonError::into_inner)
            .as_slice()
            .into()
    }

    fn alert(&self, channel: &str, alert: &HighlightAlert) {
        (self.tell)(channel, TwitchUpdate::Alert(alert.clone()));
    }
}

/// The saved settings that Twitch and the emote providers need.
struct Saved(Option<SettingsStore>);

impl Saved {
    fn load(file: Option<&Path>) -> Self {
        Self(file.and_then(|file| {
            SettingsStore::load(file)
                .inspect_err(|error| tracing::warn!(%error, "could not read the Twitch settings"))
                .ok()
        }))
    }

    fn value(&self, path: &str) -> Option<Value> {
        self.0.as_ref()?.value(path)
    }

    fn flag(&self, path: &str, default: bool) -> bool {
        let value = self.value(path).and_then(|value| value.as_bool());
        value.unwrap_or(default)
    }

    fn number(&self, path: &str, default: i64) -> i64 {
        let value = self.value(path).and_then(|value| value.as_i64());
        value.unwrap_or(default)
    }

    fn text(&self, path: &str) -> String {
        let value = self.value(path);
        let text = value.as_ref().and_then(Value::as_str);
        text.unwrap_or_default().to_owned()
    }

    fn twitch(&self, scrollback_limit: usize) -> TwitchSettings {
        let default = TwitchSettings::default();
        let chatters_limited = self.flag(
            "/behaviour/autocompletion/onlyFetchChattersForSmallerStreamers",
            true,
        );
        TwitchSettings {
            scrollback_limit,
            allow_duplicate_messages: self.flag("/behaviour/allowDuplicateMessages", true),
            send_with_api: self
                .text("/misc/chatSendProtocol")
                .eq_ignore_ascii_case("helix"),
            show_joins: self.flag("/behaviour/showJoins", false),
            show_parts: self.flag("/behaviour/showParts", false),
            load_history: self.flag("/misc/twitch/loadMessageHistoryOnConnect", true),
            history_limit: u32::try_from(self.number("/misc/twitch/messageHistoryLimit", 800))
                .unwrap_or(800),
            history_url: self.text("/misc/twitch/messageHistoryUrl"),
            show_title_in_live_message: self.flag("/extraChannels/live/showTitle", false),
            inline_whispers: self.flag("/whispers/enableInlineWhispers", true),
            max_viewers_for_chatters: chatters_limited
                .then(|| self.number("/behaviour/autocompletion/smallStreamerLimit", 1000)),
            shared_chat_refresh_seconds: u64::try_from(
                self.number("/behaviour/sharedChatSessionRefreshInterval", 60),
            )
            .unwrap_or(60),
            ..default
        }
    }

    fn providers(&self) -> ProviderSettings {
        ProviderSettings {
            bttv_global: self.flag("/emotes/bttv/global", true),
            bttv_channel: self.flag("/emotes/bttv/channel", true),
            bttv_live_updates: self.flag("/emotes/bttv/liveupdates", true),
            send_bttv_activity: self.flag("/emotes/bttv/sendActivity", true),
            ffz_global: self.flag("/emotes/ffz/global", true),
            ffz_channel: self.flag("/emotes/ffz/channel", true),
            seventv_global: self.flag("/emotes/seventv/global", true),
            seventv_channel: self.flag("/emotes/seventv/channel", true),
            seventv_personal: self.flag("/emotes/seventv/personal", true),
            seventv_events: self.flag("/emotes/seventv/eventapi", true),
            send_seventv_activity: self.flag("/emotes/seventv/sendActivity", true),
            show_unlisted_seventv: self.flag("/emotes/showUnlistedSevenTVEmotes", false),
            animate_seventv_badges: self.flag("/appearance/badges/animateSeventv", true),
            allow_avif: self.flag("/emotes/allowAvif", true),
        }
    }

    fn read_mode(&self) -> ReadConnectionMode {
        let saved = self.text("/misc/x-7tv/twitchReadConnectionMode");
        if saved.eq_ignore_ascii_case("anonymous") {
            ReadConnectionMode::Anonymous
        } else {
            ReadConnectionMode::Authenticated
        }
    }
}

/// What the server is made of.
#[derive(Clone)]
pub(crate) struct Setup {
    pub(crate) settings_file: Option<PathBuf>,
    pub(crate) cache_directory: Option<PathBuf>,
    pub(crate) emoji_set: String,
    pub(crate) scrollback: usize,
}

/// A channel that a split shows.
struct Open {
    channel: Arc<Channel>,
    subscription: ChannelSubscription,
    events: AbortHandle,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.channel.channel().unsubscribe(self.subscription);
        self.events.abort();
    }
}

/// The Twitch chats of the window.
pub(crate) struct TwitchChats {
    setup: Setup,
    network: NetworkClient,
    rules: Arc<Rules>,
    tell: Tell,
    server: Option<Arc<Server>>,
    host: Option<Arc<Host>>,
    /// `/accounts` as the window last had it, if it has changed it.
    accounts: Option<Value>,
    open: HashMap<String, Open>,
}

impl TwitchChats {
    /// Nothing is loaded or connected before the first channel.
    pub(crate) fn new<Update: Send + 'static>(
        setup: Setup,
        network: NetworkClient,
        rules: Arc<Rules>,
        updates: UnboundedSender<Update>,
        wrap: impl Fn(String, TwitchUpdate) -> Update + Send + Sync + 'static,
    ) -> Self {
        let tell: Tell = Arc::new(move |channel, update| {
            // The window is gone only while shutting down.
            let _ = updates.send(wrap(channel.to_owned(), update));
        });
        Self {
            setup,
            network,
            rules,
            tell,
            server: None,
            host: None,
            accounts: None,
            open: HashMap::new(),
        }
    }

    fn start(&mut self) -> Arc<Server> {
        let saved = Saved::load(self.setup.settings_file.as_deref());
        let accounts = self.accounts.clone().or_else(|| saved.value("/accounts"));
        let accounts = AccountManager::load(&accounts.unwrap_or_default());
        let emojis = Emojis::embedded()
            .map(|mut emojis| {
                emojis.set_emoji_set(&self.setup.emoji_set);
                emojis
            })
            .map_err(|error| tracing::warn!(%error, "could not load the emoji"))
            .ok();
        let user = accounts.current();
        let username = (!user.is_anonymous()).then(|| user.username.clone());
        let host = Arc::new(Host {
            rules: self.rules.clone(),
            emojis,
            tell: self.tell.clone(),
            username: Mutex::new(username),
            highlights: Mutex::default(),
        });
        self.host = Some(host.clone());
        let builder = Arc::new(Moderation {
            style: TimeoutStackStyle::DontStackBeyondUserMessage,
            time_of_day: |timestamp_ms| {
                let local = zoned(timestamp_ms);
                TimeOfDay {
                    hour: local.hour().unsigned_abs(),
                    minute: local.minute().unsigned_abs(),
                    second: local.second().unsigned_abs(),
                }
            },
        });
        let version = env!("CARGO_PKG_VERSION");
        let make_images: MakeImages<ImageSet> = Arc::new(|images| image_set(&images));
        let providers = EmoteProviders::new(
            self.network.clone(),
            &WebSocketPool::new("emotes"),
            ProviderUrls::new(version),
            self.setup.cache_directory.clone(),
            saved.providers(),
            &make_images,
            &Handle::current(),
        );
        let loading = providers.clone();
        tokio::spawn(async move { loading.load_globals().await });
        let server = TwitchServer::new(
            host,
            builder,
            self.network.clone(),
            Helix::new(self.network.clone()),
            providers,
            saved.twitch(self.setup.scrollback),
            accounts,
        );
        let connector = StreamConnector::from_env().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the proxy");
            StreamConnector::direct()
        });
        server.start(ServerOptions::new(connector, saved.read_mode(), version));
        server
    }

    /// Uses these accounts from now on, as `/accounts` saves them.
    pub(crate) fn set_accounts(&mut self, accounts: Value) {
        if let (Some(server), Some(host)) = (&self.server, &self.host) {
            let manager = AccountManager::load(&accounts);
            let user = manager.current();
            *locked(&host.username) = (!user.is_anonymous()).then(|| user.username.clone());
            *locked(&host.highlights) = None;
            server.with_accounts(|held| *held = manager);
        }
        self.accounts = Some(accounts);
    }

    /// Joins and leaves so that exactly the channels `names` are open. Call it on a Tokio
    /// runtime.
    pub(crate) fn show(&mut self, names: &[String]) {
        let wanted: HashSet<&str> = names.iter().map(String::as_str).collect();
        self.open.retain(|name, _| wanted.contains(name.as_str()));
        for name in names {
            if self.open.contains_key(name) {
                continue;
            }
            let server = match &self.server {
                Some(server) => server.clone(),
                None => {
                    let server = self.start();
                    self.server.insert(server).clone()
                }
            };
            let channel = server.open_channel(name);
            self.open.insert(name.clone(), self.follow(name, channel));
        }
    }

    /// Passes on what happens in `channel` as that of `name`.
    fn follow(&self, name: &str, channel: Arc<Channel>) -> Open {
        let tell = self.tell.clone();
        let of = name.to_owned();
        let weak = Arc::downgrade(&channel);
        let subscription = channel.channel().subscribe(move |event| {
            let update = match event {
                ChannelEvent::MessageAppended { message, .. } => TwitchUpdate::Add(message.clone()),
                ChannelEvent::MessageReplaced {
                    previous,
                    replacement,
                    ..
                } => TwitchUpdate::Replace {
                    previous: previous.clone(),
                    replacement: replacement.clone(),
                },
                ChannelEvent::MessagesAddedAtStart(_)
                | ChannelEvent::FilledInMessages(_)
                | ChannelEvent::MessagesCleared => {
                    let Some(channel) = weak.upgrade() else {
                        return;
                    };
                    TwitchUpdate::Reset(channel.channel().message_snapshot())
                }
                ChannelEvent::DisplayNameChanged => {
                    let Some(channel) = weak.upgrade() else {
                        return;
                    };
                    header(&channel)
                }
            };
            tell(&of, update);
        });
        let tell = self.tell.clone();
        let of = name.to_owned();
        // held weakly, so that the channel closes with its last split
        let weak = Arc::downgrade(&channel);
        let mut events = channel.events();
        let task = tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(_) | Err(RecvError::Lagged(_)) => {
                        let Some(channel) = weak.upgrade() else {
                            return;
                        };
                        tell(&of, header(&channel));
                    }
                    Err(RecvError::Closed) => return,
                }
            }
        });
        // What was there before anyone listened.
        let messages = channel.channel().message_snapshot();
        (self.tell)(name, TwitchUpdate::Reset(messages));
        (self.tell)(name, header(&channel));
        Open {
            channel,
            subscription,
            events: task.abort_handle(),
        }
    }

    /// The emotes that can be typed in `name`, by name. The flag is set for the account's own
    /// Twitch emotes, which not everybody has. A name is taken from the first that has it: the
    /// account, the channel, then everywhere.
    pub(crate) fn emotes(&self, name: &str) -> Vec<(String, EmotePtr<ImageSet>, bool)> {
        let (Some(server), Some(open)) = (&self.server, self.open.get(name)) else {
            return Vec::new();
        };
        let account = server.account_emotes();
        let channel = open.channel.emotes();
        let global = server.providers().global_emotes();
        let sources = [
            (&account.emotes, true),
            (&channel.twitch, true),
            (&channel.ffz, false),
            (&channel.bttv, false),
            (&channel.seventv, false),
            (&global[0], false),
            (&global[1], false),
            (&global[2], false),
        ];
        let mut found = HashMap::new();
        for (emotes, own) in sources {
            for (word, emote) in &emotes.0 {
                found
                    .entry(word.to_string())
                    .or_insert_with(|| (emote.clone(), own));
            }
        }
        let mut found: Vec<_> = found
            .into_iter()
            .map(|(word, (emote, own))| (word, emote, own))
            .collect();
        found.sort_by_cached_key(|(word, ..)| word.to_lowercase());
        found
    }

    /// Who was seen in the chat of `name`, the latest first.
    pub(crate) fn nicks(&self, name: &str) -> Vec<String> {
        self.open.get(name).map_or_else(Vec::new, |open| {
            let chatters = open.channel.chatters().access_chatters();
            chatters.all().into_iter().map(|(_, name)| name).collect()
        })
    }

    /// A line from the input box of a split with the channel `name`.
    pub(crate) fn say(&self, name: &str, line: &str) {
        let (Some(server), Some(open)) = (&self.server, self.open.get(name)) else {
            return;
        };
        let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
        if !server.run_command(&Place::Twitch(open.channel.clone()), &words) {
            (self.tell)(name, TwitchUpdate::NotACommand(line.to_owned()));
        }
    }

    /// A line that answers the message `id`. A command other than `/me` answers nothing.
    pub(crate) fn reply(&self, name: &str, line: &str, id: &str) {
        let command =
            line.starts_with(['/', '.']) && !line.starts_with("/me ") && !line.starts_with(".me ");
        if command {
            self.say(name, line);
        } else if let Some(server) = &self.server {
            server.send_message(name, line, Some(id));
        }
    }

    /// Sends `line` to the chat of `name`, as it is.
    pub(crate) fn send(&self, name: &str, line: &str) {
        if let Some(open) = self.open.get(name) {
            open.channel.channel().send_message(line);
        }
    }
}

fn header(channel: &Channel) -> TwitchUpdate {
    TwitchUpdate::Header {
        display_name: channel.channel().display_name(),
        stream: channel.stream_status(),
    }
}
