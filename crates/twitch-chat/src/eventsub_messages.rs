// SPDX-License-Identifier: MIT
//! The lines for what moderators and AutoMod do. Ported from
//! `src/providers/twitch/eventsub/MessageBuilder.cpp` and `MessageHandlers.cpp`.

use std::collections::BTreeMap;
use std::sync::Arc;

use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;
use chat_model::message_builder::MessageBuilder;
use chat_util::aliases::Url;
use chat_util::format_time::format_time;
use chat_util::helpers::codepoint_slice;
use twitch_eventsub::events::{
    AutomodHold, EventUser, HeldMessageStatus, HoldReason, LowTrustStatus, ModerateAction,
    RoomMode, SuspiciousMessage,
};

use crate::system_messages::{add_text, finish, shorten, start};

/// The components that `formatTime` shows unless told otherwise.
const ALL_COMPONENTS: i32 = 4;
const BLUE: Rgba = Rgba::new(0, 0, 255, 255);
const GREEN: Rgba = Rgba::new(0, 255, 0, 255);
const RED: Rgba = Rgba::new(255, 0, 0, 255);

/// Where and when something happened.
#[derive(Debug, Clone, Copy)]
pub struct EventContext<'a> {
    /// The login name of the channel.
    pub channel: &'a str,
    /// The users seen there.
    pub chatters: &'a ChannelChatters,
    /// In milliseconds since the Unix epoch.
    pub time_ms: i64,
    /// The time of day to show.
    pub time: TimeOfDay,
}

/// A line in the making, and its text.
struct EventLine<'a, Img, Set> {
    builder: MessageBuilder<Img, Set>,
    text: String,
    context: &'a EventContext<'a>,
}

impl<'a, Img, Set> EventLine<'a, Img, Set> {
    fn new(context: &'a EventContext<'a>, flags: MessageFlags) -> Self {
        let mut builder = start(context.time, flags | MessageFlags::EVENT_SUB);
        builder.message_mut().timestamp_ms = context.time_ms;
        Self {
            builder,
            text: String::new(),
            context,
        }
    }

    fn add(&mut self, text: &str) -> &mut MessageElement<Img, Set> {
        add_text(&mut self.builder, &mut self.text, text)
    }

    /// Adds text to the element before, if that is possible.
    fn append(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push(' ');
        self.builder
            .append_or_emplace_text(text, MessageColor::System, MessageElementFlags::TEXT);
    }

    fn add_user(&mut self, user: &EventUser) {
        self.add_user_with_space(user, true);
    }

    fn add_user_with_space(&mut self, user: &EventUser, space: bool) {
        let color = self.context.chatters.user_color(&user.login);
        let system = MessageColor::System;
        let mention =
            MessageElement::mention_with_optional_color(&user.name, &user.login, system, color);
        self.builder.append(mention).set_trailing_space(space);
        self.text.push_str(&user.login);
        if space {
            self.text.push(' ');
        }
    }

    /// Adds a user, and the channel in which it happened if that is another one.
    fn add_user_in(&mut self, user: &EventUser, source: Option<&EventUser>) {
        self.add_user_with_space(user, source.is_some());
        if let Some(source) = source {
            self.add("in");
            self.add_user_with_space(source, false);
        }
    }

    /// Adds `. ` or the reason.
    fn add_reason(&mut self, reason: &str) {
        if reason.is_empty() {
            self.add(".");
        } else {
            self.add(":");
            self.add(reason);
        }
    }

    fn message(&mut self) -> &mut Message<Img, Set> {
        self.builder.message_mut()
    }

    fn finish(self) -> Message<Img, Set> {
        finish(self.builder, self.text)
    }
}

/// `"a", "b", and "c"`
fn quoted_list(terms: &[String]) -> String {
    let mut list = String::new();
    for (i, term) in terms.iter().enumerate() {
        if i > 0 {
            list.push_str(match terms.len() {
                2 => " and ",
                count if i == count - 1 => ", and ",
                _ => ", ",
            });
        }
        list.push_str(&format!("\"{term}\""));
    }
    list
}

