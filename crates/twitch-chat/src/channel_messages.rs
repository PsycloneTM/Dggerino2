// SPDX-License-Identifier: MIT
//! Lines about a channel: live status, emote updates, joins, pins and clips. Ported from
//! `src/messages/MessageBuilder.cpp` and `src/providers/twitch/TwitchChannel.cpp`.

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;
use chat_model::message_builder::MessageBuilder;
use chat_util::format_time::format_time_secs;
use chat_util::helpers::unix_seconds;
use twitch_helix::{ErrorKind, HelixError, MinimalUser, PinnedChatMessage};

use crate::system_messages::{add_text, finish, start, system_text, text_with_action};

const QUIET: MessageFlags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION;
/// Longer texts of pinned messages are cut.
const PIN_LENGTH: usize = 50;

fn text<Img, Set>(text: &str, color: MessageColor) -> MessageElement<Img, Set> {
    let (flags, style) = (MessageElementFlags::TEXT, FontStyle::ChatMedium);
    MessageElement::text(text, flags, color, style)
}

fn channel_mention<Img, Set>(
    name: &str,
    channel: &MinimalUser,
    color: MessageColor,
) -> MessageElement<Img, Set> {
    let (flags, style) = (MessageElementFlags::USERNAME, FontStyle::ChatMedium);
    MessageElement::mention(name, &channel.login, color, color, flags, style)
}

/// The line for a channel that went live. `title` is `None` unless `showTitleInLiveMessage` is on.
/// Lines in the channel itself are system messages, those in `/live` aren't.
pub fn live_message<Img, Set>(
    channel: &MinimalUser,
    title: Option<&str>,
    mode: UsernameDisplayMode,
    in_channel: bool,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, QUIET);
    if !in_channel {
        let flags = &builder.message_mut().flags;
        flags.remove(MessageFlags::SYSTEM | QUIET);
    }
    let name = channel.formatted(mode);
    builder.append(channel_mention(&name, channel, MessageColor::Text));
    let full_text = if let Some(title) = title {
        builder.append(text("is live:", MessageColor::Text));
        builder.append(text(title, MessageColor::Text));
        format!("{name} is live: {title}")
    } else {
        builder.append(text("is live!", MessageColor::Text));
        format!("{name} is live!")
    };
    builder.message_mut().id.clone_from(&channel.id);
    finish(builder, full_text)
}

/// The line for a channel that went offline.
pub fn offline_message<Img, Set>(
    channel: &MinimalUser,
    mode: UsernameDisplayMode,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, QUIET);
    let name = channel.formatted(mode);
    builder.append(channel_mention(&name, channel, MessageColor::System));
    builder.append(system_text("is now offline."));
    builder.message_mut().id.clone_from(&channel.id);
    finish(builder, format!("{name} is now offline."))
}

/// The line for a channel that starts hosting, or whose hosted channel went offline.
pub fn hosting_message<Img, Set>(
    channel: &str,
    is_hosting: bool,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, QUIET);
    let name = |name: &str| {
        let (flags, style) = (MessageElementFlags::USERNAME, FontStyle::ChatMediumBold);
        let mut name = MessageElement::text(name, flags, MessageColor::System, style);
        name.set_link(Link::new(LinkType::UserInfo, channel));
        name
    };
    let full_text = if is_hosting {
        builder.append(system_text("Now hosting"));
        builder.append(name(&format!("{channel}.")));
        format!("Now hosting {channel}.")
    } else {
        builder.append(name(channel));
        builder.append(system_text("has gone offline. Exiting host mode."));
        format!("{channel} has gone offline. Exiting host mode.")
    };
    finish(builder, full_text)
}

/// A list of users by login name and shown name (`makeListOfUsersMessage`).
pub fn user_list_message<Img, Set>(
    prefix: &str,
    users: &[(&str, &str)],
    color_of: impl Fn(&str) -> Option<Rgba>,
    flags: MessageFlags,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, QUIET | flags);
    builder.append(system_text(prefix));
    for (index, (login, name)) in users.iter().enumerate() {
        if index > 0 {
            builder.append(system_text(","));
        }
        let color = color_of(login);
        builder
            .append(MessageElement::mention_with_optional_color(
                name,
                login,
                MessageColor::System,
                color,
            ))
            .set_trailing_space(false);
    }
    let names: Vec<_> = users.iter().map(|(_, name)| *name).collect();
    finish(builder, format!("{prefix}{}", names.join(", ")))
}

