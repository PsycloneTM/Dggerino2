// SPDX-License-Identifier: MIT
//! Parsing of ban, timeout and unban commands.
//! Ported from `src/controllers/commands/common/ChannelAction.*` and `CommandContext.hpp`.

#![allow(missing_docs)]

/// Context for command execution.
/// Ported from `CommandContext` in `CommandContext.hpp`.
#[derive(Debug, Clone, Default)]
pub struct CommandContext {
    /// Command words (split by whitespace).
    pub words: Vec<String>,
    /// Channel the command was executed in (can be empty).
    pub channel: String,
    /// Twitch channel login (empty when the context is not a Twitch channel).
    pub twitch_channel: String,
    /// Twitch channel ID, when available.
    pub twitch_channel_id: String,
    /// Twitch channel display name, when available.
    pub twitch_channel_display_name: String,
    /// Kick channel name (can be empty).
    pub kick_channel: String,
    /// Executor user ID.
    pub executor_id: String,
    /// Executor login name.
    pub executor_login: String,
    /// Executor display name.
    pub executor_display_name: String,
}

/// Result of parsing a channel action (ban/timeout/unban).
/// Ported from `PerformChannelAction` in `ChannelAction.hpp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformChannelAction {
    /// Channel to perform the action in.
    pub channel: IncompleteHelixUser,
    /// Target to perform the action on.
    pub target: IncompleteHelixUser,
    /// Reason for the action.
    pub reason: String,
    /// Duration in seconds (for timeout).
    pub duration: i32,
}

/// Incomplete user info for channel actions.
/// Ported from `IncompleteHelixUser` in `ChannelAction.hpp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteHelixUser {
    pub id: String,
    pub login: String,
    pub display_name: String,
}

impl IncompleteHelixUser {
    /// Hydrates from a list of Helix users (match by id or login).
    /// Ported from `hydrateFrom` method.
    pub fn hydrate_from(&mut self, users: &[HelixUser]) -> bool {
        // Match Chatterino: prefer login when one is present; only fall back to
        // the ID when the login is empty. Matching either field independently
        // can hydrate the wrong user when both fields disagree.
        let user = if !self.login.is_empty() {
            users
                .iter()
                .find(|user| user.login.eq_ignore_ascii_case(&self.login))
        } else if !self.id.is_empty() {
            users
                .iter()
                .find(|user| user.id.eq_ignore_ascii_case(&self.id))
        } else {
            None
        };

        let Some(user) = user else {
            return false;
        };
        self.id.clone_from(&user.id);
        self.login.clone_from(&user.login);
        self.display_name.clone_from(&user.display_name);
        true
    }
}

/// Helix user for hydration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelixUser {
    pub id: String,
    pub login: String,
    pub display_name: String,
}

impl From<&IncompleteHelixUser> for HelixUser {
    fn from(u: &IncompleteHelixUser) -> Self {
        Self {
            id: u.id.clone(),
            login: u.login.clone(),
            display_name: u.display_name.clone(),
        }
    }
}

/// Error type for channel action parsing.
pub type ChannelActionResult<T> = Result<T, String>;

/// Parses a channel action command (/ban, /timeout, /unban).
/// Ported from `parseChannelAction` in `ChannelAction.cpp`.
pub fn parse_channel_action(
    ctx: &CommandContext,
    command: &str,
    usage: &str,
    with_duration: bool,
    with_reason: bool,
) -> ChannelActionResult<Vec<PerformChannelAction>> {
    let words = &ctx.words;
    if words.is_empty() || !words[0].eq_ignore_ascii_case(command) {
        return Err(format!("Invalid command: expected {}", command));
    }

    if ctx.channel.is_empty() {
        return Err(format!(
            "A {} action must be performed with a channel as a context",
            command
        ));
    }

    // Chatterino parses --channel before the first positional argument. Once
    // the target starts, subsequent tokens are positional (and can be part of
    // the reason), even when they look like options.
    let mut index = 1;
    let mut channels = Vec::new();
    while let Some(word) = words.get(index) {
        if word == "--" {
            index += 1;
            break;
        } else if word == "--channel" {
            index += 1;
            // Without a value this ends as "Missing target", as in C++.
            if let Some(value) = words.get(index) {
                channels.push(parse_channel_spec(value)?);
                index += 1;
            }
        } else if let Some(value) = word.strip_prefix("--channel=") {
            channels.push(parse_channel_spec(value)?);
            index += 1;
        } else if word.len() > 1 && word.starts_with('-') {
            // QCommandLineParser leaves unknown options out of the positionals.
            index += 1;
        } else {
            break;
        }
    }

    let positional = &words[index..];
    let Some(target_word) = positional.first() else {
        return Err(format!("Missing target - {}", usage));
    };
    let target = parse_target_spec(target_word)?;

    let mut duration = 0;
    let mut reason = String::new();
    let mut reason_index = 1;

    if with_duration {
        if let Some(duration_word) = positional.get(1) {
            // The C++ PerformChannelAction stores duration in an `int`.
            // Preserve that 32-bit representation after parsing seconds.
            duration = parse_duration(duration_word)
                .map_err(|_| format!("Invalid duration - {}", usage))?
                as i32;
            if duration <= 0 {
                return Err(format!("Invalid duration - {}", usage));
            }
            reason_index = 2;
        } else {
            // The same ten-minute default used by Chatterino's channel-action
            // parser when a duration-bearing action omits its duration.
            duration = 10 * 60;
        }
    }

    if with_reason {
        reason = positional[reason_index.min(positional.len())..].join(" ");
    }

    if channels.is_empty() {
        if ctx.twitch_channel.is_empty() {
            return Err(format!(
                "The {} command only works in Twitch channels",
                command
            ));
        }
        channels.push(IncompleteHelixUser {
            id: ctx.twitch_channel_id.clone(),
            login: ctx.twitch_channel.clone(),
            display_name: if ctx.twitch_channel_display_name.is_empty() {
                ctx.twitch_channel.clone()
            } else {
                ctx.twitch_channel_display_name.clone()
            },
        });
    }

    Ok(channels
        .into_iter()
        .map(|channel| PerformChannelAction {
            channel,
            target: target.clone(),
            reason: reason.clone(),
            duration,
        })
        .collect())
}