/// The line for what a moderator did. `None` for a cleared chat, which has a line of its own.
/// Timeouts and bans have [`MessageFlags::TIMEOUT`], so that they can be stacked.
pub fn moderation_message<Img, Set>(
    context: &EventContext<'_>,
    moderator: &EventUser,
    source: Option<&EventUser>,
    action: &ModerateAction,
    deleted_length_limit: usize,
) -> Option<Message<Img, Set>> {
    let moderation = MessageFlags::MODERATION_ACTION;
    let none = MessageFlags::empty();
    // Like the lines from PubSub.
    let timeout = MessageFlags::PUB_SUB | MessageFlags::TIMEOUT | moderation;
    let (flags, target) = match action {
        ModerateAction::Clear => return None,
        ModerateAction::Ban { user, .. } | ModerateAction::Timeout { user, .. } => {
            (timeout, Some(user))
        }
        ModerateAction::Unban(user) | ModerateAction::Untimeout(user) => {
            (moderation | MessageFlags::UNTIMEOUT, Some(user))
        }
        ModerateAction::Delete { user, .. } => (
            moderation | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION,
            Some(user),
        ),
        ModerateAction::UnbanRequest { user, .. } | ModerateAction::Warn { user, .. } => {
            (moderation, Some(user))
        }
        ModerateAction::Vip(user)
        | ModerateAction::Unvip(user)
        | ModerateAction::Mod(user)
        | ModerateAction::Unmod(user) => (none, Some(user)),
        ModerateAction::AutomodTerms { .. } => (moderation, None),
        ModerateAction::Raid(_) | ModerateAction::Unraid(_) | ModerateAction::Mode { .. } => {
            (none, None)
        }
    };
    let mut line = EventLine::new(context, flags);
    line.message().login_name.clone_from(&moderator.login);
    if let Some(target) = target {
        line.message().timeout_user.clone_from(&target.login);
    }
    if let Some(source) = source.filter(|_| flags.contains(MessageFlags::TIMEOUT)) {
        let message = line.message();
        message.flags.insert(MessageFlags::SHARED_MESSAGE);
        message.channel_name.clone_from(&source.login);
    }

    if let ModerateAction::Timeout {
        user,
        reason,
        expires_at_ms,
    } = action
    {
        let seconds = (expires_at_ms - context.time_ms + 500).div_euclid(1000);
        add_timeout(&mut line, moderator, source, user, seconds, reason);
        return Some(line.finish());
    }

    line.add_user(moderator);
    match action {
        ModerateAction::Clear | ModerateAction::Timeout { .. } => {}
        ModerateAction::Ban { user, reason } => {
            line.add("banned");
            line.add_user_in(user, source);
            line.add_reason(reason);
        }
        ModerateAction::Unban(user) => {
            line.add("unbanned");
            line.add_user_in(user, source);
            line.add(".");
        }
        ModerateAction::Untimeout(user) => {
            line.add("untimedout");
            line.add_user_in(user, source);
            line.add(".");
        }
        ModerateAction::Delete {
            user,
            message_id,
            message,
        } => {
            line.add("deleted message from");
            line.add_user(user);
            if let Some(source) = source {
                line.add("in");
                line.add_user(source);
            }
            line.add("saying:");
            let message = shorten(message, deleted_length_limit);
            line.builder
                .append(MessageElement::text(
                    &message,
                    MessageElementFlags::TEXT,
                    MessageColor::Text,
                    FontStyle::ChatMedium,
                ))
                .set_link(Link::new(LinkType::JumpToMessage, message_id.clone()));
            line.text.push_str(&message);
        }
        ModerateAction::Vip(user) => {
            line.add("has added");
            line.add_user(user);
            line.add("as a VIP of this channel.");
        }
        ModerateAction::Unvip(user) => {
            line.add("has removed");
            line.add_user(user);
            line.add("as a VIP of this channel.");
        }
        ModerateAction::Mod(user) => add_simple(&mut line, "modded", user),
        ModerateAction::Unmod(user) => add_simple(&mut line, "unmodded", user),
        ModerateAction::Raid(user) => add_simple(&mut line, "initiated a raid to", user),
        ModerateAction::Unraid(user) => add_simple(&mut line, "canceled the raid to", user),
        ModerateAction::Mode { mode, on } => add_mode(&mut line, *mode, *on),
        ModerateAction::AutomodTerms { added, list, terms } => {
            let one = terms.len() == 1;
            line.add(if *added { "added" } else { "removed" });
            line.add(&quoted_list(terms));
            line.add("as");
            if one {
                line.add("a");
            }
            line.add(list);
            line.add(if one { "term" } else { "terms" });
            line.add("on AutoMod.");
        }
        ModerateAction::UnbanRequest {
            approved,
            user,
            message,
        } => {
            line.add(if *approved { "approved" } else { "denied" });
            line.append("the unban request from");
            line.add_user_with_space(user, false);
            if message.is_empty() {
                line.add(".");
            } else {
                line.add(":");
                line.append(message);
            }
        }
        ModerateAction::Warn {
            user,
            reason,
            rules,
        } => {
            line.add("has warned");
            line.add_user_with_space(user, false);
            let reasons = std::iter::once(reason).chain(rules);
            let reasons = reasons.filter(|reason| !reason.is_empty());
            let reasons: Vec<_> = reasons.map(String::as_str).collect();
            line.add_reason(&reasons.join(", "));
        }
    }
    Some(line.finish())
}

