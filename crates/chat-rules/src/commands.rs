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
    /// `{input.text}`: what is in the input box, for a command run by a hotkey.
    pub input_text: Option<&'a str>,
    /// Values supplied by the caller, checked before built-in variables as in
    /// `CommandController::execCustomCommand`.
    pub context: &'a [(&'a str, &'a str)],
}

impl<'a> Variables<'a> {
    /// `None` if there is no variable of that name.
    fn get<'s>(&self, name: &str, alternative: &'s str) -> Option<&'s str>
    where
        'a: 's,
    {
        if let Some(&(_, value)) = self.context.iter().find(|(key, _)| *key == name) {
            return Some(if value.is_empty() { alternative } else { value });
        }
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
            "input.text" => self.input_text,
            // Only populated by callers that have a message element.
            "element.copytext" => None,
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

impl Default for UserCommands {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl UserCommands {
    /// The commands in saved order. Of two with one name the first counts. Names and texts are
    /// trimmed, as the `Command` constructor does.
    #[must_use]
    pub fn new(mut commands: Vec<Command>) -> Self {
        for command in &mut commands {
            command.name = command.name.trim().to_owned();
            command.func = command.func.trim().to_owned();
        }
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

    /// The commands in saved order.
    #[must_use]
    pub fn list(&self) -> &[Command] {
        &self.commands
    }

    fn find(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|command| command.name == name)
    }

    /// Whether the user has a command of exactly this name.
    #[must_use]
    pub fn defines(&self, name: &str) -> bool {
        self.find(name).is_some()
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
    fn names_and_texts_are_trimmed() {
        let commands = UserCommands::new(vec![Command {
            name: " /hi ".into(),
            func: " hello ".into(),
            show_in_msg_context_menu: false,
        }]);
        assert!(commands.defines("/hi"));
        assert_eq!(commands.list()[0].func, "hello");
    }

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

    /// `TEST(Commands, customCommands)` in tests/src/Commands.cpp.
    #[test]
    fn custom_commands_expand_like_cpp() {
        let cases: &[(&str, &[&str], &str)] = &[
            (
                "simple custom command",
                &["/cmd", "ignored", "words"],
                "simple custom command",
            ),
            (
                "channel name: {channel.name} {channel.name;xd}",
                &[],
                "channel name: forsen forsen",
            ),
            ("msg id: {msg.id}", &[], "msg id: "),
            ("msg id2: {msg.id;lol xd}", &[], "msg id2: lol xd"),
            (
                "context: {ctx;123} and {second-ctx;alt}",
                &[],
                "context: test and alt",
            ),
            (
                "fallback: {non-existing-var;alt} {0}",
                &["/cmd", "ignored"],
                "fallback: {non-existing-var;alt} {0}",
            ),
            (
                "one {1} two {2}three {3}",
                &["/cmd", "a", "b"],
                "one a two bthree ",
            ),
            (
                "{2+} xd {1+} {3} word {4+} 123",
                &["/cmd", "test1", "test2", "test3"],
                "test2 test3 xd test1 test2 test3 test3 word  123",
            ),
            (
                "{2} literally {{1}",
                &["/cmd", "xd", "test"],
                "test literally {1}",
            ),
            ("{1} and {2;two}", &["/cmd", "one"], "one and two"),
            (
                "{1+;test} {2;two} x{3+}y {4+;test 123}",
                &["/cmd", "a", "b"],
                "a b b xy test 123",
            ),
        ];
        let commands = UserCommands::default();
        let variables = Variables {
            channel: "forsen",
            context: &[("ctx", "test"), ("second-ctx", "")],
            ..Default::default()
        };
        for (func, words, expected) in cases {
            assert_eq!(
                commands.expand(words, func, &variables),
                *expected,
                "{func}"
            );
        }
    }

    #[test]
    fn message_context_takes_precedence_and_keeps_selection_separate() {
        let variables = Variables {
            channel: "destiny.gg",
            context: &[("channel.name", "override"), ("element.copytext", "PEPE")],
            ..Default::default()
        };
        assert_eq!(
            UserCommands::default().expand(
                &["/cmd", "selected", "text"],
                "{channel.name} {element.copytext;none} {1+}",
                &variables,
            ),
            "override PEPE selected text"
        );
    }
}