/// Shown when the account's login lacks permissions (`makeMissingScopesMessage`).
pub fn missing_scopes_message<Img, Set>(scopes: &str, time: TimeOfDay) -> Message<Img, Set> {
    let warning = format!(
        "Your account is missing the following permission(s): {scopes}. Some features might not \
         work correctly."
    );
    let link = Link::new(LinkType::OpenAccountsPage, "");
    let action = "Consider re-adding your account.";
    text_with_action(&warning, action, link, QUIET, time)
}

/// Shown when somebody without an account sends a message (`showLoginMessage`).
pub fn login_message<Img, Set>(time: TimeOfDay) -> Message<Img, Set> {
    let warning = "You need to log in to send messages. You can link your Twitch account";
    let link = Link::new(LinkType::OpenAccountsPage, "");
    // Like in C++, there is nothing to search or copy.
    let mut message = text_with_action(warning, "in the settings.", link, QUIET, time);
    message.message_text.clear();
    message.search_text.clear();
    message
}

fn shorten(text: &str) -> String {
    match text.char_indices().nth(PIN_LENGTH) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// The line for a message that the user pinned. `text` may be empty if it isn't known.
pub fn pinned_message<Img, Set>(message: &str, id: &str, time: TimeOfDay) -> Message<Img, Set> {
    let mut builder = start(time, QUIET | MessageFlags::MODERATION_ACTION);
    let mut full_text = String::new();
    add_text(&mut builder, &mut full_text, "Pinned");
    let shown = if message.is_empty() {
        add_text(&mut builder, &mut full_text, "message with ID");
        id
    } else {
        message
    };
    let shown = shorten(shown);
    builder
        .append(text(&shown, MessageColor::Text))
        .set_link(Link::new(LinkType::JumpToMessage, id));
    finish(builder, full_text + &shown)
}

/// The line that says which message is pinned (`makeCurrentPinnedMessage`).
pub fn current_pin_message<Img, Set>(
    pin: &PinnedChatMessage,
    channel_name: &str,
    color_of: impl Fn(&str) -> Option<Rgba>,
    now_seconds: i64,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder: MessageBuilder<Img, Set> = start(time, QUIET);
    channel_name.clone_into(&mut builder.message_mut().channel_name);
    let mention = |user: &MinimalUser| {
        MessageElement::mention_with_optional_color(
            &user.display_name,
            &user.login,
            MessageColor::System,
            color_of(&user.login),
        )
    };
    builder.append(mention(&pin.pinned_by));
    let since = |date: &str| unix_seconds(date).map_or(0, |date| now_seconds - date);
    let age = format_time_secs(since(&pin.starts_at), 4);
    let until = match &pin.ends_at {
        Some(end) => format!("({} remaining)", format_time_secs(-since(end), 4)),
        None => "until the stream ends".to_owned(),
    };
    let about = format!("pinned a message {age} ago {until} from");
    builder.append(system_text(&about));
    builder
        .append(mention(&pin.sender))
        .set_trailing_space(false);
    builder.append(system_text(":"));
    let shown = shorten(&pin.text);
    builder
        .append(text(&shown, MessageColor::Text))
        .set_link(Link::new(LinkType::JumpToMessage, pin.message_id.clone()));
    finish(builder, shown)
}

/// The line for a clip that was made.
pub fn clip_message<Img, Set>(id: &str, edit_url: &str, time: TimeOfDay) -> Message<Img, Set> {
    let mut builder = start(time, MessageFlags::empty());
    let copy = Link::new(
        LinkType::CopyToClipboard,
        format!("https://clips.twitch.tv/{id}"),
    );
    builder.append(system_text("Clip created!"));
    builder
        .append(text("Copy link to clipboard", MessageColor::Link))
        .set_link(copy);
    builder.append(system_text("or"));
    builder
        .append(text("edit it in browser.", MessageColor::Link))
        .set_link(Link::new(LinkType::Url, edit_url));
    let full_text = "Clip created! Copy link to clipboard or edit it in browser.";
    finish(builder, full_text.to_owned())
}

/// The line for a clip that couldn't be made.
pub fn clip_error_message<Img, Set>(error: &HelixError, time: TimeOfDay) -> Message<Img, Set> {
    let reason = match error.kind {
        ErrorKind::ClipsUnavailable => {
            format!("clips are temporarily unavailable: {}", error.message)
        }
        ErrorKind::ClipsDisabled => "the streamer has clips disabled in their channel.".to_owned(),
        ErrorKind::ClipsRestricted => "the streamer has restricted clip creation to subscribers, \
             or followers of an unknown duration."
            .to_owned(),
        ErrorKind::ClipsRestrictedCategory => {
            "the streamer has disabled clips while in this category.".to_owned()
        }
        ErrorKind::UserNotAuthenticated => {
            return text_with_action(
                "Failed to create a clip - you need to re-authenticate.",
                "Click here to add your account again.",
                Link::new(LinkType::OpenAccountsPage, ""),
                MessageFlags::empty(),
                time,
            );
        }
        _ => {
            let full_text = format!("Failed to create a clip: {}", error.message);
            let mut builder = start(time, MessageFlags::empty());
            builder.append(system_text(&full_text));
            return finish(builder, full_text);
        }
    };
    let full_text = format!("Failed to create a clip - {reason}");
    let mut builder = start(time, MessageFlags::empty());
    builder.append(system_text(&full_text));
    finish(builder, full_text)
}

/// Text that may start with who did something.
fn by_actor<Img, Set>(
    actor: &str,
    action: String,
    flags: MessageFlags,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, flags | QUIET);
    let full_text = if actor.is_empty() {
        let mut letters = action.chars();
        let first = letters.next().map(|first| first.to_ascii_uppercase());
        let action = first.into_iter().chain(letters).collect::<String>();
        builder.append(system_text(&action));
        action
    } else {
        let (flags, style) = (MessageElementFlags::USERNAME, FontStyle::ChatMedium);
        builder
            .append(MessageElement::text(
                actor,
                flags,
                MessageColor::System,
                style,
            ))
            .set_link(Link::new(LinkType::UserInfo, actor));
        builder.append(system_text(&action));
        format!("{actor} {action}")
    };
    actor.clone_into(&mut builder.message_mut().login_name);
    finish(builder, full_text)
}

