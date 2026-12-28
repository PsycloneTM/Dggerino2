// SPDX-License-Identifier: MIT
//! Builds the message of a Twitch chat line. Ported from `MessageBuilder::makeIrcMessage` and its
//! helpers in `src/messages/MessageBuilder.cpp`.
//!
//! Not ported yet: replies, cheermotes, channel point rewards, shared chat, announcements and
//! subscriptions.

use std::collections::HashMap;

use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::EmotePtr;
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, TwitchBadge};
use chat_model::message_builder::{LinkResolver, MessageBuilder};
use chat_rules::filters::Subject;
use chat_rules::highlights::{Highlights, Line};
use chat_rules::ignores::{IgnorePhrase, ShowBlockedUsers, is_blocked};
use chat_util::ascii_art::is_ascii_art;
use chat_util::helpers::unescape_zero_width_joiner;
use chat_util::irc_helpers::parse_tag_string;
use twitch_irc::{
    IrcMessage, Tags, TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag,
    parse_badge_tag, parse_twitch_occurrences,
};

use crate::ignores::process_ignore_phrases;
use crate::user_color::random_color;

/// The username colour if the user has none.
const NO_COLOR: Rgba = Rgba::new(153, 153, 153, 255);
/// `Qt::gray`, behind the reply button.
const REPLY_BACKGROUND: Rgba = Rgba::new(160, 160, 164, 255);

/// A badge that does not come from Twitch.
#[derive(Debug, Clone)]
pub struct ProviderBadge<Set> {
    /// The badge. Its name is `provider:badgename`, such as `betterttv:pro`.
    pub emote: EmotePtr<Set>,
    /// The badge slot, such as [`MessageElementFlags::BADGE_FFZ`].
    pub flag: MessageElementFlags,
    /// How it is drawn.
    pub variant: BadgeVariant,
}

/// A piece of a word.
#[derive(Debug, Clone)]
pub enum WordPart<Set> {
    /// Text without emoji.
    Text(String),
    /// An emoji.
    Emoji(EmotePtr<Set>),
}

/// What a message needs from the application: images, emotes, badges and the user's own data.
pub trait TwitchMessageHost<Img, Set> {
    /// The time of day to show for `timestamp_ms`.
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay;

    /// The nickname for a displayed name, if the user set one (`matchNickname`).
    fn nickname(&self, name: &str) -> Option<String>;

    /// The colour the user picked for somebody (`UserDataController`).
    fn custom_user_color(&self, user_id: &str) -> Option<Rgba>;

    /// A badge of the channel, or else the global one.
    fn twitch_badge(&self, badge: &TwitchBadge) -> Option<EmotePtr<Set>>;

    /// The channel's own FrankerFaceZ moderator badge.
    fn ffz_moderator_badge(&self) -> Option<EmotePtr<Set>>;

    /// The channel's own FrankerFaceZ VIP badge.
    fn ffz_vip_badge(&self) -> Option<EmotePtr<Set>>;

    /// The Chatterino, FrankerFaceZ, BetterTTV and 7TV badges of a user, in this order.
    fn provider_badges(&self, user_id: &str) -> Vec<ProviderBadge<Set>>;

    /// The Twitch emote with this ID (`getOrCreateEmote`).
    fn twitch_emote(&self, id: &str, name: &str) -> Option<EmotePtr<Set>>;

    /// The 7TV, FrankerFaceZ or BetterTTV emote with this name: the user's personal emotes, then
    /// the channel's, then global ones (`parseEmote`).
    fn emote(&self, name: &str, user_id: &str) -> Option<EmotePtr<Set>>;

    /// Splits a word into text and emoji.
    fn parse_emoji(&self, word: &str) -> Vec<WordPart<Set>>;

    /// The images of a Giphy GIF.
    fn gif(&self, id: &str) -> Set;

    /// The user's highlights.
    fn highlights(&self) -> &Highlights;

    /// The user's ignored phrases.
    fn ignored_phrases(&self) -> &[IgnorePhrase];

    /// Whether the user blocked somebody on Twitch.
    fn is_blocked_user(&self, user_id: &str) -> bool;

    /// The ID of an emote that the user can send, by its name (`accessEmotes`).
    /// [`Self::twitch_emote`] is then asked for the emote.
    fn account_emote(&self, name: &str) -> Option<String>;

    /// The image of the reply button.
    fn reply_button(&self) -> Img;

