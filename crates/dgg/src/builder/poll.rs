// SPDX-License-Identifier: MIT
//! A poll line: `makePollMessage` of `DggMessageBuilder.cpp`.
//! A poll started, with its question and options.

use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::Message;

use super::chat::{
    ChatContext, HighlightAlert, HighlightArgs, TextLook, append_text, process_highlights,
};
use super::system::{LineTime, mark_backlog, system_builder};
use crate::message::DggPoll;
use crate::user::DggUser;

/// A running poll: its question and the options with their vote counts.
#[must_use]
pub fn make_poll_message<Img, Set>(
    poll: &DggPoll,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let mut builder = system_builder(LineTime {
        timestamp_ms: poll.started_at_ms,
        time_of_day: ctx.host.time_of_day(poll.started_at_ms),
    });
    if backlog {
        mark_backlog(&builder);
    }
    builder.message_mut().flags.insert(MessageFlags::SYSTEM);

    let user = &DggUser::default();
    let look = TextLook {
        is_action: false,
        backlog,
        greentext: false,
        style: FontStyle::ChatMedium,
        plain_names: false,
    };

    let mut text = String::new();
    text.push_str("POLL: ");
    text.push_str(&poll.question);
    text.push_str(" (");
    for (i, option) in poll.options.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        text.push_str(&format!("{}) {}", i + 1, option));
    }
    text.push(')');

    let shown = append_text(&mut builder, &text, user, look, ctx);
    let message = builder.message_mut();
    message.search_text = shown.clone();
    message.message_text = shown;

    let alert = process_highlights(&mut builder, ctx.host, HighlightArgs::default());
    (builder.release(), alert)
}
