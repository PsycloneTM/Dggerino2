// SPDX-License-Identifier: MIT
//! The splits that show Twitch: channels, mentions, whispers and so on. Ports of the Twitch parts
//! of `widgets/splits/Split.cpp`, `SplitHeader.cpp` and `SplitInput.cpp`.

use std::sync::Arc;

use app_core::{
    SettingsStore, accounts::twitch as twitch_accounts, completion::is_first_word,
    window_layout::SplitDescriptor,
};
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_rules::builtins;
use chat_rules::commands::Variables;
use chat_util::format_time::format_duration_exact;
use chat_util::helpers::{format_user_mention, localize_number};
use gpui::{Context, Entity, EntityId, Task, Window};
use kick::builder::LINK_PREFIX;
use tokio::sync::mpsc::unbounded_channel;
use twitch_chat::accounts::{AccountManager, TwitchAccount};
use twitch_chat::channel::{RoomModes, StreamStatus};
use twitch_helix::MinimalUser;

use super::{
    BannerView, ChatMessage, ChatWindow, HeaderParts, Place, panes, panes::Source, replies::Reply,
    scrollback, stream_tip::StreamFacts, tabs::TabMark, update_from_task,
};
use crate::appearance::Saved;
use crate::more_settings::{self as more, HIGHLIGHT_MENTIONS};
use crate::saved::Rules;
use crate::twitch::{Chat, MessagesChange, Start, Twitch, TwitchUpdate};

/// How many of the newest messages of a view are looked at for one that was in the snapshot too.
const OVERLAP: usize = 200;

/// Whether splits of this kind show something of Twitch.
pub(super) fn is_twitch(kind: &str) -> bool {
    matches!(
        kind,
        "twitch" | "mentions" | "whispers" | "live" | "automod"
    )
}

