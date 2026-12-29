// SPDX-License-Identifier: MIT
//! Replies to messages of Twitch: the message a split's input box replies to, choosing it with
//! the hotkeys, and the windows of reply threads. Ports `SplitInput::setReply`,
//! `ChannelView::setInputReply` and `src/widgets/dialogs/ReplyThreadPopup.cpp`. Owner: WP-410.

use std::sync::Arc;

use chat_images::{ImagePtr, ImageSet};
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::MessagePlatform;
use chat_model::message_thread::MessageThread;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EntityId, MouseButton, Pixels, Point, Window,
    WindowControlArea, div, px, rgb,
};

use super::{
    BannerView, ChatMessage, ChatWindow, MESSAGE_LIMIT, panes::Pane, popup::PopupKind,
    settings::Page,
};
use crate::channel_view::{message_key, now_ms};
use crate::more_settings::AUTO_CLOSE_THREADS;
use crate::twitch::{Chat, ServerChannel};

type Thread = Arc<MessageThread<ImagePtr, ImageSet>>;

/// What an input box replies to.
#[derive(Clone)]
pub(super) struct Reply {
    target: ChatMessage,
    /// Where the message was written, which `/mentions` is not.
    pub(super) channel: Arc<ServerChannel>,
    /// Whether the text begins with the name of the author. Not so in the window of a thread.
    inline: bool,
}

/// What the text of a reply to `name` begins with.
fn prefix(name: &str) -> String {
    format!("@{name}")
}

/// Whether `text` still begins with `prefix`, and not with a longer name.
fn is_reply(text: &str, prefix: &str) -> bool {
    let rest = text.trim().strip_prefix(prefix);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// `text` once a reply to `name` is given up.
fn without_reply(text: &str, name: &str) -> String {
    let text = text.trim();
    let rest = text.strip_prefix(&prefix(name)).unwrap_or(text);
    rest.trim().to_owned()
}

/// `text` as a reply to `name`. A mention of them at the start is not repeated.
fn with_reply(text: &str, name: &str) -> String {
    let prefix = prefix(name);
    let text = text.trim();
    let text = match text.strip_prefix(&prefix) {
        Some("") => "",
        // not if it is the start of a longer name
        Some(rest) => rest.strip_prefix([',', ' ']).unwrap_or(text),
        None => text,
    };
    if text.is_empty() || text.starts_with(' ') {
        format!("{prefix}{text} ")
    } else {
        format!("{prefix} {text} ")
    }
}

/// What is sent of the `text` of a reply to `name`.
fn reply_body<'a>(text: &'a str, name: &str) -> &'a str {
    let rest = text.strip_prefix(&prefix(name)).unwrap_or(text);
    rest.strip_prefix(' ').unwrap_or(rest)
}

impl Reply {
    fn name(&self) -> &str {
        &self.target.display_name
    }

    /// The message that is replied to.
    pub(super) fn id(&self) -> &str {
        &self.target.id
    }

    /// What is sent of `text`.
    pub(super) fn body<'a>(&self, text: &'a str) -> &'a str {
        if self.inline {
            reply_body(text, self.name())
        } else {
            text
        }
    }

    /// The start of the text that completion leaves out (`setIgnoredCompletionPrefix`).
    pub(super) fn mention(&self) -> String {
        if self.inline {
            prefix(self.name()) + " "
        } else {
            String::new()
        }
    }
}

/// The window of a reply thread, whose messages and input box are a [`Pane`].
pub(super) struct ThreadPane {
    id: u64,
    thread: Thread,
    /// The view of the split it was opened from.
    split: EntityId,
    /// It closes when another window is used, unless it is pinned.
    closes: bool,
    pinned: bool,
}

impl ThreadPane {
    /// Whether `message` is one of the thread.
    pub(super) fn has(&self, message: &ChatMessage) -> bool {
        let thread = message.reply_thread.as_ref();
        thread.is_some_and(|thread| Arc::ptr_eq(thread, &self.thread))
    }
}