fn add_simple<Img, Set>(line: &mut EventLine<'_, Img, Set>, what: &str, user: &EventUser) {
    line.add(what);
    line.add_user_with_space(user, false);
    line.add(".");
}

fn add_mode<Img, Set>(line: &mut EventLine<'_, Img, Set>, mode: RoomMode, on: bool) {
    let (name, duration) = match mode {
        RoomMode::Followers(minutes) => (
            "followers-only",
            (minutes > 0).then(|| format!("({minutes} minutes)")),
        ),
        RoomMode::Slow(seconds) => ("slow", Some(format!("({seconds} seconds)"))),
        RoomMode::EmoteOnly => ("emote-only", None),
        RoomMode::Subscribers => ("subscribers-only", None),
        RoomMode::UniqueChat => ("unique-chat", None),
    };
    line.add("turned");
    line.add(if on { "on" } else { "off" });
    line.add(name);
    line.add("mode.");
    if let Some(duration) = duration.filter(|_| on) {
        line.add(&duration);
    }
}

fn add_timeout<Img, Set>(
    line: &mut EventLine<'_, Img, Set>,
    moderator: &EventUser,
    source: Option<&EventUser>,
    user: &EventUser,
    seconds: i64,
    reason: &str,
) {
    // Stacked timeouts have links instead of mentions, so this one does too.
    let link = |user: &EventUser| Link::new(LinkType::UserInfo, user.login.clone());
    line.add(&moderator.login).set_link(link(moderator));
    line.add("timed out");
    line.add(&user.login).set_link(link(user));
    line.add("for");
    let duration = format_time(seconds.try_into().unwrap_or(i32::MAX), ALL_COMPONENTS);
    line.add(&duration).set_trailing_space(source.is_some());
    if let Some(source) = source {
        line.add("in");
        line.add(&source.login)
            .set_link(link(source))
            .set_trailing_space(false);
    }
    line.text.pop();
    line.add_reason(reason);
}

/// The line for a change of how a suspicious user is treated (`makeSuspiciousUserUpdate`).
pub fn suspicious_update_message<Img, Set>(
    context: &EventContext<'_>,
    moderator: &EventUser,
    user: &EventUser,
    status: LowTrustStatus,
) -> Message<Img, Set> {
    let flags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION | MessageFlags::MODERATION_ACTION;
    let mut line = EventLine::new(context, flags);
    line.message().login_name.clone_from(&moderator.login);
    line.add_user(moderator);
    let (verb, rest) = match status {
        LowTrustStatus::None => ("removed", "from the suspicious user list."),
        LowTrustStatus::Monitored => ("added", "as a monitored suspicious chatter."),
        LowTrustStatus::Restricted => ("added", "as a restricted suspicious chatter."),
    };
    line.add(verb);
    line.add_user(user);
    line.add(rest);
    line.finish()
}

