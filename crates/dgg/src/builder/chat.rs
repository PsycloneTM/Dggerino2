// SPDX-License-Identifier: MIT
//! A chat line: `makeChatMessage` of `DggMessageBuilder.cpp`, with its highlights and badges.
//!
//! The channel name is always [`DggChannel::channel_name`]; users of the chat come from
//! [`WordContext::users`].

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::{LinkResolver, MessageBuilder};

use super::words::{EmoteFactory, EmoteUse, WordContext, append_word, collect_elements};
use crate::account::DggAccount;
use crate::channel::DggChannel;
use crate::message::DggChatMessage;
use crate::user::DggUser;

/// The sound and window alert a highlight asks for. Nothing is triggered by the builder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightAlert {
    /// The sound to play, as a URL.
    pub sound: Option<String>,
    /// Flash the window.
    pub window_alert: bool,
}

/// What a highlight that matched does to the line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Highlight {
    /// The highlight colour.
    pub color: Option<Rgba>,
    /// Also list the line in mentions.
    pub show_in_mentions: bool,
    /// What to play or flash.
    pub alert: HighlightAlert,
}

/// What the highlights are told about a line besides the message itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HighlightArgs {
    /// A whisper somebody sent to the user.
    pub received_whisper: bool,
    /// The user's own line.
    pub is_self: bool,
    /// The message that came with a subscription, gift, donation or spotlight.
    pub subscription_message: bool,
}

/// What a chat line needs from the application: the clock, nicknames, highlights (WP-304) and
/// link resolving.
pub trait ChatHost<Img, Set> {
    /// The local time of day at `timestamp_ms`.
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay;

    /// The nickname the user gave `nick`, if any (`matchNickname`).
    fn nickname(&self, nick: &str) -> Option<String>;

    /// Runs the user's highlights over `message`, whose sender, text, flags and platform are set.
    /// `None` if nothing matched or the sender is blacklisted.
    fn check_highlights(
        &self,
        message: &Message<Img, Set>,
        args: HighlightArgs,
    ) -> Option<Highlight>;

    /// Told about the links of the line, if link metadata is wanted.
    fn link_resolver(&self) -> Option<LinkResolver> {
        None
    }
}

/// The application side of [`make_chat_message`].
pub struct ChatContext<'a, Img, Set> {
    /// The users seen in chat and the site's assets.
    pub words: WordContext<'a>,
    /// The logged-in (or anonymous) account.
    pub account: &'a DggAccount,
    /// Makes emotes and badges.
    pub factory: &'a dyn EmoteFactory<Set>,
    /// Clock, nicknames, highlights and links.
    pub host: &'a dyn ChatHost<Img, Set>,
}

impl<Img, Set> std::fmt::Debug for ChatContext<'_, Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatContext")
            .field("words", &self.words)
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

