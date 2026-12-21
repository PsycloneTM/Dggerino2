// SPDX-License-Identifier: MIT
//! An X post line: `makeXPostMessage` of `DggMessageBuilder.cpp`.
//! A post on X shared in chat: "@handle posted on X: text url".

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;

use super::chat::{
    ChatContext, HighlightAlert, HighlightArgs, TextLook, append_text, process_highlights,
};
use super::system::{LineTime, mark_backlog, system_builder};
use crate::message::DggXPost;
use crate::user::DggUser;

/// An X post shared in chat: "@handle posted on X: text url".
///
/// Flagged as [`MessageFlags::DGG_X_POST`], which has its own built-in highlight.
#[must_use]
pub fn make_xpost_message<Img, Set>(
    post: &DggXPost,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let mut builder = system_builder(LineTime {
        timestamp_ms: post.timestamp_ms,
        time_of_day: ctx.host.time_of_day(post.timestamp_ms),
    });
    if backlog {
        mark_backlog(&builder);
    }
    builder
        .message_mut()
        .flags
        .insert(MessageFlags::SYSTEM | MessageFlags::DGG_X_POST);

    let header = MessageElementFlags::ANNOUNCEMENT_HEADER;
    let time = ctx.host.time_of_day(post.timestamp_ms);
    builder.append(MessageElement::timestamp(
        time,
        MessageElementFlags::HEADER_TIMESTAMP | header,
    ));
    builder.append(MessageElement::text(
        "X post",
        MessageElementFlags::TEXT | header,
        MessageColor::System,
        FontStyle::ChatMediumBold,
    ));
    builder.append(MessageElement::linebreak(header));

    // The X handle is shown like a username; a click opens the user card.
    let handle_el = builder.append(MessageElement::text(
        &format!("@{}", post.handle),
        MessageElementFlags::USERNAME | MessageElementFlags::MENTION,
        MessageColor::Text,
        FontStyle::ChatMediumBold,
    ));
    handle_el.set_link(Link::new(LinkType::UserInfo, post.handle.as_str()));

    let look = TextLook {
        is_action: false,
        backlog,
        greentext: false,
        style: FontStyle::ChatMedium,
    };
    // The post text itself; no real user is behind it, so a default user is enough
    // for emote/emoji context.
    let shown = append_text(
        &mut builder,
        &format!("posted on X: {} {}", post.text, post.url),
        &DggUser::default(),
        look,
        ctx,
    );
    let message = builder.message_mut();
    message.search_text = format!("@{} {}", post.handle, shown);
    message.message_text = shown;

    let alert = process_highlights(&mut builder, ctx.host, HighlightArgs::default());
    (builder.release(), alert)
}
