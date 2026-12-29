// SPDX-License-Identifier: MIT
//! What the input box of a Twitch split can complete to. Ports `EmoteSource.cpp`,
//! `UserSource.cpp` and `CommandSource.cpp` of `src/controllers/completion/sources/`. Owner:
//! WP-410.

use app_core::completion::{Cycle, Lists, NameKind};
use chat_images::ImageSet;
use chat_model::emote::EmoteMap;
use chat_rules::completion::{EmoteItem, UserItem};

use super::{
    ChatWindow,
    complete::{Name, Names},
    replies::Reply,
};
use crate::twitch::{Chat, Twitch};

const ONLY_WITH_AT: &str = "/behaviour/autocompletion/userCompletionOnlyWithAt";
const WITH_COMMA: &str = "/behaviour/mentionUsersWithComma";
const WITH_BROADCASTER: &str =
    "/behaviour/autocompletion/alwaysIncludeBroadcasterInUserCompletions";

/// The commands of the application, in the order that `CommandController` registers them, then
/// `TWITCH_DEFAULT_COMMANDS`.
#[rustfmt::skip]
const COMMANDS: &[&str] = &[
    "/ignore", "/unignore", "/follow", "/unfollow", "/uptime", "/block", "/unblock", "/user",
    "/usercard", "/requests", "/lowtrust", "/chatters", "/test-chatters", "/mods", "/clip",
    "/marker", "/streamlink", "/popout", "/popup", "/clearmessages", "/settitle", "/setgame",
    "/openurl", "/raw", "/reply", "/fakemsg", "/debug-update-to-no-stream", "/copy", "/color",
    "/clear", "/delete", "/mod", "/unmod", "/announce", "/announceblue", "/announcegreen",
    "/announceorange", "/announcepurple", "/vip", "/unvip", "/unban", "/untimeout", "/raid",
    "/unraid", "/emoteonly", "/emoteonlyoff", "/subscribers", "/subscribersoff", "/slow",
    "/slowoff", "/followers", "/followersoff", "/uniquechat", "/r9kbeta", "/uniquechatoff",
    "/r9kbetaoff", "/timeout", "/ban", "/banid", "/warn", "/monitor", "/restrict", "/unmonitor",
    "/unrestrict", "/w", ".w", "/vips", "/commercial", "/unstable-set-user-color", "/debug-test",
    "/debug-seventv-presence", "/shield", "/shieldoff", "/shoutout", "/poll", "/cancelpoll",
    "/endpoll", "/prediction", "/lockprediction", "/cancelprediction", "/completeprediction",
    "/pin", "/unpin",
    "/help", "/w", "/me", "/disconnect", "/mods", "/vips", "/color", "/commercial", "/mod",
    "/unmod", "/vip", "/unvip", "/ban", "/unban", "/timeout", "/untimeout", "/slow", "/slowoff",
    "/r9kbeta", "/r9kbetaoff", "/emoteonly", "/emoteonlyoff", "/clear", "/subscribers",
    "/subscribersoff", "/followers", "/followersoff", "/host", "/unhost", "/raid", "/unraid",
    "/delete", "/announce",
];

/// Whether `word` is a command of a Twitch chat.
pub(super) fn is_command(word: &str) -> bool {
    COMMANDS.contains(&word)
}

fn add_emotes(names: &mut Names, emotes: &EmoteMap<ImageSet>, provider: &'static str) {
    // the C++ map has no order; this one is always the same
    let mut emotes: Vec<_> = emotes.0.iter().collect();
    emotes.sort_unstable_by_key(|(name, _)| *name);
    names.extend(emotes.into_iter().map(|(name, emote)| Name {
        search: name.to_string(),
        tab: name.to_string(),
        shown: emote.name.to_string(),
        provider,
        emoji: false,
        emote: Some(emote.clone()),
    }));
}

/// `EmoteSource::initializeFromChannel`.
fn emotes(twitch: &Twitch, chat: &Chat) -> Names {
    let server = &twitch.server;
    let providers = server.providers();
    let mut names = Vec::new();
    if let Chat::Twitch(channel) = chat {
        let own = channel.emotes();
        add_emotes(&mut names, &own.twitch, "Local Twitch Emotes");
        add_emotes(&mut names, &server.account_emotes().emotes, "Twitch Emote");
        for set in providers.twitch_personal_emotes(&server.user().user_id) {
            add_emotes(&mut names, &set, "Personal 7TV");
        }
        add_emotes(&mut names, &own.bttv, "Channel BetterTTV");
        add_emotes(&mut names, &own.ffz, "Channel FrankerFaceZ");
        add_emotes(&mut names, &own.seventv, "Channel 7TV");
    }
    add_everywhere(&mut names, twitch);
    names
}

/// The emotes and emoji that work in every chat of Twitch and Kick.
fn add_everywhere(names: &mut Names, twitch: &Twitch) {
    let [bttv, ffz, seventv] = twitch.server.providers().global_emotes();
    add_emotes(names, &bttv, "Global BetterTTV");
    add_emotes(names, &ffz, "Global FrankerFaceZ");
    add_emotes(names, &seventv, "Global 7TV");
    for emoji in twitch.emojis() {
        names.extend(emoji.short_codes.iter().map(|code| Name {
            search: code.clone(),
            tab: format!(":{code}:"),
            shown: code.clone(),
            provider: "Emoji",
            emoji: true,
            emote: emoji.emote.clone(),
        }));
    }
}