/// A chat line: timestamp, flair badges, nick (in its flair colour) and the text with emotes and
/// links. `/me` lines have no colon after the nick.
///
/// The user's highlights run over the line, except over whispers the user sent. The alert is
/// empty for backlog lines; history is coloured but must not beep.
#[must_use]
pub fn make_chat_message<Img, Set>(
    msg: &DggChatMessage,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let assets = ctx.words.assets;
    let displayed = |nick: &str| ctx.host.nickname(nick).unwrap_or_else(|| nick.to_owned());

    let mut builder = MessageBuilder::new();
    if let Some(resolver) = ctx.host.link_resolver() {
        builder = builder.with_link_resolver(resolver);
    }

    let channel_name = DggChannel::<(), ()>::channel_name();
    let message = builder.message_mut();
    message.platform = MessagePlatform::Dgg;
    message.timestamp_ms = msg.timestamp_ms;
    message.channel_name = channel_name.to_owned();
    message.id.clone_from(&msg.hash);
    message.display_name.clone_from(&msg.user.nick);
    message.login_name = msg.user.nick.to_lowercase();
    message.user_id = msg.user.id.to_string();
    if backlog {
        message
            .flags
            .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }
    if msg.is_action {
        message.flags.insert(MessageFlags::ACTION);
    }
    if msg.is_whisper {
        // private: never written to the channel's log file
        message
            .flags
            .insert(MessageFlags::WHISPER | MessageFlags::DO_NOT_LOG);
    }

    // only shown in a multichannel, before the timestamp like Kick and Twitch
    builder
        .append(MessageElement::text(
            &format!("#{channel_name}"),
            MessageElementFlags::CHANNEL_NAME,
            MessageColor::System,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(LinkType::JumpToChannel, channel_name));
    builder.append(MessageElement::timestamp(
        ctx.host.time_of_day(msg.timestamp_ms),
        MessageElementFlags::empty(),
    ));

    // flairs first, like chat-gui
    append_badges(&mut builder, &msg.user, ctx);

    let nick_style = assets.nick_style_for(&msg.user);
    let nick_color = nick_style.color.map(|[r, g, b]| Rgba::new(r, g, b, 0xff));
    builder.message_mut().username_color = nick_color;

    let nick = displayed(&msg.user.nick);
    let colon = if msg.is_action || msg.is_whisper {
        ""
    } else {
        ":"
    };
    // a whisper has no flair colours, like Twitch's
    let plain_names = msg.is_whisper;
    let name = builder.append(MessageElement::text(
        &format!("{nick}{colon}"),
        MessageElementFlags::USERNAME,
        match nick_color {
            Some(color) if !plain_names => MessageColor::Custom(color),
            _ => MessageColor::Text,
        },
        FontStyle::ChatMediumBold,
    ));
    if nick_style.rainbow && !plain_names {
        name.flags.insert(MessageElementFlags::DGG_RAINBOW_USERNAME);
    }
    // a click opens the user card
    name.set_link(Link::new(LinkType::UserInfo, msg.user.nick.as_str()));

    let received_whisper = msg.is_whisper && msg.whisper_target.is_empty();
    if msg.is_whisper {
        // `sender -> receiver:`
        builder.append(MessageElement::text(
            "->",
            MessageElementFlags::USERNAME,
            MessageColor::System,
            FontStyle::ChatMedium,
        ));
        let other = match (received_whisper, ctx.account.is_anonymous()) {
            (false, _) => msg.whisper_target.as_str(),
            (true, false) => ctx.account.display_name(),
            (true, true) => "",
        };
        builder
            .append(MessageElement::text(
                &format!("{}:", displayed(other)),
                MessageElementFlags::USERNAME,
                MessageColor::Text,
                FontStyle::ChatMediumBold,
            ))
            .set_link(Link::new(LinkType::UserInfo, other));
    }

    // chat-gui italicizes the text of a /me line, not the name
    let body_style = if msg.is_action {
        FontStyle::ChatMediumItalic
    } else {
        FontStyle::ChatMedium
    };
    let text = append_text(
        &mut builder,
        &msg.text,
        &msg.user,
        TextLook {
            is_action: msg.is_action,
            backlog,
            greentext: msg.greentext,
            style: body_style,
            plain_names: false,
        },
        ctx,
    );

    let message = builder.message_mut();
    message.message_text = text;
    message.search_text = format!("{} {nick}: {}", message.login_name, message.message_text);

    let mut alert = HighlightAlert::default();
    // a whisper the user sent is not checked
    if !msg.is_whisper || received_whisper {
        // your own lines never highlight (they come back from the server like everyone else's)
        let is_self = !ctx.account.is_anonymous()
            && msg.user.nick.to_lowercase() == ctx.account.username().to_lowercase();
        let result = process_highlights(
            &mut builder,
            ctx.host,
            HighlightArgs {
                received_whisper,
                is_self,
                subscription_message: false,
            },
        );
        // history is coloured but must not beep
        if !backlog {
            alert = result;
        }
    }

    (builder.release(), alert)
}

/// The badges of the user's flairs.
pub(super) fn append_badges<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    user: &DggUser,
    ctx: &ChatContext<'_, Img, Set>,
) {
    for badge in ctx.words.assets.badges_for(user) {
        builder.append(MessageElement::badge(
            ctx.factory.badge(&badge),
            MessageElementFlags::BADGE_VANITY,
            BadgeVariant::Plain,
        ));
    }
}

/// How the text of a user is shown.
#[derive(Debug, Clone, Copy)]
pub(super) struct TextLook {
    pub(super) is_action: bool,
    pub(super) backlog: bool,
    pub(super) greentext: bool,
    pub(super) style: FontStyle,
    /// Names are words like any other: no colour, no click.
    pub(super) plain_names: bool,
}

/// The words of a user's text, with emotes, emoji, links and names. Returns the text shown.
pub(super) fn append_text<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    text: &str,
    user: &DggUser,
    look: TextLook,
    ctx: &ChatContext<'_, Img, Set>,
) -> String {
    // emotes look different depending on who says them and on what sits next to them
    let mut context = ctx
        .words
        .assets
        .emote_context_for(user, look.is_action, look.backlog);
    context.greentext = look.greentext;
    // The browser starts CSS animations when the message's emote elements enter the DOM, not
    // when their background images finish loading. Sample once so every emote in this message
    // uses the same timeline (including sibling-selector combos such as GIGACHAD + RapThis).
    context.animation_start_position = ctx.factory.animation_clock_position();
    let words: Vec<&str> = text.split_whitespace().collect();
    let elements = collect_elements(&words, user, &ctx.words);
    context.elements = elements.names;
    let mut emotes = EmoteUse {
        user,
        context,
        factory: ctx.factory,
    };
    for (&word, &index) in words.iter().zip(&elements.index_of_word) {
        emotes.context.element_index = index;
        append_word(
            builder,
            word,
            look.greentext,
            &ctx.words,
            &emotes,
            look.style,
            look.plain_names,
        );
    }
    words.join(" ")
}

/// Runs the highlights over the message so far and colours it.
pub(super) fn process_highlights<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    host: &dyn ChatHost<Img, Set>,
    args: HighlightArgs,
) -> HighlightAlert {
    let Some(highlight) = host.check_highlights(builder.message(), args) else {
        return HighlightAlert::default();
    };
    let message = builder.message_mut();
    message.flags.insert(MessageFlags::HIGHLIGHTED);
    message.highlight_color = highlight.color;
    if highlight.show_in_mentions {
        message.flags.insert(MessageFlags::SHOW_IN_MENTIONS);
    }
    highlight.alert
}
