// SPDX-License-Identifier: MIT
//! Connects `twitch-chat` to the application: what it asks of the application, its settings and
//! its accounts. The connections run on their own threads, and what they tell goes to the window
//! as [`TwitchUpdate`]s.

mod cards;
mod followed;
mod settings;
mod streams;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

use app_core::SettingsStore;
use app_core::accounts::twitch as twitch_accounts;
use app_core::chat_log::{ChatLogs, LogSettings};
use chat_images::{
    Bitmap, DecodeOptions, Image, ImagePtr, ImageSet,
    emoji::{EmojiData, EmojiPart, Emojis},
};
use chat_model::channel::{Channel, ChannelEvent, ChannelSubscription, ChatLogger};
use chat_model::color::Rgba;
use chat_model::element::TimeOfDay;
use chat_model::flags::MessageFlags;
use chat_net::{NetworkClient, StreamConnector, WebSocketPool};
use chat_rules::highlights::Highlights;
use chat_rules::ignores::IgnorePhrase;
use chat_rules::nicknames::nickname_for;
use chat_util::aliases::Url;
use emote_providers::images::MakeImages;
use emote_providers::links::{API_URL, LinkInfo, LinkResolver};
use emote_providers::pronouns::{self, Pronouns};
use emote_providers::{EmoteProviders, ProviderSettings, ProviderUrls};
use gpui::EntityId;
use platform::toasts::ToastReaction;
use tokio::runtime::Runtime;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;
use twitch_chat::accounts::{AccountManager, TwitchAccount};
use twitch_chat::channel::{TwitchChannel, TwitchChannelEvent};
use twitch_chat::host::{LiveChange, TwitchHost};
use twitch_chat::images::ImageUrl;
use twitch_chat::message_builder::{HighlightAlert, WordPart};
use twitch_chat::server::commands::Place;
use twitch_chat::server::{ChatterLine, ServerOptions, TwitchServer};
use twitch_chat::system_messages::Moderation;
use twitch_helix::{Helix, Stream};
use twitch_irc::connection::IrcServerAddress;

use crate::appearance::Saved;
use crate::saved::{self, Rules};
pub(crate) use cards::{CardFact, CardRequest};
pub(crate) use followed::Followed;
use settings::Values;
pub(crate) use settings::similarity;

pub(crate) type ChatLine = chat_model::message::Message<ImagePtr, ImageSet>;
pub(crate) type ChatMessage = Arc<ChatLine>;
pub(crate) type Server = TwitchServer<ImagePtr, ImageSet>;
pub(crate) type ServerChannel = TwitchChannel<ImagePtr, ImageSet>;
pub(crate) type AnyChannel = Channel<ImagePtr, ImageSet>;

/// Where user colours are kept, beside the settings.
const USER_DATA: &str = "user-data.json";
const SUPPRESS_WHISPERS: &str = "/streamerMode/suppressInlineWhispers";
const HIDE_BLOCKED_TERMS: &str = "/streamerMode/hideBlockedTermText";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the threads of Twitch tell the window.
pub(crate) enum TwitchUpdate {
    /// The channel of the split with this view changed its messages.
    Messages(EntityId, MessagesChange),
    /// Something else about that channel changed, such as its stream.
    Channel(EntityId),
    /// A highlight asks for a sound or a window alert.
    Alert {
        channel: String,
        alert: HighlightAlert,
    },
    /// Save these accounts.
    SaveAccounts(AccountManager),
    /// Twitch doesn't accept the login of this account any more.
    LoginExpired(TwitchAccount),
    /// Something is known about a link.
    LinkResolved,
    /// Something is known about the user of the card with this number.
    Card(u64, CardFact),
    /// The answer for the chatter list with this number.
    Chatters(u64, Vec<ChatterLine>),
    /// The answer with this number for the followed channels window.
    Followed(u64, Followed),
    /// A channel that is open went live or offline.
    Live(LiveChange),
    /// Which of these channels, which aren't open, are live.
    Polled(Vec<String>, Vec<Stream>),
    /// The user clicked the desktop notification of this channel. Without a reaction, that of the
    /// settings counts.
    ToastClicked(String, Option<ToastReaction>),
    /// Another message is pinned in the channel of the split with this view, or the user got other
    /// rights there.
    Pin(EntityId),
    /// The emotes that the user can send were loaded.
    EmotesReloaded,
}