/// A thread whose window has not been drawn yet.
pub(super) struct UnopenedThread {
    pane: ThreadPane,
    channel: Arc<ServerChannel>,
    /// Where the pointer was, on the screen.
    at: Point<Pixels>,
}

/// Whether the messages of a split can be replied to (`ChannelView::canReplyToMessages`).
pub(super) fn can_reply(kind: &str) -> bool {
    matches!(kind, "twitch" | "mentions" | "automod")
}

impl ChatWindow {
    /// The reply that the input box in use is writing.
    pub(super) fn reply(&self) -> Option<&Reply> {
        self.pane_of(self.view.entity_id())?.reply.as_ref()
    }

    /// Replies to `target` from the split with this view, or to nothing anymore.
    fn set_reply(
        &mut self,
        view: EntityId,
        target: Option<(ChatMessage, Arc<ServerChannel>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane_of_mut(view) else {
            return;
        };
        let (view, input) = (pane.view.clone(), pane.input.clone());
        let old = pane.reply.take();
        let mut text = input.read(cx).content.to_string();
        if let Some(old) = &old {
            text = without_reply(&text, old.name());
        }
        let mut dimmed = String::new();
        if let Some((target, channel)) = target {
            let reply = Reply {
                target,
                channel,
                inline: true,
            };
            text = with_reply(&text, reply.name());
            dimmed = reply.mention();
            pane.reply = Some(reply);
        } else {
            if old.is_none() {
                return;
            }
            view.update(cx, |view, cx| view.clear_reply_target(true, cx));
        }
        if input == self.input {
            self.cycle = None;
        }
        input.update(cx, |input, cx| {
            input.set_dimmed(dimmed);
            input.set_text(&text, window, cx);
        });
        cx.notify();
    }

    /// Gives up the reply of the input box in use, and keeps the rest of its text. Returns
    /// whether there was one.
    pub(super) fn cancel_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // in the window of a thread the key closes it
        if self.reply().is_none_or(|reply| !reply.inline) {
            return false;
        }
        self.set_reply(self.view.entity_id(), None, window, cx);
        true
    }

    /// The text of `input` changed: without the name of the author it is no reply anymore.
    pub(super) fn check_reply(
        &mut self,
        input: &Entity<crate::input::TextInput>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.view_of_input(input) else {
            return;
        };
        let text = input.read(cx).content.clone();
        let Some(pane) = self.pane_of_mut(view) else {
            return;
        };
        let ended = |reply: &mut Reply| {
            reply.inline && !is_reply(&text, &prefix(&reply.target.display_name))
        };
        if pane.reply.take_if(ended).is_some() {
            let view = pane.view.clone();
            view.update(cx, |view, cx| view.clear_reply_target(true, cx));
            input.update(cx, |input, _| input.set_dimmed(String::new()));
            cx.notify();
        }
    }

    /// With `/appearance/messages/messageOverflow` at "Prevent", cuts off what is too long for
    /// a Twitch chat (`SplitInput::shouldPreventInput`).
    pub(super) fn limit_input(
        &mut self,
        input: &Entity<crate::input::TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.appearance.message_overflow != 1 {
            return;
        }
        let pane = self
            .view_of_input(input)
            .and_then(|view| self.pane_of(view));
        let twitch = pane.and_then(|pane| pane.twitch.as_ref());
        if !twitch.is_some_and(|twitch| matches!(twitch.chat, Chat::Twitch(_))) {
            return;
        }
        let content = input.read(cx).content.clone();
        if let Some((end, _)) = content.char_indices().nth(MESSAGE_LIMIT) {
            input.update(cx, |input, cx| input.set_text(&content[..end], window, cx));
        }
    }

