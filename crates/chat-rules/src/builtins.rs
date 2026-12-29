// SPDX-License-Identifier: MIT
//! The built-in commands that need no chat platform, from
//! `src/controllers/commands/builtin/Misc.cpp`. Twitch's own come first, see
//! `twitch_chat::server::commands`. This module decides what a command does and the
//! application does it.
//!
//! Not here: `/raw`, which in a destiny.gg chat goes to the server as typed, as in C++.

use url::Url;

/// What a built-in command asks of the application. None of them sends a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Builtin {
    /// Show this system message in the chat.
    Notice(String),
    /// Open this address in the browser.
    OpenUrl(String),
    /// `/openurl`: open an address as its options or the settings say.
    OpenAddress {
        /// The address, with its scheme.
        url: String,
        /// Whether the options ask for a private window; `None` leaves it to the settings.
        private: Option<bool>,
    },
    /// Put this text on the clipboard.
    Copy(String),
    /// Show a user card.
    UserCard {
        /// The user's name, or `id:` and their ID on Twitch.
        user: String,
        /// The name of the Twitch channel that it is about, instead of the current chat.
        channel: Option<String>,
    },
    /// Copy the selected split into a popup window.
    PopupSplit,
    /// Open this channel in a popup window: `destiny.gg`, or one of Twitch.
    PopupChannel(String),
    /// Open this channel or address in Streamlink.
    Streamlink(String),
    /// Empty the chat.
    ClearMessages,
    /// A command for debugging, without its slash, and what follows it.
    Debug(&'static str, Vec<String>),
    /// The command is swallowed.
    Nothing,
}

/// The built-in that the `words` of a message run, word 0 being the command. `None` if it is
/// none of this module's, so the message goes on as typed. Names are case-sensitive, as in C++.
/// `twitch_channel` is the name of the Twitch channel that the message was written in, if any.
#[must_use]
pub fn run(words: &[&str], twitch_channel: Option<&str>) -> Option<Builtin> {
    let (&name, arguments) = words.split_first()?;
    Some(match name {
        "/clearmessages" => Builtin::ClearMessages,
        "/user" => user(arguments, twitch_channel),
        "/usercard" => user_card(arguments, twitch_channel.is_some()),
        "/popup" => popup(arguments),
        "/copy" if arguments.is_empty() => {
            notice("Usage: /copy <text> - copies provided text to clipboard.")
        }
        "/copy" => Builtin::Copy(arguments.join(" ")),
        "/openurl" => open_url(arguments),
        "/popout" => twitch_page(
            arguments,
            twitch_channel,
            "https://www.twitch.tv/popout/",
            "/chat?popout=",
            "Usage: /popout <channel>. You can also use the command without arguments in any \
             Twitch channel to open its popout chat.",
        ),
        "/lowtrust" => twitch_page(
            arguments,
            twitch_channel,
            "https://www.twitch.tv/popout/moderator/",
            "/low-trust-users",
            "Usage: /lowtrust [channel]. You can also use the command without arguments in any \
             Twitch channel to open its suspicious user activity feed. Only the broadcaster and \
             moderators have permission to view this feed.",
        ),
        "/requests" => twitch_page(
            arguments,
            twitch_channel,
            "https://www.twitch.tv/popout/",
            "/reward-queue",
            "Usage: /requests [channel]. You can also use the command without arguments in any \
             Twitch channel to open its channel points requests queue. Only the broadcaster and \
             moderators have permission to view the queue.",
        ),
        "/streamlink" => match arguments.first().copied().or(twitch_channel) {
            Some(target) => Builtin::Streamlink(stripped(target).to_owned()),
            None => notice(
                "/streamlink [channel/URL]. Open specified Twitch channel or URL in streamlink. \
                 If no argument is specified, open the current Twitch channel instead.",
            ),
        },
        // C++ says nothing outside a Twitch channel.
        "/follow" | "/unfollow" => Builtin::Nothing,
        "/uptime" => notice("The /uptime command only works in Twitch Channels."),
        "/clip" => notice("The /clip command only works in Twitch Channels."),
        "/marker" => notice("The /marker command only works in Twitch channels."),
        "/fakemsg" => notice("The /fakemsg command only works in Twitch channels."),
        "/debug-update-to-no-stream" => {
            notice("The /debug-update-to-no-stream command only works in Twitch channels")
        }
        "/unstable-set-user-color" => {
            notice("The /unstable-set-user-color command only works in Twitch channels.")
        }
        _ => {
            let known = DEBUG
                .iter()
                .find(|known| name.strip_prefix('/') == Some(**known))?;
            let arguments = arguments.iter().map(|&argument| argument.to_owned());
            Builtin::Debug(known, arguments.collect())
        }
    })
}