/// What changed in the messages of a channel.
pub(crate) enum MessagesChange {
    Added(ChatMessage, MessageFlags),
    Replaced {
        previous: ChatMessage,
        replacement: ChatMessage,
    },
    /// Take all messages again.
    Reloaded,
    Cleared,
}

/// An image that is built into the application.
fn built_in(cache: &OnceLock<ImagePtr>, data: &'static [u8], scale: f64) -> ImagePtr {
    let image = cache.get_or_init(|| {
        let decoded = chat_images::decode_image(data, DecodeOptions::default()).ok();
        let frame = decoded.and_then(|image| image.frames.into_iter().next());
        frame.map_or_else(Image::empty, |frame| {
            let bitmap: Arc<Bitmap> = frame.bitmap;
            Image::from_bitmap(bitmap, scale)
        })
    });
    image.clone()
}

macro_rules! resource {
    ($path:literal, $scale:expr) => {{
        static IMAGE: OnceLock<ImagePtr> = OnceLock::new();
        let data = include_bytes!(concat!("../../../resources/", $path));
        built_in(&IMAGE, data, $scale)
    }};
}

fn image(image: &ImageUrl) -> ImagePtr {
    if image.url.is_empty() {
        return Image::empty();
    }
    let url = Url::from(image.url.as_str());
    Image::from_url(&url, image.scale, image.expected_size)
}

fn image_set(images: &[ImageUrl; 3]) -> ImageSet {
    let [x1, x2, x4] = images.each_ref().map(image);
    ImageSet::new(x1, x2, x4)
}

fn local_time(timestamp_ms: i64) -> TimeOfDay {
    crate::live::local_time(timestamp_ms)
}

/// The icon of a moderation button that bans.
pub(crate) fn ban_icon() -> ImagePtr {
    resource!("buttons/ban.png", 1.0)
}

/// The icon of a moderation button that deletes a message.
pub(crate) fn delete_icon() -> ImagePtr {
    resource!("buttons/trashCan.png", 1.0)
}

/// The icon of streamer mode, which stands for thumbnails of links then.
pub(crate) fn streamer_icon() -> ImagePtr {
    resource!("streamerMode.png", 1.0)
}

/// What Twitch channels ask of the application.
struct Host {
    updates: UnboundedSender<TwitchUpdate>,
    rules: Arc<Rules>,
    /// `None` leaves emoji as text.
    emojis: Option<Emojis>,
    /// The user's name, for the highlights.
    username: RwLock<String>,
    /// What the rules said at a revision, for a name.
    highlights: Mutex<Option<(u64, String, Arc<Highlights>)>>,
    ignored: Mutex<Option<(u64, Arc<[IgnorePhrase]>)>>,
    /// The colours that the user gave others, by their ID.
    colors: RwLock<HashMap<String, Rgba>>,
    /// `user-data.json`, unless this run must not save.
    user_data: Option<PathBuf>,
    links: Arc<LinkResolver>,
    /// `None` if this run must not write anything.
    logs: Option<Arc<ChatLogs>>,
    suppress_whispers: AtomicBool,
    hide_blocked_terms: AtomicBool,
    /// The channels of the splits on screen.
    visible: RwLock<HashSet<String>>,
}

impl Host {
    fn send(&self, update: TwitchUpdate) {
        // The window is gone only while shutting down.
        let _ = self.updates.send(update);
    }
}

