// SPDX-License-Identifier: MIT
//! Message elements (data side of `messages/MessageElement`).
//!
//! The C++ class hierarchy becomes one struct, [`MessageElement`], holding the shared fields, plus
//! an [`ElementKind`] enum. What the C++ does in `addToContainer` is layout and painting and
//! belongs to `chat-layout` (WP-201), which matches on the kind. Related changes (see
//! DEVIATIONS.md):
//! - Images are generic: `Img` is the single-image pointer (`ImagePtr`) and `Set` the `ImageSet`,
//!   both owned by `chat-images`.
//! - `LinkInfo` (resolved link metadata) is not stored here; the UI keeps it keyed by URL.
//! - `TimestampElement` keeps the time but not the formatted text; the layout formats it.
//! - `toJson` and the Lua `type()` are not needed; [`MessageElement::type_name`] returns the same
//!   strings.
//! - `clone()` is `Clone`.

use crate::color::{MessageColor, Rgba};
use crate::element_flags::MessageElementFlags;
use crate::emote::EmotePtr;
use crate::font_style::FontStyle;
use crate::link::{Link, LinkType};
use std::sync::Arc;

/// A wall-clock time without a date (`QTime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TimeOfDay {
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
    /// Second, 0 to 59.
    pub second: u8,
}

/// Words plus the colour and font they are drawn with (shared by the text-like elements).
#[derive(Debug, Clone, PartialEq)]
pub struct TextData {
    /// The words, split on single spaces (empty words are kept, like `QString::split`).
    pub words: Vec<String>,
    /// Text colour.
    pub color: MessageColor,
    /// Font style.
    pub style: FontStyle,
}

impl TextData {
    /// Splits `text` on `' '`.
    pub fn new(text: &str, color: MessageColor, style: FontStyle) -> Self {
        Self {
            words: text.split(' ').map(str::to_owned).collect(),
            color,
            style,
        }
    }

    /// Appends the words of `text` (`TextElement::appendText`).
    pub fn append_text(&mut self, text: &str) {
        self.words.extend(text.split(' ').map(str::to_owned));
    }
}

/// One emote of a [`ElementKind::LayeredEmote`] stack.
#[derive(Debug, PartialEq)]
pub struct LayeredEmote<Set> {
    /// The emote.
    pub ptr: EmotePtr<Set>,
    /// Its element flags (e.g. emote vs. emoji).
    pub flags: MessageElementFlags,
}

// Cloning an Arc does not require the value behind it to implement Clone.
impl<Set> Clone for LayeredEmote<Set> {
    fn clone(&self) -> Self {
        Self {
            ptr: Arc::clone(&self.ptr),
            flags: self.flags,
        }
    }
}

/// Which badge element it is; they differ only in how the badge is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeVariant {
    /// `BadgeElement`.
    Plain,
    /// `ModBadgeElement`: drawn on a green (`#34AE0A`) background.
    Mod,
    /// `VipBadgeElement`.
    Vip,
    /// `FfzBadgeElement`: drawn on this background.
    Ffz(Rgba),
}

/// The type-specific part of an element.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementKind<Img, Set> {
    /// A simple image (`ImageElement`).
    Image {
        /// The image.
        image: Img,
        /// Draw opacity, 0 to 1 (only used for combo splats).
        opacity: f64,
    },
    /// An image on a circular background (`CircularImageElement`).
    CircularImage {
        /// The image.
        image: Img,
        /// Padding around the image.
        padding: i32,
        /// Background colour.
        background: Rgba,
    },
    /// Text split into words (`TextElement`).
    Text(TextData),
    /// Text truncated to one line (`SingleLineTextElement`).
    SingleLineText(TextData),
    /// A link (`LinkElement`). `text.words` starts as one empty word, as in the C++.
    Link {
        /// Colour and font.
        text: TextData,
        /// Full URL, with protocol.
        full_url: String,
        /// The link words as lower-cased.
        lowercase: Vec<String>,
        /// The link words as they appeared in the message.
        original: Vec<String>,
        /// What a click opens instead of `full_url` (`setOpenUrl`).
        open_url: Option<String>,
    },
    /// A username mention (`MentionElement`).
    Mention {
        /// The displayed name, colour set by the layout from the settings.
        text: TextData,
        /// Colour when user colours are off.
        fallback_color: MessageColor,
        /// Colour when user colours are on.
        user_color: MessageColor,
        /// Login name; empty for the rare mention that does not know it.
        login_name: String,
    },
    /// An emote (`EmoteElement`).
    Emote {
        /// The emote.
        emote: EmotePtr<Set>,
        /// Colour of the fallback text.
        text_color: MessageColor,
        /// Drawn at the gigantified scale.
        gigantified: bool,
    },
    /// Emotes drawn on top of each other (`LayeredEmoteElement`).
    LayeredEmote {
        /// The layers, bottom first.
        emotes: Vec<LayeredEmote<Set>>,
        /// Colour of the fallback text.
        text_color: MessageColor,
    },
    /// A badge (`BadgeElement` and subclasses).
    Badge {
        /// The badge image data.
        emote: EmotePtr<Set>,
        /// How it is drawn.
        variant: BadgeVariant,
    },
    /// A time stamp (`TimestampElement`).
    Timestamp {
        /// The time shown.
        time: TimeOfDay,
    },
    /// Twitch moderation buttons (`TwitchModerationElement`).
    TwitchModeration,
    /// A forced line break (`LinebreakElement`).
    Linebreak,
    /// An image set picked by scale (`ScalingImageElement`).
    ScalingImage {
        /// The images.
        images: Set,
        /// Text copied for this element.
        copy_text: String,
    },
    /// A Twitch gif (`TwitchGifElement`, a `ScalingImageElement` with its own layout).
    TwitchGif {
        /// The images.
        images: Set,
        /// Text copied for this element.
        copy_text: String,
    },
    /// The curve of a reply (`ReplyCurveElement`).
    ReplyCurve,
}