/// The badge of AutoMod (`makeAutoModBadge`).
pub fn automod_badge<Set>(images: Set) -> EmotePtr<Set> {
    let mut badge = Emote::new("", images);
    badge.tooltip = "AutoMod".into();
    badge.home_page = Url("https://dashboard.twitch.tv/settings/moderation/automod".to_owned());
    Arc::new(badge)
}

fn styled<Img, Set>(text: &str, color: MessageColor, style: FontStyle) -> MessageElement<Img, Set> {
    MessageElement::text(text, MessageElementFlags::TEXT, color, style)
}

/// A message that begins with AutoMod's badge and `prefix`.
fn automod_line<Img, Set>(
    context: &EventContext<'_>,
    badge: EmotePtr<Set>,
    prefix: &str,
    flags: MessageFlags,
) -> MessageBuilder<Img, Set> {
    let mut builder = MessageBuilder::new();
    let message = builder.message_mut();
    message.channel_name = context.channel.to_owned();
    message.timestamp_ms = context.time_ms;
    message
        .flags
        .insert(flags | MessageFlags::EVENT_SUB | MessageFlags::PUB_SUB);
    builder.append(MessageElement::badge(
        badge,
        MessageElementFlags::BADGE_CHANNEL_AUTHORITY,
        BadgeVariant::Plain,
    ));
    let blue = MessageColor::Custom(BLUE);
    builder.append(styled(prefix, blue, FontStyle::ChatMediumBold));
    builder
}

