// SPDX-License-Identifier: MIT
//! Loads from the providers. Ported from the loading parts of `src/providers/bttv/`,
//! `src/providers/ffz/`, `src/providers/seventv/` and `src/providers/twitch/TwitchChannel.cpp`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::time::Duration;

use chat_model::element::BadgeVariant;
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{EmoteMap, EmotePtr};
use chat_net::backoff::fetch_with_backoff_result;
use chat_net::{
    AfterMessage, NetworkClient, NetworkRequestType, NetworkResult, PubSubManager,
    SharedSubscriptions, Subscription, SubscriptionGuard, WebSocketPool,
};
use chat_util::badge_registry::{BadgeRegistry, BadgeUser};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::badges::{BadgeEmote, ProviderBadge};
use crate::bttv::{self, BttvBadgeFactory};
use crate::bttv_events::{BttvMessage, BttvTopic, broadcast_me};
use crate::cache::ResponseCache;
use crate::chatterino::ChatterinoBadges;
use crate::ffz::{self, FfzBadges, FfzChannelBadges};
use crate::images::{MakeImages, Maker, int, list, text};
use crate::seventv::events::{
    CosmeticKind, EmoteAdded, EmoteChange, EmoteRemoved, EmoteRenamed, EmoteSetChanged,
    ServerMessage, SeventvTopic,
};
use crate::seventv::paints::{Paint, Paints};
use crate::seventv::personal::PersonalEmotes;
use crate::seventv::{
    self, EmoteRules, EmoteSetKind, PERSONAL_SET, Platform, SeventvBadgeFactory, SeventvUser,
};

const BTTV: &str = "betterttv";
const FFZ: &str = "frankerfacez";
const SEVENTV: &str = "seventv";

const TIMEOUT_MS: u64 = 20_000;
/// How long 7TV may be silent before it tells its own interval, in intervals of 25 seconds.
const SILENT_INTERVALS: u32 = 3;
const DEFAULT_INTERVAL: Duration = Duration::from_secs(25);

/// The settings of the providers.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct ProviderSettings {
    /// `enableBTTVGlobalEmotes`
    pub bttv_global: bool,
    /// `enableBTTVChannelEmotes`
    pub bttv_channel: bool,
    /// `enableBTTVLiveUpdates`, and whether channel emotes or badges are shown. Only read once.
    pub bttv_live_updates: bool,
    /// `sendBTTVActivity`
    pub send_bttv_activity: bool,
    /// `enableFFZGlobalEmotes`
    pub ffz_global: bool,
    /// `enableFFZChannelEmotes`
    pub ffz_channel: bool,
    /// `enableSevenTVGlobalEmotes`
    pub seventv_global: bool,
    /// `enableSevenTVChannelEmotes`
    pub seventv_channel: bool,
    /// `enableSevenTVPersonalEmotes`
    pub seventv_personal: bool,
    /// `enableSevenTVEventAPI`. Only read once.
    pub seventv_events: bool,
    /// `sendSevenTVActivity`
    pub send_seventv_activity: bool,
    /// `showUnlistedSevenTVEmotes`
    pub show_unlisted_seventv: bool,
    /// `animateSevenTVBadges`
    pub animate_seventv_badges: bool,
    /// `allowAvifImages`
    pub allow_avif: bool,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            bttv_global: true,
            bttv_channel: true,
            bttv_live_updates: true,
            send_bttv_activity: true,
            ffz_global: true,
            ffz_channel: true,
            seventv_global: true,
            seventv_channel: true,
            seventv_personal: true,
            seventv_events: true,
            send_seventv_activity: true,
            show_unlisted_seventv: false,
            animate_seventv_badges: true,
            allow_avif: true,
        }
    }
}

/// Where the providers are.
#[derive(Debug, Clone)]
pub struct ProviderUrls {
    /// BetterTTV's API.
    pub bttv: String,
    /// BetterTTV's events.
    pub bttv_events: String,
    /// FrankerFaceZ's API.
    pub ffz: String,
    /// 7TV's API.
    pub seventv: String,
    /// 7TV's events.
    pub seventv_events: String,
    /// The badges of Chatterino.
    pub chatterino_badges: String,
}

impl ProviderUrls {
    /// The usual ones. `version` is that of the application.
    pub fn new(version: &str) -> Self {
        Self {
            bttv: "https://api.betterttv.net/3/cached".to_owned(),
            bttv_events: "wss://sockets.betterttv.net/ws".to_owned(),
            ffz: "https://api.frankerfacez.com/v1".to_owned(),
            seventv: "https://7tv.io/v3".to_owned(),
            seventv_events: format!("wss://events.7tv.io/v3?app=Chatterino&version={version}"),
            chatterino_badges: "https://api.chatterino.com/badges".to_owned(),
        }
    }
}

