// SPDX-License-Identifier: MIT
//! The window's side of the Twitch chats (see `crate::twitch`).

use std::collections::VecDeque;

use chat_rules::builtins;
use gpui::{Context, Entity, Window};
use twitch_chat::{accounts::TwitchAccount, channel::StreamStatus};

use super::{
    BannerView, ChatMessage, ChatWindow, Command, header_parts_title, scrollback,
    splits::twitch_channels, twitch,
};
use crate::{saved::save_twitch_accounts, twitch::TwitchUpdate};

/// What the window keeps of a Twitch channel.
#[derive(Default)]
pub(super) struct Shown {
    /// The latest messages, for splits added later.
    pub(super) backlog: VecDeque<ChatMessage>,
    pub(super) display_name: String,
    pub(super) stream: StreamStatus,
}

impl ChatWindow {
    /// What the chat thread needs to set Twitch up.
    pub(super) fn twitch_setup(&self) -> twitch::Setup {
        twitch::Setup {
            settings_file: self.settings_file.clone(),
            cache_directory: self.cache_directory.clone(),
            emoji_set: self.appearance.emoji_set.clone(),
            scrollback: scrollback(),
        }
    }

    /// Tells the chat thread which channels the splits of all windows show, if that changed.
    pub(super) fn send_twitch_channels(&mut self) {
        let parked = self.parked.iter().map(|surface| &surface.tabs);
        let unopened = self.unopened.iter().map(|popup| &popup.tabs);
        let mut names = Vec::new();
        let books = std::iter::once(&self.tabs).chain(parked).chain(unopened);
        for tab in books.flat_map(|book| book.tabs()) {
            if let Some(root) = &tab.content.root {
                twitch_channels(root, &mut names);
            }
        }
        names.sort();
        names.dedup();
        if names == self.twitch_told {
            return;
        }
        // as in C++, a channel goes with its last split
        self.twitch.retain(|name, _| names.contains(name));
        self.twitch_told.clone_from(&names);
        // Fails only if the chat thread is gone.
        let _ = self.typed.send(Command::TwitchShow(names));
    }

    /// For a new chat thread, which knows nothing of the channels yet.
    pub(super) fn forget_twitch(&mut self, cx: &mut Context<Self>) {
        self.twitch_told.clear();
        let names: Vec<String> = self.twitch.keys().cloned().collect();
        self.twitch.clear();
        for name in names {
            for view in self.views_of(Some(&name)) {
                view.update(cx, |view, cx| view.clear_messages(cx));
            }
        }
        self.send_twitch_channels();
    }

