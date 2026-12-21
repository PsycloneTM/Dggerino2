// SPDX-License-Identifier: MIT
//! A Vestaboard announcement line: `makeVestaboardMessage` of `DggMessageBuilder.cpp`.
//! A design took the lead, an hourly reminder, or a reset and new auction.

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::Message;

use super::chat::{
    ChatContext, HighlightAlert, HighlightArgs, TextLook, append_text, process_highlights,
};
use super::system::{LineTime, mark_backlog, system_builder};
use crate::message::DggVestaboard;
use crate::user::DggUser;

/// A Vestaboard auction announcement.
///
/// Flagged as [`MessageFlags::DGG_VESTABOARD`], which has its own built-in highlight.
#[must_use]
pub fn make_vestaboard_message<Img, Set>(
    board: &DggVestaboard,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let mut builder = system_builder(LineTime {
        timestamp_ms: board.timestamp_ms,
        time_of_day: ctx.host.time_of_day(board.timestamp_ms),
    });
    if backlog {
        mark_backlog(&builder);
    }
    builder
        .message_mut()
        .flags
        .insert(MessageFlags::SYSTEM | MessageFlags::DGG_VESTABOARD);

    let header = MessageElementFlags::ANNOUNCEMENT_HEADER;
    let time = ctx.host.time_of_day(board.timestamp_ms);
    builder.append(MessageElement::timestamp(
        time,
        MessageElementFlags::HEADER_TIMESTAMP | header,
    ));
    builder.append(MessageElement::text(
        "Vestaboard",
        MessageElementFlags::TEXT | header,
        MessageColor::System,
        FontStyle::ChatMediumBold,
    ));
    builder.append(MessageElement::linebreak(header));

    let what = match board.kind {
        crate::message::DggVestaboardKind::Lead => "took the lead",
        crate::message::DggVestaboardKind::Hourly => "hourly reminder",
        crate::message::DggVestaboardKind::Reset => "reset and started a new auction",
    };

    let mut text = String::new();
    if !board.submitter.is_empty() {
        text.push_str(&board.submitter);
        text.push(' ');
    }
    text.push_str(what);
    if board.total_cents > 0 {
        text.push_str(&format!(" (${})", super::text::dollars(board.total_cents)));
    }
    if !board.artist.is_empty() {
        text.push_str(&format!(" — design by {}", board.artist));
    }

    let user = &DggUser::default();
    let look = TextLook {
        is_action: false,
        backlog,
        greentext: false,
        style: FontStyle::ChatMedium,
    };
    let shown = append_text(&mut builder, &text, user, look, ctx);
    let message = builder.message_mut();
    message.search_text = shown.clone();
    message.message_text = shown;

    let alert = process_highlights(&mut builder, ctx.host, HighlightArgs::default());
    (builder.release(), alert)
}
