// SPDX-License-Identifier: MIT
//! Splits command lines and reads their options, like `QProcess::splitCommand` and
//! `QCommandLineParser`, which many commands of the C++ app use.

/// Splits at spaces, except between double quotes. Three quotes in a row stand for one.
pub fn split_command(command: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut argument = String::new();
    let mut quotes = 0;
    let mut quoted = false;
    for c in command.chars() {
        if c == '"' {
            quotes += 1;
            if quotes == 3 {
                quotes = 0;
                argument.push(c);
            }
            continue;
        }
        if quotes == 1 {
            quoted = !quoted;
        }
        quotes = 0;
        if !quoted && c.is_whitespace() {
            if !argument.is_empty() {
                arguments.push(std::mem::take(&mut argument));
            }
        } else {
            argument.push(c);
        }
    }
    if !argument.is_empty() {
        arguments.push(argument);
    }
    arguments
}

/// The options and other words of a command. All options take a value, and `-name` means the same
/// as `--name` (`ParseAsLongOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The options that were given, by their place among the known ones.
    given: Vec<usize>,
    values: Vec<(usize, String)>,
    /// The words that belong to no option.
    pub positional: Vec<String>,
}

impl Options {
    /// Reads the words after a command's name. `known` has the names of each option. Unknown
    /// options are left out. With `only_before_text`, options end at the first other word.
    pub fn parse(words: &[&str], known: &[&[&str]], only_before_text: bool) -> Self {
        let mut options = Self::default();
        let mut is_text = false;
        let mut words = words.iter();
        while let Some(&word) = words.next() {
            if is_text || word == "-" || !word.starts_with('-') {
                options.positional.push(word.to_owned());
                is_text |= only_before_text && !word.starts_with('-');
                continue;
            }
            if word == "--" {
                is_text = true;
                continue;
            }
            let option = word.strip_prefix("--").unwrap_or(&word[1..]);
            let (name, value) = match option.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (option, None),
            };
            let Some(index) = known.iter().position(|names| names.contains(&name)) else {
                continue;
            };
            options.given.push(index);
            if let Some(value) = value.or_else(|| words.next().copied()) {
                options.values.push((index, value.to_owned()));
            }
        }
        options
    }

    /// Whether the option was given, even without a value.
    pub fn is_set(&self, option: usize) -> bool {
        self.given.contains(&option)
    }

    /// All values of an option.
    pub fn values(&self, option: usize) -> Vec<&str> {
        let values = self.values.iter().filter(|(index, _)| *index == option);
        values.map(|(_, value)| value.as_str()).collect()
    }

    /// The last value of an option, or an empty text.
    pub fn value(&self, option: usize) -> &str {
        self.values(option).pop().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_spaces_outside_quotes() {
        assert_eq!(
            split_command(r#"  --player "C:\Program Files\mpv.exe"  -a """x""" "#),
            ["--player", r"C:\Program Files\mpv.exe", "-a", r#""x""#]
        );
    }

    #[test]
    fn reads_options() {
        const KNOWN: [&[&str]; 2] = [&["d", "duration"], &["c", "choice"]];
        let words = [
            "--choice",
            "a b",
            "text",
            "-c=-c",
            "--nope",
            "-duration",
            "1",
            "--",
            "-d",
            "--choice",
        ];
        let options = Options::parse(&words, &KNOWN, false);
        assert_eq!(options.values(1), ["a b", "-c"]);
        assert_eq!(options.value(0), "1");
        assert_eq!(options.positional, ["text", "-d", "--choice"]);

        let options = Options::parse(&["-", "x", "-c", "y"], &KNOWN, true);
        assert_eq!(options.positional, ["-", "x", "-c", "y"]);
        let options = Options::parse(&["-c"], &KNOWN, true);
        assert!(options.is_set(1) && !options.is_set(0));
        assert_eq!(options.value(1), "");
    }
}
