// SPDX-License-Identifier: MIT
//! The built-in commands that act in a destiny.gg chat, from
//! `src/controllers/commands/builtin/Misc.cpp`. This module decides what a command does and the
//! application does it.
//!
//! Not here: `/user`, `/usercard`, `/popup`, `/streamlink <target>`, `/raw` (in a destiny.gg chat
//! it goes to the server as typed, as in C++) and the debug commands other than `/fakemsg`.

use url::Url;

/// What a built-in command asks of the application. None of them sends a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Builtin {
    /// Show this system message in the chat.
    Notice(String),
    /// Open this address in the browser.
    OpenUrl(String),
    /// Put this text on the clipboard.
    Copy(String),
    /// Empty the chat.
    ClearMessages,
    /// The command is swallowed.
    Nothing,
}

/// The built-in that the `words` of a message run, word 0 being the command. `None` if it is
/// none of this module's, so the message goes on as typed. Names are case-sensitive, as in C++.
#[must_use]
pub fn run(words: &[&str]) -> Option<Builtin> {
    let (&name, arguments) = words.split_first()?;
    Some(match name {
        "/clearmessages" => Builtin::ClearMessages,
        "/copy" if arguments.is_empty() => {
            notice("Usage: /copy <text> - copies provided text to clipboard.")
        }
        "/copy" => Builtin::Copy(arguments.join(" ")),
        "/openurl" => open_url(arguments),
        "/popout" => twitch_page(
            arguments,
            "https://www.twitch.tv/popout/",
            "/chat?popout=",
            "Usage: /popout <channel>. You can also use the command without arguments in any \
             Twitch channel to open its popout chat.",
        ),
        "/lowtrust" => twitch_page(
            arguments,
            "https://www.twitch.tv/popout/moderator/",
            "/low-trust-users",
            "Usage: /lowtrust [channel]. You can also use the command without arguments in any \
             Twitch channel to open its suspicious user activity feed. Only the broadcaster and \
             moderators have permission to view this feed.",
        ),
        "/requests" => twitch_page(
            arguments,
            "https://www.twitch.tv/popout/",
            "/reward-queue",
            "Usage: /requests [channel]. You can also use the command without arguments in any \
             Twitch channel to open its channel points requests queue. Only the broadcaster and \
             moderators have permission to view the queue.",
        ),
        "/streamlink" if arguments.is_empty() => notice(
            "/streamlink [channel/URL]. Open specified Twitch channel or URL in streamlink. If \
             no argument is specified, open the current Twitch channel instead.",
        ),
        // C++ says nothing outside a Twitch channel.
        "/follow" | "/unfollow" => Builtin::Nothing,
        "/uptime" => notice("The /uptime command only works in Twitch Channels."),
        "/clip" => notice("The /clip command only works in Twitch Channels."),
        "/marker" => notice("The /marker command only works in Twitch channels."),
        "/fakemsg" => notice("The /fakemsg command only works in Twitch channels."),
        "/unstable-set-user-color" => {
            notice("The /unstable-set-user-color command only works in Twitch channels.")
        }
        _ => return None,
    })
}

fn notice(text: &str) -> Builtin {
    Builtin::Notice(text.to_owned())
}

/// A page of the Twitch channel named by the first argument.
fn twitch_page(arguments: &[&str], before: &str, after: &str, usage: &str) -> Builtin {
    let Some(&target) = arguments.first() else {
        return notice(usage);
    };
    // `stripChannelName`
    let target = target.strip_prefix(['@', '#']).unwrap_or(target);
    let target = target.strip_suffix(',').unwrap_or(target);
    Builtin::OpenUrl(format!("{before}{target}{after}"))
}

/// `/openurl`. The application cannot open private windows, so like C++ on a system without
/// them it opens normally.
fn open_url(mut arguments: &[&str]) -> Builtin {
    let mut private = false;
    let mut normal = false;
    // Options come before the address; from there on everything is part of it.
    while let Some((&word, rest)) = arguments.split_first() {
        match word {
            "--" => {
                arguments = rest;
                break;
            }
            "--private" | "--incognito" => private = true,
            "--no-private" | "--no-incognito" => normal = true,
            _ if word.len() > 1 && word.starts_with('-') => {}
            _ => break,
        }
        arguments = rest;
    }
    if arguments.is_empty() {
        return notice("Usage: /openurl <URL> [--incognito/--no-incognito]");
    }
    let typed = arguments.join(" ");
    // `QUrl::fromUserInput`: an address without a scheme is a web address.
    let address = if typed.contains("://") || typed.starts_with("mailto:") {
        typed
    } else {
        format!("http://{typed}")
    };
    let Ok(url) = Url::parse(&address) else {
        return notice("Invalid URL specified.");
    };
    if private && normal {
        return notice(
            "Error: /openurl may only be called with --incognito or --no-incognito, not both at \
             the same time.",
        );
    }
    Builtin::OpenUrl(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_read_their_arguments() {
        assert_eq!(
            run(&["/copy", "a", "b"]),
            Some(Builtin::Copy("a b".to_owned()))
        );
        assert_eq!(
            run(&["/openurl", "--incognito", "destiny.gg/bigscreen"]),
            Some(Builtin::OpenUrl("http://destiny.gg/bigscreen".to_owned()))
        );
        assert_eq!(
            run(&["/popout", "#forsen,"]),
            Some(Builtin::OpenUrl(
                "https://www.twitch.tv/popout/forsen/chat?popout=".to_owned()
            ))
        );
        assert_eq!(run(&["/me", "waves"]), None);
        assert_eq!(run(&["/Copy", "a"]), None);
        assert_eq!(run(&[]), None);
    }
}