/// One element of a message: shared fields plus an [`ElementKind`].
#[derive(Debug, Clone, PartialEq)]
pub struct MessageElement<Img, Set> {
    /// The element's flags.
    pub flags: MessageElementFlags,
    /// Link set with [`Self::set_link`]. Use [`Self::link`] to get the effective link.
    pub link: Link,
    /// Tooltip.
    pub tooltip: String,
    /// Whether a space follows the element.
    pub trailing_space: bool,
    /// If true, a view must want all of `flags`; if false, any one of them.
    pub exhaustive_flags: bool,
    /// What kind of element this is.
    pub kind: ElementKind<Img, Set>,
}

impl<Img, Set> MessageElement<Img, Set> {
    fn base(flags: MessageElementFlags, kind: ElementKind<Img, Set>) -> Self {
        Self {
            flags,
            link: Link::default(),
            tooltip: String::new(),
            trailing_space: true,
            exhaustive_flags: false,
            kind,
        }
    }

    /// An image element.
    pub fn image(image: Img, flags: MessageElementFlags) -> Self {
        Self::base(
            flags,
            ElementKind::Image {
                image,
                opacity: 1.0,
            },
        )
    }

    /// An image on a circular background.
    pub fn circular_image(
        image: Img,
        padding: i32,
        background: Rgba,
        flags: MessageElementFlags,
    ) -> Self {
        Self::base(
            flags,
            ElementKind::CircularImage {
                image,
                padding,
                background,
            },
        )
    }

    /// A text element.
    pub fn text(
        text: &str,
        flags: MessageElementFlags,
        color: MessageColor,
        style: FontStyle,
    ) -> Self {
        Self::base(flags, ElementKind::Text(TextData::new(text, color, style)))
    }

    /// A text element from already split words (C++ `TextElement(CLONE, words, ...)`). Unlike
    /// [`Self::text`] an empty `words` stays empty instead of becoming one empty word.
    pub fn text_from_words(
        words: Vec<String>,
        flags: MessageElementFlags,
        color: MessageColor,
        style: FontStyle,
    ) -> Self {
        Self::base(
            flags,
            ElementKind::Text(TextData {
                words,
                color,
                style,
            }),
        )
    }

    /// A single-line text element.
    pub fn single_line_text(
        text: &str,
        flags: MessageElementFlags,
        color: MessageColor,
        style: FontStyle,
    ) -> Self {
        Self::base(
            flags,
            ElementKind::SingleLineText(TextData::new(text, color, style)),
        )
    }

    /// A link element. `original` is also the tooltip, like the C++.
    pub fn link_text(
        lowercase: &str,
        original: &str,
        full_url: &str,
        flags: MessageElementFlags,
        color: MessageColor,
        style: FontStyle,
    ) -> Self {
        let mut element = Self::base(
            flags,
            ElementKind::Link {
                text: TextData::new("", color, style),
                full_url: full_url.to_owned(),
                lowercase: vec![lowercase.to_owned()],
                original: vec![original.to_owned()],
                open_url: None,
            },
        );
        element.tooltip = original.to_owned();
        element
    }