    /// Told about the links in the message, if link metadata is wanted.
    fn link_resolver(&self) -> Option<LinkResolver> {
        None
    }
}

/// The settings a message depends on. The defaults are those of the C++ app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct MessageSettings {
    /// `usernameDisplayMode`
    pub username_display_mode: UsernameDisplayMode,
    /// `colorizeNicknames`
    pub colorize_nicknames: bool,
    /// `useCustomFfzModeratorBadges`
    pub ffz_moderator_badges: bool,
    /// `useCustomFfzVipBadges`
    pub ffz_vip_badges: bool,
    /// `enableZeroWidthEmotes`
    pub zero_width_emotes: bool,
    /// `findAllUsernames`
    pub find_all_usernames: bool,
    /// `wrapAsciiArt`
    pub wrap_ascii_art: bool,
    /// `showTwitchGifs`
    pub show_twitch_gifs: bool,
    /// `enableTwitchBlockedUsers`
    pub hide_blocked_users: bool,
    /// `showBlockedUsersMessages`
    pub show_blocked_users: ShowBlockedUsers,
}

/// The channel a message was sent in.
#[derive(Debug, Clone, Copy)]
pub struct MessageChannel<'a> {
    /// The channel's login name.
    pub name: &'a str,
    /// Whether the channel belongs to the logged-in user.
    pub is_broadcaster: bool,
    /// Whether the logged-in user is a moderator there.
    pub is_mod: bool,
    /// The login name of the logged-in user.
    pub user_name: &'a str,
    /// Whether the channel is live, for filter highlights.
    pub is_live: bool,
    /// Whether it is the `/watching` channel, for filter highlights.
    pub is_watching: bool,
    /// The users seen in the channel. Learns the sender's colour.
    pub chatters: &'a ChannelChatters,
}

/// The sound and window alert that highlights ask for. Nothing is triggered by the builder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HighlightAlert {
    /// The URL of the sound to play, if any.
    pub sound: Option<String>,
    /// Flash the window.
    pub window_alert: bool,
}

/// A message and what its highlights ask for.
#[derive(Debug)]
pub struct BuiltMessage<Img, Set> {
    /// The message.
    pub message: Message<Img, Set>,
    /// What its highlights ask for.
    pub alert: HighlightAlert,
}

/// Builds the message of a `PRIVMSG`, or `None` if the user ignores it. `now_ms` is its time if
/// the server didn't send one.
pub fn make_chat_message<Img, Set>(
    irc: &IrcMessage,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    now_ms: i64,
) -> Option<BuiltMessage<Img, Set>> {
    let content = unescape_zero_width_joiner(irc.content());
    let user_id = irc.tags.get_or_empty("user-id");
    let is_blocked_user = settings.hide_blocked_users
        && !user_id.is_empty()
        && host.is_blocked_user(user_id)
        && !settings
            .show_blocked_users
            .shows(channel.is_mod, channel.is_broadcaster);
    if is_blocked_user || is_blocked(host.ignored_phrases(), &content) {
        return None;
    }

    let mut builder = MessageBuilder::new();
    if let Some(resolver) = host.link_resolver() {
        builder = builder.with_link_resolver(resolver);
    }
    let built = ChatMessage {
        builder,
        tags: &irc.tags,
        channel,
        settings,
        host,
    }
    .build(irc, content, now_ms);
    Some(built)
}

struct ChatMessage<'a, Img, Set> {
    builder: MessageBuilder<Img, Set>,
    tags: &'a Tags,
    channel: &'a MessageChannel<'a>,
    settings: &'a MessageSettings,
    host: &'a dyn TwitchMessageHost<Img, Set>,
}

