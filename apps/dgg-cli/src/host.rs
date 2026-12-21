// SPDX-License-Identifier: MIT
//! The application hooks of the chat server, without images, highlights or nicknames.

use std::sync::Arc;

use chat_model::channel::{ChannelEvent, ChannelMessages};
use chat_model::color::MessageColor;
use chat_model::element::{MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::font_style::FontStyle;
use chat_model::message::Message;
use chat_model::message_sink::{ModerationMessages, TimeoutStackStyle};
use dgg::DggChatHost;
use dgg::assets::{BadgeAsset, EmoteAsset};
use dgg::builder::chat::{ChatHost, Highlight, HighlightArgs};
use dgg::builder::combo::{ImageFactory, LineImage};
use dgg::builder::words::{EmoteFactory, WordPart};
use tokio::sync::mpsc;

use crate::Server;
use crate::render::{clean, render};

/// What the front end has for the terminal.
#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    /// A line of text.
    Line(String),
    /// `/quit` was typed.
    Quit,
}

/// Sends every line that is added to the chat, or replaces one (combos, spotlights), to `out`.
pub(crate) fn forward_messages(server: &Server, out: mpsc::UnboundedSender<Output>) {
    server.channel().channel().subscribe(move |event| {
        let message = match event {
            ChannelEvent::MessageAppended { message, .. } => message,
            ChannelEvent::MessageReplaced { replacement, .. } => replacement,
            _ => return,
        };
        // the receiver is gone only while shutting down
        let _ = out.send(Output::Line(render(message)));
    });
}

/// The C++ builds system and moderation messages for any channel; DGG's own go through
/// `dgg::builder`, so only the plain text one is ever needed here.
pub(crate) struct TextMessages;

impl ModerationMessages<(), ()> for TextMessages {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStackBeyondUserMessage
    }

    fn timeout_message(&self, original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
        self.system_message(&original.message_text)
    }

    fn clear_chat_message(&self, original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
        self.system_message(&original.message_text)
    }
}

impl ChannelMessages<(), ()> for TextMessages {
    fn system_message(&self, contents: &str) -> Message<(), ()> {
        let mut message = Message::new();
        message.message_text = contents.to_owned();
        message.elements.push(MessageElement::text(
            contents,
            MessageElementFlags::TEXT,
            MessageColor::System,
            FontStyle::ChatMedium,
        ));
        message
    }
}

/// Emotes and images are only their names.
pub(crate) struct TextRenderer;

impl EmoteFactory<()> for TextRenderer {
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.clone(), ()))
    }

    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.clone(), ()))
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ()>> {
        if text.is_empty() {
            Vec::new()
        } else {
            vec![WordPart::Text(text)]
        }
    }
}

impl ImageFactory<()> for TextRenderer {
    fn image(&self, _image: &LineImage) {}
}

pub(crate) struct TextHost {
    pub(crate) out: mpsc::UnboundedSender<Output>,
}

impl ChatHost<(), ()> for TextHost {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        let Ok(timestamp) = jiff::Timestamp::from_millisecond(timestamp_ms) else {
            return TimeOfDay::default();
        };
        let local = timestamp.to_zoned(jiff::tz::TimeZone::system());
        TimeOfDay {
            hour: local.hour().unsigned_abs(),
            minute: local.minute().unsigned_abs(),
            second: local.second().unsigned_abs(),
        }
    }

    fn nickname(&self, _nick: &str) -> Option<String> {
        None
    }

    fn check_highlights(
        &self,
        _message: &Message<(), ()>,
        _args: HighlightArgs,
    ) -> Option<Highlight> {
        None
    }
}

impl DggChatHost<(), ()> for TextHost {
    /// There is no browser to open here, so the page is printed.
    fn open_url(&self, url: &str) {
        let _ = self.out.send(Output::Line(format!(
            "Open on the bigscreen: {}",
            clean(url)
        )));
    }

    fn quit(&self) {
        let _ = self.out.send(Output::Quit);
    }
}