    /// Saves the accounts after a change and has the chats use them.
    pub(super) fn twitch_accounts_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = &self.settings_file {
            save_twitch_accounts(file, &self.twitch_accounts);
        }
        let accounts = self.twitch_accounts.to_settings();
        // Fails only if the chat thread is gone.
        let _ = self.typed.send(Command::TwitchAccounts(accounts));
        let hint = super::panes::placeholder(self.name_in(Some("")));
        let inputs: Vec<_> = self
            .all_panes()
            .filter(|pane| pane.twitch.is_some())
            .map(|pane| pane.input.clone())
            .collect();
        for input in inputs {
            let hint = hint.clone();
            input.update(cx, |input, cx| input.set_placeholder(hint, cx));
        }
        cx.notify();
    }

    /// Adds a Twitch account and uses it, or says what is missing
    /// (`logInWithCredentials`).
    pub(super) fn add_twitch_account(&mut self, account: TwitchAccount) -> Result<(), String> {
        let missing = account.missing();
        if !missing.is_empty() {
            return Err(missing.join("\n"));
        }
        let name = account.username.clone();
        self.twitch_accounts.add(account);
        self.twitch_accounts.set_current(&name);
        Ok(())
    }

    fn views_of(&self, chat: Option<&str>) -> Vec<Entity<BannerView>> {
        self.all_panes()
            .filter(|pane| pane.twitch.as_deref() == chat)
            .map(|pane| pane.view.clone())
            .collect()
    }

    /// The splits with destiny.gg's chat.
    pub(super) fn dgg_views(&self) -> Vec<Entity<BannerView>> {
        self.views_of(None)
    }

    /// The Twitch channel of the split that is typed into.
    pub(super) fn selected_twitch(&self) -> Option<String> {
        let pane = self.all_panes().find(|pane| pane.input == self.input)?;
        pane.twitch.clone()
    }

    /// The account's name in this chat, as the input box's hint has it.
    pub(super) fn name_in(&self, chat: Option<&str>) -> &str {
        match chat {
            Some(_) => {
                let account = self.twitch_accounts.current();
                if account.is_anonymous() {
                    "anonymous"
                } else {
                    &account.username
                }
            }
            None => &self.user_name,
        }
    }

    /// `formatTitle` for a Twitch channel.
    pub(super) fn twitch_title(&self, channel: &str) -> String {
        let Some(shown) = self.twitch.get(channel) else {
            return channel.to_owned();
        };
        let name = if shown.display_name.is_empty() {
            channel
        } else {
            &shown.display_name
        };
        let stream = &shown.stream;
        if !stream.live {
            return name.to_owned();
        }
        let status = if stream.rerun { "rerun" } else { "live" };
        header_parts_title(
            &format!("{name} ({status})"),
            self.appearance.header,
            [
                stream.uptime.clone(),
                super::grouped(u64::try_from(stream.viewer_count).unwrap_or_default()),
                stream.game.clone(),
                stream.title.clone(),
            ],
        )
    }

    /// Runs the line of the input box in `channel`. `false` if the chat thread is gone.
    pub(super) fn say_in_twitch(&mut self, channel: String, text: &str) -> bool {
        let text = self.with_emojis(text);
        let line = self.expanded_in(&channel, &text);
        let line = self.with_emojis(&line);
        self.typed
            .send(Command::TwitchSay { channel, line })
            .is_ok()
    }

    /// [`Self::say_in_twitch`], in answer to the message `id`.
    pub(super) fn reply_in_twitch(&mut self, channel: String, text: &str, id: String) -> bool {
        let text = self.with_emojis(text);
        let line = self.expanded_in(&channel, &text);
        let line = self.with_emojis(&line);
        self.typed
            .send(Command::TwitchReply { channel, line, id })
            .is_ok()
    }

    pub(super) fn apply_twitch(
        &mut self,
        channel: &str,
        update: TwitchUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // what was on its way for a channel that has been left
        if !self.twitch_told.iter().any(|name| name == channel) {
            return;
        }
        let shown = self.twitch.entry(channel.to_owned()).or_default();
        match update {
            TwitchUpdate::Add(message) => {
                if shown.backlog.len() >= scrollback() {
                    shown.backlog.pop_front();
                }
                shown.backlog.push_back(message.clone());
                self.mark_tabs(Some(channel), &message, cx);
                self.show_message(Some(channel), message, cx);
            }
            TwitchUpdate::Replace {
                previous,
                replacement,
            } => {
                let held = shown
                    .backlog
                    .iter_mut()
                    .find(|held| std::sync::Arc::ptr_eq(held, &previous));
                if let Some(held) = held {
                    held.clone_from(&replacement);
                }
                self.show_replacement(Some(channel), &previous, &replacement, cx);
            }
            TwitchUpdate::Reset(messages) => {
                shown.backlog = messages.iter().cloned().collect();
                for view in self.views_of(Some(channel)) {
                    view.update(cx, |view, cx| view.clear_messages(cx));
                }
                for message in messages {
                    self.show_message(Some(channel), message, cx);
                }
            }
            TwitchUpdate::Header {
                display_name,
                stream,
            } => {
                shown.display_name = display_name;
                shown.stream = stream;
                cx.notify();
            }
            TwitchUpdate::Alert(alert) => {
                let alert = dgg::builder::chat::HighlightAlert {
                    sound: alert.sound,
                    window_alert: alert.window_alert,
                };
                self.alert(channel, &alert, window, cx);
            }
            TwitchUpdate::NotACommand(line) => {
                let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
                if let Some(builtin) = builtins::run(&words, Some(channel)) {
                    self.run_builtin(builtin, cx);
                } else {
                    let channel = channel.to_owned();
                    // Fails only if the chat thread is gone.
                    let _ = self.typed.send(Command::TwitchSend { channel, line });
                }
            }
        }
    }
}