/// The commands of `builtin/chatterino/Debugging.cpp` that are about the application.
const DEBUG: &[&str] = &[
    "c2-set-logging-rules",
    "c2-theme-autoreload",
    "debug-args",
    "debug-env",
    "debug-force-image-gc",
    "debug-force-image-unload",
    "debug-force-layout-channel-views",
    "debug-increment-image-generation",
    "debug-invalidate-buffers",
    "debug-eventsub",
    "debug-test",
    #[cfg(windows)]
    "debug-relaunch-with-console",
    "debug-disable-logfile",
    "debug-enable-logfile",
    "debug-relaunch-with-logfile",
];

fn notice(text: &str) -> Builtin {
    Builtin::Notice(text.to_owned())
}

/// `/popup [channel]`.
fn popup(arguments: &[&str]) -> Builtin {
    // `stripChannelName`
    let target = arguments.first().map_or("", |&target| {
        let target = target.strip_prefix(['@', '#']).unwrap_or(target);
        target.strip_suffix(',').unwrap_or(target)
    });
    if target.is_empty() {
        Builtin::PopupSplit
    } else {
        Builtin::PopupChannel(target.to_owned())
    }
}

/// `/usercard`. IDs are Twitch's, so they need one of its channels.
fn user_card(arguments: &[&str], in_twitch: bool) -> Builtin {
    let name = arguments.first().map(|&name| {
        let name = name.strip_prefix('@').unwrap_or(name);
        name.strip_suffix(',').unwrap_or(name)
    });
    match name {
        Some(name)
            if !name.is_empty()
                && (in_twitch || arguments.len() > 1 || !name.starts_with("id:")) =>
        {
            let channel = arguments.get(1).map(|&channel| {
                // `stripChannelName`
                let channel = channel.strip_prefix(['@', '#']).unwrap_or(channel);
                let channel = channel.strip_suffix(',').unwrap_or(channel);
                channel.to_owned()
            });
            Builtin::UserCard {
                user: name.to_owned(),
                channel,
            }
        }
        _ => notice("Usage: /usercard <username> [channel] or /usercard id:<id> [channel]"),
    }
}

/// `/user`: the Twitch usercard page of a user, in this channel or the one named.
fn user(arguments: &[&str], twitch_channel: Option<&str>) -> Builtin {
    let Some(&name) = arguments.first() else {
        return notice("Usage: /user <user> [channel]");
    };
    // `stripUserName`
    let name = name.strip_prefix('@').unwrap_or(name);
    let name = name.strip_suffix(',').unwrap_or(name);
    // Without a second argument C++ uses the name of the destiny.gg channel.
    let channel = match arguments.get(1) {
        Some(channel) => {
            let channel = channel.strip_prefix(['@', '#']).unwrap_or(channel);
            channel.strip_suffix(',').unwrap_or(channel)
        }
        None => twitch_channel.unwrap_or("destiny.gg"),
    };
    Builtin::OpenUrl(format!(
        "https://www.twitch.tv/popout/{channel}/viewercard/{name}"
    ))
}

