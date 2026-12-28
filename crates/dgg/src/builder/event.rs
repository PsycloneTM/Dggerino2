// SPDX-License-Identifier: MIT
//! Site events (subscriptions, gifts, donations, spotlights) and broadcasts: `makeEventMessage`
//! and `makeBroadcastMessage` of `DggMessageBuilder.cpp`.

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::MessageBuilder;

use super::chat::{
    ChatContext, HighlightAlert, HighlightArgs, TextLook, append_badges, append_text,
    process_highlights,
};
use crate::channel::DggChannel;
use crate::flairs::tier_flair_name;
use crate::message::{DggSiteEvent, DggSiteEventKind};
use crate::user::DggUser;

fn custom([r, g, b]: [u8; 3]) -> MessageColor {
    MessageColor::Custom(Rgba::new(r, g, b, 0xff))
}

fn displayed<Img, Set>(nick: &str, ctx: &ChatContext<'_, Img, Set>) -> String {
    ctx.host.nickname(nick).unwrap_or_else(|| nick.to_owned())
}

/// A builder without a timestamp element: the headers have their own.
pub(super) fn event_builder<Img, Set>(
    timestamp_ms: i64,
    ctx: &ChatContext<'_, Img, Set>,
) -> MessageBuilder<Img, Set> {
    let mut builder = MessageBuilder::new();
    if let Some(resolver) = ctx.host.link_resolver() {
        builder = builder.with_link_resolver(resolver);
    }
    let message = builder.message_mut();
    message.platform = MessagePlatform::Dgg;
    message.timestamp_ms = timestamp_ms;
    DggChannel::<(), ()>::channel_name().clone_into(&mut message.channel_name);
    builder
}

/// Adds an element that only shows with all of its flags.
pub(super) fn append_exhaustive<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    element: MessageElement<Img, Set>,
) {
    builder.append(element).exhaustive_flags = true;
}

/// The flags of a piece of an event's header. With a message (`has_content`) the header is its own
/// line, shown only while the subscription header is on. The layout looks for the rainbow flag on
/// the element alone, so a rainbow piece can't need all of its flags.
fn header_flags(
    base: MessageElementFlags,
    rainbow: bool,
    has_content: bool,
) -> (MessageElementFlags, bool) {
    let header = MessageElementFlags::SUBSCRIPTION_HEADER;
    let flags = match (rainbow, has_content) {
        (true, true) => header | MessageElementFlags::DGG_RAINBOW_USERNAME,
        (true, false) => base | MessageElementFlags::DGG_RAINBOW_USERNAME,
        (false, true) => base | header,
        (false, false) => base,
    };
    (flags, has_content && !rainbow)
}

/// The header of an event, piece by piece.
pub(super) struct Header<'a, 'c, Img, Set> {
    pub(super) builder: MessageBuilder<Img, Set>,
    pub(super) ctx: &'a ChatContext<'c, Img, Set>,
    pub(super) has_content: bool,
    /// The pieces shown so far, for the search.
    pub(super) shown: Vec<String>,
}

impl<Img, Set> Header<'_, '_, Img, Set> {
    /// A piece of text in the plain style of Twitch's system lines.
    pub(super) fn text(&mut self, text: &str, color: MessageColor, rainbow: bool) {
        let (flags, exhaustive) =
            header_flags(MessageElementFlags::TEXT, rainbow, self.has_content);
        self.builder
            .append(MessageElement::text(
                text,
                flags,
                color,
                FontStyle::ChatMedium,
            ))
            .exhaustive_flags = exhaustive;
        self.shown.push(text.to_owned());
    }

    pub(super) fn words(&mut self, words: &str) {
        self.text(words, MessageColor::System, false);
    }

    /// A name, shown like a mentioned user; a click opens the user card.
    /// Leaves no space after the last piece.
    pub(super) fn join_next(&mut self) {
        if let Some(element) = self.builder.message_mut().elements.last_mut() {
            element.trailing_space = false;
        }
    }

    pub(super) fn name(&mut self, user: &DggUser) {
        if user.nick.is_empty() {
            self.words("Anonymous");
            return;
        }
        let style = self.ctx.words.assets.nick_style_for(user);
        let nick = displayed(&user.nick, self.ctx);
        let (flags, exhaustive) = header_flags(
            MessageElementFlags::TEXT | MessageElementFlags::MENTION,
            style.rainbow,
            self.has_content,
        );
        self.builder
            .append(MessageElement::mention(
                &nick,
                &user.nick,
                MessageColor::System,
                style.color.map_or(MessageColor::System, custom),
                flags,
                FontStyle::ChatMedium,
            ))
            .exhaustive_flags = exhaustive;
        self.shown.push(nick);
    }