/// `UserSource::initializeFromChannel`. Whoever spoke last comes first.
fn users(twitch: &Twitch, chat: &Chat, with_broadcaster: bool) -> Names {
    let (whispers, channel) = match chat {
        Chat::Special(channel) => (&twitch.server.special_channels().whispers, channel),
        Chat::Twitch(channel) => {
            let mut users = channel.chatters().access_chatters().all();
            let broadcaster = channel.names();
            if with_broadcaster && !users.iter().any(|(login, _)| *login == broadcaster.login) {
                users.push((broadcaster.login, broadcaster.display_name));
            }
            return users
                .into_iter()
                .map(|(_, name)| Name::user(name))
                .collect();
        }
    };
    if !std::sync::Arc::ptr_eq(whispers, channel) {
        return Vec::new();
    }
    let mut users: Vec<_> = twitch.server.whisper_users().into_iter().collect();
    users.sort_unstable();
    users.into_iter().map(Name::user).collect()
}

impl ChatWindow {
    fn completion_flag(&self, path: &str, default: bool) -> bool {
        let saved = self.saved_value(path).and_then(|value| value.as_bool());
        saved.unwrap_or(default)
    }

    /// Whether a comma follows a name that starts a message on Twitch.
    pub(super) fn mentions_with_comma(&self) -> bool {
        self.completion_flag(WITH_COMMA, true)
    }

    /// The names that `:` or `@` lists in `chat`.
    pub(super) fn twitch_names(&self, kind: NameKind, chat: &Chat) -> Names {
        let Some(twitch) = &self.twitch else {
            return Vec::new();
        };
        match kind {
            NameKind::Emote => emotes(twitch, chat),
            NameKind::User => users(twitch, chat, self.completion_flag(WITH_BROADCASTER, true)),
        }
    }

    /// The names that `:` or `@` lists in the Kick chat of `slug`.
    pub(super) fn kick_names(&self, kind: NameKind, slug: &str) -> Names {
        let mut names = self.kick.names(slug, kind);
        match kind {
            NameKind::Emote => {
                if let Some(twitch) = &self.twitch {
                    add_everywhere(&mut names, twitch);
                }
            }
            NameKind::User => {
                let streamer = self.kick.display_name(slug);
                let mut users = names.iter();
                if !users.any(|name| name.search.eq_ignore_ascii_case(&streamer))
                    && self.completion_flag(WITH_BROADCASTER, true)
                {
                    names.push(Name::user(streamer));
                }
            }
        }
        names
    }

    /// Whether `word` is an emote or a chatter of `chat`, which the spell checker leaves alone
    /// (`InputHighlighter.cpp`).
    pub(super) fn is_twitch_name(&self, chat: &Chat, word: &str) -> bool {
        let has = |emotes: &EmoteMap<ImageSet>| emotes.0.contains_key(word);
        if let Chat::Twitch(channel) = chat {
            let own = channel.emotes();
            if [&own.twitch, &own.bttv, &own.ffz, &own.seventv]
                .into_iter()
                .any(|emotes| has(emotes))
                || channel.chatters().access_chatters().contains(word)
                || (channel.names().login.eq_ignore_ascii_case(word)
                    && self.completion_flag(WITH_BROADCASTER, true))
            {
                return true;
            }
        }
        self.works_everywhere(word)
    }

    /// The same for the Kick chat of `slug`.
    pub(super) fn is_kick_name(&self, slug: &str, word: &str) -> bool {
        let is_streamer = slug.eq_ignore_ascii_case(word);
        self.kick.knows(slug, word)
            || (is_streamer && self.completion_flag(WITH_BROADCASTER, true))
            || self.works_everywhere(word)
    }

    /// Whether `word` is an emote of the Twitch account or one that all channels have.
    fn works_everywhere(&self, word: &str) -> bool {
        self.twitch.as_ref().is_some_and(|twitch| {
            let server = &twitch.server;
            let own = server.account_emotes();
            own.emotes.0.contains_key(word) || server.providers().global_emote(word).is_some()
        })
    }

    /// `TabCompletionModel::updateResults`: what the word before `cursor` can complete to in a
    /// chat of Twitch or Kick, which has the names that `names` gives.
    pub(super) fn chat_cycle(
        &self,
        names: impl Fn(NameKind) -> Names,
        text: &str,
        cursor: usize,
    ) -> Option<Cycle> {
        let emotes = names(NameKind::Emote);
        let emotes: Vec<EmoteItem<'_>> = emotes.iter().map(Name::emote_item).collect();
        let users = names(NameKind::User);
        let lower: Vec<String> = users
            .iter()
            .map(|name| name.search.to_lowercase())
            .collect();
        let users: Vec<UserItem<'_>> = users
            .iter()
            .zip(&lower)
            .map(|(name, lower)| UserItem {
                lower,
                display: &name.shown,
            })
            .collect();
        let own = self.commands();
        let own = own.list().iter().map(|command| command.name.as_str());
        let commands: Vec<&str> = own.chain(COMMANDS.iter().copied()).collect();
        let lists = Lists {
            emotes: &emotes,
            users: &users,
            commands: &commands,
            dgg: false,
        };
        let mut options = self.completion;
        options.users_only_with_at = self.completion_flag(ONLY_WITH_AT, false);
        options.mention_with_comma = self.mentions_with_comma();
        let reply = self.reply().map(Reply::mention).unwrap_or_default();
        Cycle::start_from(text, cursor, &reply, lists, options)
    }
}