/// Connects to Twitch, and applies what it tells to the window.
pub(super) fn start(
    saved: Option<&Saved>,
    rules: Arc<Rules>,
    emoji_set: &str,
    cache_directory: Option<std::path::PathBuf>,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (Option<Twitch>, Task<()>) {
    let (updates, mut received) = unbounded_channel();
    let twitch = Twitch::new(Start {
        saved,
        rules,
        emoji_set,
        scrollback_limit: scrollback(),
        cache_directory,
        updates,
    });
    let twitch = twitch
        .inspect_err(|error| tracing::error!(%error, "could not start the Twitch chat"))
        .ok();
    // the interaction tests never go online
    if !cfg!(test)
        && let Some(twitch) = &twitch
    {
        twitch.connect(saved);
    }
    let task = cx.spawn_in(window, async move |this, cx| {
        while let Some(update) = received.recv().await {
            let applied = update_from_task(&this, cx, |this, window, cx| {
                this.apply_twitch(update, window, cx);
            });
            if applied.is_none() {
                break;
            }
        }
    });
    (twitch, task)
}

/// `formatRoomModeUnclean` and `cleanRoomModeText`. Empty if there is nothing to show.
pub(super) fn room_mode_text(modes: &RoomModes, has_mod_rights: bool) -> String {
    let mut parts = Vec::new();
    if modes.r9k {
        parts.push("unique".to_owned());
    }
    if modes.slow_mode > 0 {
        parts.push(format!("slow({})", localize_number(modes.slow_mode.into())));
    }
    if modes.emote_only {
        parts.push("emote".to_owned());
    }
    if modes.subscribers_only {
        parts.push("sub".to_owned());
    }
    match modes.follower_only {
        -1 => {}
        0 => parts.push("follow".to_owned()),
        minutes => {
            let duration = format_duration_exact(i64::from(minutes) * 60);
            parts.push(format!("follow({duration})"));
        }
    }
    if parts.is_empty() && has_mod_rights {
        return "none".to_owned();
    }
    // the third one starts a new line
    let second_line = parts.split_off(parts.len().min(2)).join(", ");
    let first_line = parts.join(", ");
    if second_line.is_empty() {
        first_line
    } else {
        format!("{first_line},\n{second_line}")
    }
}

/// What the header's title and tooltip say about a stream. `shared` are the channels it shares
/// its chat with.
fn stream_facts(
    stream: StreamStatus,
    shared: &[MinimalUser],
    mode: UsernameDisplayMode,
) -> StreamFacts {
    let state = if stream.rerun {
        "rerun".to_owned()
    } else if stream.stream_type.is_empty() || shared.is_empty() {
        // the C++ shows empty brackets for a stream without a type
        let state = if stream.stream_type.is_empty() {
            ""
        } else {
            "live"
        };
        state.to_owned()
    } else {
        let names: Vec<_> = shared.iter().map(|user| user.formatted(mode)).collect();
        format!("live with {}", names.join(", "))
    };
    StreamFacts {
        is_live: stream.live,
        state,
        is_rerun: stream.rerun,
        title: stream.title,
        game: stream.game,
        uptime: stream.uptime,
        viewers: stream.viewer_count.try_into().unwrap_or_default(),
    }
}

/// The address of the picture of a channel's stream, for each size of the setting.
fn thumbnail_url(channel: &str, size: u64) -> Option<String> {
    let size = match size {
        1 => "80x45",
        2 => "160x90",
        3 => "360x203",
        _ => return None,
    };
    let channel = channel.to_lowercase();
    let host = "https://static-cdn.jtvnw.net/previews-ttv";
    Some(format!("{host}/live_user_{channel}-{size}.jpg"))
}

/// The height of the picture for each size of the setting.
pub(super) fn thumbnail_height(size: u64) -> f32 {
    match size {
        1 => 45.0,
        2 => 90.0,
        _ => 203.0,
    }
}

/// How a new message of a Twitch or Kick channel marks its tab (`ChannelView::messageAppended`).
pub(super) fn mark_for(flags: MessageFlags, may_highlight: bool) -> Option<TabMark> {
    if flags.contains(MessageFlags::DO_NOT_TRIGGER_NOTIFICATION) {
        return None;
    }
    let highlighted = MessageFlags::HIGHLIGHTED | MessageFlags::SHOW_IN_MENTIONS;
    let highlighted =
        flags.contains(highlighted) && !flags.contains(MessageFlags::SUBSCRIPTION) && may_highlight;
    Some(if highlighted {
        TabMark::Highlighted
    } else {
        TabMark::NewMessage
    })
}

impl ChatWindow {
    /// One value of the settings file as it is now.
    pub(super) fn saved_value(&self, path: &str) -> Option<serde_json::Value> {
        let file = self.settings_file.as_ref()?;
        crate::saved::read_value(file, path)
    }

    /// What a split shows, unless it is not of Twitch or names no channel.
    pub(super) fn twitch_chat(&self, split: &SplitDescriptor) -> Option<Chat> {
        let server = &self.twitch.as_ref()?.server;
        let special = server.special_channels();
        Some(match split.kind.as_str() {
            "twitch" if !split.channel.is_empty() => {
                Chat::Twitch(server.open_channel(&split.channel))
            }
            "mentions" => Chat::Special(special.mentions.clone()),
            "whispers" => Chat::Special(special.whispers.clone()),
            "live" => Chat::Special(special.live.clone()),
            "automod" => Chat::Special(special.automod.clone()),
            _ => return None,
        })
    }

    /// The Twitch chat of the split in use. `None` for destiny.gg.
    pub(super) fn active_twitch(&self) -> Option<Chat> {
        match &self.acting_in {
            Some(Place::Twitch(chat)) => return Some(chat.clone()),
            Some(Place::Kick(_) | Place::Dgg) => return None,
            None => {}
        }
        let pane = self.pane_of(self.view.entity_id())?;
        if let Some(reply) = &pane.reply {
            return Some(Chat::Twitch(reply.channel.clone()));
        }
        pane.twitch.as_ref().map(|twitch| twitch.chat.clone())
    }

    /// Has Twitch use the settings as they are saved now.
    pub(super) fn twitch_settings_changed(&self) {
        let (Some(twitch), Some(file)) = (&self.twitch, &self.settings_file) else {
            return;
        };
        match SettingsStore::load(file) {
            Ok(settings) => {
                twitch.settings_changed(&|path| settings.value(path), scrollback());
                if let Some(folder) = &self.uploader.default_logs {
                    twitch.log_settings_changed(&settings, folder);
                }
            }
            Err(error) => tracing::warn!(%error, "could not read the settings for Twitch"),
        }
    }

    /// Tells Twitch which channels are on screen, in any window.
    pub(super) fn tell_visible_channels(&self) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let parked = self.parked.iter().map(|surface| &surface.tabs);
        let mut names = Vec::new();
        for book in std::iter::once(&self.tabs).chain(parked) {
            let mut tabs = book.tabs().iter();
            let open = tabs.find(|tab| book.selected() == Some(tab.id));
            if let Some(root) = open.and_then(|tab| tab.content.root.as_ref()) {
                super::tabs::twitch_channels(root, &mut names);
            }
        }
        twitch.set_visible(names.into_iter().map(str::to_owned).collect());
    }

    /// Whether this is the ID of the user's Twitch account.
    fn is_own_twitch(&self, user_id: &str) -> bool {
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        user.is_some_and(|user| !user.is_anonymous() && user.user_id == user_id)
    }

    /// How long the user has to wait before writing in the channel of `pane` again.
    pub(super) fn send_wait(&self, pane: &panes::Pane) -> Option<String> {
        let shown = self.appearance.more.is_on(more::SEND_WAIT);
        let kick = pane.source.kick_slug().filter(|_| shown);
        let kick = kick.and_then(|slug| self.kick.send_wait(slug));
        kick.map(str::to_owned).or_else(|| self.twitch_wait(pane))
    }

    /// The same on Twitch, which doesn't tell when it changes.
    pub(super) fn twitch_wait(&self, pane: &panes::Pane) -> Option<String> {
        let shown = self.appearance.more.is_on(more::SEND_WAIT);
        let twitch = pane.twitch.as_ref().filter(|_| shown)?;
        let Chat::Twitch(channel) = &twitch.chat else {
            return None;
        };
        Some(channel.send_wait()).filter(|wait| !wait.is_empty())
    }

    /// The name of the user's Twitch account, `anonymous` without one.
    pub(super) fn twitch_name(&self) -> String {
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        user.filter(|user| !user.is_anonymous())
            .map_or_else(|| "anonymous".to_owned(), |user| user.username.clone())
    }

    pub(super) fn apply_twitch(
        &mut self,
        update: TwitchUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match update {
            TwitchUpdate::Messages(view, change) => self.twitch_messages(view, change, cx),
            TwitchUpdate::Channel(view) => {
                self.ask_twitch_thumbnail(view);
                cx.notify();
            }
            TwitchUpdate::Alert { channel, alert } => {
                let sound = alert.sound.as_deref();
                self.alert(&channel, sound, alert.window_alert, window, cx);
            }
            TwitchUpdate::SaveAccounts(accounts) => {
                self.save_twitch_accounts(&accounts);
                self.twitch_account_changed(cx);
            }
            TwitchUpdate::LoginExpired(account) => {
                self.expired_login = Some(account);
                cx.notify();
            }
            TwitchUpdate::LinkResolved => cx.notify(),
            TwitchUpdate::Live(change) => self.stream_changed(change, window, cx),
            TwitchUpdate::Polled(names, streams) => {
                self.streams_arrived(&names, &streams, window, cx);
            }
            TwitchUpdate::ToastClicked(channel, reaction) => {
                self.toast_clicked(&channel, reaction, cx);
            }
            TwitchUpdate::Pin(view) => self.pin_changed(view, cx),
            TwitchUpdate::EmotesReloaded => {
                if self.emote_chat.is_some() {
                    self.fill_emotes(cx);
                }
            }
            TwitchUpdate::Chatters(number, lines) => self.chatters_arrived(number, lines, cx),
            TwitchUpdate::Followed(number, answer) => self.followed_arrived(number, answer, cx),
            TwitchUpdate::Card(card, fact) => self.card_fact(card, fact, cx),
        }
    }

    fn twitch_messages(&mut self, id: EntityId, change: MessagesChange, cx: &mut Context<Self>) {
        if id == self.card_view.entity_id() {
            return self.card_messages_changed(change, cx);
        }
        if self.overlay_messages(id, &change, cx) {
            return;
        }
        // it may have been closed since
        let Some(pane) = self.pane_of(id) else {
            return;
        };
        let view = pane.view.clone();
        if let Some(thread) = &pane.thread {
            // a thread keeps what the channel forgets
            match change {
                MessagesChange::Added(message, _)
                    if thread.has(&message) && !holds(&view, &message, cx) =>
                {
                    view.update(cx, |view, cx| view.push(message, cx));
                    cx.notify();
                }
                MessagesChange::Replaced {
                    previous,
                    replacement,
                } => view.update(cx, |view, cx| view.replace(&previous, replacement, cx)),
                _ => {}
            }
            return;
        }
        match change {
            MessagesChange::Added(message, flags) => {
                if !pane.filters.shows(&message) || holds(&view, &message, cx) {
                    return;
                }
                let is_mentions = pane.source.kind == "mentions";
                let own = self.is_own_twitch(&message.user_id);
                view.update(cx, |view, cx| view.push(message, cx));
                if own
                    && self.appearance.more.is_on(more::PULSE)
                    && let Some(pane) = self.pane_of_mut(id)
                {
                    let count = pane.pulse.map_or(0, |(count, _)| count + 1);
                    pane.pulse = Some((count, std::time::Instant::now()));
                    cx.notify();
                }
                let may_highlight = !is_mentions || self.appearance.more.is_on(HIGHLIGHT_MENTIONS);
                if let Some(mark) = mark_for(flags, may_highlight) {
                    self.mark_tab_of(id, mark, cx);
                }
            }
            MessagesChange::Replaced {
                previous,
                replacement,
            } => {
                // a split whose filters reject the new version keeps the old one
                if pane.filters.shows(&replacement) {
                    view.update(cx, |view, cx| view.replace(&previous, replacement, cx));
                }
            }
            MessagesChange::Reloaded => {
                let messages = self.history_of(pane.shown(), pane.twitch_chat(), &pane.filters);
                view.update(cx, |view, cx| {
                    view.clear_messages(cx);
                    for message in messages {
                        view.push(message, cx);
                    }
                });
            }
            // the others' messages stay in a combined split
            MessagesChange::Cleared if pane.multi.is_some() => {}
            MessagesChange::Cleared => view.update(cx, |view, cx| view.clear_messages(cx)),
        }
    }

    pub(super) fn save_twitch_accounts(&self, accounts: &AccountManager) {
        let Some(file) = &self.settings_file else {
            return;
        };
        let result = SettingsStore::load(file).and_then(|settings| {
            twitch_accounts::store(&settings, accounts)?;
            settings.save()
        });
        if let Err(error) = result {
            tracing::warn!(%error, "could not save the Twitch accounts");
        }
    }

    /// Another Twitch account is in use, or it has another name.
    pub(super) fn twitch_account_changed(&mut self, cx: &mut Context<Self>) {
        let name = self.twitch_name();
        if let Some(twitch) = &self.twitch {
            twitch.set_username(if name == "anonymous" { "" } else { &name });
        }
        self.followed_user_changed(cx);
        let hint = panes::placeholder(&name);
        let single = |pane: &panes::Pane| pane.thread.is_none() && pane.multi.is_none();
        for input in self.inputs_of(|pane| is_twitch(&pane.source.kind) && single(pane)) {
            input.update(cx, |input, cx| input.set_placeholder(hint.clone(), cx));
        }
        self.hint_combined(cx);
        let hint = panes::thread_placeholder(&name);
        for input in self.inputs_of(|pane| pane.thread.is_some()) {
            input.update(cx, |input, cx| input.set_placeholder(hint.clone(), cx));
        }
        self.refresh_filters(cx);
    }

    /// Whether Twitch refused the login that is in use. A new login is another one.
    pub(super) fn login_expired(&self) -> bool {
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        user.is_some_and(|user| self.expired_login.as_ref() == Some(&*user))
    }

    /// The name in the title bar. The C++ always shows that of Twitch; without a Twitch account
    /// that of destiny.gg says more.
    pub(super) fn shown_name(&self) -> String {
        match self.twitch_name() {
            name if name == "anonymous" => self.user_name.clone(),
            name => name,
        }
    }

    /// The names of the user's Twitch accounts.
    pub(super) fn twitch_accounts(&self) -> Vec<String> {
        let names = |accounts: &mut AccountManager| {
            let accounts = accounts.accounts().iter();
            accounts.map(|account| account.username.clone()).collect()
        };
        let twitch = self.twitch.as_ref();
        twitch.map_or_else(Vec::new, |twitch| twitch.server.with_accounts(names))
    }

    /// Changes the Twitch accounts and saves them. The server connects again if another one is
    /// in use then.
    pub(super) fn change_twitch_accounts(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut AccountManager),
    ) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let accounts = twitch.server.with_accounts(|accounts| {
            change(accounts);
            accounts.clone()
        });
        self.save_twitch_accounts(&accounts);
        self.twitch_account_changed(cx);
    }

    /// Adds an account and uses it (`logInWithCredentials`). Tells the user over `window` if
    /// something is missing, and returns whether it worked.
    pub(super) fn twitch_log_in(
        &mut self,
        account: TwitchAccount,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let missing = account.missing();
        if !missing.is_empty() {
            self.tell(
                "Invalid account credentials",
                &missing.join("\n"),
                window,
                cx,
            );
            return false;
        }
        self.change_twitch_accounts(cx, |accounts| {
            let username = account.username.clone();
            accounts.add(account);
            accounts.set_current(&username);
        });
        true
    }

    /// The stream of a pane's channel, for its header.
    pub(super) fn twitch_stream(&self, pane: &panes::Pane) -> StreamFacts {
        let Some(Chat::Twitch(channel)) = pane.twitch.as_ref().map(|twitch| &twitch.chat) else {
            return StreamFacts::default();
        };
        let mode = self.twitch.as_ref().map(|twitch| {
            let settings = twitch.server.settings();
            settings.lines.message.username_display_mode
        });
        let shared = channel.shared_chat();
        stream_facts(channel.stream_status(), &shared, mode.unwrap_or_default())
    }

    /// Fetches the picture of a channel's stream, if it is live and the picture is old.
    fn ask_twitch_thumbnail(&mut self, id: EntityId) {
        let size = self.appearance.stream_thumbnails;
        let typed = self.typed.clone();
        let Some(twitch) = self.pane_of_mut(id).and_then(|pane| pane.twitch.as_mut()) else {
            return;
        };
        let Chat::Twitch(channel) = &twitch.chat else {
            return;
        };
        if channel.stream_status().live
            && let Some(url) = thumbnail_url(channel.name(), size)
            && twitch.thumbnail.wants(&url)
        {
            // Fails only if the chat thread is gone.
            let _ = typed.send(super::Command::Thumbnail(url));
        }
    }

    /// The header's text for a pane, without what filters add.
    pub(super) fn twitch_title(&self, pane: &panes::Pane, parts: HeaderParts) -> String {
        let Some(twitch) = &pane.twitch else {
            return "<empty>".to_owned();
        };
        let name = twitch.chat.channel().localized_name();
        super::header_title(&name, &self.twitch_stream(pane), parts)
    }

    /// `/r ` becomes a whisper to who whispered last (`SplitInput::editTextChanged`).
    pub(super) fn complete_whisper(
        &mut self,
        input: &Entity<crate::input::TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).content.clone();
        let starts = text
            .get(..3)
            .is_some_and(|start| start.eq_ignore_ascii_case("/r "));
        if !starts {
            return;
        }
        let pane = self
            .view_of_input(input)
            .and_then(|view| self.pane_of(view));
        let user = self
            .twitch
            .as_ref()
            .filter(|_| pane.is_some_and(|pane| is_twitch(&pane.source.kind)));
        let user = user.map(|twitch| twitch.server.last_whisperer());
        if let Some(user) = user.filter(|user| !user.is_empty()) {
            let text = format!("/w {user}{}", &text[2..]);
            input.update(cx, |input, cx| input.set_text(&text, window, cx));
        }
    }

    /// Mentions `name` in the input box, as its chat writes it.
    pub(super) fn mention(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.click_input();
        let twitch = self.active_twitch().is_some();
        let kick = self.active_kick().is_some();
        let comma = self.mentions_with_comma();
        let reply = self
            .view_of_input(&input)
            .and_then(|view| self.pane_of(view));
        let reply = reply.and_then(|pane| pane.reply.as_ref());
        let reply = reply.map(Reply::mention).unwrap_or_default();
        input.update(cx, |input, cx| {
            let text = if twitch {
                let cursor = input.cursor().unwrap_or(input.content.len());
                let first = is_first_word(&input.content[..cursor], &reply);
                format!("@{} ", format_user_mention(name, first, comma))
            } else if kick {
                // it only tells users of a mention with it
                format!("@{name} ")
            } else {
                // destiny.gg has no `@`
                format!("{name} ")
            };
            input.insert(&text, window, cx);
        });
    }

    /// Goes to a split that shows the channel that the link `name` stands for, in the main window.
    pub(super) fn jump_to_channel(&mut self, name: &str, cx: &mut Context<Self>) {
        let source = match name.strip_prefix(LINK_PREFIX) {
            Some(slug) => Source::kick(slug),
            None => Source {
                kind: "twitch".to_owned(),
                channel: name.to_owned(),
                ..Source::default()
            },
        };
        self.in_main(cx, move |this, window, cx| {
            this.enter(super::surfaces::MAIN);
            let shows = |root: &app_core::window_layout::LayoutNode| {
                let (_, splits) = super::tabs::indexed(Some(root.clone()));
                splits.iter().position(|split| Source::of(split) == source)
            };
            let place = this.tabs.tabs().iter().find_map(|tab| {
                let index = tab.content.root.as_ref().and_then(shows)?;
                Some((tab.id, index))
            });
            if let Some((tab, index)) = place {
                this.switch_tab(cx, |tabs| tabs.select(tab));
                this.select_split(index, cx);
                this.sync_panes(window, cx);
            }
        });
    }

    /// Has Twitch let the message `id` that AutoMod held through, or not.
    pub(super) fn answer_automod(&self, id: &str, allow: bool) {
        let chat = self.active_twitch();
        if let (Some(twitch), Some(chat)) = (&self.twitch, chat) {
            twitch.server.answer_automod(&chat.place(), id, allow);
        }
    }

    /// Runs the `action` of a moderation button on `message`.
    pub(super) fn run_user_action(
        &mut self,
        action: &str,
        message: &ChatMessage,
        cx: &mut Context<Self>,
    ) {
        let line = self.with_variables(|variables| {
            let variables = Variables {
                user_name: Some(&message.login_name),
                message_id: Some(&message.id),
                message_text: Some(&message.message_text),
                ..variables
            };
            self.commands().expand(&[], action, &variables)
        });
        self.run_line(&line, cx);
    }

    /// Runs `words` as a built-in command in a Twitch chat. Returns whether it is one.
    pub(super) fn run_in_twitch(
        &mut self,
        chat: &Chat,
        words: &[&str],
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(twitch) = &self.twitch else {
            return false;
        };
        let channel = match chat {
            Chat::Twitch(channel) => Some(channel.name()),
            Chat::Special(_) => None,
        };
        if twitch.server.run_command(&chat.place(), words) {
            return true;
        }
        let Some(builtin) = builtins::run(words, channel) else {
            return false;
        };
        self.run_builtin(builtin, cx);
        true
    }

    /// Runs `with` with what the user's own commands can use in the split's chat.
    pub(super) fn with_variables<T>(&self, with: impl FnOnce(Variables<'_>) -> T) -> T {
        if let Some(slug) = self.active_kick() {
            let account = self.kick_accounts.current();
            return with(Variables {
                channel: &slug,
                my_name: account.map(|account| account.username.as_str()),
                ..Default::default()
            });
        }
        let Some(chat) = self.active_twitch() else {
            let account = self.accounts.current();
            return with(Variables {
                channel: "destiny.gg",
                my_name: (!account.is_anonymous()).then(|| account.username()),
                ..Default::default()
            });
        };
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        let user = user.unwrap_or_default();
        let (room_id, stream) = match &chat {
            Chat::Twitch(channel) => (Some(channel.room_id()), channel.stream_status()),
            Chat::Special(_) => (None, StreamStatus::default()),
        };
        let of_stream = |text| stream.live.then_some(text);
        with(Variables {
            channel: chat.channel().name(),
            channel_id: room_id.as_deref(),
            stream_game: of_stream(stream.game.as_str()),
            stream_title: of_stream(stream.title.as_str()),
            my_id: Some(&user.user_id),
            my_name: Some(&user.username),
            ..Default::default()
        })
    }
}