impl TwitchHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        local_time(timestamp_ms)
    }

    fn local_date(&self, timestamp_ms: i64) -> (i64, String) {
        let Ok(timestamp) = jiff::Timestamp::from_millisecond(timestamp_ms) else {
            return (0, String::new());
        };
        let date = timestamp.to_zoned(jiff::tz::TimeZone::system()).date();
        let days = date.to_zoned(jiff::tz::TimeZone::UTC);
        let days = days.map_or(0, |date| date.timestamp().as_second().div_euclid(86_400));
        (days, date.strftime("%A, %B %-d, %Y").to_string())
    }

    fn nickname(&self, name: &str) -> Option<String> {
        let nicknames = self.rules.nicknames.read();
        nickname_for(&nicknames.unwrap_or_else(PoisonError::into_inner), name)
    }

    fn custom_user_color(&self, user_id: &str) -> Option<Rgba> {
        let colors = self.colors.read().unwrap_or_else(PoisonError::into_inner);
        colors.get(user_id).copied()
    }

    fn set_custom_user_color(&self, user_id: &str, color: &str) {
        let parsed = crate::theme::parse_color(color);
        {
            let mut colors = self.colors.write().unwrap_or_else(PoisonError::into_inner);
            match parsed {
                Some(color) => colors.insert(user_id.to_owned(), color),
                None => colors.remove(user_id),
            };
        }
        if let Some(file) = &self.user_data {
            let path = format!("/users/{user_id}/color");
            let value = if parsed.is_some() { color } else { "" };
            saved::save_value(file, &path, value.into());
        }
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<ImageSet>> {
        let Some(emojis) = &self.emojis else {
            return vec![WordPart::Text(word.to_owned())];
        };
        let parts = emojis.parse(word).into_iter().map(|part| match part {
            EmojiPart::Emote(emote) => WordPart::Emoji(emote),
            EmojiPart::Text(text) => WordPart::Text(text.to_owned()),
        });
        parts.collect()
    }

    fn replace_short_codes(&self, text: &str) -> String {
        match &self.emojis {
            Some(emojis) => emojis.replace_short_codes(text),
            None => text.to_owned(),
        }
    }

    fn image_set(&self, images: [ImageUrl; 3]) -> ImageSet {
        image_set(&images)
    }

    fn shared_chat_icon(&self) -> ImageSet {
        ImageSet::from_image(resource!("twitch/sharedChat.png", 0.25))
    }

    fn automod_icon(&self) -> ImageSet {
        ImageSet::from_image(resource!("twitch/automod.png", 1.0))
    }

    fn gif(&self, id: &str) -> ImageSet {
        let image = |size: u32, scale| {
            let url = format!("https://media4.giphy.com/media/{id}/{size}.webp");
            Image::from_url(&Url::from(url.as_str()), scale, Some((size, size)))
        };
        ImageSet::new(image(100, 1.0), image(200, 0.5), Image::empty())
    }

    fn reply_button(&self) -> ImagePtr {
        resource!("buttons/replyDark.png", 0.15)
    }

    fn reply_thread_button(&self) -> ImagePtr {
        resource!("buttons/replyThreadDark.png", 0.15)
    }

    fn hides_blocked_terms(&self) -> bool {
        self.hide_blocked_terms.load(Relaxed) && self.rules.is_streaming()
    }

    fn suppresses_inline_whispers(&self) -> bool {
        self.suppress_whispers.load(Relaxed) && self.rules.is_streaming()
    }

    fn link_resolver(&self) -> Option<chat_model::message_builder::LinkResolver> {
        let links = self.links.clone();
        Some(Arc::new(move |url: &str| links.resolve(url)))
    }

    fn highlights(&self) -> Arc<Highlights> {
        let username = self.username.read().unwrap_or_else(PoisonError::into_inner);
        let revision = self.rules.revision();
        let mut current = lock(&self.highlights);
        if let Some((built, name, highlights)) = &*current
            && *built == revision
            && *name == *username
        {
            return highlights.clone();
        }
        let name = (!username.is_empty()).then_some(username.as_str());
        let highlights = Arc::new(self.rules.highlighter(name));
        *current = Some((revision, username.clone(), highlights.clone()));
        highlights
    }

    fn ignored_phrases(&self) -> Arc<[IgnorePhrase]> {
        let revision = self.rules.revision();
        let mut current = lock(&self.ignored);
        if let Some((built, phrases)) = &*current
            && *built == revision
        {
            return phrases.clone();
        }
        let phrases = self.rules.ignores.read();
        let phrases: Arc<[_]> = (*phrases.unwrap_or_else(PoisonError::into_inner))
            .as_slice()
            .into();
        *current = Some((revision, phrases.clone()));
        phrases
    }

    fn alert(&self, channel: &str, alert: &HighlightAlert) {
        let (channel, alert) = (channel.to_owned(), alert.clone());
        self.send(TwitchUpdate::Alert { channel, alert });
    }

    fn chat_logger(&self) -> Option<Arc<dyn ChatLogger<ImagePtr, ImageSet>>> {
        let logs = self.logs.clone()?;
        Some(logs)
    }

    fn live_changed(&self, change: &LiveChange) {
        self.send(TwitchUpdate::Live(change.clone()));
    }

    fn account_emotes_changed(&self) {
        self.send(TwitchUpdate::EmotesReloaded);
    }

    fn is_visible(&self, channel: &str) -> bool {
        let visible = self.visible.read().unwrap_or_else(PoisonError::into_inner);
        visible.contains(channel)
    }

    fn login_expired(&self, account: &TwitchAccount) {
        self.send(TwitchUpdate::LoginExpired(account.clone()));
    }

    fn save_accounts(&self, accounts: &AccountManager) {
        self.send(TwitchUpdate::SaveAccounts(accounts.clone()));
    }
}