/// What a channel or the application should know.
#[derive(Debug, Clone)]
pub enum ProviderEvent<Set> {
    /// The Twitch channel with this ID got a BetterTTV emote, see
    /// [`EmoteProviders::add_bttv_emote`].
    BttvAdded {
        /// The channel.
        channel_id: String,
        /// The emote.
        emote: Value,
    },
    /// A BetterTTV emote was changed, see [`EmoteProviders::update_bttv_emote`].
    BttvUpdated {
        /// The channel.
        channel_id: String,
        /// The emote.
        emote: Value,
    },
    /// The channel lost a BetterTTV emote, see [`EmoteProviders::remove_bttv_emote`].
    BttvRemoved {
        /// The channel.
        channel_id: String,
        /// The emote.
        emote_id: String,
    },
    /// See [`EmoteProviders::add_seventv_emote`].
    SeventvAdded(EmoteAdded),
    /// See [`EmoteProviders::rename_seventv_emote`].
    SeventvRenamed(EmoteRenamed),
    /// See [`EmoteProviders::remove_seventv_emote`].
    SeventvRemoved(EmoteRemoved),
    /// A 7TV user has another emote set, see [`EmoteProviders::emote_set`].
    SeventvSetChanged(EmoteSetChanged),
    /// Users got emotes for all channels, which their last messages may have.
    PersonalEmotes {
        /// The users.
        users: Vec<SeventvUser>,
        /// The emotes.
        emotes: Arc<EmoteMap<Set>>,
    },
    /// Two accounts are of the same user.
    KickAccount {
        /// The ID of the account at Twitch.
        twitch_id: String,
        /// The ID of the account at Kick.
        kick_id: u64,
    },
    /// Names look different now, so they need to be drawn again.
    PaintsChanged,
}

/// A channel's FrankerFaceZ emotes and badges.
#[derive(Debug, Clone)]
pub struct FfzChannel<Set> {
    /// The emotes.
    pub emotes: Arc<EmoteMap<Set>>,
    /// The badges. None while only the emotes from the last time are known.
    pub badges: Option<FfzChannelBadges<Set>>,
}

/// What 7TV calls a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeventvChannel {
    /// The ID of the channel's owner.
    pub user_id: String,
    /// The ID of the channel's emote set.
    pub set_id: String,
    /// Which of the owner's connected accounts the channel is.
    pub connection_index: usize,
}

/// Keeps the events of a channel coming, apart from those about its 7TV emotes.
#[derive(Debug)]
pub struct ChannelSubscriptions {
    /// Keeps them coming.
    _guards: Vec<SubscriptionGuard>,
}

struct Globals<Set> {
    bttv: Arc<EmoteMap<Set>>,
    ffz: Arc<EmoteMap<Set>>,
    seventv: Arc<EmoteMap<Set>>,
}

type OnEvent<Set> = Box<dyn Fn(&ProviderEvent<Set>) + Send + Sync>;
type SeventvBadges<Set> = BadgeRegistry<SeventvBadgeFactory<Set>>;

/// The emotes, badges and paints of all providers.
pub struct EmoteProviders<Set: 'static> {
    network: NetworkClient,
    urls: ProviderUrls,
    cache: ResponseCache,
    settings: Arc<RwLock<Arc<ProviderSettings>>>,
    globals: Mutex<Globals<Set>>,
    bttv: Maker<Set>,
    ffz: Maker<Set>,
    seventv: Maker<Set>,
    bttv_badges: BadgeRegistry<BttvBadgeFactory<Set>>,
    seventv_badges: SeventvBadges<Set>,
    ffz_badges: Mutex<Arc<FfzBadges<Set>>>,
    chatterino_badges: Mutex<ChatterinoBadges<Set>>,
    personal: Mutex<PersonalEmotes<Set>>,
    /// Who got emote sets that have no emotes yet, by the ID of the set.
    waiting_sets: Mutex<HashMap<String, Vec<SeventvUser>>>,
    paints: RwLock<Paints>,
    bttv_events: Option<Arc<SharedSubscriptions<BttvTopic>>>,
    seventv_events: Option<Arc<SharedSubscriptions<SeventvTopic>>>,
    on_event: RwLock<Vec<OnEvent<Set>>>,
}

impl<Set> std::fmt::Debug for EmoteProviders<Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmoteProviders")
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn get(settings: &RwLock<Arc<ProviderSettings>>) -> Arc<ProviderSettings> {
    let settings = settings.read().unwrap_or_else(PoisonError::into_inner);
    settings.clone()
}

/// The lines that a channel shows after its emotes were loaded.
fn lines_after(result: &NetworkResult, name: &str, manual: bool, cached: bool) -> Vec<String> {
    if result.status() == Some(404) {
        // The provider doesn't know the channel.
        let line = format!("This channel has no {name} channel emotes.");
        return manual.then_some(line).into_iter().collect();
    }
    let error = result.format_error();
    tracing::warn!(target: "emotes", "can't fetch {name} channel emotes: {error}");
    let line = format!("Failed to fetch {name} channel emotes. (Error: {error})");
    let fallback = cached.then(|| format!("Using cached {name} emotes as fallback."));
    std::iter::once(line).chain(fallback).collect()
}

fn reloaded_line(name: &str, manual: bool, has_emotes: bool) -> Vec<String> {
    let line = if has_emotes {
        format!("{name} channel emotes reloaded.")
    } else {
        format!("This channel has no {name} channel emotes.")
    };
    manual.then_some(line).into_iter().collect()
}

