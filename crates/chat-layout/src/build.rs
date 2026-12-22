// SPDX-License-Identifier: MIT
//! Turns message elements into layout elements (the C++ `addToContainer` overrides).

use crate::container::MessageLayoutContainer;
use crate::element::{ElementShape, LayoutElement};
use crate::measure::TextMeasurer;
use crate::paint::Paint;
use crate::source::{ElementSettings, EmojiPart, ImageSource};
use crate::time_format::format_time;
use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, MessageElement};
use chat_model::element_flags::MessageElementFlags as Flags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::MessagePlatform;

const MOD_BADGE_BACKGROUND: Rgba = Rgba::new(0x34, 0xAE, 0x0A, 0xFF);
const ELLIPSIS: char = '…';

/// Everything the builder reads besides the element itself.
pub struct BuildContext<'a, Img, Set> {
    /// The kinds of element the view shows.
    pub flags: Flags,
    /// Forces emotes to this height.
    pub fixed_emote_height: Option<f32>,
    /// The message's platform.
    pub message_platform: MessagePlatform,
    /// The platform of the selected channel, if the view has one.
    pub selected_platform: Option<MessagePlatform>,
    /// Settings.
    pub settings: &'a ElementSettings,
    /// Font metrics.
    pub measurer: &'a dyn TextMeasurer,
    /// Images.
    pub images: &'a dyn ImageSource<Img, Set>,
}

// What an element being added inherits from its creating message element.
struct Creator {
    index: usize,
    flags: Flags,
    link: Link,
    trailing_space: bool,
}

struct Builder<'a, 'b, Img, Set> {
    container: &'a mut MessageLayoutContainer<Paint<Img>>,
    ctx: &'a BuildContext<'b, Img, Set>,
}

/// Adds the layout elements of message element number `index`.
pub fn add_to_container<Img: Clone, Set>(
    element: &MessageElement<Img, Set>,
    index: usize,
    container: &mut MessageLayoutContainer<Paint<Img>>,
    ctx: &BuildContext<'_, Img, Set>,
) {
    Builder { container, ctx }.add(element, index);
}

fn scaled(size: (f64, f64), factor: f64) -> (f64, f64) {
    (size.0 * factor, size.1 * factor)
}

fn elide(text: &str, width: f64, style: FontStyle, scale: f32, m: &dyn TextMeasurer) -> String {
    if m.advance(style, scale, text) <= width {
        return text.to_owned();
    }
    let mut cut = text.to_owned();
    loop {
        let shown = format!("{cut}{ELLIPSIS}");
        if m.advance(style, scale, &shown) <= width {
            return shown;
        }
        if cut.pop().is_none() {
            return String::new();
        }
    }
}