    /// A mention. The element's link is `UserInfo` for `login_name` (see [`Self::link`]).
    pub fn mention(
        display_name: &str,
        login_name: &str,
        fallback_color: MessageColor,
        user_color: MessageColor,
        flags: MessageElementFlags,
        style: FontStyle,
    ) -> Self {
        Self::base(
            flags,
            ElementKind::Mention {
                text: TextData::new(display_name, MessageColor::Text, style),
                fallback_color,
                user_color,
                login_name: login_name.to_owned(),
            },
        )
    }

    /// A mention whose user colour may be missing, in which case the fallback colour is used.
    pub fn mention_with_optional_color(
        display_name: &str,
        login_name: &str,
        fallback_color: MessageColor,
        user_color: Option<Rgba>,
    ) -> Self {
        Self::mention(
            display_name,
            login_name,
            fallback_color,
            user_color.map_or(fallback_color, MessageColor::Custom),
            MessageElementFlags::TEXT | MessageElementFlags::MENTION,
            FontStyle::ChatMedium,
        )
    }

    /// A layered emote.
    pub fn layered_emote(
        emotes: Vec<LayeredEmote<Set>>,
        flags: MessageElementFlags,
        text_color: MessageColor,
    ) -> Self {
        let mut element = Self::base(flags, ElementKind::LayeredEmote { emotes, text_color });
        element.update_layered_tooltip();
        element
    }

    /// A time stamp element. The `TIMESTAMP` flag is always added.
    pub fn timestamp(time: TimeOfDay, extra_flags: MessageElementFlags) -> Self {
        Self::base(
            extra_flags | MessageElementFlags::TIMESTAMP,
            ElementKind::Timestamp { time },
        )
    }

    /// The Twitch moderation buttons (flag `MODERATOR_TOOLS`).
    pub fn twitch_moderation() -> Self {
        Self::base(
            MessageElementFlags::MODERATOR_TOOLS,
            ElementKind::TwitchModeration,
        )
    }

    /// A line break.
    pub fn linebreak(flags: MessageElementFlags) -> Self {
        Self::base(flags, ElementKind::Linebreak)
    }

    /// A scaling image element.
    pub fn scaling_image(images: Set, flags: MessageElementFlags, copy_text: String) -> Self {
        Self::base(flags, ElementKind::ScalingImage { images, copy_text })
    }

    /// A Twitch gif (flag `TWITCH_GIF`).
    pub fn twitch_gif(images: Set, copy_text: String) -> Self {
        Self::base(
            MessageElementFlags::TWITCH_GIF,
            ElementKind::TwitchGif { images, copy_text },
        )
    }

    /// The reply curve (flag `REPLIED_MESSAGE`).
    pub fn reply_curve() -> Self {
        Self::base(
            MessageElementFlags::REPLIED_MESSAGE,
            ElementKind::ReplyCurve,
        )
    }

    /// Sets the link. Returns `self` for chaining.
    ///
    /// For mentions the link comes from the login name and this is ignored (the C++ asserts).
    pub fn set_link(&mut self, link: Link) -> &mut Self {
        self.link = link;
        self
    }

    /// Sets the tooltip.
    pub fn set_tooltip(&mut self, tooltip: impl Into<String>) -> &mut Self {
        self.tooltip = tooltip.into();
        self
    }

    /// Sets whether a space follows the element.
    pub fn set_trailing_space(&mut self, value: bool) -> &mut Self {
        self.trailing_space = value;
        self
    }

    /// Adds flags.
    pub fn add_flags(&mut self, flags: MessageElementFlags) -> &mut Self {
        self.flags.insert(flags);
        self
    }

    /// Whether a view showing `context` flags should draw this element (`matchesFlags`).
    pub fn matches_flags(&self, context: MessageElementFlags) -> bool {
        if self.exhaustive_flags {
            context.contains(self.flags)
        } else {
            context.intersects(self.flags)
        }
    }

    /// The effective link, like the C++ virtual `getLink()`.
    pub fn link(&self) -> Link {
        match &self.kind {
            ElementKind::Link {
                full_url, open_url, ..
            } => Link::new(LinkType::Url, open_url.as_deref().unwrap_or(full_url)),
            ElementKind::Mention { login_name, .. } if login_name.is_empty() => Link::default(),
            ElementKind::Mention { login_name, .. } => Link::new(LinkType::UserInfo, login_name),
            _ => self.link.clone(),
        }
    }

