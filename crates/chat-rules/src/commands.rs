// SPDX-License-Identifier: MIT
//! The user's own commands (`/commands`, in `commands.json`): which one a message starts with,
//! and its text with the variables filled in.
//!
//! Ported from `src/controllers/commands/Command.*`, and `execCommand` and `execCustomCommand`
//! in `CommandController.cpp`. The built-in commands are not ported yet. Emoji short codes are
//! for the caller to replace, before and after.

use pcre2::bytes::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// `{1}`, `{2+}` or `{name}`, each with an optional `;alternative`, not escaped as `{{`.
const PLACEHOLDER: &str = r"(?:^|[^{])(?:\{\{)*\{(\d+\+?|([a-zA-Z.-]+))(;(.+?))?\}";

/// One saved command.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Command {
    /// What starts a message that runs it. It can be several words.
    pub name: String,
    /// What is sent instead.
    pub func: String,
    /// Whether it is offered in the menu of a message.
    pub show_in_msg_context_menu: bool,
}

impl Command {
    /// Splits `name func` as `Command(const QString &text)` does.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let (name, func) = text
            .split_once(' ')
            .map_or((text, ""), |(name, func)| (name.trim(), func.trim()));
        Self {
            name: name.to_owned(),
            func: func.to_owned(),
            show_in_msg_context_menu: false,
        }
    }
}

impl std::fmt::Display for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `Command::toString()` always emits the separating space.
        write!(f, "{} {}", self.name, self.func)
    }
}

/// What the named variables stand for. `None` where there is nothing to give, as for the
/// message's values outside its menu, or the Twitch values in another chat: the alternative
/// text is used then.
#[derive(Debug, Clone, Copy, Default)]
pub struct Variables<'a> {
    /// `{channel.name}`.
    pub channel: &'a str,
    /// `{channel.id}`.
    pub channel_id: Option<&'a str>,
    /// `{stream.game}`, while live.
    pub stream_game: Option<&'a str>,
    /// `{stream.title}`, while live.
    pub stream_title: Option<&'a str>,
    /// `{my.id}`.
    pub my_id: Option<&'a str>,
    /// `{my.name}`.
    pub my_name: Option<&'a str>,
    /// `{user.name}`: who sent the message.
    pub user_name: Option<&'a str>,
    /// `{msg.id}`.
    pub message_id: Option<&'a str>,
    /// `{msg.text}`.
    pub message_text: Option<&'a str>,
}

impl<'a> Variables<'a> {
    /// `None` if there is no variable of that name.
    fn get<'s>(&self, name: &str, alternative: &'s str) -> Option<&'s str>
    where
        'a: 's,
    {
        let value = match name {
            // `{channel}` is deprecated
            "channel.name" | "channel" => return Some(self.channel),
            "channel.id" => self.channel_id,
            "stream.game" => self.stream_game,
            "stream.title" => self.stream_title,
            "my.id" => self.my_id,
            "my.name" => self.my_name,
            // `{user}`, `{msg-id}` and `{message}` are deprecated
            "user.name" | "user" => self.user_name,
            "msg.id" | "msg-id" => self.message_id,
            "msg.text" | "message" => self.message_text,
            // for moderation buttons; empty in commands
            "input.text" | "element.copytext" => None,
            _ => return None,
        };
        Some(
            value
                .filter(|value| !value.is_empty())
                .unwrap_or(alternative),
        )
    }
}

/// The user's commands.
#[derive(Debug)]
pub struct UserCommands {
    commands: Vec<Command>,
    /// The most spaces in a name.
    max_spaces: usize,
    placeholder: Option<Regex>,
}

impl UserCommands {
    /// The commands in saved order. Of two with one name the first counts.
    #[must_use]
    pub fn new(commands: Vec<Command>) -> Self {
        let max_spaces = commands
            .iter()
            .map(|command| command.name.matches(' ').count())
            .max()
            .unwrap_or(0);
        let placeholder = RegexBuilder::new().utf(true).build(PLACEHOLDER).ok();
        Self {
            commands,
            max_spaces,
            placeholder,
        }
    }