impl<Img, Set> ChatMessage<'_, Img, Set> {
    fn build(
        mut self,
        irc: &IrcMessage,
        mut content: String,
        now_ms: i64,
    ) -> BuiltMessage<Img, Set> {
        let tags = self.tags;
        let user_id = tags.get_or_empty("user-id");
        let color = self.username_color();
        let login = if irc.prefix.nick.is_empty() {
            tags.get_or_empty("login")
        } else {
            &irc.prefix.nick
        };
        if let Some(color) = color {
            self.channel.chatters.set_user_color(login, color);
        }

        let mut flags = MessageFlags::COLLAPSED;
        if irc.is_action() {
            flags |= MessageFlags::ACTION;
            self.builder
                .set_text_color(MessageColor::Custom(color.unwrap_or(NO_COLOR)));
        }
        flags |= self.tag_flags();

        let timestamp_ms = message_time_ms(tags, now_ms);
        let message = self.builder.message_mut();
        message.timestamp_ms = timestamp_ms;
        message.username_color = color;
        message.user_id = user_id.to_owned();
        message.login_name = login.to_owned();
        message.channel_name = self.channel.name.to_owned();
        message.id = tags.get_or_empty("id").to_owned();

        self.append_channel_name();
        if !content.is_empty() {
            if tags.get_or_empty("first-msg") == "1" {
                flags |= MessageFlags::FIRST_MESSAGE;
            }
            if let Some(bits) = tags.get("bits") {
                flags |= MessageFlags::CHEER_MESSAGE;
                self.builder.message_mut().bits = bits.parse().unwrap_or_default();
            }
            self.append_content(&mut content, irc.is_action(), color.unwrap_or(NO_COLOR));
            // Phrases may have changed the text.
            if self.settings.wrap_ascii_art && is_ascii_art(&content) {
                flags |= MessageFlags::ASCII_ART;
            }
        }

        self.builder.message_mut().flags.insert(flags);
        let mut alert = self.highlight(&content);
        if tags.get("historical").is_some() {
            alert = HighlightAlert::default();
        }
        BuiltMessage {
            message: self.builder.release(),
            alert,
        }
    }

    /// Runs the highlights over the finished message (`parseHighlights`).
    fn highlight(&mut self, content: &str) -> HighlightAlert {
        let badges = parse_badge_tag(self.tags, "badges");
        let message = self.builder.message();
        let found = self.host.highlights().check(&Line {
            sender: &message.login_name,
            text: content,
            flags: message.flags.get(),
            is_self: message.login_name == self.channel.user_name,
            received_whisper: false,
            badges: &badges,
            announcement_color: message.announcement_color,
            subject: Subject {
                channel_live: self.channel.is_live,
                channel_watching: self.channel.is_watching,
                ..Subject::of(message)
            },
        });
        let Some(found) = found else {
            return HighlightAlert::default();
        };
        let message = self.builder.message_mut();
        message.flags.insert(MessageFlags::HIGHLIGHTED);
        message.highlight_color = found.color;
        if found.show_in_mentions {
            message.flags.insert(MessageFlags::SHOW_IN_MENTIONS);
        }
        HighlightAlert {
            sound: found.sound,
            window_alert: found.alert,
        }
    }

    /// The flags of the `msg-id`, `custom-reward-id` and `rm-deleted` tags.
    fn tag_flags(&self) -> MessageFlags {
        let kind = self.tags.get_or_empty("msg-id");
        let mut flags = match kind {
            "" => MessageFlags::empty(),
            "highlighted-message" => MessageFlags::REDEEMED_HIGHLIGHT,
            _ => MessageFlags::UNCATEGORIZED_NOTIFICATION,
        };
        // Power-ups count as channel point rewards.
        if !self.tags.get_or_empty("custom-reward-id").is_empty()
            || matches!(kind, "animated-message" | "gigantified-emote-message")
        {
            flags |= MessageFlags::REDEEMED_CHANNEL_POINT_REWARD;
        }
        if self.tags.get("rm-deleted").is_some() {
            flags |= MessageFlags::DISABLED;
        }
        flags
    }

    fn username_color(&self) -> Option<Rgba> {
        let user_id = self.tags.get("user-id");
        self.host
            .custom_user_color(user_id.unwrap_or_default())
            .or_else(|| parse_color(self.tags.get_or_empty("color")))
            .or_else(|| {
                user_id
                    .filter(|_| self.settings.colorize_nicknames)
                    .map(random_color)
            })
    }

    fn append_channel_name(&mut self) {
        let name = self.channel.name;
        self.builder
            .append(MessageElement::text(
                &format!("#{name}"),
                MessageElementFlags::CHANNEL_NAME,
                MessageColor::System,
                FontStyle::ChatMedium,
            ))
            .set_link(Link::new(LinkType::JumpToChannel, name));
    }

    fn append_content(&mut self, content: &mut String, is_action: bool, color: Rgba) {
        let time = self.host.time_of_day(self.builder.message().timestamp_ms);
        self.builder.append(MessageElement::timestamp(
            time,
            MessageElementFlags::empty(),
        ));

        // The broadcaster can't be timed out, and moderators only by the broadcaster.
        let sender_is_broadcaster = self.builder.message().login_name == self.channel.name;
        let sender_is_mod = self.tags.get_or_empty("user-type") == "mod";
        if !sender_is_broadcaster && (!sender_is_mod || self.channel.is_broadcaster) {
            self.builder.append(MessageElement::twitch_moderation());
        }

        self.append_twitch_badges();
        self.append_provider_badges();
        self.append_username(is_action, color);
        self.append_words(content);

        let message = self.builder.message();
        let displayed = self.stylize_username(&message.login_name, &message.localized_name);
        let search_text = format!(
            "{displayed} {} {}: {content} {}",
            message.localized_name, message.login_name, message.search_text
        );
        let reply = Link::new(LinkType::ReplyToMessage, message.id.clone());
        let message = self.builder.message_mut();
        message.message_text.clone_from(content);
        message.search_text = search_text;

        self.builder
            .append(MessageElement::circular_image(
                self.host.reply_button(),
                2,
                REPLY_BACKGROUND,
                MessageElementFlags::REPLY_BUTTON,
            ))
            .set_link(reply);
    }

    fn append_twitch_badges(&mut self) {
        let badges = parse_badge_tag(self.tags, "badges");
        let infos = parse_badge_info_tag(self.tags);
        for badge in &badges {
            if let Some(element) = self.badge_element(badge, &infos) {
                self.builder.append(element);
            }
        }
        let message = self.builder.message_mut();
        message.twitch_badges = badges;
        message.twitch_badge_infos = infos;
    }

    fn badge_element(
        &self,
        badge: &TwitchBadge,
        infos: &HashMap<String, String>,
    ) -> Option<MessageElement<Img, Set>> {
        let emote = self.host.twitch_badge(badge)?;
        let custom = match badge.key.as_str() {
            "moderator" if self.settings.ffz_moderator_badges => self
                .host
                .ffz_moderator_badge()
                .map(|emote| (emote, BadgeVariant::Mod)),
            "vip" if self.settings.ffz_vip_badges => self
                .host
                .ffz_vip_badge()
                .map(|emote| (emote, BadgeVariant::Vip)),
            _ => None,
        };
        if let Some((emote, variant)) = custom {
            return Some(MessageElement::badge(
                emote,
                MessageElementFlags::BADGE_CHANNEL_AUTHORITY,
                variant,
            ));
        }

        let info = infos.get(&badge.key);
        let tooltip = if badge.key == "bits" {
            Some(format!("Twitch cheer {}", badge.value))
        } else if badge.flag == MessageElementFlags::BADGE_SUBSCRIPTION {
            info.map(|months| {
                let tier = subscription_tier(&badge.value);
                format!("{} ({tier}{months} months)", emote.tooltip.as_str())
            })
        } else if badge.flag == MessageElementFlags::BADGE_PREDICTIONS {
            // Twitch sends U+2E1D, which only looks like a comma, for a comma.
            info.map(|info| format!("Predicted {}", parse_tag_string(info).replace('⸝', ",")))
        } else {
            None
        };
        let mut element = MessageElement::badge(emote, badge.flag, BadgeVariant::Plain);
        if let Some(tooltip) = tooltip {
            element.set_tooltip(tooltip);
        }
        Some(element)
    }

    fn append_provider_badges(&mut self) {
        for badge in self.host.provider_badges(self.tags.get_or_empty("user-id")) {
            let name = badge.emote.name.as_str().to_owned();
            self.builder.message_mut().external_badges.push(name);
            self.builder.append(MessageElement::badge(
                badge.emote,
                badge.flag,
                badge.variant,
            ));
        }
    }

    fn append_username(&mut self, is_action: bool, color: Rgba) {
        let message = self.builder.message_mut();
        let mut username = message.login_name.clone();
        if let Some(tag) = self.tags.get("display-name") {
            let name = parse_tag_string(tag).trim().to_owned();
            if name.to_lowercase() == username.to_lowercase() {
                username.clone_from(&name);
                message.display_name = name;
            } else {
                message.display_name.clone_from(&username);
                message.localized_name = name;
            }
        }
        let link = Link::new(LinkType::UserInfo, message.display_name.clone());

        let localized = &self.builder.message().localized_name;
        let mut text = self.stylize_username(&username, localized);
        if !is_action {
            text.push(':');
        }
        self.builder
            .append(MessageElement::text(
                &text,
                MessageElementFlags::USERNAME,
                MessageColor::Custom(color),
                FontStyle::ChatMediumBold,
            ))
            .set_link(link);
    }

    /// The name as it is shown: with the localized name if the user wants that, or a nickname.
    fn stylize_username(&self, username: &str, localized: &str) -> String {
        let name = match self.settings.username_display_mode {
            _ if localized.is_empty() => username.to_owned(),
            UsernameDisplayMode::Username => username.to_owned(),
            UsernameDisplayMode::LocalizedName => localized.to_owned(),
            UsernameDisplayMode::UsernameAndLocalizedName => format!("{username}({localized})"),
        };
        self.host.nickname(&name).unwrap_or(name)
    }

    fn append_words(&mut self, content: &mut String) {
        let mut occurrences = parse_twitch_occurrences(self.tags, content, 0);
        process_ignore_phrases(
            self.host.ignored_phrases(),
            content,
            &mut occurrences,
            &|name| self.host.account_emote(name),
        );
        occurrences.sort_by_key(|occurrence| occurrence.start);
        occurrences.dedup_by_key(|occurrence| occurrence.start);
        let last_emote = occurrences
            .iter()
            .rposition(|o| matches!(o.data, TwitchOccurrenceData::Emote { .. }));
        let gigantified = self.tags.get_or_empty("msg-id") == "gigantified-emote-message";

        for token in tokenize(content, &occurrences) {
            match token {
                Token::Word(word) => {
                    for part in self.host.parse_emoji(word) {
                        match part {
                            WordPart::Text(text) => self.append_text_or_emote(&text),
                            WordPart::Emoji(emoji) => {
                                self.builder.append(MessageElement::emote(
                                    emoji,
                                    MessageElementFlags::EMOJI_ALL,
                                    MessageColor::Text,
                                ));
                            }
                        }
                    }
                }
                Token::Special {
                    index,
                    text,
                    trailing_space,
                } => match &occurrences[index].data {
                    TwitchOccurrenceData::Emote { id, name } => {
                        // The C++ app drops an emote it can't create while it reads the tag, so
                        // its text stays. Twitch always sends a usable ID.
                        if let Some(emote) = self.host.twitch_emote(id, name) {
                            let color = self.builder.text_color();
                            self.builder
                                .append(MessageElement::emote(
                                    emote,
                                    MessageElementFlags::EMOTE,
                                    color,
                                ))
                                .set_gigantified(gigantified && Some(index) == last_emote)
                                .set_trailing_space(trailing_space);
                        } else {
                            self.append_text_or_emote(text);
                        }
                    }
                    TwitchOccurrenceData::Gif { id } => self.append_gif(id, text),
                },
            }
        }
    }

    fn append_text_or_emote(&mut self, text: &str) {
        let user_id = self.tags.get_or_empty("user-id");
        if let Some(emote) = self.host.emote(text, user_id) {
            self.append_emote(emote);
        } else {
            self.builder.add_word_with_chatters(
                text,
                self.channel.chatters,
                self.settings.find_all_usernames,
            );
        }
    }

    /// Adds an emote, or puts a zero-width emote on top of the emote before it.
    fn append_emote(&mut self, emote: EmotePtr<Set>) {
        let color = self.builder.text_color();
        let layer = LayeredEmote {
            ptr: emote.clone(),
            flags: MessageElementFlags::EMOTE,
        };
        if emote.zero_width
            && self.settings.zero_width_emotes
            && let Some(back) = self.builder.message_mut().elements.last_mut()
        {
            if let ElementKind::Emote { emote: base, .. } = &back.kind {
                let base = LayeredEmote {
                    ptr: base.clone(),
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
        self.builder.append(MessageElement::emote(
            emote,
            MessageElementFlags::EMOTE,
            color,
        ));
    }

    fn append_gif(&mut self, id: &str, text: &str) {
        let url = format!("https://i.giphy.com/{id}.webp");
        if self.settings.show_twitch_gifs {
            self.builder
                .append(MessageElement::linebreak(MessageElementFlags::TWITCH_GIF));
            self.builder
                .append(MessageElement::twitch_gif(
                    self.host.gif(id),
                    text.to_owned(),
                ))
                .set_link(Link::new(LinkType::Url, url))
                .set_tooltip(format!("<span>{}</span>", escape_html(text)));
        } else {
            self.builder.append(MessageElement::link_text(
                text,
                text,
                &url,
                MessageElementFlags::TEXT,
                MessageColor::Link,
                FontStyle::ChatMedium,
            ));
            self.builder.resolve_link(&url);
        }
    }
}

/// When a message was sent (`calculateMessageTime`), in milliseconds since the Unix epoch. The
/// `time` tag of other IRC servers is not read, since Twitch always sends `tmi-sent-ts`.
fn message_time_ms(tags: &Tags, now_ms: i64) -> i64 {
    let sent = tags
        .get("tmi-sent-ts")
        .map(|time| time.parse().unwrap_or_default());
    if tags.get("historical").is_some() {
        // From the recent messages service, which adds when it got the message.
        let received = tags.get_or_empty("rm-received-ts").parse().ok();
        return received.or(sent).unwrap_or_default();
    }
    sent.unwrap_or(now_ms)
}

/// Parses `#RRGGBB`.
fn parse_color(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(Rgba::new(r, g, b, 255))
}

/// A subscriber badge has 4 digits on higher tiers, the tier and then the months: 3054 is tier 3.
fn subscription_tier(value: &str) -> String {
    match value.chars().next() {
        Some(tier) if value.chars().count() > 3 && tier != '1' => format!("Tier {tier}, "),
        _ => String::new(),
    }
}

/// `QString::toHtmlEscaped`
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Debug, PartialEq, Eq)]
enum Token<'a> {
    Word(&'a str),
    /// An emote or GIF.
    Special {
        /// Index of the occurrence.
        index: usize,
        text: &'a str,
        /// Whether a space or the end follows.
        trailing_space: bool,
    },
}

