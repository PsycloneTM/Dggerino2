// SPDX-License-Identifier: MIT
//! A pinned message line: `makePinMessage` of `DggMessageBuilder.cpp`.
//! A moderator pinned text, or the pin was removed.

use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::Message;

use super::chat::{
    ChatContext, HighlightAlert, HighlightArgs, TextLook, append_text, process_highlights,
};
use super::system::{LineTime, mark_backlog, system_builder};
use crate::message::DggPin;
use crate::user::DggUser;

/// The text of the pinned message banner: emotes, emoji and links, without a prefix.
#[must_use]
pub fn make_pin_banner_message<Img, Set>(
    pin: &DggPin,
    ctx: &ChatContext<'_, Img, Set>,
) -> Message<Img, Set> {
    let mut builder = system_builder(LineTime {
        timestamp_ms: pin.timestamp_ms,
        time_of_day: ctx.host.time_of_day(pin.timestamp_ms),
    });
    let look = TextLook {
        is_action: false,
        backlog: false,
        greentext: false,
        style: FontStyle::ChatMedium,
        plain_names: true,
    };
    let shown = append_text(&mut builder, &pin.text, &pin.user, look, ctx);
    builder.message_mut().message_text = shown;
    builder.release()
}

/// A pinned message, or its removal.
///
/// Flagged as [`MessageFlags::SYSTEM`] and [`MessageFlags::MODERATION_ACTION`].
#[must_use]
pub fn make_pin_message<Img, Set>(
    pin: &DggPin,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let mut builder = system_builder(LineTime {
        timestamp_ms: pin.timestamp_ms,
        time_of_day: ctx.host.time_of_day(pin.timestamp_ms),
    });
    if backlog {
        mark_backlog(&builder);
    }
    builder
        .message_mut()
        .flags
        .insert(MessageFlags::SYSTEM | MessageFlags::MODERATION_ACTION);

    let text = if pin.text.is_empty() {
        "The pinned message was removed.".to_owned()
    } else {
        format!("Pinned: {}", pin.text)
    };

    let user = if pin.user.nick.is_empty() {
        &DggUser::default()
    } else {
        &pin.user
    };
    let look = TextLook {
        is_action: false,
        backlog,
        greentext: false,
        style: FontStyle::ChatMedium,
        plain_names: false,
    };
    let shown = append_text(&mut builder, &text, user, look, ctx);
    let message = builder.message_mut();
    message.search_text = shown.clone();
    message.message_text = shown;

    let alert = process_highlights(&mut builder, ctx.host, HighlightArgs::default());
    (builder.release(), alert)
}
