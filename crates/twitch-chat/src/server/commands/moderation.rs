// SPDX-License-Identifier: MIT
//! Commands for moderators.

use std::sync::Arc;

use chat_model::flags::MessageFlags;
use chat_model::message_sink::MessageContext;
use chat_rules::channel_action::{
    CommandContext, HelixUser, IncompleteHelixUser, parse_channel_action,
};
use chat_util::format_time::format_time;
use chat_util::helpers::{localize_number, now_ms, parse_duration_to_seconds};
use twitch_helix::{ErrorKind, Helix, HelixError};

use super::{Call, Line, Place, TwitchServer, only_in_twitch, reason};
use crate::channel_messages::user_list_message;
use crate::names::strip_channel_name;

/// More chatters aren't listed.
const MAX_LISTED: usize = 5000;
const MAX_MODERATORS: usize = 500;

/// What to do with a user.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Measure {
    Ban(String),
    Timeout(u32, String),
    Warn(String),
    Unban,
}

const BAN_USAGE: &str = "Usage: \"/ban [options...] <username> [reason]\" - Permanently prevent a \
    user from chatting via their username. Reason is optional and will be shown to the target \
    user and other moderators. Options: --channel <channel> to override which channel the ban \
    takes place in (can be specified multiple times).";
const TIMEOUT_USAGE: &str = "Usage: \"/timeout [options...] <username> [duration][time unit] \
    [reason]\" - Temporarily prevent a user from chatting. Duration (optional, default=10 \
    minutes) must be a positive integer; time unit (optional, default=s) must be one of s, m, h, \
    d, w; maximum duration is 2 weeks. Combinations like 1d2h are also allowed. Reason is \
    optional and will be shown to the target user and other moderators. Use \"/untimeout\" to \
    remove a timeout. Options: --channel <channel> to override which channel the timeout takes \
    place in (can be specified multiple times).";
const WARN_USAGE: &str = "Usage: \"/warn [options...] <username> <reason>\" - Warn a user via \
    their username. Reason is required and will be shown to the target user and other \
    moderators. Options: --channel <channel> to override which channel the warn takes place in \
    (can be specified multiple times).";
const BAN_ID_USAGE: &str = "Usage: \"/banid <userID> [reason]\" - Permanently prevent a user from \
    chatting via their user ID. Reason is optional and will be shown to the target user and \
    other moderators.";

impl Measure {
    /// Takes the measure. Returns the line for an error. Twitch tells of success in the chat.
    async fn take(
        &self,
        helix: &Helix,
        channel_id: &str,
        moderator_id: &str,
        target_id: &str,
        name: &str,
    ) -> Option<String> {
        let (channel, moderator, target) = (channel_id, moderator_id, target_id);
        let done = match self {
            Self::Ban(reason) => {
                let ban = helix.ban_user(channel, moderator, target, None, reason);
                ban.await
            }
            Self::Timeout(duration, reason) => {
                let ban = helix.ban_user(channel, moderator, target, Some(*duration), reason);
                ban.await
            }
            Self::Warn(reason) => helix.warn_user(channel, moderator, target, reason).await,
            Self::Unban => helix.unban_user(channel, moderator, target).await,
        };
        let error = done.err()?;
        let (verb, operation) = match self {
            Self::Ban(_) => ("ban", "ban"),
            Self::Timeout(..) => ("timeout", "ban"),
            Self::Warn(_) => ("warn", "warn"),
            Self::Unban => ("unban", "ban"),
        };
        let reason = match error.kind {
            ErrorKind::ConflictingOperation => format!(
                "There was a conflicting {operation} operation on this user. Please try again."
            ),
            ErrorKind::TargetNotBanned => {
                return Some(format!("{name} is not banned from this channel."));
            }
            ErrorKind::TargetBanned => format!("{name} is already banned in this channel."),
            ErrorKind::CannotBanUser | ErrorKind::CannotWarnUser => {
                format!("You cannot {verb} {name}.")
            }
            _ => reason(&error).to_owned(),
        };
        Some(format!("Failed to {verb} user - {reason}"))
    }
}