    /// The label of the tier, in the colour of the tier's flair.
    fn tier(&mut self, event: &DggSiteEvent) {
        let tier_user = DggUser {
            features: tier_flair_name(event.tier)
                .map(str::to_owned)
                .into_iter()
                .collect(),
            ..DggUser::default()
        };
        let style = self.ctx.words.assets.nick_style_for(&tier_user);
        let label = if event.tier_label.is_empty() {
            "Tier"
        } else {
            &event.tier_label
        };
        self.text(
            label,
            style.color.map_or(MessageColor::System, custom),
            style.rainbow,
        );
    }
}

/// The message that came with an event, as chat shows it: time, flairs, nick and text. Returns the
/// text shown.
fn append_body<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    event: &DggSiteEvent,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> String {
    let user = &event.user;
    builder.append(MessageElement::timestamp(
        ctx.host.time_of_day(event.timestamp_ms),
        MessageElementFlags::empty(),
    ));
    append_badges(builder, user, ctx);

    if !user.nick.is_empty() {
        let style = ctx.words.assets.nick_style_for(user);
        if let Some([r, g, b]) = style.color {
            builder.message_mut().username_color = Some(Rgba::new(r, g, b, 0xff));
        }
        let element = builder.append(MessageElement::text(
            &format!("{}:", displayed(&user.nick, ctx)),
            MessageElementFlags::USERNAME,
            style.color.map_or(MessageColor::Text, custom),
            FontStyle::ChatMediumBold,
        ));
        if style.rainbow {
            element
                .flags
                .insert(MessageElementFlags::DGG_RAINBOW_USERNAME);
        }
        element.set_link(Link::new(LinkType::UserInfo, user.nick.as_str()));
    }

    // the same rule as for a chat line
    let greentext = event.text.starts_with('>') && (user.is_subscriber() || user.is_privileged());
    let look = TextLook {
        is_action: false,
        backlog,
        greentext,
        style: FontStyle::ChatMedium,
        plain_names: false,
    };
    append_text(builder, &event.text, user, look, ctx)
}

