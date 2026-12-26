// SPDX-License-Identifier: MIT
//! The words of a DGG message: `appendWord`, `appendPlainWord` and `collectElements` of
//! `DggMessageBuilder.cpp`.

use std::sync::Arc;

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::EmotePtr;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message_builder::MessageBuilder;
use chat_util::link_parser;
use emote_css::{DGG_CHAT_USER_ELEMENT, DggEmoteContext};

use super::text::{ChatUsers, GREENTEXT_COLOR, as_nick_word, count_chat_user_spans};
use crate::assets::{BadgeAsset, DggAssets, EmoteAsset};
use crate::links::{hash_link_preview_url, hash_link_url};
use crate::user::DggUser;

/// What the word builders know of the room: the users seen in chat (the C++ passes a channel,
/// which may be null) and the site's assets.
#[derive(Clone, Copy)]
pub struct WordContext<'a> {
    /// The users seen in chat, if there is a channel.
    pub users: Option<&'a dyn ChatUsers>,
    /// Flairs, emotes and badges of the site.
    pub assets: &'a DggAssets,
}

impl std::fmt::Debug for WordContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WordContext")
            .field("users", &self.users.is_some())
            .finish_non_exhaustive()
    }
}

/// A piece of a word that was searched for emoji.
#[derive(Debug)]
pub enum WordPart<'a, Set> {
    /// An emoji of the set the user picked.
    Emoji(EmotePtr<Set>),
    /// Text between emoji.
    Text(&'a str),
}

/// Makes the model's emotes and badges. Images and the emoji table belong to `chat-images`, which this crate
/// does not depend on, so the application implements this.
pub trait EmoteFactory<Set> {
    /// The emote that shows `asset`.
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<Set>;

    /// The current position of the shared animation clock, in milliseconds. The builder samples
    /// it once per message so CSS animations on sibling emotes share one start time.
    fn animation_clock_position(&self) -> Option<u64> {
        None
    }

    /// The badge image data of `asset`.
    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<Set>;

    /// Splits `text` into emoji and the text between them (`Emojis::parse`).
    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, Set>>;
}

/// What deciding about the emotes of a message needs.
pub struct EmoteUse<'a, Set> {
    /// The author: decides which emotes may be used.
    pub user: &'a DggUser,
    /// How the message looks to the emote stylesheet. Set `elements` from [`collect_elements`]
    /// once, and `element_index` for every word.
    pub context: DggEmoteContext,
    /// Makes the emotes.
    pub factory: &'a dyn EmoteFactory<Set>,
}

impl<Set> std::fmt::Debug for EmoteUse<'_, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmoteUse")
            .field("user", &self.user.nick)
            .field("context", &self.context)
            .finish_non_exhaustive()
    }
}

/// The elements chat-gui's markup has for the words of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextElements {
    /// [`DggEmoteContext::elements`].
    pub names: Vec<String>,
    /// For every word, the index of its (first) element, or -1 for plain text.
    pub index_of_word: Vec<i32>,
}

/// Which words are elements to the emote rules: emotes, links and chat users (`collectElements`).
#[must_use]
pub fn collect_elements(words: &[&str], user: &DggUser, ctx: &WordContext<'_>) -> TextElements {
    let mut out = TextElements::default();
    for &word in words {
        let first = i32::try_from(out.names.len()).unwrap_or(i32::MAX);
        if ctx.assets.is_emote_for(word, user) {
            out.names.push(word.to_owned());
        } else if link_parser::parse(word).is_some() {
            out.names.push(String::new());
        } else {
            let spans = count_chat_user_spans(word, ctx.users);
            if spans == 0 {
                out.index_of_word.push(-1);
                continue;
            }
            out.names
                .extend(std::iter::repeat_n(DGG_CHAT_USER_ELEMENT.to_owned(), spans));
        }
        out.index_of_word.push(first);
    }
    out
}

/// One word of a message: a DGG emote, or text that may hold emoji (`appendWord`). See
/// [`append_plain_word`] for `greentext`, `style` and `plain_names`.
pub fn append_word<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    word: &str,
    greentext: bool,
    ctx: &WordContext<'_>,
    emotes: &EmoteUse<'_, Set>,
    style: FontStyle,
    plain_names: bool,
) {
    // only used if the image can't be shown
    let text_color = word_color(greentext);

    if let Some(asset) = ctx.assets.emote_for_in(word, emotes.user, &emotes.context) {
        builder.append(MessageElement::emote(
            emotes.factory.emote(&asset),
            MessageElementFlags::EMOTE,
            text_color,
        ));
        return;
    }

    // Emoji become images, but a link is left whole: emoji inside a URL are part of it
    if link_parser::parse(word).is_some() {
        append_plain_word(builder, word, greentext, ctx, style, plain_names);
        return;
    }
    for part in emotes.factory.split_emoji(word) {
        match part {
            WordPart::Emoji(emoji) => {
                builder.append(MessageElement::emote(
                    emoji,
                    MessageElementFlags::EMOJI_ALL,
                    text_color,
                ));
            }
            WordPart::Text(text) => {
                append_plain_word(builder, text, greentext, ctx, style, plain_names);
            }
        }
    }
}