impl<Set: Clone + PartialEq + Send + Sync> EmoteProviders<Set> {
    /// Nothing is loaded yet, see [`Self::load_globals`]. Answers are kept in `cache_folder`, if
    /// there is one. Connects on `runtime` once a channel needs it.
    pub fn new(
        network: NetworkClient,
        sockets: &WebSocketPool,
        urls: ProviderUrls,
        cache_folder: Option<PathBuf>,
        settings: ProviderSettings,
        make_images: &MakeImages<Set>,
        runtime: &Handle,
    ) -> Arc<Self> {
        let (bttv_on, seventv_on) = (settings.bttv_live_updates, settings.seventv_events);
        let settings = Arc::new(RwLock::new(Arc::new(settings)));
        let badge_settings = settings.clone();
        let badge_rules = move || {
            let settings = get(&badge_settings);
            (settings.animate_seventv_badges, settings.allow_avif)
        };
        let maker = || Maker::new(make_images.clone());
        Arc::new_cyclic(|this: &Weak<Self>| {
            let weak = this.clone();
            let on_bttv = move |message: &[u8]| {
                if let (Some(this), Some(message)) = (weak.upgrade(), BttvMessage::parse(message)) {
                    this.handle_bttv(message);
                }
                AfterMessage::Nothing
            };
            let weak = this.clone();
            let on_seventv =
                move |message: &[u8]| match (weak.upgrade(), ServerMessage::parse(message)) {
                    (_, Some(ServerMessage::Hello(interval))) => {
                        AfterMessage::SilenceLimit(interval * SILENT_INTERVALS)
                    }
                    (_, Some(ServerMessage::Reconnect)) => AfterMessage::Reconnect,
                    (Some(this), Some(message)) => {
                        this.handle_seventv(message);
                        AfterMessage::Nothing
                    }
                    _ => AfterMessage::Nothing,
                };
            let bttv_events = bttv_on
                .then(|| connect(sockets, &urls.bttv_events, runtime, on_bttv, None))
                .flatten();
            let silence_limit = Some(DEFAULT_INTERVAL * SILENT_INTERVALS);
            let seventv_events = seventv_on
                .then(|| {
                    connect(
                        sockets,
                        &urls.seventv_events,
                        runtime,
                        on_seventv,
                        silence_limit,
                    )
                })
                .flatten();
            Self {
                network,
                urls,
                cache: ResponseCache {
                    folder: cache_folder,
                },
                settings,
                globals: Mutex::new(Globals {
                    bttv: Arc::default(),
                    ffz: Arc::default(),
                    seventv: Arc::default(),
                }),
                bttv: maker(),
                ffz: maker(),
                seventv: maker(),
                bttv_badges: BadgeRegistry::new(BttvBadgeFactory(make_images.clone())),
                seventv_badges: BadgeRegistry::new(SeventvBadgeFactory {
                    make_images: make_images.clone(),
                    rules: Box::new(badge_rules),
                }),
                ffz_badges: Mutex::default(),
                chatterino_badges: Mutex::default(),
                personal: Mutex::default(),
                waiting_sets: Mutex::default(),
                paints: RwLock::default(),
                bttv_events,
                seventv_events,
                on_event: RwLock::default(),
            }
        })
    }

    /// The settings.
    pub fn settings(&self) -> Arc<ProviderSettings> {
        get(&self.settings)
    }

    /// Changes the settings. Emotes stay until they are loaded again.
    pub fn set_settings(&self, settings: ProviderSettings) {
        let mut current = self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *current = Arc::new(settings);
    }

    /// Calls `on_event` with all events from now on. It must not block.
    pub fn listen(&self, on_event: impl Fn(&ProviderEvent<Set>) + Send + Sync + 'static) {
        let mut listeners = self
            .on_event
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.push(Box::new(on_event));
    }

    fn send(&self, event: &ProviderEvent<Set>) {
        let listeners = self.on_event.read().unwrap_or_else(PoisonError::into_inner);
        for on_event in listeners.iter() {
            on_event(event);
        }
    }

    fn rules(&self) -> EmoteRules {
        let settings = self.settings();
        EmoteRules {
            show_unlisted: settings.show_unlisted_seventv,
            allow_avif: settings.allow_avif,
        }
    }

    // ---- emotes and badges that are the same everywhere ----

    /// Loads the emotes that all channels have, and the badges of FrankerFaceZ and Chatterino.
    pub async fn load_globals(&self) {
        tokio::join!(
            self.load_bttv_globals(),
            self.load_ffz_globals(),
            self.load_seventv_globals(),
            self.load_ffz_badges(),
            self.load_chatterino_badges(),
        );
    }

    /// Loads something that all channels have. `apply` gets the last answer first.
    async fn load_global(
        &self,
        is_enabled: bool,
        provider: &'static str,
        url: String,
        apply: impl Fn(&Value),
    ) {
        if !is_enabled {
            apply(&Value::Null);
            return;
        }
        if let Some(answer) = self.cache.read("global", provider) {
            apply(&answer);
        }
        let result = self.get(&url).await;
        match result.parse_json().filter(|_| result.is_success()) {
            Some(answer) => {
                self.cache.write("global", provider, result.get_data());
                apply(&answer);
            }
            None => {
                let error = result.format_error();
                tracing::warn!(target: "emotes", "can't fetch global {provider} emotes: {error}");
            }
        }
    }

    /// Loads BetterTTV's global emotes, or drops them if they are turned off.
    pub async fn load_bttv_globals(&self) {
        let url = format!("{}/emotes/global", self.urls.bttv);
        let is_enabled = self.settings().bttv_global;
        let apply = |answer: &Value| {
            let mut globals = lock(&self.globals);
            globals.bttv = Arc::new(bttv::parse_global(answer, &self.bttv, &globals.bttv));
        };
        self.load_global(is_enabled, BTTV, url, apply).await;
    }

    /// Loads FrankerFaceZ's global emotes, or drops them if they are turned off.
    pub async fn load_ffz_globals(&self) {
        let url = format!("{}/set/global", self.urls.ffz);
        let is_enabled = self.settings().ffz_global;
        let apply = |answer: &Value| {
            let emotes = ffz::parse_global(answer, &self.ffz);
            lock(&self.globals).ffz = Arc::new(emotes);
        };
        self.load_global(is_enabled, FFZ, url, apply).await;
    }

