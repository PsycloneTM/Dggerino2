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
    search: Search,
}

/// The state of `incremental-search-history`.
#[derive(Debug, Default)]
struct Search {
    /// Where Up and Down were when the search started.
    anchor: usize,
    /// The messages that contain the query, oldest first.
    found: Vec<usize>,
    /// Which of `found` is shown; -1 or `found.len()` when past an end.
    at: isize,
}

/// A message found by a search.
#[derive(Debug, PartialEq, Eq)]
pub struct Found<'a> {
    /// The message as it was sent.
    pub message: &'a str,
    /// 1 for the newest of the matches.
    pub number: usize,
    /// How many messages match.
    pub total: usize,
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

impl InputHistory {
    /// `startHistorySearch`: searches go from where Up and Down are now.
    pub fn start_search(&mut self) {
        self.search = Search {
            anchor: self.index,
            ..Search::default()
        };
    }

    /// `refreshHistorySearch`: the query changed. `None` if nothing matches in that direction.
    pub fn search(&mut self, query: &str, backwards: bool, looping: bool) -> Option<Found<'_>> {
        self.search.found.clear();
        if query.is_empty() {
            return None;
        }
        let anchor = self.search.anchor;
        self.index = anchor;
        let query = query.to_lowercase();
        let mut closest = -1;
        for (index, message) in self.sent.iter().enumerate() {
            if message.to_lowercase().contains(&query) {
                self.search.found.push(index);
            }
            if index == anchor {
                closest = self.search.found.len().cast_signed() - 1;
            }
        }
        if anchor >= self.sent.len() {
            closest = self.search.found.len().cast_signed() - 1;
        }
        // Forwards starts at the first match that is not before the anchor.
        let shown = usize::try_from(closest)
            .ok()
            .and_then(|at| self.search.found.get(at));
        if !backwards && shown.is_some_and(|&index| index != anchor) {
            closest += 1;
        }
        self.search.at = closest;
        self.select(backwards, looping)
    }

    /// `cycleHistorySearch`: the next match, older if `backwards`.
    pub fn search_step(&mut self, backwards: bool, looping: bool) -> Option<Found<'_>> {
        self.search.at += if backwards { -1 } else { 1 };
        self.select(backwards, looping)
    }

    fn select(&mut self, backwards: bool, looping: bool) -> Option<Found<'_>> {
        let total = self.search.found.len();
        let end = total.cast_signed();
        if looping {
            if backwards && self.search.at < 0 {
                self.search.at = end - 1;
            } else if !backwards && self.search.at >= end {
                self.search.at = 0;
            }
        }
        self.search.at = self.search.at.clamp(-1, end);
        let at = usize::try_from(self.search.at).ok()?;
        let index = *self.search.found.get(at)?;
        self.index = index;
        Some(Found {
            message: self.sent.get(index)?,
            number: total - at,
            total,
        })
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
    fn search_steps_through_matches_and_loops() {
        let mut history = history(&["Kappa one", "two", "kappa three"]);
        history.start_search();
        let found = |history: Option<Found<'_>>| history.map(|f| (f.message.to_owned(), f.number));
        assert_eq!(
            found(history.search("KAPPA", true, false)),
            Some(("kappa three".to_owned(), 1))
        );
        assert_eq!(
            found(history.search_step(true, false)),
            Some(("Kappa one".to_owned(), 2))
        );
        assert_eq!(found(history.search_step(true, false)), None);
        assert_eq!(
            found(history.search_step(true, true)),
            Some(("kappa three".to_owned(), 1))
        );
        assert_eq!(found(history.search("missing", true, true)), None);
    }

    #[test]
    fn nothing_sent_leaves_the_box_alone() {
        let mut history = InputHistory::default();
        assert_eq!(history.previous("draft"), None);
        assert_eq!(history.next("draft"), None);
    }
}
