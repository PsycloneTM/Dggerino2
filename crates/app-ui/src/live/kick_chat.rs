// SPDX-License-Identifier: MIT
//! The Kick chats that splits show. One thread holds the connection (`kick::client`); what it
//! reports is made into lines here. Sending is in `kick_account`.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use app_core::window_layout::SplitDescriptor;
use chat_model::element::TimeOfDay;
use chat_model::emote::EmotePtr;
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_rules::{filters::Subject, highlights::Highlights, highlights::Line};
use dgg::stream::format_uptime;
use gpui::{AnyWindowHandle, Context, Task, Window};
use kick::api::{ChannelInfo, clean_slug};
use kick::builder::{KickHost, ban_message, chat_message};
use kick::client::{self, Event};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::{ChannelMessages, ChatMessage, ChatWindow, Command, HighlightAlert, Messages};
use super::{NetworkClient, grouped, local_time, scrollback, tabs};
use crate::emotes;
use chat_images::{ImagePtr, ImageSet};

/// The channel a split shows, if it is a Kick split with one.
pub(super) fn source_of(split: &SplitDescriptor) -> Option<String> {
    let slug = clean_slug(&split.channel);
    (split.kind == "kick" && !slug.is_empty()).then_some(slug)
}

#[derive(Default)]
struct KickChat {
    backlog: VecDeque<ChatMessage>,
    /// `None` until the site has described the channel.
    info: Option<ChannelInfo>,
}

/// The chats, and the connection that feeds them once a split has asked for one.
#[derive(Default)]
pub(super) struct KickChats {
    chats: HashMap<String, KickChat>,
    connection: Option<(UnboundedSender<client::Command>, Task<()>)>,
    /// Built from the rules, and again when the settings change them.
    highlights: Option<(u64, Highlights)>,
}

impl KickChats {
    pub(super) fn backlog(&self, slug: &str) -> Option<&VecDeque<ChatMessage>> {
        self.chats.get(slug).map(|chat| &chat.backlog)
    }
}

struct Host;

