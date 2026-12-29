// SPDX-License-Identifier: MIT
//! The commands for moderators: `/ban`, `/timeout`, `/unban` and `/delete`
//! (`controllers/commands/builtin/kick/ModerationActions.cpp`).

use chat_net::{NetworkClient, NetworkRequestType};
use chat_util::helpers::parse_duration_to_seconds;
use serde_json::json;
use url::form_urlencoded::byte_serialize;

use crate::account::{Account, Endpoints, succeed};
use crate::client::look_up;

/// How long a timeout without a duration is, in minutes.
const DEFAULT_TIMEOUT: u64 = 10;

/// Something a moderator does. A `user` is a name, or `id:` and a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Ban somebody, or time them out.
    Ban {
        /// Whom.
        user: String,
        /// For how long; `None` for good.
        minutes: Option<u64>,
        /// Why, or empty.
        reason: String,
    },
    /// Take back a ban or timeout.
    Unban {
        /// Whom.
        user: String,
    },
    /// Delete a message.
    Delete {
        /// Its id.
        message: String,
    },
}

/// The nearest whole number of minutes, and the even one of two as near (`std::chrono::round`).
fn rounded_minutes(seconds: u64) -> u64 {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    minutes + u64::from(rest > 30 || (rest == 30 && minutes % 2 == 1))
}

/// What the line `text` asks for, or how the command is used. `None` if it is no such command.
#[must_use]
pub fn parse(text: &str) -> Option<Result<Action, String>> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (&name, arguments) = words.split_first()?;
    let usage = match name {
        "/ban" => "Usage: /ban <username> [message...]",
        "/timeout" => "Usage: /timeout <username> [duration] [message...]",
        "/unban" | "/untimeout" => "Usage: /unban <username>",
        "/delete" => "Usage: /delete <message-id>",
        _ => return None,
    };
    let Some((&target, rest)) = arguments.split_first() else {
        return Some(Err(usage.to_owned()));
    };
    let user = target.to_owned();
    Some(Ok(match name {
        "/ban" => Action::Ban {
            user,
            minutes: None,
            reason: rest.join(" "),
        },
        "/timeout" => {
            let (minutes, reason) = match rest.split_first() {
                None => (DEFAULT_TIMEOUT, String::new()),
                Some((duration, reason)) => {
                    let seconds = parse_duration_to_seconds(duration, 60);
                    let Some(seconds) = u64::try_from(seconds).ok().filter(|&s| s > 0) else {
                        return Some(Err("Invalid duration.".to_owned()));
                    };
                    if seconds < 60 {
                        let text = "Timeouts shorter than one minute are not supported on Kick.";
                        return Some(Err(text.to_owned()));
                    }
                    (rounded_minutes(seconds), reason.join(" "))
                }
            };
            Action::Ban {
                user,
                minutes: Some(minutes),
                reason,
            }
        }
        "/delete" => Action::Delete { message: user },
        _ => Action::Unban { user },
    }))
}

/// The number of the account called `user`.
async fn user_id(
    network: &NetworkClient,
    endpoints: &Endpoints,
    user: &str,
) -> Result<u64, String> {
    if let Some(id) = user.strip_prefix("id:") {
        return id.parse().map_err(|_| format!("{user} is not a user id."));
    }
    let name = user.trim_start_matches('@').trim_end_matches(',');
    look_up(network, &endpoints.channels, name)
        .await
        .map(|info| info.user_id)
        .map_err(|reason| format!("Failed to find user {user}: {reason}"))
}

/// Does `action` in the channel of `broadcaster`.
///
/// # Errors
/// With what to tell the user.
pub async fn moderate(
    network: &NetworkClient,
    endpoints: &Endpoints,
    account: &Account,
    broadcaster: u64,
    action: &Action,
) -> Result<(), String> {
    let bans = format!("{}/moderation/bans", endpoints.api);
    let (request, what) = match action {
        Action::Ban {
            user,
            minutes,
            reason,
        } => {
            let mut body = json!({
                "broadcaster_user_id": broadcaster,
                "user_id": user_id(network, endpoints, user).await?,
            });
            if let Some(minutes) = minutes {
                body["duration"] = json!(minutes);
            }
            if !reason.is_empty() {
                body["reason"] = json!(reason);
            }
            let verb = if minutes.is_some() { "timeout" } else { "ban" };
            let request = network.request(NetworkRequestType::Post, &bans).json(&body);
            (request, format!("{verb} {user}"))
        }
        Action::Unban { user } => {
            let body = json!({
                "broadcaster_user_id": broadcaster,
                "user_id": user_id(network, endpoints, user).await?,
            });
            let request = network
                .request(NetworkRequestType::Delete, &bans)
                .json(&body);
            (request, format!("unban {user}"))
        }
        Action::Delete { message } => {
            let id: String = byte_serialize(message.as_bytes()).collect();
            let url = format!("{}/chat/{id}", endpoints.api);
            let request = network.request(NetworkRequestType::Delete, &url);
            (request, "delete message".to_owned())
        }
    };
    let request = request.header("Authorization", &format!("Bearer {}", account.auth_token));
    succeed(request)
        .await
        .map(|_| ())
        .map_err(|reason| format!("Failed to {what}: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_as_typed() {
        let ban = |minutes, reason: &str| {
            Some(Ok(Action::Ban {
                user: "bob".to_owned(),
                minutes,
                reason: reason.to_owned(),
            }))
        };
        assert_eq!(parse("/ban bob being  rude"), ban(None, "being rude"));
        assert_eq!(parse("/timeout bob"), ban(Some(10), ""));
        assert_eq!(parse("/timeout bob 5 spam"), ban(Some(5), "spam"));
        assert_eq!(parse("/timeout bob 1h"), ban(Some(60), ""));
        let lengths = [
            (89, 1),
            (90, 2),
            (149, 2),
            (150, 2),
            (151, 3),
            (210, 4),
            (270, 4),
        ];
        for (seconds, minutes) in lengths {
            let line = format!("/timeout bob {seconds}s");
            assert_eq!(parse(&line), ban(Some(minutes), ""), "{line}");
        }
        let refused = |text| parse(text).expect("a command").expect_err("refused");
        assert!(refused("/timeout bob 30s").starts_with("Timeouts shorter"));
        assert_eq!(refused("/timeout bob soon"), "Invalid duration.");
        assert_eq!(refused("/unban"), "Usage: /unban <username>");
        assert_eq!(parse("/me waves"), None);
        assert_eq!(parse("hello"), None);
    }
}