    fn find(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|command| command.name == name)
    }

    /// What to send for `text`, or `None` if it runs no command and goes as it is. A first word
    /// that is a command goes before a longer name.
    #[must_use]
    pub fn run(&self, text: &str, variables: &Variables<'_>) -> Option<String> {
        let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
        let mut name = (*words.first()?).to_owned();
        if let Some(command) = self.find(&name) {
            return Some(self.expand(&words, &command.func, variables));
        }
        for word in words.iter().skip(1).take(self.max_spaces) {
            name.push(' ');
            name.push_str(word);
            if let Some(command) = self.find(&name) {
                return Some(self.expand(&words, &command.func, variables));
            }
        }
        None
    }

    /// `func` with `{1}` and so on replaced by the `words` of the message (word 0 is the first),
    /// and named variables by their values.
    #[must_use]
    pub fn expand(&self, words: &[&str], func: &str, variables: &Variables<'_>) -> String {
        let Some(regex) = &self.placeholder else {
            return func.to_owned();
        };
        let mut locations = regex.capture_locations();
        let mut result = String::new();
        let mut last_end = 0;
        let mut offset = 0;
        while let Ok(Some(found)) = regex.captures_read_at(&mut locations, func.as_bytes(), offset)
        {
            // The match starts with the character before the placeholder, which is kept. Any
            // `{{` after it is dropped, as in C++.
            let first = func[found.start()..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
            result.push_str(
                func.get(last_end..found.start() + first)
                    .unwrap_or_default(),
            );
            last_end = found.end();
            // so that the closing brace can be the character before the next one
            offset = last_end - 1;

            let group = |at| {
                locations
                    .get(at)
                    .map_or("", |(start, end)| &func[start..end])
            };
            let placeholder = group(1);
            let alternative = group(4);
            let index = placeholder.trim_end_matches('+').parse::<usize>();
            match index {
                Ok(index) if index > 0 => {
                    if index >= words.len() {
                        result.push_str(alternative);
                    } else if placeholder.ends_with('+') {
                        result.push_str(&words[index..].join(" "));
                    } else {
                        result.push_str(words[index]);
                    }
                }
                _ => {
                    if let Some(value) = variables.get(group(2), alternative) {
                        result.push_str(value);
                    } else {
                        result.push('{');
                        result.push_str(placeholder);
                        result.push_str(group(3));
                        result.push('}');
                    }
                }
            }
        }
        result.push_str(func.get(last_end..).unwrap_or_default());
        result
            .strip_prefix('{')
            .unwrap_or(&result)
            .replace("{{", "{")
    }
}

/// Returns the length of the longest known command trigger at the start of
/// `text`, including leading spaces. `commands` must contain the registered
/// built-in and user-defined command names, just like Chatterino's controller.
pub fn command_trigger_len(text: &str, commands: &[String]) -> usize {
    let max_spaces = commands
        .iter()
        .map(|command| command.bytes().filter(|byte| *byte == b' ').count())
        .max()
        .unwrap_or(0);

    let mut command_name = String::new();
    let mut trigger_len = 0;
    let mut spaces = 0;

    for word in text.split(' ') {
        if spaces > max_spaces {
            break;
        }
        command_name.push_str(word);
        trigger_len += word.encode_utf16().count();

        if commands.iter().any(|command| command == &command_name) {
            return trigger_len;
        }

        // Consecutive spaces count toward the returned source length, but do
        // not add more spaces to the reconstructed command name.
        if !word.is_empty() {
            command_name.push(' ');
            spaces += 1;
        }
        trigger_len += 1;
    }

    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_text_round_trips_like_cpp() {
        let command = Command::from_text("/test   hello world ");
        assert_eq!(command.name, "/test");
        assert_eq!(command.func, "hello world");
        assert_eq!(command.to_string(), "/test hello world");

        // Chatterino splits at the first literal space; it does not first
        // trim the entire persisted string.
        let leading_space = Command::from_text(" /test body ");
        assert_eq!(leading_space.name, "");
        assert_eq!(leading_space.func, "/test body");

        let no_function = Command::from_text("/simple");
        assert_eq!(no_function.name, "/simple");
        assert_eq!(no_function.func, "");
        assert_eq!(no_function.to_string(), "/simple ");

        let no_slash = Command::from_text("custom body");
        assert_eq!(no_slash.name, "custom");
        assert_eq!(no_slash.func, "body");
    }

    #[test]
    fn command_json_uses_cpp_field_names() {
        let value = serde_json::to_value(Command::default()).unwrap();
        assert_eq!(value["showInMsgContextMenu"], false);
        assert!(value.get("show_in_msg_context_menu").is_none());

        let legacy: Command = serde_json::from_str(r#"{"name":"/legacy","func":"body"}"#).unwrap();
        assert!(!legacy.show_in_msg_context_menu);
    }

    #[test]
    fn command_trigger_len_only_matches_registered_commands() {
        let commands = vec!["/ban".to_owned(), "/foo bar".to_owned()];
        assert_eq!(command_trigger_len("/ban forsen", &commands), 4);
        assert_eq!(command_trigger_len(" /ban forsen", &commands), 5);
        assert_eq!(command_trigger_len("  /ban forsen", &commands), 6);
        assert_eq!(command_trigger_len("/unknown", &commands), 0);
        assert_eq!(command_trigger_len("not a command", &commands), 0);
        assert_eq!(command_trigger_len("/foo   bar arg", &commands), 10);
        // QString::length() counts UTF-16 code units, not UTF-8 bytes.
        assert_eq!(command_trigger_len("/😀", &["/😀".to_owned()]), 3);
    }
}