/// A subscription, gift, donation or spotlight: a header, then the message that came with it, if
/// any. The alert is returned for backlog lines too.
#[must_use]
pub fn make_event_message<Img, Set>(
    event: &DggSiteEvent,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let has_content = !event.text.is_empty();
    // a spotlighted message gets a header like a broadcast
    let announced = has_content && event.kind == DggSiteEventKind::Spotlight;
    let header_flag = if announced {
        MessageElementFlags::ANNOUNCEMENT_HEADER
    } else {
        MessageElementFlags::SUBSCRIPTION_HEADER
    };

    let mut builder = event_builder(event.timestamp_ms, ctx);
    let message = builder.message_mut();
    // each kind has its own built-in highlight, which looks for its flag
    message.flags.insert(match event.kind {
        DggSiteEventKind::Subscription => MessageFlags::DGG_SUBSCRIPTION,
        DggSiteEventKind::GiftSub | DggSiteEventKind::MassGift => MessageFlags::DGG_GIFT,
        DggSiteEventKind::Donation => MessageFlags::DGG_DONATION,
        DggSiteEventKind::Spotlight => MessageFlags::DGG_SPOTLIGHT,
    });
    if backlog {
        message
            .flags
            .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }
    if !event.user.nick.is_empty() {
        message.login_name = event.user.nick.to_lowercase();
        message.display_name.clone_from(&event.user.nick);
    }

    let time = ctx.host.time_of_day(event.timestamp_ms);
    if has_content {
        append_exhaustive(
            &mut builder,
            MessageElement::timestamp(time, MessageElementFlags::HEADER_TIMESTAMP | header_flag),
        );
    } else {
        builder.append(MessageElement::timestamp(
            time,
            MessageElementFlags::empty(),
        ));
    }

    let mut header = Header {
        builder,
        ctx,
        has_content,
        shown: Vec::new(),
    };
    if !announced {
        header.name(&event.user);
    }
    match event.kind {
        DggSiteEventKind::Subscription => {
            header.words("is now a");
            header.tier(event);
            header.words("subscriber");
            if event.streak > 0 {
                header.words(&format!("({} month streak)", event.streak));
            }
        }
        DggSiteEventKind::GiftSub => {
            header.words("gifted");
            header.name(&event.recipient);
            header.words("a");
            header.tier(event);
            header.words("subscription");
        }
        DggSiteEventKind::MassGift => {
            header.words("gifted");
            header.words(&event.quantity.to_string());
            header.tier(event);
            header.words(if event.quantity > 1 {
                "subs to the community"
            } else {
                "sub to the community"
            });
        }
        DggSiteEventKind::Donation => {
            header.words("donated");
            header.words(&super::text::dollars(event.amount_cents));
        }
        DggSiteEventKind::Spotlight if announced => {
            append_exhaustive(
                &mut header.builder,
                MessageElement::text(
                    "Spotlighted",
                    MessageElementFlags::TEXT | MessageElementFlags::ANNOUNCEMENT_HEADER,
                    MessageColor::System,
                    FontStyle::ChatMediumBold,
                ),
            );
            // only for the search: who it was and who spotlighted it
            header.shown.extend([
                displayed(&event.user.nick, ctx),
                "spotlighted by".to_owned(),
                event.spotlighted_by.clone(),
            ]);
        }
        DggSiteEventKind::Spotlight => {
            header.words("spotlighted by");
            header.words(&event.spotlighted_by);
        }
    }

    let header_text = header.shown.join(" ");
    let mut builder = header.builder;
    if has_content {
        // the header is its own line above the message, like on Twitch
        append_exhaustive(&mut builder, MessageElement::linebreak(header_flag));
        let text = append_body(&mut builder, event, backlog, ctx);
        let message = builder.message_mut();
        message.search_text = format!("{header_text} {}: {text}", message.login_name);
        message.message_text = text;
    } else {
        // nothing the user typed: the whole line is a system message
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

/// A broadcast, built like a Twitch announcement: a "Broadcast" header on its own line, then the
/// message.
#[must_use]
pub fn make_broadcast_message<Img, Set>(
    timestamp_ms: i64,
    user: &DggUser,
    text: &str,
    backlog: bool,
    ctx: &ChatContext<'_, Img, Set>,
) -> (Message<Img, Set>, HighlightAlert) {
    let mut builder = event_builder(timestamp_ms, ctx);
    let flags = &builder.message().flags;
    flags.insert(MessageFlags::SYSTEM | MessageFlags::DGG_BROADCAST);
    if backlog {
        flags.insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
    }

    let header = MessageElementFlags::ANNOUNCEMENT_HEADER;
    let time = ctx.host.time_of_day(timestamp_ms);
    append_exhaustive(
        &mut builder,
        MessageElement::timestamp(time, MessageElementFlags::HEADER_TIMESTAMP | header),
    );
    append_exhaustive(
        &mut builder,
        MessageElement::text(
            "Broadcast",
            MessageElementFlags::TEXT | header,
            MessageColor::System,
            FontStyle::ChatMediumBold,
        ),
    );
    append_exhaustive(&mut builder, MessageElement::linebreak(header));
    builder.append(MessageElement::timestamp(
        time,
        MessageElementFlags::empty(),
    ));

    let mut prefix = None;
    if !user.is_system() && !user.nick.is_empty() {
        let message = builder.message_mut();
        message.login_name = user.nick.to_lowercase();
        message.display_name.clone_from(&user.nick);

        let style = ctx.words.assets.nick_style_for(user);
        let name = format!("{}:", displayed(&user.nick, ctx));
        let mut flags = MessageElementFlags::TEXT
            | MessageElementFlags::MENTION
            | MessageElementFlags::USERNAME;
        if style.rainbow {
            flags |= MessageElementFlags::DGG_RAINBOW_USERNAME;
        }
        builder.append(MessageElement::mention(
            &name,
            &user.nick,
            MessageColor::System,
            style.color.map_or(MessageColor::System, custom),
            flags,
            FontStyle::ChatMedium,
        ));
        prefix = Some(name);
    }

    let look = TextLook {
        is_action: false,
        backlog,
        greentext: false,
        style: FontStyle::ChatMedium,
        plain_names: false,
    };
    let shown = append_text(&mut builder, text, user, look, ctx);
    let message = builder.message_mut();
    message.search_text = match prefix {
        Some(prefix) => format!("{prefix} {shown}"),
        None => shown.clone(),
    };
    message.message_text = shown;

    let alert = process_highlights(&mut builder, ctx.host, HighlightArgs::default());
    (builder.release(), alert)
}