    /// Loads 7TV's global emotes, or drops them if they are turned off.
    pub async fn load_seventv_globals(&self) {
        let url = format!("{}/emote-sets/global", self.urls.seventv);
        let is_enabled = self.settings().seventv_global;
        let apply = |answer: &Value| {
            let kind = EmoteSetKind::Global;
            let emotes = seventv::parse_emotes(answer, kind, self.rules(), &self.seventv);
            lock(&self.globals).seventv = Arc::new(emotes);
        };
        self.load_global(is_enabled, SEVENTV, url, apply).await;
    }

    /// Loads the badges of FrankerFaceZ.
    pub async fn load_ffz_badges(&self) {
        let result = self.get(&format!("{}/badges/ids", self.urls.ffz)).await;
        if let Some(answer) = result.parse_json().filter(|_| result.is_success()) {
            let badges = Arc::new(FfzBadges::parse(&answer, &self.ffz));
            *lock(&self.ffz_badges) = badges;
        } else {
            let error = result.format_error();
            tracing::warn!(target: "emotes", "can't fetch badges of FrankerFaceZ: {error}");
        }
    }

    async fn load_chatterino_badges(&self) {
        let result = self.get(&self.urls.chatterino_badges).await;
        if let Some(answer) = result.parse_json().filter(|_| result.is_success()) {
            let badges = ChatterinoBadges::parse(&answer, &self.ffz);
            *lock(&self.chatterino_badges) = badges;
        }
    }

    /// The emotes that all channels have, of BetterTTV, FrankerFaceZ and 7TV.
    pub fn global_emotes(&self) -> [Arc<EmoteMap<Set>>; 3] {
        let globals = lock(&self.globals);
        [
            globals.bttv.clone(),
            globals.ffz.clone(),
            globals.seventv.clone(),
        ]
    }

    /// Puts these in their place, in the same order. For tests, which load nothing.
    pub fn set_global_emotes(&self, [bttv, ffz, seventv]: [Arc<EmoteMap<Set>>; 3]) {
        let mut globals = lock(&self.globals);
        globals.bttv = bttv;
        globals.ffz = ffz;
        globals.seventv = seventv;
    }

    /// The emote with this name that all channels have.
    pub fn global_emote(&self, name: &str) -> Option<EmotePtr<Set>> {
        let globals = lock(&self.globals);
        let mut emotes = [&globals.ffz, &globals.bttv, &globals.seventv].into_iter();
        emotes.find_map(|emotes| emotes.0.get(name).cloned())
    }

    /// The badges of a Twitch user. `of_channel` are the IDs of the FrankerFaceZ badges that the
    /// user only has in the channel.
    pub fn twitch_badges(&self, user_id: &str, of_channel: &[i64]) -> Vec<ProviderBadge<Set>> {
        let chatterino = lock(&self.chatterino_badges).of_twitch_user(user_id);
        let chatterino = chatterino.map(BadgeEmote);
        let chatterino = plain_badge(chatterino, MessageElementFlags::BADGE_CHATTERINO);
        let mut badges: Vec<_> = chatterino.into_iter().collect();
        let ffz = lock(&self.ffz_badges).clone();
        let ffz = ffz.of_user(user_id, of_channel).into_iter();
        badges.extend(ffz.map(|badge| ProviderBadge {
            emote: badge.emote,
            flag: MessageElementFlags::BADGE_FFZ,
            variant: BadgeVariant::Ffz(badge.color),
        }));
        let bttv = self.bttv_badges.badge(user_id);
        badges.extend(plain_badge(bttv, MessageElementFlags::BADGE_BTTV));
        let seventv = self.seventv_badges.badge(user_id);
        badges.extend(plain_badge(seventv, MessageElementFlags::BADGE_SEVEN_TV));
        badges
    }

    /// The badges of a Kick user.
    pub fn kick_badges(&self, user_id: u64) -> Vec<ProviderBadge<Set>> {
        let chatterino = lock(&self.chatterino_badges).of_kick_user(user_id);
        let chatterino = chatterino.map(BadgeEmote);
        let seventv = self.seventv_badges.kick_badge(user_id);
        let mut badges = Vec::new();
        badges.extend(plain_badge(
            chatterino,
            MessageElementFlags::BADGE_CHATTERINO,
        ));
        badges.extend(plain_badge(seventv, MessageElementFlags::BADGE_SEVEN_TV));
        badges
    }

    // ---- personal emotes and paints ----

    /// The 7TV emote with this name that a Twitch user has in all channels.
    pub fn twitch_personal_emote(&self, user_id: &str, name: &str) -> Option<EmotePtr<Set>> {
        let is_enabled = self.settings().seventv_personal;
        let personal = is_enabled.then(|| lock(&self.personal))?;
        personal.of_twitch_user(user_id, name)
    }

    /// The 7TV emote with this name that a Kick user has in all channels.
    pub fn kick_personal_emote(&self, user_id: u64, name: &str) -> Option<EmotePtr<Set>> {
        let is_enabled = self.settings().seventv_personal;
        let personal = is_enabled.then(|| lock(&self.personal))?;
        personal.of_kick_user(user_id, name)
    }

