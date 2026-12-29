// SPDX-License-Identifier: MIT
//! The emote menu and the chatter list for Twitch. Ports the Twitch parts of `EmotePopup.cpp` and
//! `ChatterListWidget.cpp`. Owner: WP-410.

use std::sync::Arc;

use chat_images::ImageSet;
use chat_model::emote::{EmoteMap, EmotePtr};
use gpui::Context;
use twitch_chat::server::ChatterLine;

use super::lists::{EmoteTab, UserRow, emote_group, note, text_line};
use super::{ChatMessage, ChatWindow, PanelKind, PopupKind};
use crate::twitch::{Chat, ServerChannel, Twitch, TwitchUpdate};

const NO_SUBSCRIPTIONS: &str = "no subscription emotes available";
const NO_EMOTES: &str = "No emotes available";

/// Emotes under a heading.
struct Group {
    title: String,
    emotes: Vec<EmotePtr<ImageSet>>,
}

impl Group {
    fn new(title: impl Into<String>, emotes: &EmoteMap<ImageSet>) -> Self {
        Self {
            title: title.into(),
            emotes: emotes.0.values().cloned().collect(),
        }
    }

    fn lines(self) -> [ChatMessage; 2] {
        let heading = text_line(&self.title);
        if self.emotes.is_empty() {
            return [heading, note(NO_EMOTES)];
        }
        [heading, emote_group(self.emotes)]
    }
}

fn lines(groups: Vec<Group>) -> Vec<ChatMessage> {
    groups.into_iter().flat_map(Group::lines).collect()
}

/// The user's emotes of Twitch by who they belong to.
struct Sets {
    /// Those of the channel, which come first.
    own: Vec<Group>,
    subscriptions: Vec<Group>,
    global: Vec<Group>,
}

fn sets(twitch: &Twitch, room_id: &str) -> Sets {
    let mut sorted = Sets {
        own: Vec::new(),
        subscriptions: Vec::new(),
        global: Vec::new(),
    };
    for set in twitch.server.account_emotes().sets.values() {
        let owner = set.owner_id.as_deref();
        let name = owner.map(|id| twitch.server.users().get(id).display_name);
        let group = Group::new(set.title(&name.unwrap_or_default()), &set.emotes);
        let list = if owner.is_some_and(|id| id == room_id) {
            &mut sorted.own
        } else if set.is_sub_like {
            &mut sorted.subscriptions
        } else {
            &mut sorted.global
        };
        list.push(group);
    }
    for list in [
        &mut sorted.own,
        &mut sorted.subscriptions,
        &mut sorted.global,
    ] {
        list.sort_by_cached_key(|group| group.title.to_lowercase());
    }
    sorted
}

/// The user's personal emotes of 7TV.
fn personal(twitch: &Twitch) -> Vec<Arc<EmoteMap<ImageSet>>> {
    let user = twitch.server.user();
    let providers = twitch.server.providers();
    providers.twitch_personal_emotes(&user.user_id)
}

fn follower_title(channel: &ServerChannel) -> String {
    format!("{} (Follower)", channel.name())
}

/// The channel's emotes from others, with whether the settings have them shown.
fn of_channel(twitch: &Twitch, channel: &ServerChannel) -> [(bool, Group); 3] {
    let settings = twitch.server.providers().settings();
    let emotes = channel.emotes();
    [
        (settings.bttv_channel, Group::new("BetterTTV", &emotes.bttv)),
        (
            settings.ffz_channel,
            Group::new("FrankerFaceZ", &emotes.ffz),
        ),
        (settings.seventv_channel, Group::new("7TV", &emotes.seventv)),
    ]
}

/// The same for the emotes that work everywhere.
fn everywhere(twitch: &Twitch) -> [(bool, Group); 3] {
    let settings = twitch.server.providers().settings();
    let [bttv, ffz, seventv] = twitch.server.providers().global_emotes();
    [
        (settings.bttv_global, Group::new("BetterTTV", &bttv)),
        (settings.ffz_global, Group::new("FrankerFaceZ", &ffz)),
        (settings.seventv_global, Group::new("7TV", &seventv)),
    ]
}

fn shown(groups: [(bool, Group); 3]) -> impl Iterator<Item = Group> {
    let shown = groups.into_iter().filter(|(shown, _)| *shown);
    shown.map(|(_, group)| group)
}

/// The emotes of others that work everywhere, for the page of a Kick chat.
pub(super) fn global(twitch: &Twitch) -> Vec<ChatMessage> {
    lines(shown(everywhere(twitch)).collect())
}

/// The same of those that `keep` lets through.
pub(super) fn found_global(
    twitch: &Twitch,
    keep: impl Fn(&EmotePtr<ImageSet>) -> bool,
) -> Vec<ChatMessage> {
    kept(named(everywhere(twitch), "Global").into(), keep)
}

