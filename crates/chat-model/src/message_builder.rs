// SPDX-License-Identifier: MIT
//! The element-building core of the C++ `MessageBuilder` (`messages/MessageBuilder.{hpp,cpp}`):
//! appending elements, merging text, links and the words of a user message.
//!
//! Only the parts every provider shares are here. The platform-specific constructors (Twitch
//! IRC, EventSub, ...) belong to the providers. Differences from the C++ (see DEVIATIONS.md):
//!
//! - The `ChannelChatters` argument of `addWordFromUserMessage` is its own method,
//!   [`MessageBuilder::add_word_with_chatters`], and `findAllUsernames` is an argument of it.
//! - Link metadata is not resolved here ([`crate::element`] does not store `LinkInfo`); a
//!   resolver set with [`MessageBuilder::with_link_resolver`] is told the URL of every link that
//!   [`MessageBuilder::add_link`] adds, which is what the C++ `LinkResolver::resolve` call is for.

use std::sync::Arc;

use chat_util::link_parser::{self, Parsed};

use crate::channel_chatters::ChannelChatters;
use crate::color::MessageColor;
use crate::element::{ElementKind, LayeredEmote, MessageElement};
use crate::element_flags::MessageElementFlags;
use crate::emote::EmotePtr;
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

    /// Adds an emote (`appendEmote`). One without a width goes on top of the emote before it if
    /// `layered` (`enableZeroWidthEmotes`).
    pub fn append_emote(&mut self, emote: EmotePtr<Set>, layered: bool) {
        let color = self.text_color;
        if emote.zero_width
            && layered
            && let Some(back) = self.message.elements.last_mut()
        {
            let layer = LayeredEmote {
                ptr: Arc::clone(&emote),
                flags: MessageElementFlags::EMOTE,
            };
            if let ElementKind::Emote { emote: base, .. } = &back.kind {
                let base = LayeredEmote {
                    ptr: Arc::clone(base),
                    flags: back.flags,
                };
                let flags = back.flags | MessageElementFlags::EMOTE;
                *back = MessageElement::layered_emote(vec![base, layer], flags, color);
                return;
            }
            if matches!(back.kind, ElementKind::LayeredEmote { .. }) {
                back.add_emote_layer(layer)
                    .add_flags(MessageElementFlags::EMOTE);
                return;
            }
        }
        self.append(MessageElement::emote(
            emote,
            MessageElementFlags::EMOTE,
            color,
        ));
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
        self.add_word(word, None, false);
    }

    /// Like [`Self::add_word_from_user_message`], but mentions get the colour that `chatters`
    /// knows. With `find_all_usernames`, names of chatters are mentions without an `@` too.
    pub fn add_word_with_chatters(
        &mut self,
        word: &str,
        chatters: &ChannelChatters,
        find_all_usernames: bool,
    ) {
        self.add_word(word, Some(chatters), find_all_usernames);
    }

    fn add_word(
        &mut self,
        word: &str,
        chatters: Option<&ChannelChatters>,
        find_all_usernames: bool,
    ) {
        if let Some(parsed) = link_parser::parse(word) {
            self.add_link(&parsed, word);
            return;
        }

        let text_color = self.text_color;
        let name = word
            .strip_prefix('@')
            .and_then(leading_name)
            .map(|name| (1 + name.len(), name))
            .or_else(|| {
                let name = leading_name(word).filter(|_| find_all_usernames)?;
                chatters?
                    .access_chatters()
                    .contains(name)
                    .then_some((name.len(), name))
            });
        if let Some((length, username)) = name {
            let (mention, remainder) = word.split_at(length);
            let user_color = chatters
                .and_then(|chatters| chatters.user_color(username))
                .map_or(text_color, MessageColor::Custom);
            self.append(MessageElement::mention(
                mention,
                username,
                text_color,
                user_color,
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

/// The name in a word that is only a name and punctuation: the C++ `^(\w+)[.,!?;:]*?$`. `\w` is
/// ASCII only there (no Unicode property option), and `$` also matches before one final newline.
fn leading_name(body: &str) -> Option<&str> {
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
