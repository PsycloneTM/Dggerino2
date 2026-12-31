// SPDX-License-Identifier: MIT
//! The entries of a split's menu that Twitch channels have, and what they and their hotkeys do.
//! Ports of `SplitHeader::createMainMenu` and the `open…` functions of `Split.cpp`.
//! Owner: WP-410.

use std::time::{Duration, Instant};

use gpui::Context;
use kick::api::page_url;

use super::{
    ChatWindow, PanelKind,
    menus::{Entry, Submenu, item, opens},
    moderation::TimedMode,
    panes::Pane,
};
use crate::more_settings::{CUSTOM_PLAYER, HIGHLIGHT_MENTIONS, STREAMS_PRIVATE};
use crate::twitch::{Chat, ServerChannel};

/// How long to wait before emotes can be loaded again.
const RELOAD_WAIT: Duration = Duration::from_secs(30);

/// Which emotes of a channel to load again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reload {
    /// Those of BetterTTV, FrankerFaceZ and 7TV.
    Channel,
    /// Those of Twitch.
    Subscriber,
}

/// When the emotes of a split's channel were last loaded by hand.
#[derive(Debug, Default)]
pub(super) struct Reloaded {
    channel: Option<Instant>,
    subscriber: Option<Instant>,
}

impl Reloaded {
    /// Whether it may be done `now`, which is then remembered.
    fn may(&mut self, which: Reload, now: Instant) -> bool {
        let last = match which {
            Reload::Channel => &mut self.channel,
            Reload::Subscriber => &mut self.subscriber,
        };
        if last.is_some_and(|last| last + RELOAD_WAIT > now) {
            return false;
        }
        *last = Some(now);
        true
    }
}

fn channel_address(channel: &str) -> String {
    format!("https://www.twitch.tv/{channel}")
}

/// `on`, `off` or anything else to toggle, as the hotkeys have it.
pub(super) fn wanted(argument: Option<&str>) -> Option<bool> {
    match argument {
        Some("on") => Some(true),
        Some("off") => Some(false),
        _ => None,
    }
}

impl ChatWindow {
    /// The pane of the selected split, unless nothing of that kind can be shown yet.
    pub(super) fn split_pane(&self) -> Option<&Pane> {
        self.pane(self.selected_split())
    }

    /// What the selected split shows of Twitch.
    pub(super) fn split_chat(&self) -> Option<Chat> {
        let twitch = self.split_pane()?.twitch.as_ref();
        twitch.map(|twitch| twitch.chat.clone())
    }

    /// The Twitch channel of the selected split.
    pub(super) fn split_channel(&self) -> Option<std::sync::Arc<ServerChannel>> {
        match self.split_chat()? {
            Chat::Twitch(channel) => Some(channel),
            Chat::Special(_) => None,
        }
    }

    /// The Kick channel of the selected split.
    fn split_kick(&self) -> Option<&str> {
        self.split_pane()?.source.kick_slug()
    }

    fn custom_player(&self) -> &str {
        let more = &self.appearance.more;
        more.chosen_name(CUSTOM_PLAYER).unwrap_or_default()
    }

    pub(super) fn has_custom_player(&self) -> bool {
        !self.custom_player().is_empty()
    }

    /// The first key that is bound to `action` with this argument, or else without any.
    fn keys_with(&self, action: &str, argument: &str) -> Option<String> {
        let split = chat_rules::hotkeys::HotkeyCategory::Split;
        self.keys_of(split, action, Some(&[argument]))
            .or_else(|| self.keys_of(split, action, Some(&[])))
    }

    /// The entries that open the channel somewhere else.
    pub(super) fn open_entries(&self) -> Vec<Entry> {
        let channel = self.split_channel();
        if channel.is_none() && self.split_kick().is_none() {
            return Vec::new();
        }
        let browser = item("Open stream in browser", |this, _, cx| {
            this.open_in_browser(cx)
        });
        let mut entries = vec![browser.keys(self.split_keys("openInBrowser")).into()];
        if channel.is_some() {
            let player = item("Open player in browser", |this, _, cx| {
                this.open_player_in_browser(cx);
            });
            entries.push(player.keys(self.split_keys("openPlayerInBrowser")).into());
        }
        let streamlink = item("Open in streamlink", |this, _, cx| {
            this.open_in_streamlink(cx)
        });
        entries.push(streamlink.keys(self.split_keys("openInStreamlink")).into());
        if self.has_custom_player() {
            let open = item("Open in custom player", |this, _, cx| {
                this.open_in_custom_player(cx);
            });
            let keys = self.split_keys("openInCustomPlayer");
            entries.push(open.keys(keys).into());
        }
        let moderates = match (&channel, self.split_kick()) {
            (Some(channel), _) => channel.has_mod_rights(),
            (None, Some(slug)) => self.moderates_on_kick(slug),
            (None, None) => false,
        };
        if moderates {
            let open = item("Open mod view in browser", |this, _, cx| {
                this.open_mod_view(cx)
            });
            entries.push(open.keys(self.split_keys("openModView")).into());
        }
        entries
    }