/// The `Logs` folder beside `Themes`.
fn log_folder(themes: &Path) -> PathBuf {
    themes.with_file_name("Logs")
}

/// The colours in `user-data.json`.
fn user_colors(file: &Path) -> HashMap<String, Rgba> {
    let Some(serde_json::Value::Object(users)) = saved::read_value(file, "/users") else {
        return HashMap::new();
    };
    let users = users.into_iter().filter_map(|(id, data)| {
        let color = crate::theme::parse_color(data["color"].as_str()?)?;
        Some((id, color))
    });
    users.collect()
}

/// What Twitch needs to know when the application starts.
pub(crate) struct Start<'a> {
    pub(crate) saved: Option<&'a Saved>,
    pub(crate) rules: Arc<Rules>,
    pub(crate) emoji_set: &'a str,
    pub(crate) scrollback_limit: usize,
    /// The folder of `/cache/path`.
    pub(crate) cache_directory: Option<PathBuf>,
    pub(crate) updates: UnboundedSender<TwitchUpdate>,
}

/// The connection to Twitch.
pub(crate) struct Twitch {
    pub(crate) server: Arc<Server>,
    pub(crate) links: Arc<LinkResolver>,
    pronouns: Arc<Pronouns>,
    network: NetworkClient,
    host: Arc<Host>,
    pub(crate) updates: UnboundedSender<TwitchUpdate>,
    connected: AtomicBool,
    /// Last, as the others may still use it when they are dropped.
    runtime: Option<Runtime>,
}

impl Drop for Twitch {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // must not wait for requests while the window closes
            runtime.shutdown_background();
        }
    }
}

impl Twitch {
    /// Reads the settings. Nothing is asked of Twitch before [`Self::connect`].
    pub(crate) fn new(start: Start<'_>) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("twitch")
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        let _entered = runtime.enter();
        let network = NetworkClient::new().map_err(|error| error.to_string())?;
        let lookup = |path: &str| start.saved.and_then(|saved| saved.settings.value(path));
        let values = Values(&lookup);
        let emojis = Emojis::embedded()
            .map(|mut emojis| {
                emojis.set_emoji_set(start.emoji_set);
                emojis
            })
            .inspect_err(|error| tracing::warn!(%error, "could not load the emoji"))
            .ok();

        let changed = start.updates.clone();
        let link_url = std::env::var("CHATTERINO2_LINK_RESOLVER_URL");
        let links = LinkResolver::new(
            network.clone(),
            link_url.as_deref().unwrap_or(API_URL),
            settings::link_settings(&values),
            runtime.handle().clone(),
            move |_: &LinkInfo| {
                let _ = changed.send(TwitchUpdate::LinkResolved);
            },
        );
        let accounts = start
            .saved
            .map(|saved| twitch_accounts::load(&saved.settings));
        let accounts = accounts.unwrap_or_default();
        let data_file = start
            .saved
            .map(|saved| saved.settings.file().with_file_name(USER_DATA));
        let may_save = start.saved.is_some_and(|saved| saved.file.is_some());
        let host = Arc::new(Host {
            updates: start.updates.clone(),
            rules: start.rules,
            emojis,
            username: RwLock::new(accounts.current().username.clone()),
            highlights: Mutex::default(),
            ignored: Mutex::default(),
            colors: RwLock::new(data_file.as_deref().map(user_colors).unwrap_or_default()),
            user_data: data_file.filter(|_| may_save),
            links: links.clone(),
            logs: start.saved.filter(|_| may_save).map(|saved| {
                let settings = LogSettings::read(&saved.settings, &log_folder(&saved.themes));
                Arc::new(ChatLogs::new(settings))
            }),
            suppress_whispers: values.flag(SUPPRESS_WHISPERS, true).into(),
            hide_blocked_terms: values.flag(HIDE_BLOCKED_TERMS, true).into(),
            visible: RwLock::default(),
        });
        let make_images: MakeImages<ImageSet> = Arc::new(|images| image_set(&images));
        let providers = EmoteProviders::new(
            network.clone(),
            &WebSocketPool::new("emotes"),
            ProviderUrls::new(env!("CARGO_PKG_VERSION")),
            start.cache_directory,
            settings::provider_settings(&values),
            &make_images,
            runtime.handle(),
        );
        let pronouns = Arc::new(Pronouns::new(network.clone(), pronouns::API_URL));
        let server = TwitchServer::new(
            host.clone(),
            Arc::new(Moderation {
                style: settings::timeout_stack_style(&values),
                time_of_day: local_time,
            }),
            network.clone(),
            Helix::new(network.clone()),
            providers,
            settings::twitch_settings(&values, start.scrollback_limit),
            accounts,
        );
        drop(_entered);
        Ok(Self {
            server,
            links,
            pronouns,
            network,
            host,
            updates: start.updates,
            connected: false.into(),
            runtime: Some(runtime),
        })
    }