/// Adds the second line: the channel, the time, the moderation buttons, and the message.
fn add_held_message<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    context: &EventContext<'_>,
    display_name: &str,
    login: &str,
    text: &str,
) {
    builder.append(MessageElement::linebreak(MessageElementFlags::TEXT));
    builder
        .append(MessageElement::text(
            &format!("#{}", context.channel),
            MessageElementFlags::CHANNEL_NAME,
            MessageColor::System,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(LinkType::JumpToChannel, context.channel));
    let no_flags = MessageElementFlags::empty();
    builder.append(MessageElement::timestamp(context.time, no_flags));
    builder.append(MessageElement::twitch_moderation());
    builder.append(MessageElement::mention_with_optional_color(
        &format!("{display_name}:"),
        login,
        MessageColor::Text,
        context.chatters.user_color(login),
    ));
    builder.append(styled(text, MessageColor::Text, FontStyle::ChatMedium));
}

/// Why AutoMod holds a message (`stringifyAutomodReason`).
fn hold_reason(reason: &HoldReason, text: &str, hide_terms: bool) -> String {
    let terms = match reason {
        HoldReason::Automod { category, level } => return format!("{category} level {level}"),
        HoldReason::Other(reason) => return reason.replace('_', " "),
        HoldReason::BlockedTerms(terms) => terms,
    };
    let mut found = BTreeMap::new();
    for &(first, last) in terms {
        let (Ok(begin), Ok(end)) = (isize::try_from(first), isize::try_from(last)) else {
            continue;
        };
        let term = codepoint_slice(text, begin, end.saturating_add(1));
        // Terms are empty if the blocked term is an emote, which is a bug of Twitch.
        if !term.is_empty() {
            found.entry(term.to_lowercase()).or_insert(term);
        }
    }
    let mut reason = match found.len() {
        0 => return "blocked term usage".to_owned(),
        1 => "matches 1 blocked term".to_owned(),
        count => format!("matches {count} blocked terms"),
    };
    if !hide_terms {
        let found: Vec<_> = found.into_values().collect();
        reason.push_str(&format!(" \"{}\"", found.join("\", \"")));
    }
    reason
}

/// The message that AutoMod holds, with buttons to allow or deny it (`makeAutomodHoldMessage`).
/// `hide_terms` keeps blocked terms off the screen.
pub fn automod_hold_message<Img, Set>(
    context: &EventContext<'_>,
    held: &AutomodHold,
    badge: EmotePtr<Set>,
    display_mode: UsernameDisplayMode,
    hide_terms: bool,
) -> Message<Img, Set> {
    let mut flags = MessageFlags::MODERATION_ACTION
        | MessageFlags::AUTO_MOD
        | MessageFlags::AUTO_MOD_OFFENDING_MESSAGE_HEADER
        | MessageFlags::AUTO_MOD_OFFENDING_MESSAGE;
    if matches!(held.reason, HoldReason::BlockedTerms(_)) {
        flags |= MessageFlags::AUTO_MOD_BLOCKED_TERM;
    }
    let mut builder = automod_line(context, badge, "AutoMod:", flags);
    let login = &held.user.login;
    let message = builder.message_mut();
    message.id = automod_id(&held.message_id);
    message.login_name.clone_from(login);

    let reason = hold_reason(&held.reason, &held.text, hide_terms);
    let header = format!("Held a message for reason: {reason}. Allow will post it in chat. ");
    builder.append(styled(&header, MessageColor::Text, FontStyle::ChatMedium));
    for (label, color, action) in [
        ("Allow", GREEN, LinkType::AutoModAllow),
        (" Deny", RED, LinkType::AutoModDeny),
    ] {
        let color = MessageColor::Custom(color);
        builder
            .append(styled(label, color, FontStyle::ChatMediumBold))
            .set_link(Link::new(action, held.message_id.clone()));
    }

    let name = &held.user.name;
    let is_localized = name.to_lowercase() != login.to_lowercase();
    let display_name = match display_mode {
        UsernameDisplayMode::Username if is_localized => login.clone(),
        UsernameDisplayMode::UsernameAndLocalizedName if is_localized => {
            format!("{login}({name})")
        }
        _ => name.clone(),
    };
    add_held_message(&mut builder, context, &display_name, login, &held.text);
    let text = format!("AutoMod: {header}Allow Deny {display_name}: {}", held.text);
    finish(builder, text)
}

/// The ID of the line about a held message.
pub fn automod_id(message_id: &str) -> String {
    format!("automod_{message_id}")
}

/// A message of a suspicious user (`makeSuspiciousUserMessage`).
pub fn suspicious_message<Img, Set>(
    context: &EventContext<'_>,
    suspicious: &SuspiciousMessage,
    badge: EmotePtr<Set>,
) -> Message<Img, Set> {
    let prefix = "Suspicious User:";
    let (mut header, flag) = if suspicious.status == LowTrustStatus::Restricted {
        ("Restricted".to_owned(), MessageFlags::RESTRICTED_MESSAGE)
    } else {
        ("Monitored".to_owned(), MessageFlags::MONITORED_MESSAGE)
    };
    if let Some(likely) = suspicious.ban_evasion {
        let evader = if likely { "likely" } else { "possible" };
        header.push_str(&format!(". Detected as {evader} ban evader"));
    }
    if let Some(channels) = suspicious.shared_bans {
        header.push_str(&format!(". Banned in {channels} shared channels"));
    }
    let flags = MessageFlags::LOW_TRUST_USERS | flag;
    let mut builder = automod_line(context, badge, prefix, flags);
    builder.append(styled(&header, MessageColor::Text, FontStyle::ChatMedium));
    let EventUser { login, name } = &suspicious.user;
    builder.message_mut().login_name.clone_from(login);
    add_held_message(&mut builder, context, name, login, &suspicious.text);
    let text = format!("{prefix} {header} {name}: {}", suspicious.text);
    finish(builder, text)
}

/// Tells the user that AutoMod holds their message, or with a `status` what the moderators decided
/// (`makeUserMessageHeldMessage` and `makeUserMessageUpdateMessage`).
pub fn own_message_message<Img, Set>(
    context: &EventContext<'_>,
    message_id: &str,
    status: Option<HeldMessageStatus>,
    badge: EmotePtr<Set>,
) -> Message<Img, Set> {
    let mut builder = automod_line(context, badge, "AutoMod:", MessageFlags::AUTO_MOD);
    let message = builder.message_mut();
    message.id = automod_id(message_id);
    message.login_name = "automod".to_owned();
    let text = match status {
        None => "Hey! Your message is being checked by mods and has not been sent.",
        Some(HeldMessageStatus::Approved) => "Mods have accepted your message.",
        Some(HeldMessageStatus::Denied) => "Mods have denied your message.",
        Some(HeldMessageStatus::Invalid) => "Your message was lost in the void.",
    };
    builder.append(styled(text, MessageColor::Text, FontStyle::ChatMedium));
    finish(builder, format!("AutoMod: {text}"))
}