    /// The channel that `message`, shown in the split in use, was written in (`inferChannel`).
    fn channel_of(&self, message: &ChatMessage) -> Option<Arc<ServerChannel>> {
        // a channel of Twitch can have the same name
        if message.platform == MessagePlatform::Kick {
            return None;
        }
        match &self.pane_of(self.view.entity_id())?.twitch.as_ref()?.chat {
            Chat::Twitch(channel) => Some(channel.clone()),
            Chat::Special(_) => {
                let server = &self.twitch.as_ref()?.server;
                server.channel(&message.channel_name)
            }
        }
    }

    /// The message named `key`, from wherever it is shown.
    fn message_of(&self, key: usize, cx: &Context<Self>) -> Option<ChatMessage> {
        let mut views = vec![self.view.clone(), self.card_view.clone()];
        views.extend(self.chat_views());
        views.iter().find_map(|view: &Entity<BannerView>| {
            let view = view.read(cx);
            let mut messages = view.messages();
            messages
                .find(|message| message_key(message) == key)
                .cloned()
        })
    }

    /// Replies to the message named `key` (`ChannelView::setInputReply`).
    pub(super) fn reply_to(
        &mut self,
        key: usize,
        to_root: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.message_of(key, cx) else {
            return;
        };
        let Some(channel) = self.channel_of(&message) else {
            return;
        };
        let target = if to_root {
            let thread = message.reply_thread.as_ref();
            let Some(root) = thread.and_then(|thread| thread.root()) else {
                return;
            };
            root.clone()
        } else {
            message
        };
        let view = self.view.clone();
        // chosen with the mouse, the chat stays where it is
        view.update(cx, |view, cx| view.clear_reply_target(false, cx));
        self.set_reply(view.entity_id(), Some((target, channel)), window, cx);
        let typing = self.input.read(cx).focus_handle.clone();
        window.focus(&typing, cx);
    }

    /// The `selectReplyTarget` hotkey.
    pub(super) fn navigate_reply(
        &mut self,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.reply().map(|reply| reply.target.clone());
        let view = self.view.clone();
        let next = view.update(cx, |view, cx| {
            view.next_reply_target(current.as_ref(), older, now_ms(), cx)
        });
        let Some(next) = next else {
            return;
        };
        let target = next.and_then(|message| {
            let channel = self.channel_of(&message)?;
            Some((message, channel))
        });
        self.set_reply(view.entity_id(), target, window, cx);
    }

