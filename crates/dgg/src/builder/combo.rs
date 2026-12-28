// SPDX-License-Identifier: MIT
//! The line chat-gui shows for repeated emotes: `makeComboMessage` of `DggMessageBuilder.cpp`
//! with its splatter and spacer images.

use chat_model::color::MessageColor;
use chat_model::element::{MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::EmotePtr;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::MessageBuilder;
use emote_css::{Point, Size, SpriteColorFilter, SpriteFilterKind, SpriteSheetSpec};
use url::Url;

use crate::channel::DggChannel;
use crate::combo::combo_step;
use crate::site_images::SiteImages;

/// An image of a message line that is not an emote. `chat-images` makes it.
#[derive(Debug, Clone, PartialEq)]
pub enum LineImage {
    /// The whole image.
    Whole {
        /// Where the image is.
        url: Url,
    },
    /// A part of a sheet, with its filters.
    SpriteSheet {
        /// Where the sheet is.
        url: Url,
        /// Which part, and how it is filtered.
        spec: Box<SpriteSheetSpec>,
    },
    /// The picture of a Vestaboard ([`super::board::board_picture`]), shown at half size.
    Board {
        /// Rows of tile codes.
        rows: Vec<Vec<i32>>,
    },
    /// A transparent box, one pixel high.
    Spacer {
        /// Its width in pixels.
        width: u16,
    },
}

/// Makes the model's images.
pub trait ImageFactory<Img> {
    /// The image for `image`. The same description should give the same image.
    fn image(&self, image: &LineImage) -> Img;
}

/// What a combo line shows: the emote that was repeated and how often.
#[derive(Debug, Clone)]
pub struct DggComboLine<Set> {
    /// The emote's name, for search and copying.
    pub emote_name: String,
    /// How the emote looks in a combo line ([`crate::assets::DggAssets::combo_emote_for`]).
    pub emote: Option<EmotePtr<Set>>,
    /// The number of lines in the combo (at least 2).
    pub count: i32,
    /// The count is over (`C-C-C-COMBO`), not still running (`HITS`).
    pub complete: bool,
    /// Unix time of the first line in milliseconds.
    pub timestamp_ms: i64,
    /// The id of the message the combo started with.
    pub id: String,
    /// The last line came from the history replay.
    pub backlog: bool,
    /// How far the splatter of a completed x10+ combo has faded to grey, in percent.
    pub splat_grey: i32,
}

/// The splatter at `grayscale(100%)`.
fn grey_splat(url: Url) -> LineImage {
    LineImage::SpriteSheet {
        url,
        spec: Box::new(SpriteSheetSpec {
            // the image is 178x178 px
            frame_size: Size::new(178, 178),
            offsets: vec![Point::new(0, 0)],
            durations_ms: vec![100],
            filters: vec![SpriteColorFilter {
                kind: SpriteFilterKind::Grayscale,
                amount: 1.0,
                ..SpriteColorFilter::default()
            }],
            ..SpriteSheetSpec::default()
        }),
    }
}

/// A transparent box: chat-gui spaces the parts of the line with margins and letter spacing.
fn spacer<Img, Set>(width: u16, images: &dyn ImageFactory<Img>) -> MessageElement<Img, Set> {
    let mut element = MessageElement::image(
        images.image(&LineImage::Spacer { width }),
        MessageElementFlags::TEXT,
    );
    element.trailing_space = false;
    element
}

/// The combo line: the time of the first line, the emote once, and how many times it was sent.
/// `time` is the local time of day of `combo.timestamp_ms`. No nick or flairs, since the lines can
/// come from many users.
#[must_use]
pub fn make_combo_message<Img, Set>(
    combo: &DggComboLine<Set>,
    time: TimeOfDay,
    site: &SiteImages,
    images: &dyn ImageFactory<Img>,
) -> Message<Img, Set> {
    let mut builder = MessageBuilder::new();
    let message = builder.message_mut();
    message.platform = MessagePlatform::Dgg;
    message.timestamp_ms = combo.timestamp_ms;
    DggChannel::<(), ()>::channel_name().clone_into(&mut message.channel_name);
    message.id.clone_from(&combo.id);
    if combo.backlog {
        message
            .flags
            .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }
    builder.append(MessageElement::timestamp(
        time,
        MessageElementFlags::empty(),
    ));

    // centred on the line against the emote
    let text_flags = MessageElementFlags::TEXT | MessageElementFlags::DGG_COMBO_TEXT;
    // the count, `X` and `C-C-C-COMBO`: what the splatter is drawn behind
    let body_flags = text_flags | MessageElementFlags::DGG_COMBO_BODY;
    let step = combo_step(combo.count);

    // Grey at the bottom, red over it, fading out. The grey one is asked for while still hidden,
    // so it is loaded by the time it shows. Without the site's image there is no splatter.
    if combo.complete
        && step >= 10
        && let Some(url) = site.get("emote-splat")
    {
        let splat_flags = MessageElementFlags::TEXT | MessageElementFlags::DGG_COMBO_SPLAT;
        let grey = combo.splat_grey.clamp(0, 100);
        builder.append(MessageElement::image(
            images.image(&grey_splat(url.clone())),
            splat_flags,
        ));
        if grey < 100 {
            builder
                .append(MessageElement::image(
                    images.image(&LineImage::Whole { url: url.clone() }),
                    splat_flags,
                ))
                .set_opacity(1.0 - f64::from(grey) / 100.0);
        }
    }

    match &combo.emote {
        Some(emote) => builder.append(MessageElement::emote(
            emote.clone(),
            MessageElementFlags::EMOTE,
            MessageColor::Text,
        )),
        None => builder.append(MessageElement::text(
            &combo.emote_name,
            text_flags,
            MessageColor::Text,
            FontStyle::ChatMedium,
        )),
    };
    // the website leaves about 4 px more between the emote and the count
    builder.append(spacer(4, images));
    // Chatterino has no large bold font: the count stays bold at every size
    builder
        .append(MessageElement::text(
            &combo.count.to_string(),
            body_flags,
            MessageColor::Text,
            FontStyle::ChatMediumBold,
        ))
        .trailing_space = false;
    builder.append(spacer(2, images));
    builder.append(MessageElement::text(
        "X",
        body_flags,
        MessageColor::Text,
        FontStyle::ChatMediumBold,
    ));
    let (word, color, style) = match (combo.complete, step >= 10) {
        (true, true) => ("C-C-C-COMBO", MessageColor::Text, FontStyle::ChatMediumBold),
        (true, false) => ("C-C-C-COMBO", MessageColor::Text, FontStyle::ChatMedium),
        (false, _) => ("HITS", MessageColor::System, FontStyle::ChatMediumItalic),
    };
    builder.append(MessageElement::text(word, body_flags, color, style));

    let text = format!("{} x{}", combo.emote_name, combo.count);
    let message = builder.message_mut();
    message.message_text.clone_from(&text);
    message.search_text = text;

    builder.release()
}