/// The line for emotes that were added to or removed from a channel on BetterTTV or 7TV. `actor`
/// is empty if nobody knows who did it.
pub fn emotes_changed_message<Img, Set>(
    is_added: bool,
    platform: &str,
    actor: &str,
    names: &[String],
    time_ms: i64,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let (action, flags) = if is_added {
        ("added", MessageFlags::LIVE_UPDATES_ADD)
    } else {
        ("removed", MessageFlags::LIVE_UPDATES_REMOVE)
    };
    let list = match names {
        [name] => format!("{platform} emote {name}"),
        [names @ .., last] => {
            let count = names.len() + 1;
            format!("{count} {platform} emotes {} and {last}", names.join(", "))
        }
        [] => format!("0 {platform} emotes "),
    };
    let mut message = by_actor(actor, format!("{action} {list}."), flags, time);
    message.timestamp_ms = time_ms;
    message
}

/// The line for an emote with a new name.
pub fn emote_renamed_message<Img, Set>(
    platform: &str,
    actor: &str,
    name: &str,
    old_name: &str,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let action = format!("renamed {platform} emote {old_name} to {name}.");
    by_actor(actor, action, MessageFlags::LIVE_UPDATES_UPDATE, time)
}

/// The line for another emote set in use.
pub fn emote_set_message<Img, Set>(
    platform: &str,
    actor: &str,
    name: &str,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let action = format!("switched the active {platform} Emote Set to \"{name}\".");
    by_actor(actor, action, MessageFlags::LIVE_UPDATES_UPDATE, time)
}

#[cfg(test)]
mod tests {
    use chat_model::element::ElementKind;

    use super::*;

    type Line = Message<(), ()>;