/// A page of the menu, unless it is the same for every chat (`reloadEmotes`).
pub(super) fn page(twitch: &Twitch, chat: &Chat, tab: EmoteTab) -> Vec<ChatMessage> {
    let channel = match chat {
        Chat::Twitch(channel) => Some(channel),
        Chat::Special(_) => None,
    };
    match tab {
        EmoteTab::Subs => {
            let mut groups = Vec::new();
            if let Some(channel) = channel {
                let local = channel.emotes().twitch;
                if !local.0.is_empty() {
                    groups.push(Group::new(follower_title(channel), &local));
                }
                let sets = sets(twitch, &channel.room_id());
                groups.extend(sets.own);
                groups.extend(sets.subscriptions);
                let personal = personal(twitch);
                groups.extend(personal.iter().map(|set| Group::new("7TV (Personal)", set)));
            }
            if groups.is_empty() {
                return vec![note(NO_SUBSCRIPTIONS)];
            }
            lines(groups)
        }
        EmoteTab::Channel => {
            let channel = channel.map(|channel| of_channel(twitch, channel));
            lines(channel.into_iter().flat_map(shown).collect())
        }
        EmoteTab::Global => {
            let sets = channel.map(|channel| sets(twitch, &channel.room_id()).global);
            let mut groups = sets.unwrap_or_default();
            groups.extend(shown(everywhere(twitch)));
            lines(groups)
        }
        EmoteTab::Favourite | EmoteTab::Emojis => Vec::new(),
    }
}

fn named(groups: [(bool, Group); 3], place: &str) -> [Group; 3] {
    groups.map(|(_, group)| Group {
        title: format!("{} ({place})", group.title),
        ..group
    })
}

/// The groups with only the emotes that `keep` lets through, without those left empty.
fn kept(mut groups: Vec<Group>, keep: impl Fn(&EmotePtr<ImageSet>) -> bool) -> Vec<ChatMessage> {
    for group in &mut groups {
        group.emotes.retain(&keep);
    }
    groups.retain(|group| !group.emotes.is_empty());
    lines(groups)
}

/// The emotes that `keep` lets through (`filterTwitchEmotes`).
pub(super) fn found(
    twitch: &Twitch,
    chat: &Chat,
    keep: impl Fn(&EmotePtr<ImageSet>) -> bool,
) -> Vec<ChatMessage> {
    let mut groups = Vec::new();
    if let Chat::Twitch(channel) = chat {
        groups.push(Group::new(
            follower_title(channel),
            &channel.emotes().twitch,
        ));
        let sets = sets(twitch, &channel.room_id());
        groups.extend(sets.own);
        groups.extend(sets.subscriptions);
        groups.extend(sets.global);
    }
    groups.extend(named(everywhere(twitch), "Global"));
    if let Chat::Twitch(channel) = chat {
        groups.extend(named(of_channel(twitch, channel), "Channel"));
        let personal = personal(twitch);
        groups.extend(
            personal
                .iter()
                .map(|set| Group::new("SevenTV (Personal)", set)),
        );
    }
    kept(groups, keep)
}

/// The emote that `name` stands for in the chat (`findEmote`).
pub(super) fn find(twitch: &Twitch, chat: &Chat, name: &str) -> Option<EmotePtr<ImageSet>> {
    let in_map = |map: &EmoteMap<ImageSet>| map.0.get(name).cloned();
    if let Chat::Twitch(channel) = chat {
        let (emotes, room_id) = (channel.emotes(), channel.room_id());
        let account = twitch.server.account_emotes();
        let mut own = account.sets.values();
        let own = own.find(|set| set.owner_id.as_ref() == Some(&room_id));
        let found = in_map(&emotes.twitch)
            .or_else(|| in_map(&own?.emotes))
            .or_else(|| in_map(&account.emotes))
            .or_else(|| in_map(&emotes.ffz))
            .or_else(|| in_map(&emotes.bttv))
            .or_else(|| in_map(&emotes.seventv));
        if found.is_some() {
            return found;
        }
    }
    let [bttv, ffz, seventv] = twitch.server.providers().global_emotes();
    in_map(&ffz)
        .or_else(|| in_map(&bttv))
        .or_else(|| in_map(&seventv))
}

/// Whose chatters the list shows.
pub(super) struct Chatters {
    channel: Arc<ServerChannel>,
    /// Tells the answer from those for lists before this one.
    number: u64,
    /// `None` until they arrive.
    lines: Option<Vec<ChatterLine>>,
}

impl Chatters {
    pub(super) fn are_loading(&self) -> bool {
        self.lines.is_none()
    }