/// Whether `view` has this very message among its newest.
pub(super) fn holds(
    view: &Entity<BannerView>,
    message: &ChatMessage,
    cx: &Context<ChatWindow>,
) -> bool {
    let view = view.read(cx);
    let count = view.messages().count();
    let newest = view.messages().skip(count.saturating_sub(OVERLAP));
    newest.into_iter().any(|held| Arc::ptr_eq(held, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_modes_as_in_the_header() {
        let mut modes = RoomModes::default();
        assert_eq!(room_mode_text(&modes, false), "");
        assert_eq!(room_mode_text(&modes, true), "none");
        modes.slow_mode = 1500;
        modes.follower_only = 0;
        assert_eq!(room_mode_text(&modes, true), "slow(1,500), follow");
        modes.r9k = true;
        modes.follower_only = 90;
        let text = room_mode_text(&modes, false);
        assert_eq!(text, "unique, slow(1,500),\nfollow(90m)");
    }

    #[test]
    fn titles_name_the_channels_of_a_shared_chat() {
        let stream = StreamStatus {
            live: true,
            stream_type: "live".to_owned(),
            ..StreamStatus::default()
        };
        let mode = UsernameDisplayMode::default();
        assert_eq!(stream_facts(stream.clone(), &[], mode).state, "live");
        let user = |name: &str| MinimalUser {
            login: name.to_owned(),
            display_name: name.to_owned(),
            ..MinimalUser::default()
        };
        let shared = [user("a"), user("b")];
        let facts = stream_facts(stream.clone(), &shared, mode);
        assert_eq!(facts.state, "live with a, b");
        let rerun = StreamStatus {
            rerun: true,
            ..stream
        };
        assert_eq!(stream_facts(rerun, &shared, mode).state, "rerun");
    }

    #[test]
    fn marks_only_for_new_messages() {
        let mention = MessageFlags::HIGHLIGHTED | MessageFlags::SHOW_IN_MENTIONS;
        assert_eq!(mark_for(mention, true), Some(TabMark::Highlighted));
        assert_eq!(mark_for(mention, false), Some(TabMark::NewMessage));
        let subscription = mention | MessageFlags::SUBSCRIPTION;
        assert_eq!(mark_for(subscription, true), Some(TabMark::NewMessage));
        assert_eq!(
            mark_for(MessageFlags::DO_NOT_TRIGGER_NOTIFICATION, true),
            None
        );
    }
}
