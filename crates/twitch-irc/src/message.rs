// SPDX-License-Identifier: MIT
//! IRC line parser. Replaces the parts of libcommuni's `IrcMessage`, `IrcPrivateMessage` and
//! `TagsRef` that the C++ app uses.

use std::fmt;

/// Why a line is not an IRC message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The line has no command.
    MissingCommand,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCommand => f.write_str("the line has no IRC command"),
        }
    }
}

impl std::error::Error for ParseError {}

/// The IRCv3 tags of a message, in the order they were sent.
///
/// Values are kept as sent. Use [`chat_util::irc_helpers::parse_tag_string`] to unescape one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags(Vec<(String, String)>);

impl Tags {
    /// Parses `key=value;key2=value2` (without the leading `@`). A tag without `=` is empty.
    pub fn parse(input: &str) -> Self {
        Self(
            input
                .split(';')
                .filter(|tag| !tag.is_empty())
                .map(|tag| {
                    let (key, value) = tag.split_once('=').unwrap_or((tag, ""));
                    (key.to_owned(), value.to_owned())
                })
                .collect(),
        )
    }

    /// The raw value of a tag. If a tag was sent twice, the last one counts (IRCv3).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.iter().rev().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    /// The raw value of a tag, or an empty string.
    pub fn get_or_empty(&self, key: &str) -> &str {
        self.get(key).unwrap_or_default()
    }

    /// All tags with their raw values.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

/// Who sent a message: `nick!ident@host`, or only a server name (then in `nick`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prefix {
    /// Nickname or server name.
    pub nick: String,
    /// User name. Empty if not sent.
    pub ident: String,
    /// Host. Empty if not sent.
    pub host: String,
}

impl Prefix {
    fn parse(input: &str) -> Self {
        let (rest, host) = input.split_once('@').unwrap_or((input, ""));
        let (nick, ident) = rest.split_once('!').unwrap_or((rest, ""));
        Self {
            nick: nick.to_owned(),
            ident: ident.to_owned(),
            host: host.to_owned(),
        }
    }
}

/// One parsed IRC line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrcMessage {
    /// IRCv3 tags.
    pub tags: Tags,
    /// The sender. Empty if not sent.
    pub prefix: Prefix,
    /// The command, such as `PRIVMSG` or `001`.
    pub command: String,
    /// The parameters. The last one may contain spaces.
    pub params: Vec<String>,
}

impl IrcMessage {
    /// Parses one line. A line ending is ignored.
    pub fn parse(line: &str) -> Result<Self, ParseError> {
        let mut rest = line.trim_end_matches(['\r', '\n']).trim_start_matches(' ');

        let mut tags = Tags::default();
        if let Some(tagged) = rest.strip_prefix('@') {
            let (raw, after) = next_word(tagged);
            tags = Tags::parse(raw);
            rest = after;
        }

        let mut prefix = Prefix::default();
        if let Some(prefixed) = rest.strip_prefix(':') {
            let (raw, after) = next_word(prefixed);
            prefix = Prefix::parse(raw);
            rest = after;
        }

        let (command, mut rest) = next_word(rest);
        if command.is_empty() {
            return Err(ParseError::MissingCommand);
        }

        let mut params = Vec::new();
        while !rest.is_empty() {
            if let Some(trailing) = rest.strip_prefix(':') {
                params.push(trailing.to_owned());
                break;
            }
            let (param, after) = next_word(rest);
            params.push(param.to_owned());
            rest = after;
        }

        Ok(Self {
            tags,
            prefix,
            command: command.to_owned(),
            params,
        })
    }

    /// A parameter, or an empty string if it was not sent.
    pub fn param(&self, index: usize) -> &str {
        self.params.get(index).map_or("", String::as_str)
    }

    /// Whether the text (second parameter) is a `/me` message.
    pub fn is_action(&self) -> bool {
        action_text(self.param(1)).is_some()
    }

    /// The text of a chat message (second parameter), without the CTCP wrapping of `/me`
    /// messages and other CTCP requests.
    pub fn content(&self) -> &str {
        let text = self.param(1);
        action_text(text)
            .or_else(|| text.strip_prefix('\x01')?.strip_suffix('\x01'))
            .unwrap_or(text)
    }
}

fn action_text(text: &str) -> Option<&str> {
    text.strip_prefix("\x01ACTION ")?.strip_suffix('\x01')
}

/// Splits at the first run of spaces.
fn next_word(input: &str) -> (&str, &str) {
    input.split_once(' ').map_or((input, ""), |(word, rest)| {
        (word, rest.trim_start_matches(' '))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_message() {
        let m = IrcMessage::parse(
            "@id=1;flag;k=a=b :nick!user@host.tv PRIVMSG #chan :hello : world \r\n",
        )
        .unwrap();
        assert_eq!(m.tags.get("id"), Some("1"));
        assert_eq!(m.tags.get("flag"), Some(""));
        assert_eq!(m.tags.get("k"), Some("a=b"));
        assert_eq!(m.tags.get("missing"), None);
        assert_eq!(
            (&*m.prefix.nick, &*m.prefix.ident, &*m.prefix.host),
            ("nick", "user", "host.tv")
        );
        assert_eq!(m.command, "PRIVMSG");
        assert_eq!(m.params, ["#chan", "hello : world "]);
        assert_eq!(m.content(), "hello : world ");
        assert!(!m.is_action());
    }

    #[test]
    fn without_tags_or_prefix() {
        let m = IrcMessage::parse("PING :tmi.twitch.tv").unwrap();
        assert_eq!(
            (&*m.command, m.param(0), m.param(1)),
            ("PING", "tmi.twitch.tv", "")
        );
        assert_eq!(m.prefix, Prefix::default());

        let m = IrcMessage::parse(":tmi.twitch.tv RECONNECT").unwrap();
        assert_eq!(
            (&*m.prefix.nick, &*m.command),
            ("tmi.twitch.tv", "RECONNECT")
        );
        assert!(m.params.is_empty());

        let m = IrcMessage::parse(":tmi.twitch.tv CLEARCHAT  #chan  :").unwrap();
        assert_eq!(m.params, ["#chan", ""]);
    }

    #[test]
    fn no_command() {
        for line in ["", "\r\n", "@a=b", "@a=b :nick", ":nick ", "@", ":"] {
            assert_eq!(
                IrcMessage::parse(line),
                Err(ParseError::MissingCommand),
                "{line:?}"
            );
        }
    }

    #[test]
    fn repeated_tag_uses_last_value() {
        assert_eq!(Tags::parse("a=1;a=2;;").get("a"), Some("2"));
    }

    #[test]
    fn ctcp() {
        let content = |text: &str| {
            let m = IrcMessage::parse(&format!("PRIVMSG #c :{text}")).unwrap();
            (m.is_action(), m.content().to_owned())
        };
        assert_eq!(content("\x01ACTION waves\x01"), (true, "waves".into()));
        assert_eq!(content("\x01VERSION\x01"), (false, "VERSION".into()));
        assert_eq!(
            content("\x01ACTION waves"),
            (false, "\x01ACTION waves".into())
        );
        assert_eq!(content("\x01"), (false, "\x01".into()));
    }
}