    /// All 7TV emotes that a Twitch user has in all channels.
    pub fn twitch_personal_emotes(&self, user_id: &str) -> Vec<Arc<EmoteMap<Set>>> {
        if self.settings().seventv_personal {
            lock(&self.personal).sets_of_twitch_user(user_id)
        } else {
            Vec::new()
        }
    }

    /// All 7TV emotes that a Kick user has in all channels.
    pub fn kick_personal_emotes(&self, user_id: u64) -> Vec<Arc<EmoteMap<Set>>> {
        if self.settings().seventv_personal {
            lock(&self.personal).sets_of_kick_user(user_id)
        } else {
            Vec::new()
        }
    }

    /// Closes the connections for live updates of 7TV, or only one, so that they are made again.
    pub fn reconnect_seventv(&self, one: bool) {
        if let Some(events) = &self.seventv_events {
            events.manager().reconnect(one);
        }
    }

    /// How the name of a user looks, by their login name.
    pub fn paint(&self, platform: Platform, name: &str) -> Option<Arc<Paint>> {
        let paints = self.paints.read().unwrap_or_else(PoisonError::into_inner);
        match platform {
            Platform::Twitch => paints.of_twitch_user(name),
            Platform::Kick => paints.of_kick_user(name),
        }
    }

    // ---- channels ----

    async fn get(&self, url: &str) -> NetworkResult {
        let request = self.network.request(NetworkRequestType::Get, url);
        match request.timeout(TIMEOUT_MS).send().await {
            Ok(result) => result,
            Err(error) => NetworkResult::err(error, None),
        }
    }

    /// Loads a Twitch channel's BetterTTV emotes. `apply` gets those from the last time first.
    /// Returns lines for the channel; `manual` is whether the user asked to load them.
    pub async fn load_bttv_channel(
        &self,
        channel_id: &str,
        channel_name: &str,
        manual: bool,
        apply: impl Fn(Arc<EmoteMap<Set>>),
    ) -> Vec<String> {
        const NAME: &str = "BetterTTV";
        if !self.settings().bttv_channel {
            apply(Arc::default());
            return Vec::new();
        }
        let parse = |answer: &Value| bttv::parse_channel(answer, channel_name, &self.bttv);
        let cached = self.cache.read(channel_id, BTTV);
        if let Some(answer) = &cached {
            apply(Arc::new(parse(answer)));
        }
        let url = format!("{}/users/twitch/{channel_id}", self.urls.bttv);
        let result = fetch_with_backoff_result(&self.network, &url).await;
        if !result.is_success() {
            return lines_after(&result, NAME, manual, cached.is_some());
        }
        self.cache.write(channel_id, BTTV, result.get_data());
        let emotes = parse(&result.parse_json().unwrap_or_default());
        let has_emotes = !emotes.0.is_empty();
        apply(Arc::new(emotes));
        reloaded_line(NAME, manual, has_emotes)
    }

    /// Loads a Twitch channel's FrankerFaceZ emotes and badges, like [`Self::load_bttv_channel`].
    pub async fn load_ffz_channel(
        &self,
        channel_id: &str,
        manual: bool,
        apply: impl Fn(FfzChannel<Set>),
    ) -> Vec<String> {
        const NAME: &str = "FrankerFaceZ";
        if !self.settings().ffz_channel {
            apply(FfzChannel {
                emotes: Arc::default(),
                badges: None,
            });
            return Vec::new();
        }
        let cached = self.cache.read(channel_id, FFZ);
        if let Some(answer) = &cached {
            apply(FfzChannel {
                emotes: Arc::new(ffz::parse_channel(answer, &self.ffz)),
                badges: None,
            });
        }
        let url = format!("{}/room/id/{channel_id}", self.urls.ffz);
        let result = fetch_with_backoff_result(&self.network, &url).await;
        if !result.is_success() {
            return lines_after(&result, NAME, manual, cached.is_some());
        }
        self.cache.write(channel_id, FFZ, result.get_data());
        let answer = result.parse_json().unwrap_or_default();
        let emotes = ffz::parse_channel(&answer, &self.ffz);
        let has_emotes = !emotes.0.is_empty();
        apply(FfzChannel {
            emotes: Arc::new(emotes),
            badges: Some(ffz::parse_channel_badges(&answer, &self.ffz)),
        });
        reloaded_line(NAME, manual, has_emotes)
    }

    /// Loads a channel's 7TV emotes, like [`Self::load_bttv_channel`]. `apply` also gets what 7TV
    /// calls the channel, once that is known.
    pub async fn load_seventv_channel(
        &self,
        platform: Platform,
        channel_id: &str,
        manual: bool,
        apply: impl Fn(Arc<EmoteMap<Set>>, Option<SeventvChannel>),
    ) -> Vec<String> {
        const NAME: &str = "7TV";
        if !self.settings().seventv_channel {
            apply(Arc::default(), None);
            return Vec::new();
        }
        let parse = |answer: &Value| {
            let set = &answer["emote_set"];
            seventv::parse_emotes(set, EmoteSetKind::Channel, self.rules(), &self.seventv)
        };
        let (cache_id, path) = match platform {
            Platform::Twitch => (channel_id.to_owned(), "twitch"),
            Platform::Kick => (format!("kick.{channel_id}"), "kick"),
        };
        let cached = self.cache.read(&cache_id, SEVENTV);
        if let Some(answer) = &cached {
            apply(Arc::new(parse(answer)), None);
        }
        let url = format!("{}/users/{path}/{channel_id}", self.urls.seventv);
        let result = self.get(&url).await;
        if !result.is_success() {
            return lines_after(&result, NAME, manual, cached.is_some());
        }
        self.cache.write(&cache_id, SEVENTV, result.get_data());
        let answer = result.parse_json().unwrap_or_default();
        let emotes = parse(&answer);
        let has_emotes = !emotes.0.is_empty();
        if has_emotes {
            let connections = list(&answer["user"]["connections"]);
            let index = connections
                .iter()
                .position(|connection| connection["platform"] == platform.as_str());
            let channel = SeventvChannel {
                user_id: text(&answer["user"]["id"]).to_owned(),
                set_id: text(&answer["emote_set"]["id"]).to_owned(),
                connection_index: index.unwrap_or(connections.len()),
            };
            apply(Arc::new(emotes), Some(channel));
        }
        reloaded_line(NAME, manual, has_emotes)
    }