impl<Img: Clone, Set> Builder<'_, '_, Img, Set> {
    fn add(&mut self, element: &MessageElement<Img, Set>, index: usize) {
        let creator = Creator {
            index,
            flags: element.flags,
            link: element.link(),
            trailing_space: element.trailing_space,
        };
        let shown = element.matches_flags(self.ctx.flags);
        let settings = self.ctx.settings;
        let scale = f64::from(self.container.scale());
        let image_scale = self.container.image_scale();

        match &element.kind {
            ElementKind::Text(data) => {
                self.platform_badge(&creator);
                if shown {
                    self.words(&creator, &data.words, data.style, data.color);
                }
            }
            ElementKind::Link {
                text,
                lowercase,
                original,
                ..
            } => {
                self.platform_badge(&creator);
                if shown {
                    let words = if settings.lowercase_domains {
                        lowercase
                    } else {
                        original
                    };
                    self.words(&creator, words, text.style, text.color);
                }
            }
            ElementKind::Mention {
                text,
                fallback_color,
                user_color,
                ..
            } => {
                let color = if settings.color_usernames {
                    *user_color
                } else {
                    *fallback_color
                };
                let style = if settings.bold_usernames {
                    FontStyle::ChatMediumBold
                } else {
                    FontStyle::ChatMedium
                };
                self.platform_badge(&creator);
                if shown {
                    self.words(&creator, &text.words, style, color);
                }
            }
            ElementKind::SingleLineText(data) => {
                if shown {
                    self.single_line(&creator, &data.words, data.style, data.color);
                }
            }
            ElementKind::Timestamp { time } => {
                if shown {
                    let text = format_time(*time, &settings.timestamp_format);
                    // the inner text element keeps its own trailing space
                    let inner = Creator {
                        trailing_space: true,
                        ..creator
                    };
                    let words: Vec<String> = text.split(' ').map(str::to_owned).collect();
                    self.words(
                        &inner,
                        &words,
                        FontStyle::TimestampMedium,
                        MessageColor::System,
                    );
                }
            }
            ElementKind::Image { image, opacity } => {
                if shown {
                    if element.flags.intersects(Flags::DGG_COMBO_SPLAT) {
                        self.container
                            .add_background_image(Paint::Image(image.clone()), *opacity);
                        return;
                    }
                    let size = scaled(self.ctx.images.size(image), scale);
                    self.image(&creator, size, Paint::Image(image.clone()));
                }
            }
            ElementKind::CircularImage {
                image,
                padding,
                background,
            } => {
                if shown {
                    let (w, h) = self.ctx.images.size(image);
                    // `QSize * float` rounds
                    let image_size = ((w.trunc() * scale).round(), (h.trunc() * scale).round());
                    let pad = f64::from(*padding) * 2.0;
                    self.image(
                        &creator,
                        (image_size.0 + pad, image_size.1 + pad),
                        Paint::CircularImage {
                            image: image.clone(),
                            image_size,
                            padding: *padding,
                            background: *background,
                        },
                    );
                }
            }
            ElementKind::Emote {
                emote,
                text_color,
                gigantified,
            } => {
                if !self.ctx.flags.intersects(element.flags) {
                    return;
                }
                let is_emoji = element.flags.intersects(Flags::EMOJI_IMAGE);
                let mut color = *text_color;
                if self.ctx.flags.intersects(Flags::EMOTE_IMAGE)
                    || (is_emoji && self.ctx.flags.intersects(Flags::EMOJI_IMAGE))
                {
                    let giant = if *gigantified {
                        settings.gigantified_emote_scale
                    } else {
                        1.0
                    };
                    if let Some(image) = self.ctx.images.pick(&emote.images, image_scale * giant) {
                        let natural = self.ctx.images.size(&image);
                        let mut emote_scale = f64::from(settings.emote_scale);
                        if let Some(fixed) = self.ctx.fixed_emote_height
                            && !is_emoji
                            && natural.1 > 0.0
                        {
                            emote_scale = f64::from(fixed) / natural.1;
                        }
                        let size = scaled(natural, scale * emote_scale * f64::from(giant));
                        let copy = self.ctx.images.clean_emote_code(emote.copy_string());
                        self.copyable_image(&creator, size, Paint::Image(image), Some(copy));
                        return;
                    }
                    color = MessageColor::System;
                }
                self.fallback_text(index, emote.copy_string(), color);
            }
            ElementKind::LayeredEmote { emotes, text_color } => {
                if shown {
                    self.layered(&creator, emotes, *text_color);
                }
            }
            ElementKind::Badge {
                emote: badge,
                variant,
            } => {
                if shown && let Some(image) = self.ctx.images.pick(&badge.images, image_scale) {
                    let size = scaled(self.ctx.images.size(&image), scale);
                    let paint = match variant {
                        BadgeVariant::Plain | BadgeVariant::Vip => Paint::Image(image),
                        BadgeVariant::Mod => Paint::BackedImage {
                            image,
                            background: MOD_BADGE_BACKGROUND,
                        },
                        BadgeVariant::Ffz(background) => Paint::BackedImage {
                            image,
                            background: *background,
                        },
                    };
                    self.image(&creator, size, paint);
                }
            }
            ElementKind::TwitchModeration => {
                if self.ctx.flags.intersects(Flags::MODERATOR_TOOLS) {
                    self.moderation(&creator);
                }
            }
            ElementKind::Linebreak => {
                if shown {
                    self.container.break_line();
                }
            }
            ElementKind::ScalingImage { images, copy_text } => {
                if shown && let Some(image) = self.ctx.images.pick(images, image_scale) {
                    let size = scaled(self.ctx.images.size(&image), scale);
                    self.copyable_image(
                        &creator,
                        size,
                        Paint::Image(image),
                        Some(copy_text.clone()),
                    );
                }
            }
            ElementKind::TwitchGif { images, copy_text } => {
                let gif = settings.twitch_gif_scale;
                if shown && let Some(image) = self.ctx.images.pick(images, image_scale * gif) {
                    let mut size = scaled(self.ctx.images.size(&image), scale * f64::from(gif));
                    let room = self.container.remaining_width();
                    if size.0 > room {
                        size = scaled(size, room / size.0);
                    }
                    self.copyable_image(
                        &creator,
                        size,
                        Paint::Image(image),
                        Some(copy_text.clone()),
                    );
                }
            }
            ElementKind::ReplyCurve => {
                if shown {
                    let mut curve = LayoutElement::new(
                        ElementShape::ReplyCurve,
                        18.0 * scale,
                        0.0,
                        element.flags,
                        Paint::ReplyCurve {
                            thickness: 1.5 * scale,
                            radius: 6.0 * scale,
                            margin: 2.0 * scale,
                        },
                    );
                    curve.link = creator.link;
                    curve.source = Some(index);
                    self.container.add_element(curve);
                }
            }
        }
    }

