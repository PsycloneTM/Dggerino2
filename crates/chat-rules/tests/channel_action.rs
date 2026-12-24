// SPDX-License-Identifier: MIT
//! The `parse…Actions` tests of `tests/src/Commands.cpp`, case for case.

use chat_rules::channel_action::{
    CommandContext, IncompleteHelixUser, PerformChannelAction, parse_channel_action,
};

const PAJLADA: (&str, &str, &str) = ("", "pajlada", "");
const BY_ID: (&str, &str, &str) = ("11148817", "", "");
const OWN: (&str, &str, &str) = ("", "forsen", "forsen");

/// The words typed, and the channels, reason and duration they give, or the error.
type Case = (
    &'static str,
    Result<
        (
            &'static [(&'static str, &'static str, &'static str)],
            &'static str,
            i32,
        ),
        &'static str,
    >,
);

fn user((id, login, display_name): (&str, &str, &str)) -> IncompleteHelixUser {
    IncompleteHelixUser {
        id: id.to_owned(),
        login: login.to_owned(),
        display_name: display_name.to_owned(),
    }
}

/// In the channel `forsen`, except that a lone command is also tried without a channel.
fn check(command: &str, with_duration: bool, with_reason: bool, cases: &[Case]) {
    let context = |typed: &str| CommandContext {
        words: typed.split(' ').map(str::to_owned).collect(),
        channel: "forsen".to_owned(),
        twitch_channel: "forsen".to_owned(),
        ..CommandContext::default()
    };
    let parse = |context: &CommandContext| {
        parse_channel_action(context, command, "usage string", with_duration, with_reason)
    };
    for (typed, expected) in cases {
        let expected = match *expected {
            Ok((channels, reason, duration)) => Ok(channels
                .iter()
                .map(|&channel| PerformChannelAction {
                    channel: user(channel),
                    target: user(("", "forsen", "")),
                    reason: reason.to_owned(),
                    duration,
                })
                .collect()),
            Err(error) => Err(error.to_owned()),
        };
        assert_eq!(parse(&context(typed)), expected, "{typed}");
    }
    let nowhere = CommandContext {
        words: vec![command.to_owned()],
        ..CommandContext::default()
    };
    assert_eq!(
        parse(&nowhere),
        Err(format!(
            "A {command} action must be performed with a channel as a context"
        ))
    );
}

#[test]
fn commands_parse_ban_actions() {
    check(
        "/ban",
        false,
        true,
        &[
            (
                "/ban forsen the ban reason --channel xD",
                Ok((&[OWN], "the ban reason --channel xD", 0)),
            ),
            (
                "/ban forsen the ban reason",
                Ok((&[OWN], "the ban reason", 0)),
            ),
            ("/ban forsen", Ok((&[OWN], "", 0))),
            ("/ban", Err("Missing target - usage string")),
            (
                "/ban --channel pajlada",
                Err("Missing target - usage string"),
            ),
            ("/ban --channel pajlada forsen", Ok((&[PAJLADA], "", 0))),
            (
                "/ban --channel pajlada --channel id:11148817 forsen",
                Ok((&[PAJLADA, BY_ID], "", 0)),
            ),
            (
                "/ban --channel pajlada --channel id:11148817 forsen the ban reason",
                Ok((&[PAJLADA, BY_ID], "the ban reason", 0)),
            ),
        ],
    );
}

#[test]
fn commands_parse_timeout_actions() {
    check(
        "/timeout",
        true,
        true,
        &[
            ("/timeout forsen", Ok((&[OWN], "", 600))),
            ("/timeout forsen 5m", Ok((&[OWN], "", 300))),
            (
                "/timeout forsen 5m the timeout reason",
                Ok((&[OWN], "the timeout reason", 300)),
            ),
            (
                "/timeout forsen the timeout reason",
                Err("Invalid duration - usage string"),
            ),
            ("/timeout", Err("Missing target - usage string")),
            (
                "/timeout --channel pajlada",
                Err("Missing target - usage string"),
            ),
            (
                "/timeout --channel pajlada forsen",
                Ok((&[PAJLADA], "", 600)),
            ),
            (
                "/timeout --channel pajlada --channel id:11148817 forsen",
                Ok((&[PAJLADA, BY_ID], "", 600)),
            ),
            (
                "/timeout --channel pajlada --channel id:11148817 forsen 5m",
                Ok((&[PAJLADA, BY_ID], "", 300)),
            ),
            (
                "/timeout --channel pajlada --channel id:11148817 forsen 10m the timeout reason",
                Ok((&[PAJLADA, BY_ID], "the timeout reason", 600)),
            ),
        ],
    );
}

#[test]
fn commands_parse_unban_actions() {
    check(
        "/unban",
        false,
        false,
        &[
            ("/unban forsen", Ok((&[OWN], "", 0))),
            ("/unban forsen foo bar baz", Ok((&[OWN], "", 0))),
            ("/unban", Err("Missing target - usage string")),
            (
                "/unban --channel pajlada",
                Err("Missing target - usage string"),
            ),
            ("/unban --channel pajlada forsen", Ok((&[PAJLADA], "", 0))),
            (
                "/unban --channel pajlada --channel id:11148817 forsen",
                Ok((&[PAJLADA, BY_ID], "", 0)),
            ),
        ],
    );
}