    /// The box above the input that shows what is replied to.
    pub(super) fn reply_box(&self, pane: &Pane, cx: &mut Context<Self>) -> Option<Div> {
        let reply = pane.reply.as_ref().filter(|reply| reply.inline)?;
        let light = self.appearance.theme.is_light();
        let border = if light {
            rgb(0xcc_cc_cc)
        } else {
            rgb(0x33_33_33)
        };
        let view = pane.view.entity_id();
        let cancel = self
            .sized_icon_button(
                "cancel-reply",
                self.themed_icon("buttons/cancelDark.svg", "buttons/cancel.svg"),
                "",
                self.icon_tint(),
                12.0,
            )
            .debug_selector(|| "cancel-reply".to_owned())
            .p(px(0.0))
            .w(self.scaled(20.0))
            .flex()
            .justify_center()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_reply(view, None, window, cx);
            }));
        let scale = self.appearance.scale;
        let fonts = &self.appearance.fonts;
        let (font, size) = fonts.resolve(FontStyle::ChatMedium, scale);
        let (small_font, small_size) = fonts.resolve(FontStyle::ChatMediumSmall, scale);
        // `marginForTheme`
        let gap = if light { 3.0 } else { 1.0 };
        Some(
            div()
                .debug_selector(|| "reply-box".to_owned())
                .flex_none()
                .flex()
                .flex_col()
                .mb(self.scaled(gap))
                .border_1()
                .border_color(border)
                .bg(self.color("splits.input.background"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font(font)
                                .text_size(px(size))
                                .text_color(if light {
                                    rgb(0x33_33_33)
                                } else {
                                    rgb(0xcc_cc_cc)
                                })
                                .child(format!("Replying to @{}", reply.name())),
                        )
                        .child(cancel),
                )
                .child(
                    div()
                        .pl(px(10.0))
                        .truncate()
                        .font(small_font)
                        .text_size(px(small_size))
                        .text_color(self.color("messages.textColors.system"))
                        .child(reply.target.message_text.replace('\n', " ")),
                ),
        )
    }

    /// Opens the thread of the message named `key` (`showReplyThreadPopup`).
    pub(super) fn view_thread(&mut self, key: usize, window: &Window, cx: &mut Context<Self>) {
        let Some(message) = self.message_of(key, cx) else {
            return;
        };
        let Some((thread, channel)) = message.reply_thread.clone().zip(self.channel_of(&message))
        else {
            return;
        };
        let used = self.threads.iter().filter_map(|pane| pane.thread.as_ref());
        let unopened = self.unopened_threads.iter().map(|thread| &thread.pane);
        let id = used.chain(unopened).map(|thread| thread.id).max();
        let id = id.map_or(0, |id| id + 1);
        self.unopened_threads.push(UnopenedThread {
            pane: ThreadPane {
                id,
                thread,
                split: self.view.entity_id(),
                closes: self.appearance.more.is_on(AUTO_CLOSE_THREADS),
                pinned: false,
            },
            channel,
            at: window.bounds().origin + window.mouse_position(),
        });
        self.open_popup(PopupKind::Thread(id), cx);
    }

    /// The pane of the thread window `id`.
    pub(super) fn thread_pane(&self, id: u64) -> Option<&Pane> {
        self.threads.iter().find(|pane| {
            let thread = pane.thread.as_ref();
            thread.is_some_and(|thread| thread.id == id)
        })
    }

    fn unopened_thread(&self, id: u64) -> Option<&UnopenedThread> {
        self.unopened_threads
            .iter()
            .find(|thread| thread.pane.id == id)
    }

    /// The title of a thread's window that opens, whether it closes by itself, and its corner.
    pub(super) fn thread_window(&self, id: u64) -> Option<(String, bool, Point<Pixels>)> {
        let thread = self.unopened_thread(id)?;
        let root = thread.pane.thread.root();
        let author = root.map(|root| root.login_name.as_str());
        let split = self.pane_of(thread.pane.split);
        let twitch = split.and_then(|pane| pane.twitch.as_ref());
        let channel = twitch.map(|twitch| twitch.chat.channel().name().to_owned());
        let title = format!(
            "Reply Thread - @{} in #{}",
            author.unwrap_or_default(),
            channel.unwrap_or_default()
        );
        let scale = self.appearance.scale;
        let offset = gpui::point(px((150.0 * scale).trunc()), px((70.0 * scale).trunc()));
        Some((title, thread.pane.closes, thread.at - offset))
    }

    /// Makes the view and the input box of the thread window `id` when it is first drawn.
    fn make_thread_pane(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let mut unopened = self.unopened_threads.iter();
        let Some(at) = unopened.position(|thread| thread.pane.id == id) else {
            return;
        };
        let UnopenedThread { pane, channel, .. } = self.unopened_threads.remove(at);
        let split = self.pane_of(pane.split);
        let Some(source) = split.map(|split| split.source.clone()) else {
            super::popup::close_after_frame(window, cx);
            return;
        };
        let thread = pane.thread.clone();
        let Some(root) = thread.root().cloned() else {
            super::popup::close_after_frame(window, cx);
            return;
        };
        let reply = Reply {
            target: root.clone(),
            channel,
            inline: false,
        };
        let pane = self.new_thread_pane(source, pane, reply, window, cx);
        let replies = thread.replies();
        let replies = replies.iter().filter_map(std::sync::Weak::upgrade);
        pane.view.update(cx, |view, cx| {
            for message in std::iter::once(root).chain(replies) {
                view.push(message, cx);
            }
        });
        let typing = pane.input.read(cx).focus_handle.clone();
        window.focus(&typing, cx);
        self.threads.push(pane);
    }

    /// What the thread window `id` shows.
    pub(super) fn thread_body(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.make_thread_pane(id, window, cx);
        let body = div().size_full().flex().flex_col();
        let Some(pane) = self.thread_pane(id) else {
            return body.into_any_element();
        };
        let Some(thread) = &pane.thread else {
            return body.into_any_element();
        };
        let closes = thread.closes;
        let subscribed = thread.thread.subscribed();
        let (saved, content) = (self.rules.highlights.read(), pane.view.clone());
        let saved = saved.unwrap_or_else(std::sync::PoisonError::into_inner);
        let subscribing = saved
            .iter()
            .find(|highlight| highlight.id == "subscribedthread")
            .is_none_or(|highlight| highlight.is_enabled());
        drop(saved);
        let shared = thread.thread.clone();
        let subscribe = div()
            .id("subscribe-to-thread")
            .debug_selector(|| "subscribe-to-thread".to_owned())
            .occlude()
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(self.check_box(subscribed))
            .child("Subscribe to thread")
            .on_click(cx.listener(move |_, _, _, cx| {
                if shared.subscribed() {
                    shared.mark_unsubscribed();
                } else {
                    shared.mark_subscribed();
                }
                cx.notify();
            }));
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .map(|row| {
                if closes {
                    row.pb(px(5.0))
                } else {
                    row.pl(px(10.0)).pb(px(4.0))
                }
            })
            .children(subscribing.then_some(subscribe))
            .child(div().flex_1())
            .when(closes, |row| row.child(self.thread_pin(id, thread, cx)));
        // `Channel::isWritable`
        let writable = pane.source.kind == "twitch";
        let active = pane.input == self.input;
        let edge = if closes { 15.0 } else { 1.0 };
        body.p(px(edge))
            // without a title bar the window is moved by its edge
            .when(closes, |body| {
                body.window_control_area(WindowControlArea::Drag)
                    .when(!cfg!(windows), |body| {
                        body.on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.start_window_move();
                        })
                    })
            })
            .children((subscribing || closes).then_some(row))
            .child(
                div()
                    .id("thread")
                    .occlude()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content)
                    .children(active.then(|| self.names_layer(cx)).flatten()),
            )
            .children(writable.then(|| {
                div()
                    .id("thread-input")
                    .occlude()
                    .flex_none()
                    .child(self.input_row(pane, cx))
            }))
            .into_any_element()
    }

    fn thread_pin(
        &self,
        id: u64,
        thread: &ThreadPane,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let path = if thread.pinned {
            "buttons/pinEnabled.svg"
        } else {
            self.themed_icon(
                "buttons/pinDisabled-darkMode.svg",
                "buttons/pinDisabled-lightMode.svg",
            )
        };
        self.card_icon("thread-pin", path, "Pin Window")
            .on_click(cx.listener(move |this, _, _, cx| this.pin_thread(id, cx)))
    }

    /// Pins the thread window `id`, or lets it close by itself again.
    pub(super) fn pin_thread(&mut self, id: u64, cx: &mut Context<Self>) {
        let mut threads = self.threads.iter_mut();
        let mut threads = threads.by_ref().filter_map(|pane| pane.thread.as_mut());
        if let Some(thread) = threads.find(|thread| thread.id == id && thread.closes) {
            thread.pinned = !thread.pinned;
            cx.notify();
        }
    }

    /// Whether the thread window `id` closes now that another window is used.
    pub(super) fn thread_closes_on_blur(&self, id: u64) -> bool {
        let thread = self.thread_pane(id).and_then(|pane| pane.thread.as_ref());
        thread.is_some_and(|thread| thread.closes && !thread.pinned)
    }

    /// The thread window `id` closed.
    pub(super) fn thread_closed(&mut self, id: u64) {
        self.unopened_threads.retain(|thread| thread.pane.id != id);
        for window in self.window_ids() {
            self.in_window(window, Self::leave_thread);
        }
        self.threads.retain(|pane| {
            let thread = pane.thread.as_ref();
            thread.is_none_or(|thread| thread.id != id)
        });
    }

    /// Goes back from a thread's input box to that of the selected split.
    pub(super) fn leave_thread(&mut self) {
        if !self.threads.iter().any(|pane| pane.view == self.view) {
            return;
        }
        let selected = self.pane(self.selected_split());
        let first = self.panes.values().flatten().flatten().next();
        if let Some(pane) = selected.or(first) {
            let (view, input) = (pane.view.clone(), pane.input.clone());
            self.searching = None;
            self.switch_input(view, input);
        }
    }

    /// Closes the threads of splits that are gone, as they belong to them.
    pub(super) fn close_orphaned_threads(&mut self, cx: &mut Context<Self>) {
        let orphaned = |pane: &Pane| {
            let thread = pane.thread.as_ref()?;
            self.pane_of(thread.split).is_none().then_some(thread.id)
        };
        let orphans: Vec<_> = self.threads.iter().filter_map(orphaned).collect();
        for id in orphans {
            self.close_popup(PopupKind::Thread(id), cx);
        }
    }

    /// The input box that a click in a chat writes into: from a thread that of its split.
    pub(super) fn click_input(&self) -> Entity<crate::input::TextInput> {
        let pane = self.pane_of(self.view.entity_id());
        let split = pane.and_then(|pane| pane.thread.as_ref());
        let split = split.and_then(|thread| self.pane_of(thread.split));
        split.map_or_else(|| self.input.clone(), |pane| pane.input.clone())
    }

    /// Follows a link that only Twitch's messages have (`ChannelView::handleLinkClick`).
    pub(super) fn follow_link(&mut self, link: &Link, message: usize, cx: &mut Context<Self>) {
        match link.kind {
            LinkType::OpenAccountsPage => {
                self.settings_page = Page::Accounts;
                self.open_popup(PopupKind::Settings, cx);
                cx.notify();
            }
            LinkType::JumpToChannel => self.jump_to_channel(&link.value, cx),
            LinkType::AutoModAllow => self.answer_automod(&link.value, true),
            LinkType::AutoModDeny => self.answer_automod(&link.value, false),
            LinkType::UserAction => {
                if let Some(message) = self.message_of(message, cx) {
                    self.run_user_action(&link.value, &message, cx);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/src/SplitInput.cpp: SplitInputTest.Reply
    #[test]
    fn a_reply_keeps_the_text_and_drops_a_mention() {
        for (text, expected) in [
            ("Test message", "@forsen Test message "),
            ("@forsen", "@forsen "),
            ("@forsen ", "@forsen "),
            ("@forsen Test message", "@forsen Test message "),
            ("@forsen,", "@forsen "),
            ("@forsen, ", "@forsen "),
            ("", "@forsen "),
            ("@forsenX hi", "@forsen @forsenX hi "),
        ] {
            assert_eq!(with_reply(text, "forsen"), expected, "{text}");
        }
    }

    #[test]
    fn the_name_is_not_part_of_what_is_sent() {
        assert_eq!(reply_body("@forsen hi there ", "forsen"), "hi there ");
        assert_eq!(reply_body("@forsen", "forsen"), "");
        assert_eq!(without_reply("@forsen hi ", "forsen"), "hi");
    }

    #[test]
    fn another_name_ends_the_reply() {
        assert!(is_reply("@forsen", "@forsen") && is_reply("@forsen hi", "@forsen"));
        assert!(!is_reply("@forsenX hi", "@forsen") && !is_reply("@forse", "@forsen"));
        assert!(!is_reply("", "@forsen"));
    }
}