    fn image_element(
        &self,
        creator: &Creator,
        size: (f64, f64),
        paint: Paint<Img>,
    ) -> LayoutElement<Paint<Img>> {
        let mut element =
            LayoutElement::new(ElementShape::Image, size.0, size.1, creator.flags, paint);
        element.link = creator.link.clone();
        element.trailing_space = creator.trailing_space;
        element.source = Some(creator.index);
        element
    }

    fn image(&mut self, creator: &Creator, size: (f64, f64), paint: Paint<Img>) {
        self.copyable_image(creator, size, paint, None);
    }

    fn copyable_image(
        &mut self,
        creator: &Creator,
        size: (f64, f64),
        paint: Paint<Img>,
        copy: Option<String>,
    ) {
        let mut element = self.image_element(creator, size, paint);
        element.copy_text = copy;
        self.container.add_element(element);
    }

    fn text_element(
        &self,
        creator: &Creator,
        text: &str,
        width: f64,
        style: FontStyle,
        color: MessageColor,
    ) -> LayoutElement<Paint<Img>> {
        let height = self.ctx.measurer.height(style, self.container.scale());
        let mut element = LayoutElement::new(
            ElementShape::Text(style),
            width,
            height,
            creator.flags,
            Paint::Text { style, color },
        );
        element.text = text.to_owned();
        element.link = creator.link.clone();
        element.trailing_space = creator.trailing_space;
        element.source = Some(creator.index);
        element
    }

    // The words of an emote shown as text; a `Misc` text element of its own.
    fn fallback_text(&mut self, index: usize, text: &str, color: MessageColor) {
        let creator = Creator {
            index,
            flags: Flags::MISC,
            link: Link::default(),
            trailing_space: true,
        };
        let words: Vec<String> = text.split(' ').map(str::to_owned).collect();
        self.words(&creator, &words, FontStyle::ChatMedium, color);
    }

    fn words(
        &mut self,
        creator: &Creator,
        words: &[String],
        style: FontStyle,
        color: MessageColor,
    ) {
        let scale = self.container.scale();
        let m = self.ctx.measurer;
        for word in words {
            let word_id = self.container.next_word_id();
            let width = m.advance(style, scale, word);

            if !self.container.fits_in_line(width) && !self.container.at_start_of_line() {
                self.container.break_line();
            }
            if self.container.fits_in_line(width) {
                self.push_word(creator, word, width, style, color, word_id, true);
                continue;
            }

            // the word is wider than a line: cut it between characters
            let mut start = 0;
            let mut width = 0.0;
            for (i, c) in word.char_indices() {
                let char_width = m.char_advance(style, scale, c);
                if self.container.fits_in_line(width + char_width) {
                    width += char_width;
                    continue;
                }
                self.push_word(
                    creator,
                    &word[start..i],
                    width,
                    style,
                    color,
                    word_id,
                    false,
                );
                self.container.break_line();
                start = i;
                width = char_width;
            }
            self.push_word(creator, &word[start..], width, style, color, word_id, true);
        }
    }

    // `last` pieces of a word take the element's trailing space.
    #[allow(clippy::too_many_arguments)]
    fn push_word(
        &mut self,
        creator: &Creator,
        text: &str,
        width: f64,
        style: FontStyle,
        color: MessageColor,
        word_id: i32,
        last: bool,
    ) {
        let mut element = self.text_element(creator, text, width, style, color);
        element.trailing_space = last && creator.trailing_space;
        element.word_id = word_id;
        self.container.add_element_no_line_break(element);
    }

    // The platform badge in front of a channel name.
    fn platform_badge(&mut self, creator: &Creator) {
        let wanted =
            self.ctx.flags & (Flags::PLATFORM_BADGE_ALWAYS | Flags::PLATFORM_BADGE_IF_UNSELECTED);
        if !creator.flags.intersects(Flags::CHANNEL_NAME) || wanted.is_empty() {
            return;
        }
        let Some(selected) = self.ctx.selected_platform else {
            return;
        };
        if self
            .ctx
            .flags
            .intersects(Flags::PLATFORM_BADGE_IF_UNSELECTED)
            && self.ctx.message_platform == selected
        {
            return;
        }
        let Some(set) = self.ctx.images.platform_badge(self.ctx.message_platform) else {
            return;
        };
        let Some(image) = self.ctx.images.pick(&set, self.container.image_scale()) else {
            return;
        };
        let size = scaled(
            self.ctx.images.size(&image),
            f64::from(self.container.scale()),
        );
        let mut element = self.image_element(creator, size, Paint::Image(image));
        element.link = Link::default();
        self.container.add_element(element);
    }