    /// Reports the changes of a channel's 7TV user and emote set until the guard is dropped. The
    /// channel must know that they are for it before this is called.
    pub fn follow_seventv(&self, channel: &SeventvChannel) -> Option<SubscriptionGuard> {
        let is_known = |id: &&String| !id.is_empty();
        let user = Some(&channel.user_id).filter(is_known);
        let user = user.map(|id| SeventvTopic::User(id.clone()));
        let set = Some(&channel.set_id).filter(is_known);
        let set = set.map(|id| SeventvTopic::EmoteSet(id.clone()));
        let topics = user.into_iter().chain(set).collect();
        let events = self.seventv_events.as_ref();
        events.map(|events| events.subscribe(topics))
    }

    /// Reports the emotes of a channel and the cosmetics of its users. `user_id` is the ID of the
    /// user's own account on the platform, or empty.
    pub fn subscribe_channel(
        &self,
        platform: Platform,
        channel_id: &str,
        user_id: &str,
    ) -> ChannelSubscriptions {
        let bttv = self.bttv_events.as_ref();
        let bttv = bttv.filter(|_| platform == Platform::Twitch).map(|events| {
            let me = BttvTopic::Me {
                channel_id: channel_id.to_owned(),
                user_id: user_id.to_owned(),
            };
            events.subscribe(vec![BttvTopic::Channel(channel_id.to_owned()), me])
        });
        let seventv = self.seventv_events.as_ref();
        let seventv =
            seventv.map(|events| events.subscribe(SeventvTopic::of_channel(platform, channel_id)));
        ChannelSubscriptions {
            _guards: bttv.into_iter().chain(seventv).collect(),
        }
    }

    /// Loads an emote set. Returns its emotes and its name, or what went wrong.
    pub async fn emote_set(&self, set_id: &str) -> Result<(Arc<EmoteMap<Set>>, String), String> {
        let url = format!("{}/emote-sets/{set_id}", self.urls.seventv);
        let result = self.get(&url).await;
        if !result.is_success() {
            return Err(result.format_error());
        }
        let set = result.parse_json().unwrap_or_default();
        let kind = if int(&set["flags"]) & PERSONAL_SET != 0 {
            EmoteSetKind::Personal
        } else {
            EmoteSetKind::Channel
        };
        let emotes = seventv::parse_emotes(&set, kind, self.rules(), &self.seventv);
        Ok((Arc::new(emotes), text(&set["name"]).to_owned()))
    }

    /// Loads the 7TV ID and the personal emotes of the user's own account. None if the user isn't
    /// at 7TV.
    pub async fn load_own_user(&self, platform: Platform, user_id: &str) -> Option<String> {
        let path = platform.as_str().to_lowercase();
        let url = format!("{}/users/{path}/{user_id}", self.urls.seventv);
        let result = self.get(&url).await;
        if !result.is_success() {
            let error = result.format_error();
            tracing::debug!(target: "emotes", "can't load your 7TV user: {error}");
            return None;
        }
        let answer = result.parse_json()?;
        let user = &answer["user"];
        let id = Some(text(&user["id"])).filter(|id| !id.is_empty())?;
        let mut sets = list(&user["emote_sets"]).iter();
        if let Some(set) = sets.find(|set| int(&set["flags"]) & PERSONAL_SET != 0) {
            let set_id = text(&set["id"]);
            match self.emote_set(set_id).await {
                Ok((emotes, _)) => {
                    let user = match platform {
                        Platform::Twitch => SeventvUser::Twitch {
                            id: user_id.to_owned(),
                            name: String::new(),
                        },
                        Platform::Kick => SeventvUser::Kick {
                            id: user_id.parse().unwrap_or_default(),
                            name: String::new(),
                        },
                    };
                    let mut personal = lock(&self.personal);
                    personal.add(set_id, Arc::unwrap_or_clone(emotes));
                    personal.assign(set_id, &[user]);
                }
                Err(error) => {
                    tracing::debug!(target: "emotes", "can't load your personal emotes: {error}");
                }
            }
        }
        Some(id.to_owned())
    }

    /// Tells BetterTTV that the user wrote in a channel.
    pub fn send_bttv_activity(&self, channel_id: &str, user_id: &str) {
        if let Some(events) = &self.bttv_events
            && self.settings().send_bttv_activity
        {
            let message = broadcast_me(channel_id, user_id);
            events.manager().send_on_any(&message);
        }
    }

    /// Whether 7TV may know in which channels the user writes.
    pub fn sends_seventv_activity(&self) -> bool {
        let settings = self.settings();
        settings.seventv_events && settings.send_seventv_activity
    }

