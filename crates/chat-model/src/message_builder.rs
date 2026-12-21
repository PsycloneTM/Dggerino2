// SPDX-License-Identifier: MIT
//! The element-building core of the C++ `MessageBuilder` (`messages/MessageBuilder.{hpp,cpp}`):
//! appending elements, merging text, links and the words of a user message.
//!
//! Only the parts every provider shares are here. The platform-specific constructors (Twitch
//! IRC, EventSub, ...) belong to the providers. Differences from the C++ (see DEVIATIONS.md):
//!
//! - [`MessageBuilder::add_word_from_user_message`] has no `ChannelChatters` argument and so no
//!   `findAllUsernames` branch: DGG, the only caller so far, never passes chatters.
//! - Link metadata is not resolved here ([`crate::element`] does not store `LinkInfo`); a
//!   resolver set with [`MessageBuilder::with_link_resolver`] is told the URL of every link that
//!   [`MessageBuilder::add_link`] adds, which is what the C++ `LinkResolver::resolve` call is for.

use std::sync::Arc;

use chat_util::link_parser::{self, Parsed};

use crate::color::MessageColor;
use crate::element::{ElementKind, MessageElement};
use crate::element_flags::MessageElementFlags;
use crate::font_style::FontStyle;
use crate::message::Message;

/// Called with the full URL of every link the builder adds.
pub type LinkResolver = Arc<dyn Fn(&str) + Send + Sync>;

/// Builds a [`Message`] element by element.
pub struct MessageBuilder<Img, Set> {
    message: Message<Img, Set>,
    text_color: MessageColor,
    link_resolver: Option<LinkResolver>,
}

impl<Img, Set> std::fmt::Debug for MessageBuilder<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageBuilder")
            .field("elements", &self.message.elements.len())
            .field("text_color", &self.text_color)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> Default for MessageBuilder<Img, Set> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Img, Set> MessageBuilder<Img, Set> {
    /// A builder holding an empty message.
    #[must_use]
    pub fn new() -> Self {
        Self::from_message(Message::new())
    }

    /// A builder that adds to `message`.
    #[must_use]
    pub fn from_message(message: Message<Img, Set>) -> Self {
        Self {
            message,
            text_color: MessageColor::Text,
            link_resolver: None,
        }
    }

    /// Sets what is told about the links the builder adds.
    #[must_use]
    pub fn with_link_resolver(mut self, resolver: LinkResolver) -> Self {
        self.link_resolver = Some(resolver);
        self
    }

    /// The message so far.
    #[must_use]
    pub fn message(&self) -> &Message<Img, Set> {
        &self.message
    }

    /// The message so far, to change.
    pub fn message_mut(&mut self) -> &mut Message<Img, Set> {
        &mut self.message
    }

    /// Hands out the finished message (`release`).
    #[must_use]
    pub fn release(self) -> Message<Img, Set> {
        self.message
    }

    /// The colour plain words are drawn in (`textColor`).
    #[must_use]
    pub fn text_color(&self) -> MessageColor {
        self.text_color
    }

    /// Sets the colour plain words are drawn in.
    pub fn set_text_color(&mut self, color: MessageColor) {
        self.text_color = color;
    }

    /// Adds an element and returns it (`append`, `emplace`).
    pub fn append(&mut self, element: MessageElement<Img, Set>) -> &mut MessageElement<Img, Set> {
        self.message.elements.push(element);
        let last = self.message.elements.len() - 1;
        &mut self.message.elements[last]
    }

    /// Adds `text`, or appends it to the last element if that is a text element with the same
    /// flags and colour that still has its trailing space (`appendOrEmplaceText`). Mentions and
    /// links never take more text.
    pub fn append_or_emplace_text(
        &mut self,
        text: &str,
        color: MessageColor,
        flags: MessageElementFlags,
    ) -> &mut MessageElement<Img, Set> {
        let merges = self.message.elements.last().is_some_and(|back| {
            back.trailing_space
                && back.flags == flags
                && matches!(&back.kind, ElementKind::Text(data) if data.color == color)
        });
        if !merges {
            return self.append(MessageElement::text(
                text,
                flags,
                color,
                FontStyle::ChatMedium,
            ));
        }
        let last = self.message.elements.len() - 1;
        let back = &mut self.message.elements[last];
        back.append_text(text);
        back
    }

    /// Tells the link resolver about `url`, for links a provider makes itself
    /// (`LinkResolver::resolve`).
    pub fn resolve_link(&self, url: &str) {
        if let Some(resolver) = &self.link_resolver {
            resolver(url);
        }
    }

    /// Adds the link found in `source` (`addLink`): the text before it, the link, then the text
    /// after it. A link without a protocol gets `http://` in front of its address.
    pub fn add_link(&mut self, parsed: &Parsed<'_>, source: &str) {
        let original = parsed.link;
        let (full_url, mut lowercase) = if parsed.protocol.is_empty() {
            (format!("http://{original}"), String::new())
        } else {
            (original.to_owned(), parsed.protocol.to_owned())
        };
        lowercase.push_str(&parsed.host.to_lowercase());
        lowercase.push_str(parsed.rest);

        let text_color = self.text_color;
        if parsed.has_prefix() {
            self.append(MessageElement::text(
                parsed.prefix(source),
                MessageElementFlags::TEXT,
                text_color,
                FontStyle::ChatMedium,
            ))
            .set_trailing_space(false);
        }
        let link = self.append(MessageElement::link_text(
            &lowercase,
            original,
            &full_url,
            MessageElementFlags::TEXT,
            MessageColor::Link,
            FontStyle::ChatMedium,
        ));
        if parsed.has_suffix(source) {
            link.set_trailing_space(false);
            self.append(MessageElement::text(
                parsed.suffix(source),
                MessageElementFlags::TEXT,
                text_color,
                FontStyle::ChatMedium,
            ));
        }
        self.resolve_link(&full_url);
    }

    /// Adds one word of a user's message (`addWordFromUserMessage`, without chatters): a link,
    /// an `@mention` of a valid name (with the punctuation behind it as its own text), or text.
    pub fn add_word_from_user_message(&mut self, word: &str) {
        if let Some(parsed) = link_parser::parse(word) {
            self.add_link(&parsed, word);
            return;
        }

        let text_color = self.text_color;
        if let Some(username) = mention_name(word) {
            let remainder = &word[1 + username.len()..];
            self.append(MessageElement::mention(
                &format!("@{username}"),
                username,
                text_color,
                text_color,
                MessageElementFlags::TEXT | MessageElementFlags::MENTION,
                FontStyle::ChatMedium,
            ))
            .set_trailing_space(remainder.is_empty());
            if !remainder.is_empty() {
                self.append(MessageElement::text(
                    remainder,
                    MessageElementFlags::TEXT,
                    text_color,
                    FontStyle::ChatMedium,
                ));
            }
            return;
        }

        self.append_or_emplace_text(word, text_color, MessageElementFlags::TEXT);
    }
}

/// The name of an `@mention`: the C++ `^@(\w+)[.,!?;:]*?$`. `\w` is ASCII only there (no
/// Unicode property option), and `$` also matches before one final newline.
fn mention_name(word: &str) -> Option<&str> {
    let body = word.strip_prefix('@')?;
    let length = body
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if length == 0 {
        return None;
    }
    let tail = &body[length..];
    let tail = tail.strip_suffix('\n').unwrap_or(tail);
    tail.chars()
        .all(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':'))
        .then(|| &body[..length])
}
