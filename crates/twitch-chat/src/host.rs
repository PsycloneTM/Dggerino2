// SPDX-License-Identifier: MIT
//! What the server needs from the application, and how the lines of a channel get at that and at
//! what the server knows itself.

use std::sync::Arc;

use chat_model::channel::ChatLogger;
use chat_model::color::Rgba;
use chat_model::element::TimeOfDay;
use chat_model::emote::EmotePtr;
use chat_model::message::{ChannelPointReward, TwitchBadge};
use chat_model::message_builder::LinkResolver;
use chat_rules::highlights::Highlights;
use chat_rules::ignores::{IgnorePhrase, ShowBlockedUsers};
use twitch_helix::MinimalUser;

use crate::accounts::{AccountManager, TwitchAccount};
use crate::badges::TwitchBadges;
use crate::channel::{ChannelEmotes, TwitchChannel};
use crate::cheermotes::CheerEmotes;
use crate::handler::HandlerSettings;
use crate::images::ImageUrl;
use crate::message_builder::{
    HighlightAlert, ProviderBadge, Room, TwitchMessageHost, TwitchUser, WordPart,
};
use crate::server::TwitchServer;

/// The settings that Twitch channels depend on.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct TwitchSettings {
    /// Those of single lines.
    pub lines: HandlerSettings,
    /// `scrollbackSplitLimit`: how many messages a new channel keeps.
    pub scrollback_limit: usize,
    /// `allowDuplicateMessages`
    pub allow_duplicate_messages: bool,
    /// `chatSendProtocol`: whether messages are sent with the API instead of IRC.
    pub send_with_api: bool,
    /// `showJoins`
    pub show_joins: bool,
    /// `showParts`
    pub show_parts: bool,
    /// `loadTwitchMessageHistoryOnConnect`
    pub load_history: bool,
    /// `twitchMessageHistoryLimit`
    pub history_limit: u32,
    /// `messageHistoryUrl`
    pub history_url: String,
    /// `showTitleInLiveMessage`
    pub show_title_in_live_message: bool,
    /// `inlineWhispers`
    pub inline_whispers: bool,
    /// `smallStreamerLimit`: chatters of channels with more viewers aren't loaded. `None` unless
    /// `onlyFetchChattersForSmallerStreamers` is on.
    pub max_viewers_for_chatters: Option<i64>,
    /// `sharedChatSessionRefreshInterval` in seconds
    pub shared_chat_refresh_seconds: u64,
}

impl Default for TwitchSettings {
    fn default() -> Self {
        Self {
            lines: HandlerSettings::default(),
            scrollback_limit: 1000,
            allow_duplicate_messages: true,
            send_with_api: false,
            show_joins: false,
            show_parts: false,
            load_history: true,
            history_limit: 800,
            history_url: String::new(),
            show_title_in_live_message: false,
            inline_whispers: true,
            max_viewers_for_chatters: Some(1000),
            shared_chat_refresh_seconds: 60,
        }
    }
}

/// A channel that went live or offline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveChange {
    /// The channel.
    pub channel: MinimalUser,
    /// The stream's ID, if it is live.
    pub stream_id: Option<String>,
    /// The stream's title.
    pub title: String,
    /// Whether this is the first time that the status is known.
    pub is_initial: bool,
}

/// What the application does for Twitch channels.
pub trait TwitchHost<Img, Set>: Send + Sync {
    /// The local time of day to show for `timestamp_ms`.
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay;

    /// The local date of `timestamp_ms`: a number that counts days, and the date in words.
    fn local_date(&self, timestamp_ms: i64) -> (i64, String);

    /// The nickname for a displayed name, if the user set one.
    fn nickname(&self, name: &str) -> Option<String>;

    /// The colour the user picked for somebody.
    fn custom_user_color(&self, user_id: &str) -> Option<Rgba>;

    /// Splits a word into text and emoji.
    fn parse_emoji(&self, word: &str) -> Vec<WordPart<Set>>;

    /// Replaces codes such as `:smile:` with emoji, before a message is sent.
    fn replace_short_codes(&self, text: &str) -> String;

    /// Makes an image set.
    fn image_set(&self, images: [ImageUrl; 3]) -> Set;

    /// The image for shared chat, for a channel without a known profile picture.
    fn shared_chat_icon(&self) -> Set;