    /// The 7TV ID of a user, or what went wrong.
    pub async fn seventv_user_id(
        &self,
        platform: Platform,
        user_id: &str,
    ) -> Result<String, String> {
        let path = platform.as_str().to_lowercase();
        let url = format!("{}/users/{path}/{user_id}", self.urls.seventv);
        let result = self.get(&url).await;
        if !result.is_success() {
            return Err(result.format_error());
        }
        let answer = result.parse_json().unwrap_or_default();
        Ok(text(&answer["user"]["id"]).to_owned())
    }

    /// The 7TV ID of a user and the address of their picture there, which is empty if they have
    /// none. `None` if they aren't at 7TV.
    pub async fn seventv_avatar(
        &self,
        platform: Platform,
        user_id: &str,
    ) -> Option<(String, String)> {
        let path = platform.as_str().to_lowercase();
        let url = format!("{}/users/{path}/{user_id}", self.urls.seventv);
        let answer = self.get(&url).await;
        let answer = answer.is_success().then(|| answer.parse_json())??;
        let user = &answer["user"];
        let id = Some(text(&user["id"])).filter(|id| !id.is_empty())?;
        let mut avatar = text(&user["avatar_url"]).to_owned();
        if !avatar.is_empty() && !avatar.starts_with("https:") {
            avatar.insert_str(0, "https:");
        }
        Some((id.to_owned(), avatar))
    }

    /// Tells 7TV that the user with this 7TV ID wrote in a channel. Returns what went wrong.
    pub async fn send_seventv_activity(
        &self,
        platform: Platform,
        channel_id: &str,
        user_id: &str,
    ) -> Result<(), String> {
        let url = format!("{}/users/{user_id}/presences", self.urls.seventv);
        let body = json!({
            "kind": 1,
            "data": {"id": channel_id, "platform": platform.as_str()},
        });
        let request = self.network.request(NetworkRequestType::Post, &url);
        let result = request.json(&body).timeout(10_000).send().await;
        let error = match result {
            Ok(result) if result.is_success() => return Ok(()),
            Ok(result) => result.format_error(),
            Err(error) => error.to_string(),
        };
        tracing::debug!(target: "emotes", "can't update 7TV activity: {error}");
        Err(error)
    }

    // ---- changes of a channel's emotes ----

