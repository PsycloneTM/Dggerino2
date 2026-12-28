// SPDX-License-Identifier: MIT
//! A post on X shared in chat: `makeXPostMessage` of `DggMessageBuilder.cpp`. An
//! "@handle posted on X" header, then the post's text and a link to it.

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;

use super::chat::{ChatContext, HighlightAlert, HighlightArgs, process_highlights};
use super::event::{Header, append_exhaustive, event_builder};
use super::text::{is_http_url, is_x_handle};
use crate::message::DggXPost;

/// An X post shared in chat.
///
/// Flagged as [`MessageFlags::DGG_X_POST`], which has its own built-in highlight.
#[must_use]
pub fn make_xpost_message<Img, Set>(
    post: &DggXPost,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let has_content = !post.text.is_empty();

    let mut builder = event_builder(post.timestamp_ms, ctx);
    let message = builder.message_mut();
    message.flags.insert(MessageFlags::DGG_X_POST);
    if backlog {
        message
            .flags
            .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }

    let time = ctx.host.time_of_day(post.timestamp_ms);
    if has_content {
        append_exhaustive(
            &mut builder,
            MessageElement::timestamp(
                time,
                MessageElementFlags::HEADER_TIMESTAMP | MessageElementFlags::SUBSCRIPTION_HEADER,
            ),
        );
    } else {
        builder.append(MessageElement::timestamp(
            time,
            MessageElementFlags::empty(),
        ));
    }

    // The handle is not a chat user: it opens the profile on X. It comes from the server, so
    // only a real handle becomes part of a link.
    let handle = format!("@{}", post.handle);
    let mut header = Header {
        builder,
        ctx,
        has_content,
        shown: Vec::new(),
    };
    header.text(&handle, MessageColor::Link, false);
    if is_x_handle(&post.handle)
        && let Some(element) = header.builder.message_mut().elements.last_mut()
    {
        element.set_link(Link::new(
            LinkType::Url,
            format!("https://x.com/{}", post.handle).as_str(),
        ));
    }
    header.words("posted on X");
    let header_text = header.shown.join(" ");
    let mut builder = header.builder;

    let view = |builder: &mut chat_model::message_builder::MessageBuilder<Img, Set>| {
        if is_http_url(&post.url) {
            builder
                .append(MessageElement::text(
                    "View Post on X",
                    MessageElementFlags::TEXT,
                    MessageColor::Link,
                    FontStyle::ChatMedium,
                ))
                .set_link(Link::new(LinkType::Url, post.url.as_str()));
        }
    };
    if has_content {
        append_exhaustive(
            &mut builder,
            MessageElement::linebreak(MessageElementFlags::SUBSCRIPTION_HEADER),
        );
        builder.append(MessageElement::timestamp(
            time,
            MessageElementFlags::empty(),
        ));
        let words: Vec<&str> = post.text.split_whitespace().collect();
        for word in &words {
            builder.add_word_from_user_message(word);
        }
        view(&mut builder);
        let message = builder.message_mut();
        message.message_text = words.join(" ");
        message.search_text = format!("{header_text} {}", message.message_text);
    } else {
        view(&mut builder);
        let message = builder.message_mut();
        message.flags.insert(MessageFlags::SYSTEM);
        message.message_text.clone_from(&header_text);
        message.search_text = header_text;
    }

    let alert = process_highlights(
        &mut builder,
        ctx.host,
        HighlightArgs {
            subscription_message: has_content,
            ..HighlightArgs::default()
        },
    );
    (builder.release(), alert)
}