impl KickHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        local_time(timestamp_ms)
    }

    fn emote(&self, id: &str, name: &str) -> EmotePtr<ImageSet> {
        emotes::kick_emote(id, name)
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

impl ChatWindow {
    /// Sends `line` to the chat in use. False if it could not be sent.
    pub(super) fn say(&mut self, line: String, cx: &mut Context<Self>) -> bool {
        match self.active_kick() {
            Some(slug) => self.say_on_kick(slug, &line, cx),
            None => self.typed.send(Command::Say(line)).is_ok(),
        }
    }

    /// Sends `line` to the channel `slug`. False if it could not be.
    fn say_on_kick(&mut self, slug: String, line: &str, cx: &mut Context<Self>) -> bool {
        let content = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if content.is_empty() {
            return false;
        }
        let Some(account) = self.kick_accounts.current().cloned() else {
            let text = "You need to log in to send messages. You can link your Kick account \
                        in the settings.";
            self.kick_notice(&slug, text, cx);
            return false;
        };
        // so that a command is not said for all to read
        if content.starts_with('/') {
            self.kick_notice(&slug, "Kick commands aren't available yet.", cx);
            return false;
        }
        let info = self.kick.chats.get(&slug).and_then(|c| c.info.as_ref());
        let Some(broadcaster) = info.map(|info| info.user_id) else {
            self.kick_notice(&slug, "The channel isn't connected yet.", cx);
            return false;
        };
        let command = kick::worker::Command::Send {
            account: Box::new(account),
            broadcaster,
            content,
            slug,
        };
        self.ask_kick_account(command, cx)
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
            .filter_map(|split| source_of(&split))
            // an overlay keeps its chat after its split has gone
            .chain(
                self.overlays
                    .iter()
                    .filter_map(|overlay| overlay.source.clone()),
            )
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

    fn kick_line(&mut self, slug: &str, message: ChatMessage, cx: &mut Context<Self>) {
        let Some(chat) = self.kick.chats.get_mut(slug) else {
            return;
        };
        if chat.backlog.len() >= scrollback() {
            chat.backlog.pop_front();
        }
        chat.backlog.push_back(message.clone());
        self.show_message(Some(slug), &message, cx);
    }

    /// Greys out the lines of `slug` that `of` picks.
    fn kick_disable(
        &mut self,
        slug: &str,
        of: impl Fn(&Message<ImagePtr, ImageSet>) -> bool,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.kick.chats.get(slug) else {
            return;
        };
        for message in chat.backlog.iter().filter(|message| of(message)) {
            message.flags.insert(MessageFlags::DISABLED);
        }
        for view in self.chat_views() {
            view.update(cx, |view, cx| view.relayout(cx));
        }
    }

    pub(super) fn kick_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Found { slug, info } => {
                let Some(chat) = self.kick.chats.get_mut(&slug) else {
                    return;
                };
                let was_live = chat.info.as_ref().map(|info| info.stream.is_some());
                let is_live = info.stream.is_some();
                let name = info.username.clone();
                chat.info = Some(info);
                // the header shows the stream
                cx.notify();
                // as the C++, a stream found on at the first look is announced too
                if was_live.unwrap_or(false) != is_live {
                    let text = if is_live {
                        format!("{name} is live!")
                    } else {
                        format!("{name} is now offline.")
                    };
                    self.kick_line(&slug, system(&text), cx);
                }
            }
            Event::Joined { slug } => self.kick_line(&slug, system("connected"), cx),
            Event::NotFound { slug, reason } => self.kick_line(&slug, system(&reason), cx),
            Event::Lost => {
                let slugs: Vec<String> = self.kick.chats.keys().cloned().collect();
                for slug in slugs {
                    self.kick_line(&slug, system("disconnected"), cx);
                }
            }
            Event::Chat { slug, name, data } => {
                self.kick_chat_event(&slug, &name, &data, window, cx);
            }
        }
    }

    fn kick_chat_event(
        &mut self,
        slug: &str,
        name: &str,
        data: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match name {
            "ChatMessageEvent" => {
                let Some(info) = self.kick.chats.get(slug).and_then(|c| c.info.as_ref()) else {
                    return;
                };
                let Some(message) = chat_message(data, info, &Host) else {
                    return;
                };
                if self
                    .rules
                    .blocks(&message.login_name, &message.message_text)
                {
                    return;
                }
                let (message, alert) = self.kick_highlighted(message);
                if let Some(alert) = alert {
                    self.alert_in(slug, &alert, window, cx);
                }
                self.kick_line(slug, Arc::new(message), cx);
            }
            "UserBannedEvent" => {
                let now = jiff::Timestamp::now().as_millisecond();
                if let Some(message) = ban_message(data, now, &Host) {
                    let user = message.timeout_user.clone();
                    self.kick_disable(slug, |line| line.login_name == user, cx);
                    self.kick_line(slug, Arc::new(message), cx);
                }
            }
            "MessageDeletedEvent" => {
                if let Some(id) = data["message"]["id"].as_str() {
                    self.kick_disable(slug, |line| line.id == id, cx);
                }
            }
            "ChatroomClearEvent" => {
                self.kick_disable(slug, |_| true, cx);
                let text = "The chat has been cleared by a moderator.";
                self.kick_line(slug, system(text), cx);
            }
            _ => tracing::debug!(name, "a Kick event that isn't shown yet"),
        }
    }

    /// The message coloured as the user's highlights say, and what they ask to be played.
    fn kick_highlighted(
        &mut self,
        mut message: Message<ImagePtr, ImageSet>,
    ) -> (Message<ImagePtr, ImageSet>, Option<HighlightAlert>) {
        let revision = self.rules.revision();
        if self
            .kick
            .highlights
            .as_ref()
            .is_none_or(|(built, _)| *built != revision)
        {
            self.kick.highlights = Some((revision, self.rules.highlighter(None)));
        }
        let found = self.kick.highlights.as_ref().and_then(|(_, highlights)| {
            highlights.check(&Line {
                sender: &message.login_name,
                text: &message.message_text,
                flags: message.flags.get(),
                is_self: false,
                received_whisper: false,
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