    fn time() -> TimeOfDay {
        TimeOfDay::default()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn emote_lists() {
        let text = |actor, list: &[&str]| {
            let line: Line = emotes_changed_message(true, "7TV", actor, &names(list), 0, time());
            line.message_text.clone()
        };
        assert_eq!(text("", &["a"]), "Added 7TV emote a.");
        assert_eq!(text("mod", &["a", "b"]), "mod added 2 7TV emotes a and b.");
        assert_eq!(text("", &["a", "b", "c"]), "Added 3 7TV emotes a, b and c.");
        let line: Line = emote_renamed_message("BTTV", "", "new", "old", time());
        assert_eq!(line.message_text, "Renamed BTTV emote old to new.");
    }

    #[test]
    fn pins_are_cut() {
        let line: Line = pinned_message("", "id", time());
        assert_eq!(line.message_text, "Pinned message with ID id");
        let line: Line = pinned_message(&"ä".repeat(51), "id", time());
        assert_eq!(line.message_text, format!("Pinned {}…", "ä".repeat(50)));

        let user = |login: &str| MinimalUser {
            id: String::new(),
            login: login.to_owned(),
            display_name: login.to_uppercase(),
        };
        let pin = PinnedChatMessage {
            sender: user("a"),
            pinned_by: user("b"),
            message_id: "id".to_owned(),
            text: "hi".to_owned(),
            starts_at: "2026-01-01T00:00:00Z".to_owned(),
            ends_at: Some("2026-01-01T00:20:00Z".to_owned()),
        };
        let now = unix_seconds("2026-01-01T00:05:00Z").unwrap();
        let line: Line = current_pin_message(&pin, "c", |_| None, now, time());
        assert_eq!(
            match &line.elements[2].kind {
                ElementKind::Text(text) => text.words.join(" "),
                _ => String::new(),
            },
            "pinned a message 5m ago (15m remaining) from"
        );
        assert_eq!(line.message_text, "hi");
    }

    #[test]
    fn user_lists() {
        let users = [("a", "A"), ("b", "B")];
        let color = |login: &str| (login == "a").then_some(Rgba::new(1, 2, 3, 255));
        let line: Line = user_list_message("Mods: ", &users, color, MessageFlags::empty(), time());
        assert_eq!(line.message_text, "Mods: A, B");
        assert_eq!(line.elements.len(), 5);
    }

    /// `NotificationController.StatusMessagesRespectUsernameStyle`, for the lines themselves.
    #[test]
    fn live_lines_follow_the_username_style() {
        use UsernameDisplayMode::{LocalizedName, Username, UsernameAndLocalizedName};

        let check = |line: &Line, name: &str, text: &str| {
            let element = &line.elements[1];
            let shown = match &element.kind {
                ElementKind::Mention { text, .. } => text.words.join(" "),
                _ => String::new(),
            };
            assert_eq!(shown, name);
            let link = element.link();
            assert_eq!(link.kind, LinkType::UserInfo);
            assert_eq!(link.value, "chinese_forsen");
            assert_eq!(element.flags, MessageElementFlags::USERNAME);
            assert_eq!(line.message_text, text);
            assert_eq!(line.search_text, text);
            assert_eq!(line.id, "22484632");
        };
        let same = "cHiNeSe_FoRsEn";
        for (mode, display_name, name) in [
            (Username, "福森", "chinese_forsen"),
            (LocalizedName, "福森", "福森"),
            (UsernameAndLocalizedName, "福森", "chinese_forsen (福森)"),
            (Username, same, same),
            (LocalizedName, same, same),
            (UsernameAndLocalizedName, same, same),
        ] {
            let channel = MinimalUser {
                id: "22484632".to_owned(),
                login: "chinese_forsen".to_owned(),
                display_name: display_name.to_owned(),
            };
            for in_channel in [false, true] {
                let line = live_message(&channel, None, mode, in_channel, time());
                check(&line, name, &format!("{name} is live!"));
                let title = Some("游戏与便便！");
                let line = live_message(&channel, title, mode, in_channel, time());
                check(&line, name, &format!("{name} is live: 游戏与便便！"));
            }
            let line = offline_message(&channel, mode, time());
            check(&line, name, &format!("{name} is now offline."));
        }
    }
}
