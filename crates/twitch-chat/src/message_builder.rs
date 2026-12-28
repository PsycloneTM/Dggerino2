// SPDX-License-Identifier: MIT
//! Builds the message of a Twitch chat line. Ported from `MessageBuilder::makeIrcMessage` and its
//! helpers in `src/messages/MessageBuilder.cpp`. [`crate::handler`] calls it for a line.

use std::collections::HashMap;
use std::sync::Arc;

use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{AnnouncementColor, ChannelPointReward, Message, TwitchBadge};
use chat_model::message_builder::{LinkResolver, MessageBuilder};
use chat_rules::filters::Subject;
use chat_rules::highlights::{Highlights, Line};
use chat_rules::ignores::{IgnorePhrase, ShowBlockedUsers, is_blocked};
use chat_util::aliases::Url;
use chat_util::ascii_art::is_ascii_art;
use chat_util::helpers::unescape_zero_width_joiner;
use chat_util::irc_helpers::parse_tag_string;
use twitch_irc::{
    IrcMessage, Tags, TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag,
    parse_badge_tag, parse_twitch_occurrences,
};

use crate::cheermotes::CheerEmotes;
use crate::ignores::process_ignore_phrases;
use crate::images::ImageUrl;
use crate::replies::ReplyContext;
use crate::rewards::reward_id;
use crate::system_messages::words;
use crate::user_color::{parse_color, random_color, user_color};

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

/// What is known about a Twitch user. Empty until it is loaded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TwitchUser {
    /// The login name.
    pub name: String,
    /// The displayed name.
    pub display_name: String,
    /// The address of the profile picture, which has `300x300` in it.
    pub profile_picture_url: String,
}

/// A channel whose badges, emotes and rewards apply to a message.
pub struct Room<'a, Img, Set> {
    /// The channel's login name.
    pub name: &'a str,
    /// Its images, emotes and badges.
    pub host: &'a dyn TwitchMessageHost<Img, Set>,
    /// The users seen in it.
    pub chatters: &'a ChannelChatters,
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

    /// The channel's cheermotes.
    fn cheer_emotes(&self) -> &CheerEmotes<Set>;

    /// A reward of the channel, if Twitch has reported it already.
    fn channel_point_reward(&self, id: &str) -> Option<ChannelPointReward<Set>>;

    /// The channel with this ID, if it is open. Messages that shared chat brings from there use its
    /// badges and emotes.
    fn open_channel(&self, room_id: &str) -> Option<Room<'_, Img, Set>>;

    /// What is known about a user (`TwitchUsers::resolveID`).
    fn twitch_user(&self, id: &str) -> TwitchUser;

    /// Makes an image set.
    fn image_set(&self, images: [ImageUrl; 3]) -> Set;

    /// The image for shared chat, for a channel without a known profile picture.
    fn shared_chat_icon(&self) -> Set;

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

    /// The colour of the user's own name, which whispers show. It isn't known until the user has
    /// written something.
    fn own_color(&self) -> Option<Rgba> {
        None
    }

    /// The image of the reply button.
    fn reply_button(&self) -> Img;

    /// The image of the reply button of messages in a thread.
    fn reply_thread_button(&self) -> Img;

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
    /// `stripReplyMention`
    pub strip_reply_mention: bool,
    /// `hideReplyContext`
    pub hide_reply_context: bool,
    /// `stackBits`
    pub stack_bits: bool,
    /// `sharedChatAlwaysShowBadge`
    pub shared_chat_always_show_badge: bool,
    /// `enableTwitchBlockedUsers`
    pub hide_blocked_users: bool,
    /// `showBlockedUsersMessages`
    pub show_blocked_users: ShowBlockedUsers,
}

impl Default for MessageSettings {
    fn default() -> Self {
        Self {
            username_display_mode: UsernameDisplayMode::default(),
            colorize_nicknames: true,
            ffz_moderator_badges: true,
            ffz_vip_badges: true,
            zero_width_emotes: true,
            find_all_usernames: false,
            wrap_ascii_art: false,
            show_twitch_gifs: true,
            strip_reply_mention: true,
            hide_reply_context: false,
            stack_bits: false,
            shared_chat_always_show_badge: true,
            hide_blocked_users: true,
            show_blocked_users: ShowBlockedUsers::Never,
        }
    }
}