    /// Every emoji.
    pub(crate) fn emojis(&self) -> &[EmojiData] {
        self.host.emojis.as_ref().map_or(&[], Emojis::emojis)
    }

    /// Connects to Twitch and the emote providers.
    pub(crate) fn connect(&self, saved: Option<&Saved>) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let lookup = |path: &str| saved.and_then(|saved| saved.settings.value(path));
        let mode = settings::read_mode(&Values(&lookup));
        let connector = match StreamConnector::from_env() {
            Ok(connector) => connector,
            Err(error) => {
                tracing::warn!(%error, "ignoring the proxy for Twitch");
                StreamConnector::direct()
            }
        };
        let _entered = runtime.enter();
        let mut options = ServerOptions::new(connector, mode, env!("CARGO_PKG_VERSION"));
        options.address = address();
        self.server.start(options);
        self.connected.store(true, Relaxed);
        let providers = self.server.providers().clone();
        runtime.spawn(async move { providers.load_globals().await });
    }

    /// Takes the settings that changed, for new messages and channels.
    pub(crate) fn settings_changed(
        &self,
        lookup: &dyn Fn(&str) -> Option<serde_json::Value>,
        scrollback_limit: usize,
    ) {
        let values = Values(lookup);
        let settings = settings::twitch_settings(&values, scrollback_limit);
        self.server.set_settings(settings);
        let host = &self.host;
        host.suppress_whispers
            .store(values.flag(SUPPRESS_WHISPERS, true), Relaxed);
        host.hide_blocked_terms
            .store(values.flag(HIDE_BLOCKED_TERMS, true), Relaxed);
        self.links.set_settings(settings::link_settings(&values));
        let providers = self.server.providers();
        let before = providers.settings();
        providers.set_settings(settings::provider_settings(&values));
        if self.connected.load(Relaxed) {
            self.load_changed_emotes(&before);
        }
    }

    /// Takes the settings of the chat logs. `folder` is where they go unless the user chose
    /// another place.
    pub(crate) fn log_settings_changed(&self, settings: &SettingsStore, folder: &Path) {
        if let Some(logs) = &self.host.logs {
            logs.set_settings(LogSettings::read(settings, folder));
        }
    }

    /// Loads the emotes that a setting turned on, and drops those that one turned off.
    fn load_changed_emotes(&self, before: &ProviderSettings) {
        let providers = self.server.providers();
        let now = providers.settings();
        let globals = |settings: &ProviderSettings| {
            (
                settings.bttv_global,
                settings.ffz_global,
                settings.seventv_global,
            )
        };
        if let Some(runtime) = &self.runtime
            && globals(before) != globals(&now)
        {
            let providers = providers.clone();
            runtime.spawn(async move { providers.load_globals().await });
        }
        for channel in self.server.channels() {
            if before.bttv_channel != now.bttv_channel {
                self.server.refresh_bttv_emotes(&channel, false);
            }
            if before.ffz_channel != now.ffz_channel {
                self.server.refresh_ffz_emotes(&channel, false);
            }
            if before.seventv_channel != now.seventv_channel
                || before.show_unlisted_seventv != now.show_unlisted_seventv
            {
                self.server.refresh_seventv_emotes(&channel, false);
            }
        }
    }

    /// The user goes by another name now.
    pub(crate) fn set_username(&self, name: &str) {
        let mut username = self
            .host
            .username
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        name.clone_into(&mut username);
    }

    /// The names of the channels on screen, which are joined first.
    pub(crate) fn set_visible(&self, channels: HashSet<String>) {
        *self
            .host
            .visible
            .write()
            .unwrap_or_else(PoisonError::into_inner) = channels;
    }

    /// Tells the window what happens in a channel, for the split with this view.
    pub(crate) fn listen(&self, view: EntityId, chat: &Chat) -> Listening {
        let channel = chat.channel();
        let updates = self.updates.clone();
        let subscription = channel.subscribe(move |event| {
            let change = match event {
                ChannelEvent::MessageAppended {
                    message,
                    overriding_flags,
                } => {
                    let flags = overriding_flags.unwrap_or_else(|| message.flags.get());
                    MessagesChange::Added(message.clone(), flags)
                }
                ChannelEvent::MessageReplaced {
                    previous,
                    replacement,
                    ..
                } => MessagesChange::Replaced {
                    previous: previous.clone(),
                    replacement: replacement.clone(),
                },
                ChannelEvent::MessagesAddedAtStart(_) | ChannelEvent::FilledInMessages(_) => {
                    MessagesChange::Reloaded
                }
                ChannelEvent::MessagesCleared => MessagesChange::Cleared,
                ChannelEvent::DisplayNameChanged => {
                    let _ = updates.send(TwitchUpdate::Channel(view));
                    return;
                }
            };
            let _ = updates.send(TwitchUpdate::Messages(view, change));
        });
        let forwarding = match (chat, &self.runtime) {
            (Chat::Twitch(channel), Some(runtime)) => {
                let (mut events, updates) = (channel.events(), self.updates.clone());
                let task = runtime.spawn(async move {
                    loop {
                        match events.recv().await {
                            Err(RecvError::Closed) => return,
                            // some were missed, which may have been these
                            Ok(
                                TwitchChannelEvent::PinnedMessageChanged
                                | TwitchChannelEvent::UserStateChanged,
                            )
                            | Err(RecvError::Lagged(_)) => {
                                let _ = updates.send(TwitchUpdate::Pin(view));
                            }
                            Ok(_) => {}
                        }
                        let _ = updates.send(TwitchUpdate::Channel(view));
                    }
                });
                Some(task.abort_handle())
            }
            _ => None,
        };
        Listening {
            chat: chat.clone(),
            subscription,
            forwarding,
        }
    }
}