    fn single_line(
        &mut self,
        creator: &Creator,
        words: &[String],
        style: FontStyle,
        color: MessageColor,
    ) {
        let scale = self.container.scale();
        let m = self.ctx.measurer;
        let creator = Creator {
            trailing_space: false,
            index: creator.index,
            flags: creator.flags,
            link: creator.link.clone(),
        };
        let mut current = String::new();
        'words: for (n, word) in words.iter().enumerate() {
            if n > 0 {
                current.push(' ');
            }
            for part in self.ctx.images.parse_emoji(word) {
                match part {
                    EmojiPart::Text(text) => {
                        current.push_str(&text);
                        let elided =
                            elide(&current, self.container.remaining_width(), style, scale, m);
                        if elided != current {
                            current = elided;
                            break 'words;
                        }
                    }
                    EmojiPart::Emoji(emoji) => {
                        let Some(image) = self.ctx.images.pick(&emoji.images, scale) else {
                            continue;
                        };
                        let width = m.advance(style, scale, &current);
                        let size = scaled(
                            self.ctx.images.size(&image),
                            f64::from(self.ctx.settings.emote_scale) * f64::from(scale),
                        );
                        if !self.container.fits_in_line(width + size.0) {
                            current.push(ELLIPSIS);
                            break 'words;
                        }
                        let text = self.text_element(&creator, &current, width, style, color);
                        self.container.add_element_no_line_break(text);
                        current.clear();
                        let element = self.image_element(&creator, size, Paint::Image(image));
                        self.container.add_element_no_line_break(element);
                    }
                }
            }
        }
        if !current.is_empty() {
            let width = m.advance(style, scale, &current);
            let element = self.text_element(&creator, &current, width, style, color);
            self.container.add_element_no_line_break(element);
        }
        self.container.break_line();
    }

    fn layered(
        &mut self,
        creator: &Creator,
        emotes: &[LayeredEmote<Set>],
        text_color: MessageColor,
    ) {
        if !self.ctx.flags.intersects(Flags::EMOTE_IMAGE) {
            let copy = LayeredEmote::copy_string_of(emotes);
            if !emotes.is_empty() {
                self.fallback_text(creator.index, &copy, text_color);
            }
            return;
        }
        let image_scale = self.container.image_scale();
        let images: Vec<Img> = emotes
            .iter()
            .filter_map(|e| self.ctx.images.pick(&e.ptr.images, image_scale))
            .collect();
        if images.is_empty() {
            return;
        }
        let sizes: Vec<(f64, f64)> = images.iter().map(|i| self.ctx.images.size(i)).collect();
        let bounds = sizes
            .iter()
            .fold((0.0_f64, 0.0_f64), |b, s| (b.0.max(s.0), b.1.max(s.1)));
        let mut emote_scale = f64::from(self.ctx.settings.emote_scale);
        if let Some(fixed) = self.ctx.fixed_emote_height
            && bounds.1 > 0.0
        {
            emote_scale = f64::from(fixed) / bounds.1;
        }
        let overall = emote_scale * f64::from(self.container.scale());
        let layers = images
            .into_iter()
            .zip(sizes)
            .map(|(image, size)| (image, scaled(size, overall)))
            .collect();
        let copy = emotes
            .iter()
            .map(|e| self.ctx.images.clean_emote_code(e.ptr.copy_string()))
            .collect::<Vec<_>>()
            .join(" ");
        self.copyable_image(
            creator,
            scaled(bounds, overall),
            Paint::Layered(layers),
            Some(copy),
        );
    }

    fn moderation(&mut self, creator: &Creator) {
        let side = f64::from(self.container.scale()) * 16.0;
        for button in self.ctx.images.moderation_buttons() {
            let mut element = match button.image {
                Some(image) => self.image_element(creator, (side, side), Paint::Image(image)),
                None => {
                    let mut icon = self.image_element(
                        creator,
                        (side, side),
                        Paint::TextIcon {
                            line1: button.line1,
                            line2: button.line2,
                        },
                    );
                    icon.trailing_space = true;
                    icon
                }
            };
            element.link = Link::new(LinkType::UserAction, button.action);
            self.container.add_element(element);
        }
    }
}