/// The two numbers of a text such as `must be between 3 through 120`.
fn range_in(text: &str) -> Option<(i32, i32)> {
    text.match_indices(" through ").find_map(|(at, separator)| {
        let (before, after) = (&text[..at], &text[at + separator.len()..]);
        let is_no_digit = |c: char| !c.is_ascii_digit();
        let from = before.rsplit(is_no_digit).next()?;
        let to = after.split(is_no_digit).next()?;
        Some((from.parse().ok()?, to.parse().ok()?))
    })
}

/// The line for a mode that could not be changed. `unit` is how many seconds Twitch's unit has.
fn mode_error(error: &HelixError, unit: i32) -> String {
    let time = |value: i32| match value {
        0 => "0s".to_owned(),
        value => format_time(value.saturating_mul(unit), 4),
    };
    let reason = match error.kind {
        ErrorKind::Forwarded => return error.message.clone(),
        ErrorKind::Forbidden => "You don't have permission to perform that action.".to_owned(),
        ErrorKind::OutOfRange => match range_in(&error.message) {
            Some((from, to)) => format!(
                "The duration is out of the valid range: {} through {}.",
                time(from),
                time(to)
            ),
            None => error.message.clone(),
        },
        _ => reason(error).to_owned(),
    };
    format!("Failed to update - {reason}")
}

/// A mode of the chat.
#[derive(Debug, Clone, Copy)]
enum Mode {
    EmoteOnly(bool),
    Subscribers(bool),
    Slow(Option<u32>),
    Followers(Option<u32>),
    UniqueChat(bool),
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    // ---- bans and warnings ----

    pub(super) fn moderate(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let usage = match name {
            "/ban" => BAN_USAGE.to_owned(),
            "/timeout" => TIMEOUT_USAGE.to_owned(),
            "/warn" => WARN_USAGE.to_owned(),
            _ => format!(
                "Usage: \"{name} <username> - Removes a ban on a user. Options: --channel \
                 <channel> to override which channel the unban takes place in (can be specified \
                 multiple times)."
            ),
        };
        let words = std::iter::once(&name).chain(args);
        let mut context = CommandContext {
            words: words.map(|word| (*word).to_owned()).collect(),
            // Only whether there is one matters.
            channel: name.to_owned(),
            ..CommandContext::default()
        };
        if let Place::Twitch(channel) = place {
            channel.name().clone_into(&mut context.twitch_channel);
            context.twitch_channel_id = channel.room_id();
            context.twitch_channel_display_name = channel.display_name();
        }
        let is_unban = matches!(name, "/unban" | "/untimeout");
        let actions = parse_channel_action(&context, name, &usage, name == "/timeout", !is_unban);
        let actions = match actions {
            Ok(actions) => actions,
            Err(error) => return place.say(&error),
        };
        let user = self.user();
        if user.is_anonymous() {
            let verb = if is_unban { "unban" } else { &name[1..] };
            return place.say(&format!("You must be logged in to {verb} someone!"));
        }
        // As in C++, `/unban` calls it so too.
        let verb = if is_unban { "timeout" } else { &name[1..] };
        for action in actions {
            let measure = match name {
                "/ban" => Measure::Ban(action.reason),
                "/timeout" => {
                    let duration = u32::try_from(action.duration).unwrap_or_default();
                    Measure::Timeout(duration, action.reason)
                }
                "/warn" if action.reason.is_empty() => {
                    return place.say("Failed to warn, you must specify a reason");
                }
                "/warn" => Measure::Warn(action.reason),
                _ => Measure::Unban,
            };
            let (user, verb) = (user.clone(), verb.to_owned());
            let (mut channel, mut target) = (action.channel, action.target);
            self.answer(place.clone(), move |server| async move {
                let helix = &server.helix;
                if let Err(problem) = complete_users(helix, &mut channel, &mut target).await {
                    return Some(format!("Failed to {verb}, bad {problem}").into());
                }
                let name = match target.display_name.as_str() {
                    "" => &target.id,
                    name => name,
                };
                let taken = measure.take(helix, &channel.id, &user.user_id, &target.id, name);
                taken.await.map(Line::from)
            });
        }
    }