/// Parses a channel specification (login or id:XXX).
fn parse_channel_spec(spec: &str) -> ChannelActionResult<IncompleteHelixUser> {
    Ok(parse_user_name_or_id(spec))
}

/// Parses a target specification (login or id:XXX).
fn parse_target_spec(spec: &str) -> ChannelActionResult<IncompleteHelixUser> {
    Ok(parse_user_name_or_id(spec))
}

/// Mirrors Chatterino's parseUserNameOrID helper.
fn parse_user_name_or_id(input: &str) -> IncompleteHelixUser {
    if let Some(id) = input.strip_prefix("id:") {
        return IncompleteHelixUser {
            id: id.to_owned(),
            login: String::new(),
            display_name: String::new(),
        };
    }

    let unprefixed = input
        .strip_prefix('@')
        .or_else(|| input.strip_prefix('#'))
        .unwrap_or(input);
    let login = unprefixed
        .strip_suffix(',')
        .unwrap_or(unprefixed)
        .to_owned();
    IncompleteHelixUser {
        id: String::new(),
        login,
        display_name: String::new(),
    }
}

/// Parses a duration string (e.g., "5m", "1h", "30s").
fn parse_duration(input: &str) -> ChannelActionResult<i64> {
    // Chatterino accepts compound durations (for example, `1h30m` or
    // `1 week 2 days`) and a bare number means seconds.
    let input = input.trim();
    if input.is_empty() {
        return Err("Empty duration".into());
    }

    let bytes = input.as_bytes();
    let mut index = 0;
    let mut total = 0_i64;
    let mut segments = 0_usize;

    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index == bytes.len() {
            break;
        }

        let number_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if number_start == index {
            return Err(format!("Invalid duration: {}", input));
        }
        // Chatterino converts each numeric component with QString::toUInt();
        // failed/out-of-range conversions therefore contribute zero.
        let number = input[number_start..index].parse::<u32>().unwrap_or(0) as i64;

        let had_space = index < bytes.len() && bytes[index].is_ascii_whitespace();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }

        if index == bytes.len() {
            if segments != 0 || had_space {
                return Err(format!("Invalid duration: {}", input));
            }
            total = total
                .checked_add(number)
                .ok_or_else(|| "Duration is too large".to_owned())?;
            segments += 1;
            break;
        }

        let unit_start = index;
        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }
        if unit_start == index {
            return Err(format!("Invalid duration unit: {}", input));
        }
        let unit = &input[unit_start..index];
        let multiplier = match unit {
            "s" | "second" | "seconds" => 1,
            "m" | "minute" | "minutes" => 60,
            "mo" | "month" | "months" => 60 * 60 * 24 * 30,
            "h" | "hour" | "hours" => 60 * 60,
            "d" | "day" | "days" => 60 * 60 * 24,
            "w" | "week" | "weeks" => 60 * 60 * 24 * 7,
            _ => return Err(format!("Unknown duration unit: {}", unit)),
        };
        let seconds = number
            .checked_mul(multiplier)
            .ok_or_else(|| "Duration is too large".to_owned())?;
        total = total
            .checked_add(seconds)
            .ok_or_else(|| "Duration is too large".to_owned())?;
        segments += 1;
    }

    if segments == 0 {
        return Err("Empty duration".into());
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn twitch_context(words: &[&str]) -> CommandContext {
        CommandContext {
            words: words.iter().map(|word| (*word).to_owned()).collect(),
            channel: "forsen".into(),
            twitch_channel: "forsen".into(),
            twitch_channel_display_name: "Forsen".into(),
            twitch_channel_id: "11148817".into(),
            ..Default::default()
        }
    }

    #[test]
    fn duration_parser_matches_chatterino_units_and_compounds() {
        assert_eq!(parse_duration("5m").unwrap(), 5 * 60);
        assert_eq!(parse_duration("1h").unwrap(), 3600);
        assert_eq!(parse_duration("30").unwrap(), 30);
        assert_eq!(parse_duration("1h30m").unwrap(), 90 * 60);
        assert_eq!(parse_duration("1 week 2 days").unwrap(), 9 * 86400);
        assert_eq!(parse_duration("1mo").unwrap(), 30 * 86400);
        assert_eq!(parse_duration("4294967296s").unwrap(), 0);
        assert_eq!(parse_duration("4294967296s 2m").unwrap(), 120);
        assert!(parse_duration("").is_err());
        assert!(parse_duration("-5m").is_err());
        assert!(parse_duration("1h 30").is_err());
        assert_eq!(parse_duration("999999999999999999999w").unwrap(), 0);
    }

    #[test]
    fn hydrate_prefers_login_when_id_disagrees() {
        let users = [
            HelixUser {
                id: "1".into(),
                login: "first".into(),
                display_name: "First".into(),
            },
            HelixUser {
                id: "2".into(),
                login: "second".into(),
                display_name: "Second".into(),
            },
        ];
        let mut user = IncompleteHelixUser {
            id: "1".into(),
            login: "second".into(),
            display_name: String::new(),
        };
        assert!(user.hydrate_from(&users));
        assert_eq!(user.id, "2");
        assert_eq!(user.display_name, "Second");
    }

    #[test]
    fn parse_ban_preserves_option_like_text_in_reason_after_target() {
        let ctx = twitch_context(&["/ban", "forsen", "the", "reason", "--channel", "xD"]);
        let result = parse_channel_action(&ctx, "/ban", "usage", false, true).unwrap();
        assert_eq!(result[0].channel.login, "forsen");
        assert_eq!(result[0].channel.display_name, "Forsen");
        assert_eq!(result[0].target.login, "forsen");
        assert_eq!(result[0].reason, "the reason --channel xD");
        assert_eq!(result[0].duration, 0);
    }

    #[test]
    fn parse_ban_supports_multiple_channel_overrides_and_id_targets() {
        let ctx = twitch_context(&[
            "/ban",
            "--channel",
            "@pajlada",
            "--channel",
            "id:11148817",
            "#forsen,",
            "reason",
        ]);
        let result = parse_channel_action(&ctx, "/ban", "usage", false, true).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].channel.login, "pajlada");
        assert_eq!(result[0].channel.display_name, "");
        assert_eq!(result[1].channel.id, "11148817");
        assert_eq!(result[0].target.login, "forsen");
        assert_eq!(result[0].reason, "reason");
    }

    #[test]
    fn parse_timeout_uses_default_or_custom_duration_and_reason() {
        let default = twitch_context(&["/timeout", "forsen"]);
        let result = parse_channel_action(&default, "/timeout", "usage", true, true).unwrap();
        assert_eq!(result[0].duration, 10 * 60);
        assert_eq!(result[0].reason, "");

        let custom = twitch_context(&["/timeout", "forsen", "5m", "the", "reason"]);
        let result = parse_channel_action(&custom, "/timeout", "usage", true, true).unwrap();
        assert_eq!(result[0].duration, 5 * 60);
        assert_eq!(result[0].reason, "the reason");
    }

    #[test]
    fn parse_timeout_rejects_reason_without_a_duration() {
        let ctx = twitch_context(&["/timeout", "forsen", "the", "reason"]);
        assert_eq!(
            parse_channel_action(&ctx, "/timeout", "usage", true, true),
            Err("Invalid duration - usage".into())
        );
    }

    #[test]
    fn parse_channel_action_requires_twitch_channel_without_override() {
        let mut ctx = twitch_context(&["/ban", "forsen"]);
        ctx.twitch_channel.clear();
        assert_eq!(
            parse_channel_action(&ctx, "/ban", "usage", false, true),
            Err("The /ban command only works in Twitch channels".into())
        );

        ctx.words = ["/ban", "--channel", "pajlada", "forsen"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert!(parse_channel_action(&ctx, "/ban", "usage", false, true).is_ok());
    }

    #[test]
    fn parse_channel_action_reads_leading_options_like_qt() {
        for words in [
            &["/ban", "--unknown", "forsen"][..],
            &["/ban", "-x", "forsen"],
            &["/ban", "--", "forsen"],
        ] {
            let ctx = twitch_context(words);
            let result = parse_channel_action(&ctx, "/ban", "usage", false, true).unwrap();
            assert_eq!(result[0].target.login, "forsen");
        }

        let ctx = twitch_context(&["/ban", "--channel"]);
        assert_eq!(
            parse_channel_action(&ctx, "/ban", "usage", false, true),
            Err("Missing target - usage".into())
        );
    }
}