    /// The type name (the C++ `TYPE` constants).
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            ElementKind::Image { .. } => "image",
            ElementKind::CircularImage { .. } => "circular-image",
            ElementKind::Text(_) => "text",
            ElementKind::SingleLineText(_) => "single-line-text",
            ElementKind::Link { .. } => "link",
            ElementKind::Mention { .. } => "mention",
            ElementKind::Emote { .. } => "emote",
            ElementKind::LayeredEmote { .. } => "layered-emote",
            ElementKind::Badge {
                variant: BadgeVariant::Plain,
                ..
            } => "badge",
            ElementKind::Badge {
                variant: BadgeVariant::Mod,
                ..
            } => "mod-badge",
            ElementKind::Badge {
                variant: BadgeVariant::Vip,
                ..
            } => "vip-badge",
            ElementKind::Badge {
                variant: BadgeVariant::Ffz(_),
                ..
            } => "ffz-badge",
            ElementKind::Timestamp { .. } => "timestamp",
            ElementKind::TwitchModeration => "twitch-moderation",
            ElementKind::Linebreak => "linebreak",
            ElementKind::ScalingImage { .. } | ElementKind::TwitchGif { .. } => "scaling-image",
            ElementKind::ReplyCurve => "reply-curve",
        }
    }

    /// Makes a click open `url` instead of the link's own URL. Only affects link elements.
    pub fn set_open_url(&mut self, url: impl Into<String>) -> &mut Self {
        if let ElementKind::Link { open_url, .. } = &mut self.kind {
            *open_url = Some(url.into());
        }
        self
    }

    /// Sets `opacity` on an image element (0 to 1). No effect on other kinds.
    pub fn set_opacity(&mut self, value: f64) -> &mut Self {
        if let ElementKind::Image { opacity, .. } = &mut self.kind {
            *opacity = value;
        }
        self
    }

    /// Marks an emote element as gigantified. No effect on other kinds.
    pub fn set_gigantified(&mut self, value: bool) -> &mut Self {
        if let ElementKind::Emote { gigantified, .. } = &mut self.kind {
            *gigantified = value;
        }
        self
    }

    /// Appends text to a text-like element. No effect on other kinds.
    pub fn append_text(&mut self, text: &str) -> &mut Self {
        match &mut self.kind {
            ElementKind::Text(data)
            | ElementKind::SingleLineText(data)
            | ElementKind::Mention { text: data, .. }
            | ElementKind::Link { text: data, .. } => data.append_text(text),
            _ => {}
        }
        self
    }

    /// Adds a layer to a layered emote element and refreshes its tooltip.
    pub fn add_emote_layer(&mut self, layer: LayeredEmote<Set>) -> &mut Self {
        if let ElementKind::LayeredEmote { emotes, .. } = &mut self.kind {
            emotes.push(layer);
            self.update_layered_tooltip();
        }
        self
    }

    // Tooltip of a layered emote: the unique emote tooltips joined by newlines.
    fn update_layered_tooltip(&mut self) {
        if let ElementKind::LayeredEmote { emotes, .. } = &self.kind {
            let mut seen: Vec<&str> = Vec::new();
            for layer in emotes {
                let tip = layer.ptr.tooltip.as_str();
                if !seen.contains(&tip) {
                    seen.push(tip);
                }
            }
            self.tooltip = seen.join("\n");
        }
    }
}

impl<Img, Set> MessageElement<Img, Set> {
    /// An emote element; the tooltip is the emote's tooltip.
    pub fn emote(
        emote: EmotePtr<Set>,
        flags: MessageElementFlags,
        text_color: MessageColor,
    ) -> Self {
        let tooltip = emote.tooltip.as_str().to_owned();
        let mut element = Self::base(
            flags,
            ElementKind::Emote {
                emote,
                text_color,
                gigantified: false,
            },
        );
        element.tooltip = tooltip;
        element
    }

    /// A badge element; the tooltip is the emote's tooltip.
    pub fn badge(emote: EmotePtr<Set>, flags: MessageElementFlags, variant: BadgeVariant) -> Self {
        let tooltip = emote.tooltip.as_str().to_owned();
        let mut element = Self::base(flags, ElementKind::Badge { emote, variant });
        element.tooltip = tooltip;
        element
    }
}

impl<Set> LayeredEmote<Set> {
    /// The copy text of the layers joined by spaces (`getCopyString`).
    pub fn copy_string_of(layers: &[Self]) -> String {
        layers
            .iter()
            .map(|l| l.ptr.copy_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The layers with duplicates removed, keeping layering order (`getUniqueEmotes`).
    /// Duplicates are the same shared emote (pointer identity), like the C++.
    pub fn unique(layers: &[Self]) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for layer in layers {
            if !out
                .iter()
                .any(|seen| std::sync::Arc::ptr_eq(&seen.ptr, &layer.ptr))
            {
                out.push(layer.clone());
            }
        }
        out
    }
}