/// The channel a message was sent in.
#[derive(Debug, Clone, Copy)]
pub struct MessageChannel<'a> {
    /// The channel's login name.
    pub name: &'a str,
    /// The channel's ID. Empty if it isn't known yet; then the message tells it.
    pub room_id: &'a str,
    /// Whether the channel shares its chat with others now.
    pub in_shared_chat: bool,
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

/// Builds the message of a `PRIVMSG`, or `None` if the user ignores it. `reply` is what it
/// replies to. `now_ms` is its time if the server didn't send one.
pub fn make_chat_message<Img, Set: Clone>(
    irc: &IrcMessage,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    reply: &ReplyContext<Img, Set>,
    now_ms: i64,
) -> Option<BuiltMessage<Img, Set>> {
    let content = unescape_zero_width_joiner(irc.content());
    make_message(irc, content, channel, settings, host, reply, now_ms)
}

/// Builds the message that a user sent with an event (`USERNOTICE`), or that says what happened.
/// See [`crate::user_notice`].
pub fn make_notice_message<Img, Set: Clone>(
    irc: &IrcMessage,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    reply: &ReplyContext<Img, Set>,
    now_ms: i64,
) -> Option<BuiltMessage<Img, Set>> {
    let content = irc.param(1).to_owned();
    make_message(irc, content, channel, settings, host, reply, now_ms)
}

/// Builds a whisper that the user got.
pub fn make_whisper_message<Img, Set: Clone>(
    irc: &IrcMessage,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    now_ms: i64,
) -> Option<BuiltMessage<Img, Set>> {
    let content = unescape_zero_width_joiner(irc.param(1));
    let reply = ReplyContext::default();
    make_message(irc, content, channel, settings, host, &reply, now_ms)
}

/// Builds the line for a channel point reward that comes without a message.
pub fn make_reward_message<Img, Set: Clone>(
    reward: ChannelPointReward<Set>,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    now_ms: i64,
) -> BuiltMessage<Img, Set> {
    let (tags, reply) = (Tags::default(), ReplyContext::default());
    let mut message = ChatMessage::new(&tags, channel, settings, host, &reply);
    message.builder.message_mut().timestamp_ms = now_ms;
    message.builder.message_mut().channel_name = channel.name.to_owned();
    if !message.is_blocked_user(&reward.user.id) {
        message.append_reward(reward, now_ms);
    }
    let line = message.builder.message_mut();
    let alert = highlight(line, &[], "", &tags, channel, host.highlights(), false);
    BuiltMessage {
        message: message.builder.release(),
        alert,
    }
}

fn make_message<Img, Set: Clone>(
    irc: &IrcMessage,
    mut content: String,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    reply: &ReplyContext<Img, Set>,
    now_ms: i64,
) -> Option<BuiltMessage<Img, Set>> {
    let message_offset = strip_reply_mention(&irc.tags, settings, &mut content);

    let message = ChatMessage {
        message_offset,
        is_whisper: irc.command == "WHISPER",
        ..ChatMessage::new(&irc.tags, channel, settings, host, reply)
    };
    let user_id = irc.tags.get_or_empty("user-id");
    if is_ignored(user_id, &content, channel, settings, host) {
        return None;
    }
    Some(message.build(irc, content, now_ms))
}

struct ChatMessage<'a, Img, Set> {
    builder: MessageBuilder<Img, Set>,
    tags: &'a Tags,
    channel: &'a MessageChannel<'a>,
    settings: &'a MessageSettings,
    /// The application, for what belongs to the user.
    host: &'a dyn TwitchMessageHost<Img, Set>,
    /// The channel the message is from, for its badges, emotes and rewards. Another one than
    /// `channel` for a message that shared chat brings from an open channel.
    room: Room<'a, Img, Set>,
    reply: &'a ReplyContext<Img, Set>,
    /// The characters of the reply mention that were removed.
    message_offset: usize,
    /// The bits that no cheermote has spent.
    bits_left: i32,
    /// With `stack_bits`, whether the one cheermote was added.
    bits_stacked: bool,
    /// Whether it is a whisper that the user got.
    is_whisper: bool,
}