    /// The images of a Giphy GIF.
    fn gif(&self, id: &str) -> Set;

    /// The image of the reply button.
    fn reply_button(&self) -> Img;

    /// The image of the reply button of messages in a thread.
    fn reply_thread_button(&self) -> Img;

    /// The image of AutoMod's badge.
    fn automod_icon(&self) -> Set;

    /// Whether streamer mode keeps blocked terms off the screen
    /// (`streamerModeHideBlockedTermText`).
    fn hides_blocked_terms(&self) -> bool {
        false
    }

    /// Told about the links in messages, if link metadata is wanted.
    fn link_resolver(&self) -> Option<LinkResolver> {
        None
    }

    /// The user's highlights.
    fn highlights(&self) -> Arc<Highlights>;

    /// The user's ignored phrases.
    fn ignored_phrases(&self) -> Arc<[IgnorePhrase]>;

    /// Plays a sound or flashes the window, unless `channel` is muted.
    fn alert(&self, channel: &str, alert: &HighlightAlert);

    /// Whether streamer mode keeps whispers out of channels
    /// (`streamerModeSuppressInlineWhispers`).
    fn suppresses_inline_whispers(&self) -> bool {
        false
    }

    /// The emotes that the user can send were loaded.
    fn account_emotes_changed(&self) {}

    /// Whether a channel can be seen now, so that it is joined first.
    fn is_visible(&self, _channel: &str) -> bool {
        false
    }

    /// Whether this is the channel that the user watches in the browser.
    fn is_watching(&self, _channel: &str) -> bool {
        false
    }

    /// Gives a user's name a colour that only this user sees, or takes it away if `color` is empty.
    fn set_custom_user_color(&self, _user_id: &str, _color: &str) {}

    /// Saves the accounts, as one has another name.
    fn save_accounts(&self, _accounts: &AccountManager) {}

    /// Twitch doesn't accept the login of this account any more.
    fn login_expired(&self, _account: &TwitchAccount) {}

    /// A channel went live or offline.
    fn live_changed(&self, _change: &LiveChange) {}

    /// Where the messages of the channels are logged. Asked once for each channel.
    fn chat_logger(&self) -> Option<Arc<dyn ChatLogger<Img, Set>>> {
        None
    }
}

/// What the lines of one channel need, at the time of one line.
pub(crate) struct LineHost<'a, Img: Send + Sync + 'static, Set: Send + Sync + 'static> {
    server: &'a TwitchServer<Img, Set>,
    /// None for whispers, which have no emotes and badges of a channel.
    channel: Option<Arc<TwitchChannel<Img, Set>>>,
    channel_name: String,
    emotes: ChannelEmotes<Set>,
    badges: Arc<TwitchBadges<Set>>,
    cheer_emotes: Arc<CheerEmotes<Set>>,
    highlights: Arc<Highlights>,
    ignored_phrases: Arc<[IgnorePhrase]>,
    /// The open channel that shared chat brings the line from.
    source: Option<Box<Self>>,
}

impl<'a, Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> LineHost<'a, Img, Set> {
    /// `source_id` is the ID of the channel that the line comes from, if it says so.
    pub(crate) fn new(
        server: &'a TwitchServer<Img, Set>,
        channel: Option<Arc<TwitchChannel<Img, Set>>>,
        source_id: Option<&str>,
    ) -> Self {
        let room_id = channel.as_ref().map(|channel| channel.room_id());
        let source = source_id.filter(|id| !id.is_empty() && Some(*id) != room_id.as_deref());
        let source = source.and_then(|id| server.channel_by_id(id));
        let source = source.map(|source| Box::new(Self::new(server, Some(source), None)));
        let of_channel = channel
            .as_ref()
            .map(|channel| (channel.emotes(), channel.badges(), channel.cheer_emotes()));
        let (emotes, badges, cheer_emotes) = of_channel.unwrap_or_default();
        let name = channel.as_ref().map(|channel| channel.name().to_owned());
        Self {
            server,
            channel_name: name.unwrap_or_default(),
            channel,
            emotes,
            badges,
            cheer_emotes,
            highlights: server.host().highlights(),
            ignored_phrases: server.host().ignored_phrases(),
            source,
        }
    }
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchMessageHost<Img, Set>
    for LineHost<'_, Img, Set>
{
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        self.server.host().time_of_day(timestamp_ms)
    }