    /// Those that `query` finds. What has a bracket is a heading, as in the C++.
    pub(super) fn rows(&self, query: &str) -> Vec<UserRow> {
        rows(self.lines.as_deref().unwrap_or_default(), query)
    }
}

fn rows(lines: &[ChatterLine], query: &str) -> Vec<UserRow> {
    let query = query.to_lowercase();
    let rows = lines.iter().map(|line| match line {
        ChatterLine::Heading(title) => UserRow::Heading(title.clone()),
        ChatterLine::Name(name) => UserRow::Name(name.clone()),
        ChatterLine::Gap => UserRow::Gap,
    });
    if query.is_empty() {
        return rows.collect();
    }
    let found = rows.filter_map(|row| match row {
        UserRow::Heading(text) | UserRow::Name(text)
            if text.to_lowercase().contains(&query) && !text.contains('(') =>
        {
            Some(UserRow::Name(text))
        }
        _ => None,
    });
    found.collect()
}

impl ChatWindow {
    /// Has the chatter list show a channel of Twitch.
    pub(super) fn ask_for_chatters(&mut self, channel: Arc<ServerChannel>, cx: &mut Context<Self>) {
        let number = self.chatter_lists;
        self.chatter_lists += 1;
        if let Some(twitch) = &self.twitch {
            twitch.list_chatters(number, &channel);
        }
        self.user_list.chatters = Some(Chatters {
            channel,
            number,
            lines: None,
        });
        self.fill_users(cx);
    }

    pub(super) fn chatters_arrived(
        &mut self,
        number: u64,
        lines: Vec<ChatterLine>,
        cx: &mut Context<Self>,
    ) {
        let chatters = self.user_list.chatters.as_mut();
        if let Some(chatters) = chatters.filter(|chatters| chatters.number == number) {
            chatters.lines = Some(lines);
            self.fill_users(cx);
        }
    }

    /// The title of a list's window.
    pub(super) fn list_title(&self, kind: PopupKind) -> Option<String> {
        match kind {
            PopupKind::List(PanelKind::Emotes) => {
                let chat = self.emote_chat.as_ref();
                let kick = self.emotes_of.as_deref();
                let other = kick.unwrap_or("destiny.gg");
                let name = chat.map_or(other, |chat| chat.channel().name());
                Some(format!("Emotes in #{name}"))
            }
            PopupKind::List(PanelKind::Viewers) => {
                let chatters = self.user_list.chatters.as_ref();
                let name = chatters.map_or("destiny.gg", |chatters| chatters.channel.name());
                Some(format!("Chatter List - {name}"))
            }
            PopupKind::Search => Some(self.search_title()),
            _ => None,
        }
    }

    /// `SearchPopup::updateWindowTitle`.
    fn search_title(&self) -> String {
        let several = self.search_everywhere && self.split_views().len() > 1;
        let chat = self.active_twitch();
        let name = chat.as_ref().map(|chat| chat.channel().name());
        let history = match name {
            _ if several => "multiple channels'".to_owned(),
            Some(name @ ("/automod" | "/mentions" | "/whispers")) => name[1..].to_owned(),
            Some(name) => format!("{name}'s"),
            None => match self.active_kick() {
                Some(slug) => format!("{slug}'s"),
                None => "destiny.gg's".to_owned(),
            },
        };
        format!("Searching in {history} history")
    }

    /// Someone in the chatter list was clicked twice.
    pub(super) fn open_card_of_chatter(&mut self, name: &str, cx: &mut Context<Self>) {
        let channel = self.user_list.chatters.as_ref();
        match channel.map(|chatters| chatters.channel.name().to_owned()) {
            // the list has remarks too
            Some(_) if name.contains(' ') => {}
            Some(channel) => {
                let view = self.view.entity_id();
                self.open_twitch_card(name, &channel, view, cx);
            }
            None => self.open_user_card(name, cx),
        }
    }
}

impl Twitch {
    /// Fetches the chatters of a channel for the list with this number.
    pub(super) fn list_chatters(&self, number: u64, channel: &Arc<ServerChannel>) {
        let updates = self.updates.clone();
        self.server.list_chatters(channel, move |lines| {
            // The window is gone only while shutting down.
            let _ = updates.send(TwitchUpdate::Chatters(number, lines));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_leaves_headings_with_counts_out() {
        let name = |name: &str| ChatterLine::Name(name.to_owned());
        let heading = |title: &str| ChatterLine::Heading(title.to_owned());
        let lines = [
            heading("Broadcaster"),
            name("forsen"),
            ChatterLine::Gap,
            heading("Chatters (1)"),
            name("chat_fan"),
            ChatterLine::Gap,
        ];
        assert_eq!(rows(&lines, "").len(), 6);
        assert_eq!(rows(&lines, "CHAT"), [UserRow::Name("chat_fan".to_owned())]);
    }
}