/// Splits `text` at spaces and around the sorted `occurrences` (`tokenizeWords`). As in C++, an
/// occurrence that starts inside the one before it hides itself and all that follow.
fn tokenize<'a>(text: &'a str, occurrences: &[TwitchOccurrence]) -> Vec<Token<'a>> {
    let mut tokens = Vec::new();
    let mut word_start = None;
    let mut index = 0;
    let mut utf16 = 0;
    let mut chars = text.char_indices().peekable();
    while let Some(&(byte, c)) = chars.peek() {
        let special = occurrences.get(index).filter(|o| o.start == utf16);
        if (special.is_some() || c == ' ')
            && let Some(start) = word_start.take()
        {
            tokens.push(Token::Word(&text[start..byte]));
        }
        if let Some(special) = special {
            let end = utf16 + special.length;
            while utf16 < end
                && let Some((_, c)) = chars.next()
            {
                utf16 += c.len_utf16();
            }
            let next = chars.peek();
            tokens.push(Token::Special {
                index,
                text: &text[byte..next.map_or(text.len(), |(byte, _)| *byte)],
                trailing_space: next.is_none_or(|(_, c)| *c == ' '),
            });
            index += 1;
            continue;
        }
        if c != ' ' && word_start.is_none() {
            word_start = Some(byte);
        }
        utf16 += c.len_utf16();
        chars.next();
    }
    if let Some(start) = word_start {
        tokens.push(Token::Word(&text[start..]));
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(start: usize, length: usize) -> TwitchOccurrence {
        TwitchOccurrence {
            start,
            length,
            data: TwitchOccurrenceData::Gif { id: String::new() },
        }
    }

    fn special(index: usize, text: &str, trailing_space: bool) -> Token<'_> {
        Token::Special {
            index,
            text,
            trailing_space,
        }
    }

    #[test]
    fn tokenizes_words_and_occurrences() {
        assert_eq!(
            tokenize("  a😂b  cEMOTEd 😂x", &[gif(9, 5), gif(16, 2)]),
            [
                Token::Word("a😂b"),
                Token::Word("c"),
                special(0, "EMOTE", false),
                Token::Word("d"),
                special(1, "😂", false),
                Token::Word("x"),
            ]
        );
        assert_eq!(
            tokenize("ab cd", &[gif(0, 2), gif(1, 1), gif(3, 2)]),
            [special(0, "ab", true), Token::Word("cd")]
        );
        assert!(tokenize("   ", &[]).is_empty());
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#0A141E"), Some(Rgba::new(10, 20, 30, 255)));
        for invalid in ["", "#", "#12345", "red", "#12345é"] {
            assert_eq!(parse_color(invalid), None);
        }
    }

    #[test]
    fn subscription_tiers() {
        assert_eq!(subscription_tier("3054"), "Tier 3, ");
        assert_eq!(subscription_tier("1054"), "");
        assert_eq!(subscription_tier("24"), "");
    }
}