impl<'a, Img, Set: Clone> ChatMessage<'a, Img, Set> {
    fn new(
        tags: &'a Tags,
        channel: &'a MessageChannel<'a>,
        settings: &'a MessageSettings,
        host: &'a dyn TwitchMessageHost<Img, Set>,
        reply: &'a ReplyContext<Img, Set>,
    ) -> Self {
        let mut builder = MessageBuilder::new();
        if let Some(resolver) = host.link_resolver() {
            builder = builder.with_link_resolver(resolver);
        }
        let room = Room {
            name: channel.name,
            host,
            chatters: channel.chatters,
        };
        Self {
            builder,
            tags,
            channel,
            settings,
            host,
            room,
            reply,
            message_offset: 0,
            bits_left: 0,
            bits_stacked: false,
            is_whisper: false,
        }
    }

    fn build(
        mut self,
        irc: &IrcMessage,
        mut content: String,
        now_ms: i64,
    ) -> BuiltMessage<Img, Set> {
        let tags = self.tags;
        let user_id = tags.get_or_empty("user-id");
        let color = self.username_color();
        let is_notice = irc.command == "USERNOTICE";
        let login = if irc.prefix.nick.is_empty() || is_notice {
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
        flags |= type_flags(tags);
        if tags.get("rm-deleted").is_some() {
            flags |= MessageFlags::DISABLED;
        }

        let timestamp_ms = message_time_ms(tags, now_ms);
        let message = self.builder.message_mut();
        message.timestamp_ms = timestamp_ms;
        message.username_color = color;
        message.user_id = user_id.to_owned();
        message.login_name = login.to_owned();
        message.channel_name = self.channel.name.to_owned();
        message.id = tags.get_or_empty("id").to_owned();

        flags |= self.enter_source_room();
        if let Some(id) = reward_id(tags) {
            flags |= MessageFlags::REDEEMED_CHANNEL_POINT_REWARD;
            if let Some(reward) = self.room.host.channel_point_reward(id)
                && !self.is_blocked_user(&reward.user.id)
            {
                self.append_reward(reward, now_ms);
            }
        }
        self.append_channel_name();
        flags |= self.append_header(!content.is_empty());
        if !content.is_empty() {
            if tags.get_or_empty("first-msg") == "1" {
                flags |= MessageFlags::FIRST_MESSAGE;
            }
            if let Some(bits) = tags.get("bits") {
                flags |= MessageFlags::CHEER_MESSAGE;
                let bits = bits.parse().unwrap_or_default();
                self.builder.message_mut().bits = bits;
                self.bits_left = i32::try_from(bits).unwrap_or(i32::MAX);
            }
            flags |= self.append_reply_context();
            self.append_content(&mut content, irc.is_action(), color.unwrap_or(NO_COLOR));
            if !self.is_whisper
                && !flags.contains(MessageFlags::SUBSCRIPTION)
                && tags.get_or_empty("msg-id") != "announcement"
            {
                self.append_reply_button();
            }
            // Phrases may have changed the text.
            if self.settings.wrap_ascii_art && is_ascii_art(&content) {
                flags |= MessageFlags::ASCII_ART;
            }
        }

        self.builder.message_mut().flags.insert(flags);
        let badges = self.author_badges();
        let alert = highlight(
            self.builder.message_mut(),
            &badges,
            &content,
            tags,
            self.channel,
            self.host.highlights(),
            self.is_whisper,
        );
        BuiltMessage {
            message: self.builder.release(),
            alert,
        }
    }

    fn is_blocked_user(&self, user_id: &str) -> bool {
        is_blocked_user(user_id, self.channel, self.settings, self.host)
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

    /// The ID of the channel, which the first message tells (`parseRoomID`).
    fn room_id(&self) -> &str {
        if self.channel.room_id.is_empty() {
            self.tags.get_or_empty("room-id")
        } else {
            self.channel.room_id
        }
    }

    /// Whether shared chat brought the message from another channel.
    fn is_shared(&self) -> bool {
        self.tags
            .get("source-room-id")
            .is_some_and(|source| source != self.room_id())
    }

    /// Goes to the channel that a shared message is from, if it is open (`parseSharedChatInfo`).
    fn enter_source_room(&mut self) -> MessageFlags {
        if !self.is_shared() {
            return MessageFlags::empty();
        }
        let source_id = self.tags.get_or_empty("source-room-id");
        let Some(room) = self.host.open_channel(source_id) else {
            return MessageFlags::SHARED_MESSAGE;
        };
        self.room = room;
        // The message is in the other channel too, and would notify twice.
        MessageFlags::SHARED_MESSAGE | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION
    }

    /// The line above a message that redeemed `reward` (`appendChannelPointRewardMessage`).
    fn append_reward(&mut self, reward: ChannelPointReward<Set>, now_ms: i64) {
        let flag = MessageElementFlags::CHANNEL_POINT_REWARD;
        let text = |text: &str, style| MessageElement::text(text, flag, MessageColor::Text, style);
        let bold = |value: &str| text(value, FontStyle::ChatMediumBold);

        // As in C++, this is when the line is made, not when the reward was redeemed.
        self.builder.append(MessageElement::timestamp(
            self.host.time_of_day(now_ms),
            MessageElementFlags::empty(),
        ));
        let mut summary = Vec::new();
        let redeemed = if reward.is_user_input_required {
            "Redeemed"
        } else {
            let login = &reward.user.login;
            self.builder
                .append(bold(login))
                .set_link(Link::new(LinkType::UserInfo, login.clone()));
            summary.push(login.clone());
            "redeemed"
        };
        self.builder.append(text(redeemed, FontStyle::ChatMedium));
        if reward.id == "CELEBRATION"
            && let Some(emote) = self.host.twitch_emote(&reward.emote_id, &reward.emote_name)
        {
            self.builder
                .append(MessageElement::emote(emote, flag, MessageColor::Text));
        }
        self.builder.append(bold(&reward.title));
        self.builder.append(MessageElement::scaling_image(
            reward.image.clone(),
            MessageElementFlags::CHANNEL_POINT_REWARD_IMAGE,
            String::new(),
        ));
        let cost = reward.cost.to_string();
        self.builder.append(bold(&cost));
        if reward.is_bits {
            self.builder.append(bold("bits"));
        }
        if reward.is_user_input_required {
            self.builder.append(MessageElement::linebreak(flag));
        }

        summary.extend([redeemed.to_owned(), reward.title.clone(), cost]);
        let summary = summary.join(" ");
        let message = self.builder.message_mut();
        message.message_text.clone_from(&summary);
        message.search_text = summary;
        if !reward.user.login.is_empty() {
            message.login_name.clone_from(&reward.user.login);
        }
        message.reward = Some(Arc::new(reward));
    }

    /// The line that shows what the message replies to (`parseThread`).
    fn append_reply_context(&mut self) -> MessageFlags {
        let replied = |text: &str, color| {
            MessageElement::text(
                text,
                MessageElementFlags::REPLIED_MESSAGE,
                color,
                FontStyle::ChatMediumSmall,
            )
        };
        let body = |text: &str, color| {
            MessageElement::single_line_text(
                text,
                MessageElementFlags::REPLIED_MESSAGE | MessageElementFlags::TEXT,
                color,
                FontStyle::ChatMediumSmall,
            )
        };

        if let Some(thread) = &self.reply.thread {
            let message = self.builder.message_mut();
            message.reply_thread = Some(thread.clone());
            message.reply_parent.clone_from(&self.reply.parent);
            let mut flags = MessageFlags::REPLY_MESSAGE;
            if thread.subscribed() {
                flags |= MessageFlags::SUBSCRIBED_THREAD;
            }
            let Some(parent) = self.reply.parent.as_ref().or_else(|| thread.root()) else {
                return flags;
            };

            let view_thread = Link::new(LinkType::ViewThread, thread.root_id());
            let name = self.stylize_username(&parent.login_name, &parent.localized_name);
            let name_color = MessageColor::Custom(parent.username_color.unwrap_or(NO_COLOR));
            let (colon, text_color) = if parent.flags.get().contains(MessageFlags::ACTION) {
                ("", name_color)
            } else {
                (":", MessageColor::Text)
            };
            self.builder.append(MessageElement::reply_curve());
            self.builder
                .append(replied("Replying to", MessageColor::System))
                .set_link(view_thread.clone());
            self.builder
                .append(replied(&format!("@{name}{colon}"), name_color))
                .set_link(Link::new(LinkType::UserInfo, parent.display_name.clone()));
            self.builder
                .append(body(&parent.message_text, text_color))
                .set_link(view_thread);
            return flags;
        }

        // Without the original message, the tags tell the most important.
        if self.tags.get("reply-parent-msg-id").is_some()
            && let Some(name) = self.tags.get("reply-parent-display-name")
            && let Some(text) = self.tags.get("reply-parent-msg-body")
        {
            let color = self.builder.text_color();
            self.builder.append(MessageElement::reply_curve());
            self.builder
                .append(replied("Replying to", MessageColor::System));
            if self.is_blocked_user(self.tags.get_or_empty("reply-parent-user-id")) {
                self.builder.append(body("[Blocked user]", color));
            } else {
                self.builder
                    .append(replied(&format!("@{name}:"), color))
                    .set_link(Link::new(LinkType::UserInfo, name));
                self.builder.append(body(&parse_tag_string(text), color));
            }
        }
        MessageFlags::empty()
    }

    /// The line above a message that says what happened, or the whole message if the user wrote
    /// nothing (`parseMessageTags`).
    fn append_header(&mut self, has_content: bool) -> MessageFlags {
        let (kind, _) = message_type(self.tags);
        let (text, header) = match kind {
            "sub" | "resub" => match subscription_text(self.tags, kind) {
                Some(text) => (text, MessageElementFlags::SUBSCRIPTION_HEADER),
                None => return MessageFlags::empty(),
            },
            "viewermilestone" => (
                parse_tag_string(self.tags.get_or_empty("system-msg")),
                MessageElementFlags::WATCH_STREAK_HEADER,
            ),
            "announcement" => {
                self.append_announcement_header();
                return MessageFlags::empty();
            }
            _ => return MessageFlags::empty(),
        };

        let (header, timestamp) = if has_content {
            (header, header | MessageElementFlags::HEADER_TIMESTAMP)
        } else {
            (MessageElementFlags::empty(), MessageElementFlags::empty())
        };
        let time = self.host.time_of_day(self.builder.message().timestamp_ms);
        self.append_exhaustive(MessageElement::timestamp(time, timestamp));

        let login = self.builder.message().login_name.clone();
        let display_name = match self.tags.get_or_empty("display-name") {
            "" => &login,
            name => name,
        };
        let color = user_color(
            self.host
                .custom_user_color(self.tags.get_or_empty("user-id")),
            parse_color(self.tags.get_or_empty("color")),
            self.room.chatters,
            &login,
        );
        for word in words(&text) {
            if word == display_name {
                let mut mention = MessageElement::mention_with_optional_color(
                    display_name,
                    &login,
                    MessageColor::System,
                    color,
                );
                mention.flags |= header;
                self.append_exhaustive(mention);
            } else {
                self.builder
                    .append_or_emplace_text(
                        word,
                        MessageColor::System,
                        MessageElementFlags::TEXT | header,
                    )
                    .exhaustive_flags = true;
            }
        }

        if has_content {
            self.append_exhaustive(MessageElement::linebreak(header));
            return MessageFlags::empty();
        }
        let message = self.builder.message_mut();
        message.message_text.clone_from(&text);
        message.search_text = text;
        MessageFlags::SYSTEM
    }

    fn append_announcement_header(&mut self) {
        let header = MessageElementFlags::ANNOUNCEMENT_HEADER;
        if let Some(color) = self.tags.get("msg-param-color") {
            self.builder.message_mut().announcement_color = announcement_color(color);
        }
        let time = self.host.time_of_day(self.builder.message().timestamp_ms);
        self.append_exhaustive(MessageElement::timestamp(
            time,
            header | MessageElementFlags::HEADER_TIMESTAMP,
        ));
        self.append_exhaustive(MessageElement::text(
            "Announcement",
            header | MessageElementFlags::TEXT,
            MessageColor::System,
            FontStyle::ChatMediumBold,
        ));
        self.append_exhaustive(MessageElement::linebreak(header));
    }

    /// Adds an element that is only shown if all its flags are wanted.
    fn append_exhaustive(&mut self, element: MessageElement<Img, Set>) {
        self.builder.append(element).exhaustive_flags = true;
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
        let message = self.builder.message_mut();
        message.message_text.clone_from(content);
        message.search_text = search_text;
    }

    fn append_reply_button(&mut self) {
        let (button, link) = match &self.reply.thread {
            Some(thread) => (
                self.host.reply_thread_button(),
                Link::new(LinkType::ViewThread, thread.root_id()),
            ),
            None => (
                self.host.reply_button(),
                Link::new(LinkType::ReplyToMessage, self.builder.message().id.clone()),
            ),
        };
        self.builder
            .append(MessageElement::circular_image(
                button,
                2,
                REPLY_BACKGROUND,
                MessageElementFlags::REPLY_BUTTON,
            ))
            .set_link(link);
    }

    /// The badges of the author. For shared messages, these are first the moderator and VIP
    /// badges from the source channel (`parseAuthorBadges`).
    fn author_badges(&self) -> Vec<TwitchBadge> {
        let badges = parse_badge_tag(self.tags, "badges");
        if !self.is_shared() {
            return badges;
        }
        let mut all = self.source_badges();
        for badge in badges {
            if !all.iter().any(|other| same_badge(other, &badge)) {
                all.push(badge);
            }
        }
        all
    }

    /// The moderator and VIP badges from the source channel (`parseSharedChatBadges`).
    fn source_badges(&self) -> Vec<TwitchBadge> {
        let mut badges = parse_badge_tag(self.tags, "source-badges");
        badges.retain(|badge| matches!(&*badge.key, "moderator" | "vip" | "lead_moderator"));
        badges
    }

    /// Adds the badge of the source channel and the author's badges there, which are taken out
    /// of `badges`.
    fn append_shared_chat_badges(&mut self, badges: &mut Vec<TwitchBadge>) {
        let source_id = self.tags.get_or_empty("source-room-id");
        let user = if source_id.is_empty() {
            TwitchUser::default()
        } else {
            self.host.twitch_user(source_id)
        };
        let source = self.host.open_channel(source_id);
        let name = source.map_or(&*user.display_name, |source| source.name);
        self.builder.append(MessageElement::badge(
            shared_chat_badge(self.host, &user, name),
            MessageElementFlags::BADGE_SHARED_CHANNEL,
            BadgeVariant::Plain,
        ));

        for badge in self.source_badges() {
            let Some(emote) = self.room.host.twitch_badge(&badge) else {
                continue;
            };
            let mut tooltip = emote.tooltip.as_str().to_owned();
            if !name.is_empty() {
                tooltip = format!("{tooltip} ({name})");
            }
            self.builder
                .append(MessageElement::badge(
                    emote,
                    badge.flag,
                    BadgeVariant::Plain,
                ))
                .set_tooltip(tooltip);
            if let Some(index) = badges.iter().position(|other| same_badge(other, &badge)) {
                badges.remove(index);
            }
        }
    }

    fn append_twitch_badges(&mut self) {
        let mut badges = parse_badge_tag(self.tags, "badges");
        if self.is_shared()
            || (self.settings.shared_chat_always_show_badge && self.channel.in_shared_chat)
        {
            self.append_shared_chat_badges(&mut badges);
        }
        let infos = parse_badge_info_tag(self.tags);
        for badge in &badges {
            if let Some(element) = self.badge_element(badge, &infos) {
                self.builder.append(element);
            }
        }
        let author_badges = self.author_badges();
        let message = self.builder.message_mut();
        message.twitch_badges = author_badges;
        message.twitch_badge_infos = infos;
    }

    fn badge_element(
        &self,
        badge: &TwitchBadge,
        infos: &HashMap<String, String>,
    ) -> Option<MessageElement<Img, Set>> {
        let emote = self.room.host.twitch_badge(badge)?;
        let custom = match badge.key.as_str() {
            "moderator" if self.settings.ffz_moderator_badges => self
                .room
                .host
                .ffz_moderator_badge()
                .map(|emote| (emote, BadgeVariant::Mod)),
            "vip" if self.settings.ffz_vip_badges => self
                .room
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
        for badge in self
            .room
            .host
            .provider_badges(self.tags.get_or_empty("user-id"))
        {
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
        let link = if self.is_whisper {
            LinkType::UserWhisper
        } else {
            LinkType::UserInfo
        };
        let link = Link::new(link, message.display_name.clone());

        let localized = &self.builder.message().localized_name;
        let mut text = self.stylize_username(&username, localized);
        if !is_action && !self.is_whisper {
            text.push(':');
        }
        let name = |text: &str, color, style| {
            MessageElement::text(text, MessageElementFlags::USERNAME, color, style)
        };
        let bold = FontStyle::ChatMediumBold;
        self.builder
            .append(name(&text, MessageColor::Custom(color), bold))
            .set_link(link);
        if self.is_whisper {
            let arrow = name("->", MessageColor::System, FontStyle::ChatMedium);
            self.builder.append(arrow);
            let color = self.host.own_color();
            let color = color.map_or(MessageColor::System, MessageColor::Custom);
            let own_name = format!("{}:", self.channel.user_name);
            self.builder.append(name(&own_name, color, bold));
        }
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
        let mut occurrences = parse_twitch_occurrences(self.tags, content, self.message_offset);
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
        if self.append_cheermote(text) {
            return;
        }
        let user_id = self.tags.get_or_empty("user-id");
        if let Some(emote) = self.room.host.emote(text, user_id) {
            self.append_emote(emote);
        } else {
            self.builder.add_word_with_chatters(
                text,
                self.room.chatters,
                self.settings.find_all_usernames,
            );
        }
    }

    /// Adds `word` if it is a cheermote that the message has bits for (`tryAppendCheermote`).
    fn append_cheermote(&mut self, word: &str) -> bool {
        if self.bits_left == 0 {
            return false;
        }
        let cheermotes = self.room.host.cheer_emotes();
        let found = if self.settings.stack_bits {
            // One cheermote stands for all of them.
            let found = cheermotes.find(word);
            if found.is_some() && std::mem::replace(&mut self.bits_stacked, true) {
                return true;
            }
            found.map(|(cheermote, _)| (cheermote, self.bits_left))
        } else {
            cheermotes
                .find_within(word, self.bits_left)
                .inspect(|(_, amount)| self.bits_left -= amount)
        };
        let Some((cheermote, amount)) = found else {
            return false;
        };

        let color = self.builder.text_color();
        for (emote, flag) in [
            (&cheermote.still, MessageElementFlags::BITS_STATIC),
            (&cheermote.animated, MessageElementFlags::BITS_ANIMATED),
        ] {
            self.builder
                .append(MessageElement::emote(emote.clone(), flag, color));
        }
        if let Some(color) = cheermote.color {
            self.builder.append(MessageElement::text(
                &amount.to_string(),
                MessageElementFlags::BITS_AMOUNT,
                MessageColor::Custom(color),
                FontStyle::ChatMedium,
            ));
        }
        true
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

/// The kind of message, and whether it is a copy of one in another channel (`parseMessageType`).
pub(crate) fn message_type(tags: &Tags) -> (&str, bool) {
    match tags.get_or_empty("msg-id") {
        "sharedchatnotice" => (tags.get_or_empty("source-msg-id"), true),
        kind => (kind, false),
    }
}

/// The flags of the kind of message.
pub(crate) fn type_flags(tags: &Tags) -> MessageFlags {
    let (kind, is_mirrored) = message_type(tags);
    let flags = match kind {
        "" => MessageFlags::empty(),
        "highlighted-message" => MessageFlags::REDEEMED_HIGHLIGHT,
        "sub" | "subgift" | "resub" | "submysterygift" => MessageFlags::SUBSCRIPTION,
        "announcement" => MessageFlags::ANNOUNCEMENT,
        "viewermilestone" | "modiversary" => MessageFlags::WATCH_STREAK,
        _ => MessageFlags::UNCATEGORIZED_NOTIFICATION,
    };
    if is_mirrored {
        flags | MessageFlags::SHARED_MESSAGE
    } else {
        flags
    }
}

/// What a subscription says. Twitch's text doesn't tell about months paid in advance.
fn subscription_text(tags: &Tags, kind: &str) -> Option<String> {
    let text = tags.get("system-msg")?;
    let number = |key| tags.get_or_empty(key).parse::<i32>().unwrap_or_default();
    let months = number("msg-param-multimonth-duration");
    if tags.get("msg-param-multimonth-tenure").is_none()
        || number("msg-param-multimonth-tenure") != 0
        || months <= 1
    {
        return Some(parse_tag_string(text));
    }
    let name = tags.get_or_empty("display-name");
    let tier = number("msg-param-sub-plan") / 1000;
    let text = format!("{name} subscribed at Tier {tier} for {months} months in advance");
    let text = if kind == "resub" {
        let total = number("msg-param-cumulative-months");
        format!("{text}, reaching {total} months cumulatively so far!")
    } else {
        text + "!"
    };
    Some(parse_tag_string(&text))
}

fn announcement_color(name: &str) -> AnnouncementColor {
    match name.to_ascii_lowercase().as_str() {
        "blue" => AnnouncementColor::Blue,
        "green" => AnnouncementColor::Green,
        "orange" => AnnouncementColor::Orange,
        "purple" => AnnouncementColor::Purple,
        _ => AnnouncementColor::Primary,
    }
}

fn is_blocked_user<Img, Set>(
    user_id: &str,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
) -> bool {
    settings.hide_blocked_users
        && !user_id.is_empty()
        && host.is_blocked_user(user_id)
        && !settings
            .show_blocked_users
            .shows(channel.is_mod, channel.is_broadcaster)
}

/// Whether the user doesn't want to see a message (`isIgnoredMessage`).
pub(crate) fn is_ignored<Img, Set>(
    user_id: &str,
    content: &str,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
) -> bool {
    is_blocked_user(user_id, channel, settings, host) || is_blocked(host.ignored_phrases(), content)
}

/// Runs the highlights over a finished message (`parseHighlights`).
pub(crate) fn highlight<Img, Set>(
    message: &mut Message<Img, Set>,
    badges: &[TwitchBadge],
    text: &str,
    tags: &Tags,
    channel: &MessageChannel<'_>,
    highlights: &Highlights,
    is_whisper: bool,
) -> HighlightAlert {
    let found = highlights.check(&Line {
        sender: &message.login_name,
        text,
        flags: message.flags.get(),
        is_self: message.login_name == channel.user_name,
        received_whisper: is_whisper,
        badges,
        announcement_color: message.announcement_color,
        subject: Subject {
            channel_live: channel.is_live,
            channel_watching: channel.is_watching,
            ..Subject::of(message)
        },
    });
    let Some(found) = found else {
        return HighlightAlert::default();
    };
    message.flags.insert(MessageFlags::HIGHLIGHTED);
    message.highlight_color = found.color;
    if found.show_in_mentions {
        message.flags.insert(MessageFlags::SHOW_IN_MENTIONS);
    }
    if tags.get("historical").is_some() {
        return HighlightAlert::default();
    }
    HighlightAlert {
        sound: found.sound,
        window_alert: found.alert,
    }
}

/// Removes the `@name ` that Twitch puts before a reply (`stripLeadingReplyMention`). Returns how
/// many characters it had.
fn strip_reply_mention(tags: &Tags, settings: &MessageSettings, content: &mut String) -> usize {
    // Without the line above the message, the mention is needed.
    if !settings.strip_reply_mention || settings.hide_reply_context {
        return 0;
    }
    let Some(name) = tags.get("reply-parent-display-name") else {
        return 0;
    };
    let mention = format!("@{} ", parse_tag_string(name));
    if !content.starts_with(&mention) {
        return 0;
    }
    content.drain(..mention.len());
    mention.chars().count()
}

/// The badge for a message from another channel (`makeSharedChatBadge`).
fn shared_chat_badge<Img, Set>(
    host: &dyn TwitchMessageHost<Img, Set>,
    user: &TwitchUser,
    name: &str,
) -> EmotePtr<Set> {
    let picture = &user.profile_picture_url;
    let images = if picture.is_empty() {
        host.shared_chat_icon()
    } else {
        // Shown like an image of 18 by 18.
        let (begin, end) = picture.split_once("300x300").unwrap_or((picture, ""));
        host.image_set([28_u8, 70, 150].map(|size| ImageUrl {
            url: format!("{begin}{size}x{size}{end}"),
            scale: 18.0 / f64::from(size),
            expected_size: None,
        }))
    };
    let home_page = if picture.is_empty() || user.name.is_empty() {
        "https://link.twitch.tv/SharedChatViewer".to_owned()
    } else {
        format!("https://www.twitch.tv/{}", user.name)
    };
    let mut badge = Emote::new("", images);
    badge.home_page = Url(home_page);
    badge.tooltip = if name.is_empty() {
        "Shared Message".into()
    } else {
        format!("Shared Message from {name}").into()
    };
    Arc::new(badge)
}

/// Whether two badges are the same, whatever slot they take up.
fn same_badge(a: &TwitchBadge, b: &TwitchBadge) -> bool {
    a.key == b.key && a.value == b.value
}

/// When a message was sent (`calculateMessageTime`), in milliseconds since the Unix epoch. The
/// `time` tag of other IRC servers is not read, since Twitch always sends `tmi-sent-ts`.
pub(crate) fn message_time_ms(tags: &Tags, now_ms: i64) -> i64 {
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
    fn subscription_tiers() {
        assert_eq!(subscription_tier("3054"), "Tier 3, ");
        assert_eq!(subscription_tier("1054"), "");
        assert_eq!(subscription_tier("24"), "");
    }
}
