// SPDX-License-Identifier: MIT
//! A Vestaboard auction card: `makeVestaboardMessage` of `DggMessageBuilder.cpp`. A header
//! worded like chat-gui's, then the board, the top contributors and a call to action.

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;

use super::chat::{ChatContext, HighlightAlert, HighlightArgs, process_highlights};
use super::combo::{ImageFactory, LineImage};
use super::event::{Header, append_exhaustive, event_builder};
use super::text::dollars;
use crate::message::{DggVestaboard, DggVestaboardKind};
use crate::site::site_url;
use crate::user::DggUser;

/// A name that may be in the viewer list: its flair is used if it is.
fn user_named<Img, Set>(nick: &str, ctx: &ChatContext<'_, Img, Set>) -> DggUser {
    ctx.words
        .users
        .and_then(|users| users.find_user(nick))
        .unwrap_or_else(|| DggUser {
            nick: nick.to_owned(),
            ..DggUser::default()
        })
}

/// A Vestaboard auction announcement. It has no timestamp: the site's card has none.
///
/// Flagged as [`MessageFlags::DGG_VESTABOARD`], which has its own built-in highlight.
#[must_use]
pub fn make_vestaboard_message<Img, Set>(
    board: &DggVestaboard,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
    images: &dyn ImageFactory<Img>,
) -> (Message<Img, Set>, HighlightAlert) {
    let open_hourly = board.kind == DggVestaboardKind::Hourly && board.submitter.is_empty();

    let mut builder = event_builder(board.timestamp_ms, ctx);
    let message = builder.message_mut();
    message.flags.insert(MessageFlags::DGG_VESTABOARD);
    if backlog {
        message
            .flags
            .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }
    if !board.submitter.is_empty() {
        message.login_name = board.submitter.to_lowercase();
        message.display_name.clone_from(&board.submitter);
    }

    let mut header = Header {
        builder,
        ctx,
        has_content: true,
        shown: Vec::new(),
    };
    let amount = dollars(board.total_cents);
    if open_hourly {
        header.words("No designs on the Vestaboard yet");
    } else if board.kind == DggVestaboardKind::Lead && !board.is_new_design {
        // a contribution pushed an existing design to the lead
        header.name(&user_named(&board.submitter, ctx));
        header.words("funded");
        header.name(&user_named(&board.artist, ctx));
        header.join_next();
        header.words(&format!("'s design into the lead · {amount}"));
    } else {
        let verb = match board.kind {
            DggVestaboardKind::Lead => "took the lead with a new design",
            DggVestaboardKind::Hourly => "is leading the Vestaboard",
            DggVestaboardKind::Reset => "won the Vestaboard auction",
        };
        header.name(&user_named(&board.submitter, ctx));
        header.words(&format!("{verb} · {amount}"));
    }
    let header_text = header.shown.join(" ");

    append_exhaustive(
        &mut header.builder,
        MessageElement::linebreak(MessageElementFlags::SUBSCRIPTION_HEADER),
    );
    // what follows is part of the message, not of its header
    header.has_content = false;

    let text = MessageElementFlags::TEXT;
    let system = |words: &str, style: FontStyle| {
        MessageElement::text(words, text, MessageColor::System, style)
    };
    if board.characters.iter().any(|row| !row.is_empty()) {
        header.builder.append(MessageElement::linebreak(text));
        let image = images.image(&LineImage::Board {
            rows: board.characters.clone(),
        });
        header.builder.append(MessageElement::image(image, text));
    }
    if !board.contributors.is_empty() {
        header.builder.append(MessageElement::linebreak(text));
        header
            .builder
            .append(system("Top contributors:", FontStyle::ChatMediumBold));
        for (index, contributor) in board.contributors.iter().enumerate() {
            if index > 0 {
                header.builder.append(system("·", FontStyle::ChatMedium));
            }
            header.name(&user_named(&contributor.name, ctx));
            header.builder.append(system(
                &dollars(contributor.amount_cents),
                FontStyle::ChatMedium,
            ));
        }
    }

    let prompt = if open_hourly {
        "Be the first. Submit a design to claim the board."
    } else {
        match board.kind {
            DggVestaboardKind::Lead => {
                "Think you can top it? Fund a challenger or submit your own."
            }
            DggVestaboardKind::Hourly => "The auction's live. Fund a design to take the lead.",
            DggVestaboardKind::Reset => {
                "A new auction begins now! Submit a design to claim the board."
            }
        }
    };
    let mut builder = header.builder;
    builder.append(MessageElement::linebreak(text));
    builder.append(system(prompt, FontStyle::ChatMedium));
    builder
        .append(MessageElement::text(
            "Visit the Auction",
            text,
            MessageColor::Link,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(LinkType::Url, site_url("/vestaboard").as_str()));

    let message = builder.message_mut();
    message.search_text = format!("{header_text} {prompt}");
    message.message_text = header_text;

    let alert = process_highlights(
        &mut builder,
        ctx.host,
        HighlightArgs {
            subscription_message: true,
            ..HighlightArgs::default()
        },
    );
    (builder.release(), alert)
}
