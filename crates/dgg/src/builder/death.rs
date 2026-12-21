// SPDX-License-Identifier: MIT
//! A `DEATH` line: `makeDeathMessage` and `deathIcon` of `DggMessageBuilder.cpp`.

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;
use emote_css::{Point, Size, SpriteSheetSpec};

use super::chat::ChatContext;
use super::combo::{ImageFactory, LineImage};
use super::system::{LineTime, mark_backlog, system_builder};
use super::words::{WordPart, collect_elements};
use crate::message::DggDeath;
use crate::site_images::SiteImages;

/// The warning sign in front of a death line: a 16x16 part of the site's icon sheet. `None` until
/// the sheet's address has been read from the site.
fn death_icon(site: &SiteImages) -> Option<LineImage> {
    Some(LineImage::SpriteSheet {
        url: site.get("icons")?.clone(),
        spec: Box::new(SpriteSheetSpec {
            frame_size: Size::new(16, 16),
            offsets: vec![Point::new(32, 0)],
            durations_ms: vec![100],
            ..SpriteSheetSpec::default()
        }),
    })
}

/// A death line, like the site shows it: a warning icon, the nick in its flair colour and the
/// cause in italics (with emotes). Flagged as a system line, so greying out the dead user's
/// messages skips it.
#[must_use]
pub fn make_death_message<Img, Set>(
    death: &DggDeath,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
    site: &SiteImages,
    images: &dyn ImageFactory<Img>,
) -> Message<Img, Set> {
    let assets = ctx.words.assets;
    let user = &death.user;
    let mut builder = system_builder(LineTime {
        timestamp_ms: death.timestamp_ms,
        time_of_day: ctx.host.time_of_day(death.timestamp_ms),
    });
    if backlog {
        mark_backlog(&builder);
    }
    builder
        .message()
        .flags
        .insert(MessageFlags::MODERATION_ACTION);

    if let Some(icon) = death_icon(site) {
        builder.append(MessageElement::image(
            images.image(&icon),
            MessageElementFlags::TEXT,
        ));
    }

    let style = assets.nick_style_for(user);
    let nick = ctx
        .host
        .nickname(&user.nick)
        .unwrap_or_else(|| user.nick.clone());
    let element = builder.append(MessageElement::text(
        &nick,
        MessageElementFlags::USERNAME,
        style.color.map_or(MessageColor::Text, |[r, g, b]| {
            MessageColor::Custom(Rgba::new(r, g, b, 0xff))
        }),
        FontStyle::ChatMediumBold,
    ));
    if style.rainbow {
        element
            .flags
            .insert(MessageElementFlags::DGG_RAINBOW_USERNAME);
    }
    element.set_link(Link::new(LinkType::UserInfo, user.nick.as_str()));

    let mut context = assets.emote_context_for(user, false, backlog);
    let words: Vec<&str> = death.cause.split_whitespace().collect();
    let elements = collect_elements(&words, user, &ctx.words);
    context.elements = elements.names;
    for (&word, &index) in words.iter().zip(&elements.index_of_word) {
        context.element_index = index;
        if let Some(asset) = assets.emote_for_in(word, user, &context) {
            builder.append(MessageElement::emote(
                ctx.factory.emote(&asset),
                MessageElementFlags::EMOTE,
                MessageColor::Text,
            ));
            continue;
        }
        for part in ctx.factory.split_emoji(word) {
            builder.append(match part {
                WordPart::Emoji(emoji) => {
                    MessageElement::emote(emoji, MessageElementFlags::EMOJI_ALL, MessageColor::Text)
                }
                WordPart::Text(text) => MessageElement::text(
                    text,
                    MessageElementFlags::TEXT,
                    MessageColor::Text,
                    FontStyle::ChatMediumItalic,
                ),
            });
        }
    }

    let full = if words.is_empty() {
        nick
    } else {
        format!("{nick} {}", words.join(" "))
    };
    let message = builder.message_mut();
    message.message_text.clone_from(&full);
    message.search_text = full;
    builder.release()
}