    fn nickname(&self, name: &str) -> Option<String> {
        self.server.host().nickname(name)
    }

    fn custom_user_color(&self, user_id: &str) -> Option<Rgba> {
        self.server.host().custom_user_color(user_id)
    }

    fn twitch_badge(&self, badge: &TwitchBadge) -> Option<EmotePtr<Set>> {
        let (set, version) = (&badge.key, &badge.value);
        let of_channel = self.badges.get(set, version).cloned();
        of_channel.or_else(|| self.server.global_badges().get(set, version).cloned())
    }

    fn ffz_moderator_badge(&self) -> Option<EmotePtr<Set>> {
        self.channel.as_ref()?.ffz_role_badges().0
    }

    fn ffz_vip_badge(&self) -> Option<EmotePtr<Set>> {
        self.channel.as_ref()?.ffz_role_badges().1
    }

    fn provider_badges(&self, user_id: &str) -> Vec<ProviderBadge<Set>> {
        let channel = self.channel.as_ref();
        let of_channel = channel.map(|channel| channel.ffz_user_badges());
        let of_channel = of_channel.as_ref().and_then(|badges| badges.get(user_id));
        let of_channel = of_channel.map(Vec::as_slice).unwrap_or_default();
        self.server.providers().twitch_badges(user_id, of_channel)
    }

    fn twitch_emote(&self, id: &str, name: &str) -> Option<EmotePtr<Set>> {
        Some(self.server.twitch_emote(id, name))
    }

    fn emote(&self, name: &str, user_id: &str) -> Option<EmotePtr<Set>> {
        let providers = self.server.providers();
        if let Some(personal) = providers.twitch_personal_emote(user_id, name) {
            return Some(personal);
        }
        let emotes = &self.emotes;
        [&emotes.ffz, &emotes.bttv, &emotes.seventv]
            .iter()
            .find_map(|emotes| emotes.0.get(name).cloned())
            .or_else(|| providers.global_emote(name))
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<Set>> {
        self.server.host().parse_emoji(word)
    }

    fn cheer_emotes(&self) -> &CheerEmotes<Set> {
        &self.cheer_emotes
    }

    fn channel_point_reward(&self, id: &str) -> Option<ChannelPointReward<Set>> {
        self.channel.as_ref()?.reward(id)
    }

    fn open_channel(&self, room_id: &str) -> Option<Room<'_, Img, Set>> {
        let source = self.source.as_deref()?;
        let channel = source.channel.as_ref()?;
        (channel.room_id() == room_id).then(|| Room {
            name: &source.channel_name,
            host: source,
            chatters: channel.chatters(),
        })
    }

    fn twitch_user(&self, id: &str) -> TwitchUser {
        self.server.users().get(id)
    }

    fn image_set(&self, images: [ImageUrl; 3]) -> Set {
        self.server.host().image_set(images)
    }

    fn shared_chat_icon(&self) -> Set {
        self.server.host().shared_chat_icon()
    }

    fn gif(&self, id: &str) -> Set {
        self.server.host().gif(id)
    }

    fn highlights(&self) -> &Highlights {
        &self.highlights
    }

    fn ignored_phrases(&self) -> &[IgnorePhrase] {
        &self.ignored_phrases
    }

    fn is_blocked_user(&self, user_id: &str) -> bool {
        self.server.blocks().has_id(user_id)
    }

    fn account_emote(&self, name: &str) -> Option<String> {
        let emotes = self.server.account_emotes();
        let emote = emotes.emotes.0.get(name)?;
        Some(emote.id.to_string())
    }

    fn own_color(&self) -> Option<Rgba> {
        self.server.own_color()
    }

    fn reply_button(&self) -> Img {
        self.server.host().reply_button()
    }

    fn reply_thread_button(&self) -> Img {
        self.server.host().reply_thread_button()
    }

    fn link_resolver(&self) -> Option<LinkResolver> {
        self.server.host().link_resolver()
    }
}

/// Whether messages of blocked users are hidden from this user (`isIgnoredMessage`).
pub(crate) fn hides_blocked_users(
    settings: &HandlerSettings,
    is_mod: bool,
    is_broadcaster: bool,
) -> bool {
    let show: ShowBlockedUsers = settings.message.show_blocked_users;
    settings.message.hide_blocked_users && !show.shows(is_mod, is_broadcaster)
}