    pub(super) fn ban_id(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/banid")) else {
            return;
        };
        let [target, reason @ ..] = args else {
            return place.say(BAN_ID_USAGE);
        };
        let Some(call) = self.call(channel, "You must be logged in to ban someone!") else {
            return;
        };
        let (target, measure) = ((*target).to_owned(), Measure::Ban(reason.join(" ")));
        self.answer(place.clone(), move |server| async move {
            let (room_id, user_id) = (&call.room_id, &call.user.user_id);
            let taken = measure.take(&server.helix, room_id, user_id, &target, &target);
            taken.await.map(Line::from)
        });
    }

    /// `/monitor`, `/restrict` and the commands that undo them. Events tell of success.
    pub(super) fn change_treatment(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let refusal = format!("The {name} command only works in Twitch channels");
        let Some(channel) = self.twitch(place, &refusal) else {
            return;
        };
        let Some(target) = args.first() else {
            let effect = match name {
                "/monitor" => "Mark a user as monitored.",
                "/restrict" => "Mark a user as restricted.",
                _ => "Remove a user from suspicious treatment.",
            };
            return place.say(&format!("Usage: \"{name} <username>\" - {effect}"));
        };
        let refusal = format!("You must be logged in to {name} someone!");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        let name = name.to_owned();
        let unknown = format!("Failed to query user to {name}");
        let target = strip_channel_name(target);
        self.answer_about(
            place.clone(),
            target,
            unknown,
            move |server, user| async move {
                let (helix, room_id) = (&server.helix, &call.room_id);
                let user_id = &call.user.user_id;
                let changed = match name.as_str() {
                    "/monitor" | "/restrict" => {
                        let is_restricted = name == "/restrict";
                        let add =
                            helix.add_suspicious_user(room_id, user_id, &user.id, is_restricted);
                        add.await
                    }
                    _ => {
                        let remove = helix.remove_suspicious_user(room_id, user_id, &user.id);
                        remove.await
                    }
                };
                let error = changed.err()?;
                Some(format!("Failed to {name} user - {error}").into())
            },
        );
    }

    // ---- modes ----

    pub(super) fn change_chat_mode(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let user = self.user();
        if user.is_anonymous() {
            return place.say("You must be logged in to update chat settings!");
        }
        let name = match name {
            "/r9kbeta" => "/uniquechat",
            "/r9kbetaoff" => "/uniquechatoff",
            name => name,
        };
        let Some(channel) = self.twitch(place, &only_in_twitch(name)) else {
            return;
        };
        let modes = channel.room_modes();
        let is_on = !name.ends_with("off");
        // Whether nothing changes, and what to say then.
        let (mode, is_so, state) = match name {
            "/emoteonly" | "/emoteonlyoff" => (
                Mode::EmoteOnly(is_on),
                modes.emote_only == is_on,
                "emote-only mode.".to_owned(),
            ),
            "/subscribers" | "/subscribersoff" => (
                Mode::Subscribers(is_on),
                modes.subscribers_only == is_on,
                "subscribers-only mode.".to_owned(),
            ),
            "/uniquechat" | "/uniquechatoff" => (
                Mode::UniqueChat(is_on),
                modes.r9k == is_on,
                "unique-chat mode.".to_owned(),
            ),
            "/slow" => {
                let seconds = args.first().map_or(Some(30), |text| text.parse().ok());
                let Some(seconds) = seconds.filter(|seconds: &i32| *seconds > 0) else {
                    return place.say(
                        "Usage: \"/slow [duration]\" - Enables slow mode (limit how often users \
                         may send messages). Duration (optional, default=30) must be a positive \
                         number of seconds. Use \"slowoff\" to disable.",
                    );
                };
                (
                    Mode::Slow(Some(seconds.unsigned_abs())),
                    modes.slow_mode == seconds,
                    format!("{seconds}-second slow mode."),
                )
            }
            "/slowoff" => (
                Mode::Slow(None),
                modes.slow_mode <= 0,
                "slow mode.".to_owned(),
            ),
            "/followers" => {
                let seconds = match args {
                    [] => 0,
                    args => parse_duration_to_seconds(&args.join(" "), 60),
                };
                if seconds < 0 {
                    return place.say(
                        "Usage: \"/followers [duration]\" - Enables followers-only mode (only \
                         users who have followed for 'duration' may chat). Examples: \"30m\", \
                         \"1 week\", \"5 days 12 hours\". Must be less than 3 months.",
                    );
                }
                let minutes = i32::try_from(seconds / 60).unwrap_or(i32::MAX);
                let time = format_time(minutes.saturating_mul(60), 4);
                (
                    Mode::Followers(Some(minutes.unsigned_abs())),
                    modes.follower_only == minutes,
                    format!("{time} followers-only mode."),
                )
            }
            _ => (
                Mode::Followers(None),
                modes.follower_only < 0,
                // C++ has a space at the end.
                "followers-only mode. ".to_owned(),
            ),
        };
        if is_so {
            let is_in = if is_on { "already" } else { "not" };
            return place.say(&format!("This room is {is_in} in {state}"));
        }
        let room_id = channel.room_id();
        self.answer(place.clone(), move |server| async move {
            let (helix, user_id) = (&server.helix, &user.user_id);
            let changed = match mode {
                Mode::EmoteOnly(on) => helix.update_emote_mode(&room_id, user_id, on).await,
                Mode::Subscribers(on) => helix.update_subscriber_mode(&room_id, user_id, on).await,
                Mode::UniqueChat(on) => helix.update_unique_chat_mode(&room_id, user_id, on).await,
                Mode::Slow(seconds) => helix.update_slow_mode(&room_id, user_id, seconds).await,
                Mode::Followers(minutes) => {
                    helix.update_follower_mode(&room_id, user_id, minutes).await
                }
            };
            let unit = if matches!(mode, Mode::Followers(Some(_))) {
                60
            } else {
                1
            };
            // Twitch tells of success in the chat.
            Some(mode_error(&changed.err()?, unit).into())
        });
    }

    pub(super) fn update_shield_mode(&self, place: &Place<Img, Set>, name: &str) {
        let Some(channel) = self.twitch(place, &only_in_twitch(name)) else {
            return;
        };
        let refusal = format!("You must be logged in to use the {name} command.");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        let is_on = name == "/shield";
        self.answer(place.clone(), move |server| async move {
            let (room_id, user_id) = (&call.room_id, &call.user.user_id);
            let updated = server.helix.update_shield_mode(room_id, user_id, is_on);
            let error = match updated.await {
                Ok(status) if status.is_active => {
                    return Some("Shield mode was activated.".to_owned().into());
                }
                Ok(_) => return Some("Shield mode was deactivated.".to_owned().into()),
                Err(error) => error,
            };
            let reason = match error.kind {
                ErrorKind::MissingPermission => {
                    "You must be a moderator of the channel.".to_owned()
                }
                ErrorKind::UserMissingScope | ErrorKind::Forwarded => reason(&error).to_owned(),
                _ => format!("An unknown error has occurred ({error})."),
            };
            Some(format!("Failed to update shield mode - {reason}").into())
        });
    }

    // ---- roles ----

    /// `/mod`, `/unmod`, `/vip` and `/unvip`.
    pub(super) fn change_role(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch(name)) else {
            return;
        };
        let Some(target) = args.first() else {
            return place.say(match name {
                "/vip" => {
                    "Usage: \"/vip <username>\" - Grant VIP status to a user. Use \"/vips\" to \
                     list the VIPs of this channel."
                }
                "/unvip" => {
                    "Usage: \"/unvip <username>\" - Revoke VIP status from a user. Use \"/vips\" \
                     to list the VIPs of this channel."
                }
                "/mod" => {
                    "Usage: \"/mod <username>\" - Grant moderator status to a user. Use \"/mods\" \
                     to list the moderators of this channel."
                }
                _ => {
                    "Usage: \"/unmod <username>\" - Revoke moderator status from a user. Use \
                     \"/mods\" to list the moderators of this channel."
                }
            });
        };
        let verb = match name {
            "/vip" => "VIP",
            "/unvip" => "UnVIP",
            name => &name[1..],
        };
        let refusal = format!("You must be logged in to {verb} someone!");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        let name = name.to_owned();
        let target = strip_channel_name(target);
        // The same as what IRC says.
        let unknown = format!("Invalid username: {target}");
        self.answer_about(
            place.clone(),
            target,
            unknown,
            move |server, user| async move {
                let (helix, room_id) = (&server.helix, &call.room_id);
                let changed = match name.as_str() {
                    "/vip" => helix.add_channel_vip(room_id, &user.id).await,
                    "/unvip" => helix.remove_channel_vip(room_id, &user.id).await,
                    "/mod" => helix.add_channel_moderator(room_id, &user.id).await,
                    _ => helix.remove_channel_moderator(room_id, &user.id).await,
                };
                let shown = &user.display_name;
                let Err(error) = changed else {
                    let (verb, role) = match name.as_str() {
                        "/vip" => ("added", "a VIP"),
                        "/unvip" => ("removed", "a VIP"),
                        "/mod" => ("added", "a moderator"),
                        _ => ("removed", "a moderator"),
                    };
                    return Some(Line {
                        text: format!("You have {verb} {shown} as {role} of this channel."),
                        about: user.login,
                    });
                };
                let what = match name.as_str() {
                    "/vip" => "add VIP",
                    "/unvip" => "remove VIP",
                    "/mod" => "add channel moderator",
                    _ => "remove channel moderator",
                };
                let reason = match error.kind {
                    // Twitch's words are enough for these.
                    ErrorKind::Forwarded if name.ends_with("vip") => {
                        return Some(error.message.into());
                    }
                    ErrorKind::TargetAlreadyModded => {
                        let line = format!("{shown} is already a moderator of this channel.");
                        return Some(line.into());
                    }
                    ErrorKind::TargetIsVip => {
                        format!(
                            "{shown} is currently a VIP, \"/unvip\" them and retry this command."
                        )
                    }
                    ErrorKind::TargetNotModded => {
                        format!("{shown} is not a moderator of this channel.")
                    }
                    _ => reason(&error).to_owned(),
                };
                Some(format!("Failed to {what} - {reason}").into())
            },
        );
    }

    pub(super) fn list_moderators(&self, place: &Place<Img, Set>) {
        let refusal = "The /mods command only works in Twitch Channels.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let call = self.call_or_anonymous(channel);
        self.answer(place.clone(), |server| async move {
            let moderators = server.helix.get_moderators(&call.room_id, MAX_MODERATORS);
            let moderators = match moderators.await {
                Ok(moderators) => moderators,
                Err(error) => {
                    let reason = match error.kind {
                        ErrorKind::UserNotAuthorized => {
                            "Due to Twitch restrictions, this command can only be used by the \
                             broadcaster. To see the list of mods you must use the Twitch website."
                        }
                        _ => reason(&error),
                    };
                    return Some(format!("Failed to get moderators - {reason}").into());
                }
            };
            if moderators.is_empty() {
                let line = "This channel does not have any moderators.";
                return Some(line.to_owned().into());
            }
            let users = moderators.iter();
            let users = users.map(|user| (&*user.user_login, &*user.user_name));
            let prefix = "The moderators of this channel are";
            server.show_users(&call, prefix, &users.collect::<Vec<_>>());
            None
        });
    }

    pub(super) fn list_vips(&self, place: &Place<Img, Set>) {
        const RESTRICTED: &str = "Due to Twitch restrictions, this command can only be used by \
            the broadcaster. To see the list of VIPs you must use the Twitch website.";
        let Some(channel) = self.twitch(place, &only_in_twitch("/vips")) else {
            return;
        };
        let Some(call) = self.call(channel, RESTRICTED) else {
            return;
        };
        self.answer(place.clone(), |server| async move {
            let vips = match server.helix.get_channel_vips(&call.room_id).await {
                Ok(vips) => vips,
                Err(error) => {
                    let reason = match error.kind {
                        ErrorKind::UserNotBroadcaster => RESTRICTED,
                        _ => reason(&error),
                    };
                    return Some(format!("Failed to list VIPs - {reason}").into());
                }
            };
            if vips.is_empty() {
                let line = "This channel does not have any VIPs.";
                return Some(line.to_owned().into());
            }
            let users = vips
                .iter()
                .map(|user| (&*user.user_login, &*user.user_name));
            let prefix = "The VIPs of this channel are";
            server.show_users(&call, prefix, &users.collect::<Vec<_>>());
            None
        });
    }

    /// `/chatters` and `/test-chatters`, which lists them.
    pub(super) fn show_chatters(&self, place: &Place<Img, Set>, name: &str) {
        let refusal = format!("The {name} command only works in Twitch Channels.");
        let Some(channel) = self.twitch(place, &refusal) else {
            return;
        };
        let call = self.call_or_anonymous(channel);
        let max = if name == "/chatters" { 1 } else { MAX_LISTED };
        self.answer(place.clone(), move |server| async move {
            let (room_id, user_id) = (&call.room_id, &call.user.user_id);
            let chatters = match server.helix.get_chatters(room_id, user_id, max).await {
                Ok(chatters) => chatters,
                Err(error) => {
                    let reason = match error.kind {
                        ErrorKind::UserNotAuthorized => {
                            "You must have moderator permissions to use this command."
                        }
                        _ => reason(&error),
                    };
                    return Some(format!("Failed to get chatter count - {reason}").into());
                }
            };
            let total = chatters.total;
            if max == 1 {
                return Some(format!("Chatter count: {}.", localize_number(total)).into());
            }
            let prefix = if usize::try_from(total).is_ok_and(|total| total > MAX_LISTED) {
                format!("Chatters ({MAX_LISTED}/{total}):")
            } else {
                format!("Chatters ({total}):")
            };
            let mut users: Vec<_> = chatters
                .logins
                .iter()
                .map(|user| (&**user, &**user))
                .collect();
            users.sort_unstable();
            server.show_users(&call, &prefix, &users);
            None
        });
    }

    fn show_users(&self, call: &Call<Img, Set>, prefix: &str, users: &[(&str, &str)]) {
        let color = |user: &str| call.channel.chatters().user_color(user);
        let time = self.host.time_of_day(now_ms());
        let line = user_list_message(prefix, users, color, MessageFlags::empty(), time);
        (call.channel).add_message(Arc::new(line), MessageContext::Original, None);
    }
}

