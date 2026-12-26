// SPDX-License-Identifier: MIT
//! The search popup (`SearchPopup`): the recent messages that match what is typed. A word must
//! be in the message, and `from:name,other` keeps only what those people said. The other
//! filters of the C++ are missing.

use gpui::prelude::*;
use gpui::{Context, Div, div};

use super::ChatWindow;

/// Whether a message by `login` or `name` that reads `text` is what `query` asks for.
fn matches(query: &str, login: &str, name: &str, text: &str) -> bool {
    let login = login.to_lowercase();
    let name = name.to_lowercase();
    let text = text.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| match word.strip_prefix("from:") {
            Some(authors) => authors
                .split(',')
                .any(|author| !author.is_empty() && (author == login || author == name)),
            None => text.contains(word),
        })
}

impl ChatWindow {
    /// Shows the messages that match the search box.
    pub(super) fn fill_search(&mut self, cx: &mut Context<Self>) {
        let query = &self.search_query;
        let found: Vec<_> = self
            .backlog
            .iter()
            .filter(|message| {
                matches(
                    query,
                    &message.login_name,
                    &message.display_name,
                    &message.search_text,
                )
            })
            .cloned()
            .collect();
        self.search_view.update(cx, |view, cx| {
            view.clear_messages(cx);
            for message in found {
                view.push(message, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn search_body(&self) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.search_box(&self.search_input))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.search_view.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn words_and_authors_must_all_match() {
        let found = |query| matches(query, "cake", "Cake", "cake Cake: Hello there");
        assert!(found(""));
        assert!(found("HELLO there"));
        assert!(found("from:someone,cake hello"));
        assert!(!found("from:someone hello"));
        assert!(!found("hello goodbye"));
    }
}