    /// The entries between those and "How to...".
    pub(super) fn channel_entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let channel = self.split_channel();
        if channel.as_ref().is_some_and(|channel| channel.is_live()) {
            let clip = item("Create a clip", |this, _, _| this.create_clip());
            entries.push(clip.keys(self.split_keys("createClip")).into());
        }
        entries.push(Entry::Line);
        let pane = self.split_pane();
        if pane.is_some_and(|pane| pane.source.kind == "whispers") {
            let open = item("Open whispers in browser", |this, _, cx| {
                this.open_in_browser(cx)
            });
            entries.push(open.keys(self.split_keys("openInBrowser")).into());
            entries.push(Entry::Line);
        }
        let reconnects = match self.split_chat() {
            Some(chat) => chat.channel().can_reconnect(),
            None => pane.is_some_and(Pane::is_dgg),
        };
        if reconnects {
            let reconnect = item("Reconnect", |this, _, cx| this.reconnect_split(cx));
            entries.push(reconnect.keys(self.split_keys("reconnect")).into());
        }
        if channel.is_some() {
            entries.extend([
                item("Reload channel emotes", |this, _, _| {
                    this.reload_emotes(Reload::Channel);
                })
                .keys(self.keys_with("reloadEmotes", "channel"))
                .into(),
                item("Reload subscriber emotes", |this, _, _| {
                    this.reload_emotes(Reload::Subscriber);
                })
                .keys(self.keys_with("reloadEmotes", "subscriber"))
                .into(),
            ]);
        }
        entries
    }

    /// The entries of "More".
    pub(super) fn more_entries(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = vec![
            item("Toggle moderation mode", |this, _, cx| {
                this.set_moderation_mode(None, cx);
            })
            .enabled(self.selected_root().is_some())
            .keys(self.keys_with("setModerationMode", "toggle"))
            .into(),
        ];
        let pane = self.split_pane();
        if pane.is_some_and(|pane| pane.source.kind == "mentions") {
            let on = self.appearance.more.is_on(HIGHLIGHT_MENTIONS);
            let toggle = item("Enable /mention tab highlights", move |this, _, cx| {
                this.set_display_option(HIGHLIGHT_MENTIONS, (!on).into(), cx);
            });
            entries.push(toggle.check(on).into());
        }
        if let Some(channel) = self.split_channel() {
            if channel.has_mod_rights() {
                let list = item("Show chatter list", |this, _, cx| {
                    this.open_list(PanelKind::Viewers, cx);
                });
                entries.push(list.keys(self.split_keys("openViewerList")).into());
            }
            entries.extend([
                item("Subscribe", |this, _, cx| this.open_subscription_page(cx))
                    .keys(self.split_keys("openSubscriptionPage"))
                    .into(),
                item("Notify when live", |this, _, cx| {
                    this.set_notified(None, cx);
                })
                .check(self.notifications.is_notified(channel.name()))
                .keys(self.keys_with("setChannelNotification", "toggle"))
                .into(),
                item("Mute highlight sounds", |this, _, _| this.set_muted(None))
                    .check(self.rules.is_muted(channel.name()))
                    .keys(self.keys_with("setHighlightSounds", "toggle"))
                    .into(),
            ]);
        } else if pane.is_some_and(Pane::is_dgg) {
            let list = item("Show viewer list", |this, _, cx| {
                this.open_list(PanelKind::Viewers, cx);
            });
            entries.push(list.keys(self.split_keys("openViewerList")).into());
        }
        entries.extend([
            Entry::Line,
            item("Clear messages", |this, _, cx| {
                this.view.update(cx, |view, cx| view.clear_messages(cx));
            })
            .keys(self.split_keys("clearMessages"))
            .into(),
        ]);
        entries
    }

    /// The menu of the chat's modes. Those that are on are ticked.
    pub(super) fn mode_entries(&self) -> Vec<Entry> {
        let Some(channel) = self.split_channel() else {
            return Vec::new();
        };
        let modes = channel.room_modes();
        let toggle = |label: &str, command: &'static str, on: bool| {
            let command = format!("{command}{}", if on { "off" } else { "" });
            item(label, move |this, _, cx| this.run_line(&command, cx)).check(on)
        };
        let ask = |label: &str, mode: TimedMode, off: &'static str, on: bool| {
            item(label, move |this, _, cx| {
                if on {
                    this.run_line(off, cx);
                } else {
                    this.ask_mode(mode, cx);
                }
            })
            .check(on)
        };
        let slow = modes.slow_mode > 0;
        let followers = modes.follower_only != -1;
        vec![
            toggle("Emote only", "/emoteonly", modes.emote_only).into(),
            toggle("Subscriber only", "/subscribers", modes.subscribers_only).into(),
            ask("Slow", TimedMode::Slow, "/slowoff", slow).into(),
            toggle("Unique chat (R9K)", "/r9kbeta", modes.r9k).into(),
            ask(
                "Followers only",
                TimedMode::Followers,
                "/followersoff",
                followers,
            )
            .into(),
        ]
    }

    /// The menu of the pinned message, for moderators.
    pub(super) fn pin_entries(&self) -> Vec<Entry> {
        vec![
            item("Unpin this Message", |this, _, _| this.unpin()).into(),
            opens("Unpin After", Submenu::UnpinAfter).into(),
            Entry::Line,
            item("Hide for Yourself", |this, _, cx| {
                this.hide_pin(cx);
            })
            .into(),
        ]
    }

    /// How long the message can stay pinned from now.
    pub(super) fn unpin_entries(&self) -> Vec<Entry> {
        let after = |label: &str, minutes: Option<u64>| -> Entry {
            let time = minutes.map(|minutes| Duration::from_secs(minutes * 60));
            item(label, move |this, _, _| this.unpin_after(time)).into()
        };
        vec![
            after("1 minute", Some(1)),
            after("5 minutes", Some(5)),
            after("10 minutes", Some(10)),
            after("20 minutes", Some(20)),
            after("30 minutes", Some(30)),
            Entry::Line,
            after("End of stream", None),
        ]
    }

    /// Opens a stream. It is private only if links are too (`openStreamUrl`).
    fn open_stream(&self, url: &str, cx: &mut Context<Self>) {
        if self.appearance.more.is_on(STREAMS_PRIVATE) {
            crate::links::open(url, cx);
        } else {
            cx.open_url(url);
        }
    }

    /// Opens the channel in the browser, or the whispers.
    pub(super) fn open_in_browser(&self, cx: &mut Context<Self>) {
        let pane = self.split_pane();
        if pane.is_some_and(|pane| pane.source.kind == "whispers") {
            let name = self.twitch_name();
            let url = format!("https://www.twitch.tv/popout/moderator/{name}/whispers");
            cx.open_url(&url);
        } else if let Some(channel) = self.split_channel() {
            self.open_stream(&channel_address(channel.name()), cx);
        } else if let Some(slug) = self.split_kick() {
            cx.open_url(&page_url(slug));
        }
    }

    pub(super) fn open_player_in_browser(&self, cx: &mut Context<Self>) {
        if let Some(channel) = self.split_channel() {
            self.open_player_of(channel.name(), cx);
        }
    }

    pub(super) fn open_player_of(&self, name: &str, cx: &mut Context<Self>) {
        let url = format!("https://player.twitch.tv/?channel={name}&parent=twitch.tv");
        self.open_stream(&url, cx);
    }

    pub(super) fn open_in_streamlink(&mut self, cx: &mut Context<Self>) {
        if let Some(channel) = self.split_channel() {
            self.open_streamlink(channel.name(), cx);
        } else if let Some(slug) = self.split_kick() {
            self.open_streamlink(&format!("kick.com/{slug}"), cx);
        }
    }

    pub(super) fn open_in_custom_player(&self, cx: &mut Context<Self>) {
        if let Some(channel) = self.split_channel() {
            self.open_custom_player_of(channel.name(), cx);
        } else if let Some(slug) = self.split_kick() {
            self.play(slug, true, cx);
        }
    }

    pub(super) fn open_custom_player_of(&self, name: &str, cx: &mut Context<Self>) {
        self.play(name, false, cx);
    }

    /// Opens a channel of Twitch or `kick` in the player.
    fn play(&self, name: &str, kick: bool, cx: &mut Context<Self>) {
        if let Some(uri) = platform::custom_player::uri(self.custom_player(), name, kick) {
            cx.open_url(&uri);
        }
    }

    pub(super) fn open_mod_view(&self, cx: &mut Context<Self>) {
        if let Some(channel) = self.split_channel() {
            let name = channel.name();
            cx.open_url(&format!("https://www.twitch.tv/moderator/{name}"));
        } else if let Some(slug) = self.split_kick() {
            cx.open_url(&format!("https://dashboard.kick.com/moderator/{slug}"));
        }
    }

    pub(super) fn open_subscription_page(&self, cx: &mut Context<Self>) {
        if let Some(channel) = self.split_channel() {
            let name = channel.name();
            cx.open_url(&format!("https://www.twitch.tv/subs/{name}"));
        }
    }

    pub(super) fn create_clip(&self) {
        if let (Some(twitch), Some(channel)) = (&self.twitch, self.split_channel()) {
            twitch.server.create_clip(&channel, "", None);
        }
    }

    /// Connects the chat of the selected split again.
    pub(super) fn reconnect_split(&mut self, cx: &mut Context<Self>) {
        // every channel of a combined split
        if let Some(multi) = self.split_pane().and_then(|pane| pane.multi.as_ref()) {
            for part in multi.source.parts.clone() {
                if part.is_dgg() {
                    self.request_reconnect(cx);
                } else if let Some(chat) = self.chat_of(&part)
                    && chat.channel().can_reconnect()
                {
                    chat.channel().reconnect();
                }
            }
            return;
        }
        if self.split_pane().is_some_and(Pane::is_dgg) {
            self.request_reconnect(cx);
        } else if let Some(chat) = self.split_chat()
            && chat.channel().can_reconnect()
        {
            chat.channel().reconnect();
        }
    }

    /// Loads emotes of the selected split's channel again, unless that was just done.
    pub(super) fn reload_emotes(&mut self, which: Reload) {
        let index = self.selected_split();
        let (Some(channel), Some(tab)) = (self.split_channel(), self.tabs.selected()) else {
            return;
        };
        let panes = self.panes.get_mut(&tab);
        let pane = panes.and_then(|panes| panes.get_mut(index)?.as_mut());
        if !pane.is_some_and(|pane| pane.reloaded.may(which, Instant::now())) {
            return;
        }
        let Some(twitch) = &self.twitch else {
            return;
        };
        match which {
            Reload::Channel => {
                twitch.server.refresh_ffz_emotes(&channel, true);
                twitch.server.refresh_bttv_emotes(&channel, true);
                twitch.server.refresh_seventv_emotes(&channel, true);
            }
            Reload::Subscriber => twitch.server.reload_twitch_emotes(&channel),
        }
    }

    /// Whether the user is told when the selected split's channel goes live. `None` toggles it.
    pub(super) fn set_notified(&mut self, on: Option<bool>, cx: &mut Context<Self>) {
        let Some(channel) = self.split_channel() else {
            return;
        };
        let name = channel.name();
        match on {
            Some(true) => self.notifications.add(name),
            Some(false) => self.notifications.remove(name),
            None => self.notifications.toggle(name),
        }
        self.save_notified(cx);
    }

    /// Whether highlights in the selected split's channel make no sound. `None` toggles it.
    pub(super) fn set_muted(&mut self, on: Option<bool>) {
        if let Some(channel) = self.split_channel() {
            let names = self.rules.set_muted(channel.name(), on);
            self.save(crate::saved::MUTED, names.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emotes_are_loaded_again_after_a_while() {
        let mut reloaded = Reloaded::default();
        let start = Instant::now();
        assert!(reloaded.may(Reload::Channel, start));
        assert!(!reloaded.may(Reload::Channel, start + Duration::from_secs(29)));
        assert!(reloaded.may(Reload::Subscriber, start + Duration::from_secs(29)));
        assert!(reloaded.may(Reload::Channel, start + Duration::from_secs(30)));
    }

    #[test]
    fn a_player_gets_the_escaped_address() {
        assert_eq!(
            platform::custom_player::uri("mpv://", "forsen", false).unwrap(),
            "mpv://https%3A%2F%2Fwww.twitch.tv%2Fforsen"
        );
    }
}