/// Asks Twitch for the IDs of a channel and a user if only their names are known. Returns what
/// was wrong with them.
async fn complete_users(
    helix: &Helix,
    channel: &mut IncompleteHelixUser,
    target: &mut IncompleteHelixUser,
) -> Result<(), String> {
    let (mut ids, mut logins) = (Vec::new(), Vec::new());
    for user in [&*target, &*channel] {
        if user.id.is_empty() {
            logins.push(user.login.as_str());
        } else {
            ids.push(user.id.as_str());
        }
    }
    if logins.is_empty() {
        return Ok(());
    }
    let Ok(users) = helix.fetch_users(&ids, &logins).await else {
        return Err(format!("username(s): {}", logins.join(", ")));
    };
    let users = users.into_iter().map(|user| HelixUser {
        id: user.id,
        login: user.login,
        display_name: user.display_name,
    });
    let users: Vec<_> = users.collect();
    for (what, user) in [("channel", channel), ("target", target)] {
        if !user.hydrate_from(&users) {
            return Err(format!("{what} name: {}", user.login));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_durations() {
        let error = |kind, message: &str| HelixError {
            kind,
            message: message.to_owned(),
            status: Some(400),
        };
        let range = "The value must be in the range 3 through 120.";
        assert_eq!(
            mode_error(&error(ErrorKind::OutOfRange, range), 1),
            "Failed to update - The duration is out of the valid range: 3s through 2m."
        );
        let range = "must be in the range 0 through 129600";
        assert_eq!(
            mode_error(&error(ErrorKind::OutOfRange, range), 60),
            "Failed to update - The duration is out of the valid range: 0s through 90d."
        );
        assert_eq!(
            mode_error(&error(ErrorKind::OutOfRange, "too long"), 1),
            "Failed to update - too long"
        );
        assert_eq!(mode_error(&error(ErrorKind::Forwarded, "no"), 1), "no");
    }
}