fn address() -> IrcServerAddress {
    let default = IrcServerAddress::default();
    let read = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let port = read("CHATTERINO2_TWITCH_SERVER_PORT").and_then(|port| port.parse().ok());
    // `QVariant::toBool` of a text
    let secure = read("CHATTERINO2_TWITCH_SERVER_SECURE")
        .map(|value| !matches!(value.to_lowercase().as_str(), "0" | "false"));
    IrcServerAddress {
        host: read("CHATTERINO2_TWITCH_SERVER_HOST").unwrap_or(default.host),
        port: port.unwrap_or(default.port),
        secure: secure.unwrap_or(default.secure),
    }
}

/// What a split on Twitch shows.
#[derive(Clone)]
pub(crate) enum Chat {
    Twitch(Arc<ServerChannel>),
    /// `/mentions`, `/whispers`, `/live` or `/automod`.
    Special(Arc<AnyChannel>),
}

impl Chat {
    pub(crate) fn channel(&self) -> &AnyChannel {
        match self {
            Self::Twitch(channel) => channel.channel(),
            Self::Special(channel) => channel,
        }
    }

    /// Where a command typed here runs.
    pub(crate) fn place(&self) -> Place<ImagePtr, ImageSet> {
        match self {
            Self::Twitch(channel) => Place::Twitch(channel.clone()),
            Self::Special(channel) => Place::Other(channel.clone()),
        }
    }
}

/// Keeps a split told about its channel.
pub(crate) struct Listening {
    chat: Chat,
    subscription: ChannelSubscription,
    forwarding: Option<AbortHandle>,
}

#[cfg(test)]
impl Listening {
    /// Stops the events that come from another thread, so that a test can tell the window itself.
    pub(crate) fn stop_forwarding(&self) {
        self.forwarding.iter().for_each(AbortHandle::abort);
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.chat.channel().unsubscribe(self.subscription);
        if let Some(task) = &self.forwarding {
            task.abort();
        }
    }
}
