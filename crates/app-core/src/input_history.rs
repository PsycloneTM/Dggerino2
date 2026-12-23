// SPDX-License-Identifier: MIT
//! The messages sent from an input box, recalled with Up and Down (WP-302). Port of the
//! `previousMessage` and `nextMessage` actions of `widgets/splits/SplitInput.cpp`.

/// What was sent, oldest first, and where Up and Down have got to.
#[derive(Debug, Default)]
pub struct InputHistory {
    sent: Vec<String>,
    /// `sent.len()` when at the line being written.
    index: usize,
    /// The unsent line, kept while older messages are shown.
    current: String,
}

impl InputHistory {
    /// Records a sent message, unless it is blank or repeats the last one.
    pub fn add(&mut self, message: &str) {
        if !message.trim().is_empty() && self.sent.last().is_none_or(|last| last != message) {
            self.sent.push(message.to_owned());
        }
        self.index = self.sent.len();
        self.current.clear();
    }

    /// Up: the message before the one shown, given what the box holds now. `None` leaves the
    /// box as it is.
    pub fn previous(&mut self, text: &str) -> Option<&str> {
        let index = self.index.checked_sub(1)?;
        if self.index == self.sent.len() {
            text.clone_into(&mut self.current);
        }
        self.index = index;
        self.sent.get(index).map(String::as_str)
    }

    /// Down: the message after the one shown, and after the newest the unsent line.
    pub fn next(&mut self, text: &str) -> Option<&str> {
        if self.index + 1 < self.sent.len() {
            self.index += 1;
            return self.sent.get(self.index).map(String::as_str);
        }
        let newest = self.sent.last()?;
        self.index = self.sent.len();
        if text == newest {
            return Some(&self.current);
        }
        // something else was typed: that is the unsent line now
        text.clone_into(&mut self.current);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(messages: &[&str]) -> InputHistory {
        let mut history = InputHistory::default();
        for message in messages {
            history.add(message);
        }
        history
    }

    #[test]
    fn up_and_down_return_to_the_unsent_line() {
        let mut history = history(&["one", "two"]);
        assert_eq!(history.previous("draft"), Some("two"));
        assert_eq!(history.previous("two"), Some("one"));
        assert_eq!(history.previous("one"), None);
        assert_eq!(history.next("one"), Some("two"));
        assert_eq!(history.next("two"), Some("draft"));
        assert_eq!(history.next("draft"), None);
    }

    #[test]
    fn blanks_and_repeats_are_not_recorded() {
        let mut history = history(&["one", "one", "  "]);
        assert_eq!(history.previous(""), Some("one"));
        assert_eq!(history.previous("one"), None);
    }

    #[test]
    fn an_edited_newest_message_stays() {
        let mut history = history(&["one"]);
        assert_eq!(history.previous(""), Some("one"));
        assert_eq!(history.next("one more"), None);
        assert_eq!(history.previous("one more"), Some("one"));
        assert_eq!(history.next("one"), Some("one more"));
    }

    #[test]
    fn nothing_sent_leaves_the_box_alone() {
        let mut history = InputHistory::default();
        assert_eq!(history.previous("draft"), None);
        assert_eq!(history.next("draft"), None);
    }
}