    /// Adds an emote of [`ProviderEvent::BttvAdded`], and returns it.
    pub fn add_bttv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        emote: &Value,
        channel_name: &str,
    ) -> EmotePtr<Set> {
        bttv::add(emotes, emote, channel_name, &self.bttv)
    }

    /// Changes an emote of [`ProviderEvent::BttvUpdated`]. Returns the old and the new one.
    pub fn update_bttv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        emote: &Value,
        channel_name: &str,
    ) -> Option<(EmotePtr<Set>, EmotePtr<Set>)> {
        bttv::update(emotes, emote, channel_name)
    }

    /// Removes an emote of [`ProviderEvent::BttvRemoved`], and returns it.
    pub fn remove_bttv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        emote_id: &str,
    ) -> Option<EmotePtr<Set>> {
        bttv::remove(emotes, emote_id)
    }

    /// Adds an emote of [`ProviderEvent::SeventvAdded`]. None if it isn't shown.
    pub fn add_seventv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        event: &EmoteAdded,
    ) -> Option<EmotePtr<Set>> {
        let kind = EmoteSetKind::Channel;
        seventv::add(emotes, &event.emote, kind, self.rules(), &self.seventv)
    }

    /// Renames an emote of [`ProviderEvent::SeventvRenamed`]. None if there is no such emote.
    pub fn rename_seventv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        event: &EmoteRenamed,
    ) -> Option<EmotePtr<Set>> {
        seventv::rename(emotes, &event.emote_id, &event.name, EmoteSetKind::Channel)
    }

    /// Removes an emote of [`ProviderEvent::SeventvRemoved`], and returns it.
    pub fn remove_seventv_emote(
        &self,
        emotes: &mut Arc<EmoteMap<Set>>,
        event: &EmoteRemoved,
    ) -> Option<EmotePtr<Set>> {
        seventv::remove(emotes, &event.emote_id, &event.name)
    }

    // ---- events ----

    fn handle_bttv(&self, message: BttvMessage) {
        let event = match message {
            BttvMessage::Added { channel_id, emote } => {
                ProviderEvent::BttvAdded { channel_id, emote }
            }
            BttvMessage::Updated { channel_id, emote } => {
                ProviderEvent::BttvUpdated { channel_id, emote }
            }
            BttvMessage::Removed {
                channel_id,
                emote_id,
            } => ProviderEvent::BttvRemoved {
                channel_id,
                emote_id,
            },
            BttvMessage::Badge { user_id, badge } => {
                let badge = self.bttv_badges.register_badge(&badge);
                self.bttv_badges.assign_badge_to_user(&badge, &user_id);
                return;
            }
        };
        self.send(&event);
    }

    fn handle_seventv(&self, message: ServerMessage) {
        match message {
            ServerMessage::Hello(_) | ServerMessage::Reconnect => {}
            ServerMessage::EmoteSet(set_id, changes) => {
                for change in changes {
                    self.handle_emote_change(&set_id, change);
                }
                // The users got this set before it had emotes.
                let set = lock(&self.personal).set(&set_id).cloned();
                let users = lock(&self.waiting_sets).remove(&set_id);
                if let (Some(users), Some(emotes)) = (users, set) {
                    self.send_personal(users, emotes);
                }
            }
            ServerMessage::UserUpdated(changes) => {
                for change in changes {
                    self.send(&ProviderEvent::SeventvSetChanged(change));
                }
            }
            ServerMessage::PersonalSetCreated(set_id) => lock(&self.personal).create(&set_id),
            ServerMessage::CosmeticCreated(kind, data) => match kind {
                CosmeticKind::Badge => {
                    self.seventv_badges.register_badge(&data);
                }
                CosmeticKind::Paint => {
                    let mut paints = self.paints.write().unwrap_or_else(PoisonError::into_inner);
                    paints.add(&data);
                }
                CosmeticKind::EmoteSet => {}
            },
            ServerMessage::Entitlement {
                is_new,
                kind,
                id,
                users,
            } => self.handle_entitlement(is_new, kind, &id, users),
        }
    }

    fn handle_emote_change(&self, set_id: &str, change: EmoteChange) {
        let mut personal = lock(&self.personal);
        let Some(emotes) = personal.set_mut(set_id) else {
            drop(personal);
            self.send(&match change {
                EmoteChange::Added(event) => ProviderEvent::SeventvAdded(event),
                EmoteChange::Renamed(event) => ProviderEvent::SeventvRenamed(event),
                EmoteChange::Removed(event) => ProviderEvent::SeventvRemoved(event),
            });
            return;
        };
        let kind = EmoteSetKind::Personal;
        match change {
            EmoteChange::Added(event) => {
                // 7TV tells about the emotes again for each channel of the user.
                if !emotes.0.contains_key(text(&event.emote["name"])) {
                    seventv::add(emotes, &event.emote, kind, self.rules(), &self.seventv);
                }
            }
            EmoteChange::Renamed(event) => {
                seventv::rename(emotes, &event.emote_id, &event.name, kind);
            }
            EmoteChange::Removed(event) => {
                seventv::remove(emotes, &event.emote_id, &event.name);
            }
        }
    }

    fn send_personal(&self, users: Vec<SeventvUser>, emotes: Arc<EmoteMap<Set>>) {
        if self.settings().seventv_personal {
            self.send(&ProviderEvent::PersonalEmotes { users, emotes });
        }
    }

    fn handle_entitlement(
        &self,
        is_new: bool,
        kind: CosmeticKind,
        id: &str,
        users: Vec<SeventvUser>,
    ) {
        if is_new {
            self.link_accounts(&users);
        }
        let badge_users: Vec<BadgeUser> = users.iter().map(SeventvUser::badge_user).collect();
        match (kind, is_new) {
            (CosmeticKind::Badge, true) => {
                self.seventv_badges.assign_badge_to_users(id, &badge_users);
            }
            (CosmeticKind::Badge, false) => {
                self.seventv_badges.clear_badge_from_users(id, &badge_users);
            }
            (CosmeticKind::Paint, _) => {
                let is_changed = {
                    let mut paints = self.paints.write().unwrap_or_else(PoisonError::into_inner);
                    if is_new {
                        paints.assign(id, &users)
                    } else {
                        paints.clear(id, &users)
                    }
                };
                if is_changed {
                    self.send(&ProviderEvent::PaintsChanged);
                }
            }
            (CosmeticKind::EmoteSet, true) => {
                let set = {
                    let mut personal = lock(&self.personal);
                    let is_assigned = personal.assign(id, &users);
                    personal.set(id).filter(|_| is_assigned).cloned()
                };
                match set {
                    Some(emotes) if emotes.0.is_empty() => {
                        lock(&self.waiting_sets).insert(id.to_owned(), users);
                    }
                    Some(emotes) => self.send_personal(users, emotes),
                    None => {}
                }
            }
            (CosmeticKind::EmoteSet, false) => {}
        }
    }

    fn link_accounts(&self, users: &[SeventvUser]) {
        let twitch = users.iter().rev().find_map(|user| match user {
            SeventvUser::Twitch { id, .. } if !id.is_empty() => Some(id),
            _ => None,
        });
        let kick = users.iter().rev().find_map(|user| match user {
            SeventvUser::Kick { id, .. } if *id != 0 => Some(*id),
            _ => None,
        });
        if let (Some(twitch_id), Some(kick_id)) = (twitch, kick) {
            lock(&self.chatterino_badges).link_accounts(twitch_id, kick_id);
            self.send(&ProviderEvent::KickAccount {
                twitch_id: twitch_id.clone(),
                kick_id,
            });
        }
    }
}

fn plain_badge<Set>(
    badge: Option<BadgeEmote<Set>>,
    flag: MessageElementFlags,
) -> Option<ProviderBadge<Set>> {
    badge.map(|badge| ProviderBadge {
        emote: badge.0,
        flag,
        variant: BadgeVariant::Plain,
    })
}

fn connect<S: Subscription>(
    sockets: &WebSocketPool,
    url: &str,
    runtime: &Handle,
    on_message: impl Fn(&[u8]) -> AfterMessage + Send + Sync + 'static,
    silence_limit: Option<Duration>,
) -> Option<Arc<SharedSubscriptions<S>>> {
    let manager = PubSubManager::new(sockets.clone(), url)
        .inspect_err(|error| tracing::error!(target: "emotes", "{url}: {error}"))
        .ok()?
        .with_message_handler(on_message);
    let manager = match silence_limit {
        Some(limit) => manager.with_silence_limit(limit),
        None => manager,
    };
    Some(SharedSubscriptions::new(manager, runtime.clone()))
}