/// A page of the Twitch channel named by the first argument, else of the current one.
fn twitch_page(
    arguments: &[&str],
    twitch_channel: Option<&str>,
    before: &str,
    after: &str,
    usage: &str,
) -> Builtin {
    let Some(target) = arguments.first().copied().or(twitch_channel) else {
        return notice(usage);
    };
    Builtin::OpenUrl(format!("{before}{}{after}", stripped(target)))
}

/// A channel's name without what one writes around it (`stripChannelName`).
fn stripped(name: &str) -> &str {
    let name = name.strip_prefix(['@', '#']).unwrap_or(name);
    name.strip_suffix(',').unwrap_or(name)
}

/// `/openurl`.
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
    // as C++: the option to open normally goes before the setting
    let private = normal.then_some(false).or(private.then_some(true));
    Builtin::OpenAddress {
        url: url.into(),
        private,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_read_their_arguments() {
        assert_eq!(
            run(&["/copy", "a", "b"], None),
            Some(Builtin::Copy("a b".to_owned()))
        );
        assert_eq!(
            run(&["/openurl", "--incognito", "destiny.gg/bigscreen"], None),
            Some(Builtin::OpenAddress {
                url: "http://destiny.gg/bigscreen".to_owned(),
                private: Some(true),
            })
        );
        assert_eq!(
            run(&["/popout", "#forsen,"], None),
            Some(Builtin::OpenUrl(
                "https://www.twitch.tv/popout/forsen/chat?popout=".to_owned()
            ))
        );
        assert_eq!(
            run(&["/user", "@forsen,", "#pajlada"], None),
            Some(Builtin::OpenUrl(
                "https://www.twitch.tv/popout/pajlada/viewercard/forsen".to_owned()
            ))
        );
        assert_eq!(
            run(&["/popout"], Some("forsen")),
            Some(Builtin::OpenUrl(
                "https://www.twitch.tv/popout/forsen/chat?popout=".to_owned()
            ))
        );
        assert_eq!(
            run(&["/user", "a"], Some("forsen")),
            Some(Builtin::OpenUrl(
                "https://www.twitch.tv/popout/forsen/viewercard/a".to_owned()
            ))
        );
        assert_eq!(
            run(&["/usercard", "@forsen,", "#pajlada"], None),
            Some(Builtin::UserCard {
                user: "forsen".to_owned(),
                channel: Some("pajlada".to_owned()),
            })
        );
        assert!(matches!(
            run(&["/usercard", "id:22484632"], Some("forsen")),
            Some(Builtin::UserCard { channel: None, .. })
        ));
        assert!(matches!(
            run(&["/usercard", "id:22484632"], None),
            Some(Builtin::Notice(_))
        ));
        assert_eq!(
            run(&["/streamlink", "#channel,"], None),
            Some(Builtin::Streamlink("channel".to_owned()))
        );
        assert_eq!(run(&["/popup"], None), Some(Builtin::PopupSplit));
        assert_eq!(
            run(&["/popup", "#Destiny.gg,"], None),
            Some(Builtin::PopupChannel("Destiny.gg".to_owned()))
        );
        assert_eq!(
            run(&["/debug-test", "a", "b"], None),
            Some(Builtin::Debug(
                "debug-test",
                vec!["a".to_owned(), "b".to_owned()]
            ))
        );
        assert_eq!(run(&["debug-args"], None), None);
        assert_eq!(run(&["/me", "waves"], None), None);
        assert_eq!(run(&["/Copy", "a"], None), None);
        assert_eq!(run(&[], None), None);
    }

    #[test]
    fn dgg_reports_the_twitch_only_stream_debug_command() {
        assert_eq!(
            run(&["/debug-update-to-no-stream"], None),
            Some(Builtin::Notice(
                "The /debug-update-to-no-stream command only works in Twitch channels".to_owned()
            ))
        );
    }
}