/// The colour of a plain word: green for greentext.
fn word_color(greentext: bool) -> MessageColor {
    if greentext {
        MessageColor::Custom(GREENTEXT_COLOR)
    } else {
        MessageColor::Text
    }
}

/// A word that is not a DGG emote and has no emoji in it: a clickable name, a link or plain text.
/// A name is drawn in the colour of that user's own nick (their flair colour, or the scrolling
/// rainbow), if the user is known. With `plain_names` a name is just a word: no colour and no
/// click (the pinned message and the poll).
pub fn append_plain_word<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    word: &str,
    greentext: bool,
    ctx: &WordContext<'_>,
    style: FontStyle,
    plain_names: bool,
) {
    let text_color = word_color(greentext);

    // A bigscreen hash (`#youtube/<id>`) is a link to that stream on the bigscreen, like the
    // embed button chat-gui puts next to it
    if let Some(hash_url) = hash_link_url(word) {
        // Hovering it works like hovering a link to the stream itself (its title, the
        // thumbnail, ...), while a click still goes to the bigscreen
        if let Some(preview_url) = hash_link_preview_url(word) {
            builder
                .append(MessageElement::link_text(
                    word,
                    word,
                    preview_url.as_str(),
                    MessageElementFlags::TEXT,
                    MessageColor::Link,
                    style,
                ))
                .set_open_url(hash_url.as_str());
            builder.resolve_link(preview_url.as_str());
            return;
        }

        builder
            .append(MessageElement::text(
                word,
                MessageElementFlags::TEXT,
                MessageColor::Link,
                style,
            ))
            .set_link(Link::new(LinkType::Url, hash_url.as_str()));
        return;
    }

    // A name that can be clicked: it opens the user card
    if !plain_names
        && link_parser::parse(word).is_none()
        && let Some(nick_word) = as_nick_word(word, ctx.users)
    {
        let (text, trailing) = word.split_at(nick_word.length);
        // A mention, not a plain text element with a link: `append_or_emplace_text` merges the
        // following plain words into a trailing text element, which would make the whole rest of
        // the sentence part of the clickable name. It never merges into a mention, and its login
        // name gives the same user info link.
        //
        // The mention gets the colour the nick has in chat. It is shown while "Color @usernames"
        // is on (the same setting Twitch mentions follow); with it off the mention keeps the
        // text colour.
        let mut user_color = text_color;
        let mut flags = MessageElementFlags::TEXT | MessageElementFlags::MENTION;
        if let Some(user) = ctx.users.and_then(|users| users.find_user(&nick_word.nick)) {
            let nick_style = ctx.assets.nick_style_for(&user);
            if let Some([r, g, b]) = nick_style.color {
                user_color = MessageColor::Custom(chat_model::color::Rgba::new(r, g, b, 0xff));
            }
            if nick_style.rainbow {
                // drawn like the rainbow nick of a chat line
                flags.insert(MessageElementFlags::DGG_RAINBOW_USERNAME);
            }
        }
        let mention = builder.append(MessageElement::mention(
            text,
            &nick_word.nick,
            text_color,
            user_color,
            flags,
            style,
        ));
        if !trailing.is_empty() {
            // the punctuation sits right behind the name
            mention.set_trailing_space(false);
            builder.append(MessageElement::text(
                trailing,
                MessageElementFlags::TEXT,
                text_color,
                style,
            ));
        }
        return;
    }

    // `add_word_from_user_message` turns an `@name` into a mention (bold, coloured and
    // clickable), so with `plain_names` such a word is emitted as plain text below instead
    if !greentext && style == FontStyle::ChatMedium && !(plain_names && word.starts_with('@')) {
        builder.add_word_from_user_message(word);
        return;
    }

    // `add_word_from_user_message` always uses the default text colour and font, so greentext
    // and /me words are emitted here. Links keep their link colour (and font).
    if let Some(parsed) = link_parser::parse(word) {
        builder.add_link(&parsed, word);
        return;
    }
    builder.append(MessageElement::text(
        word,
        MessageElementFlags::TEXT,
        text_color,
        style,
    ));
}
