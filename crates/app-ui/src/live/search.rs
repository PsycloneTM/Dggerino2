// SPDX-License-Identifier: MIT
//! The search popup (`SearchPopup`): the recent messages that match what is typed, with the
//! filters of the C++ (`from:`, `has:link`, `is:`, `regex:` and the rest).

use chat_rules::predicates::parse_search;
use gpui::prelude::*;
use gpui::{Context, Div, div};

use super::ChatWindow;

impl ChatWindow {
    /// Shows the messages that match the search box.
    pub(super) fn fill_search(&mut self, cx: &mut Context<Self>) {
        let predicates = parse_search(&self.search_query);
        // what the split holds, so its filters and "Clear Messages" count (`SearchPopup`)
        let Some(source) = &self.search_source else {
            return;
        };
        let found: Vec<_> = source
            .read(cx)
            .messages()
            .filter(|message| {
                predicates
                    .iter()
                    .all(|predicate| predicate.applies_to(message))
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
