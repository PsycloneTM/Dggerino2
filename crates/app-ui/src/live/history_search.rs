// SPDX-License-Identifier: MIT
//! `incremental-search-history`: the history search of `widgets/splits/SplitInput.cpp`.

use app_core::input_history::Found;
use gpui::{Context, Window};

use super::ChatWindow;

/// A search in progress.
pub(super) struct HistorySearch {
    backwards: bool,
    looping: bool,
    query: String,
    /// "1/3", "no match" or nothing.
    pub(super) status: String,
}

impl ChatWindow {
    /// The hotkey: starts a search, or goes to the next match of the one running.
    pub(super) fn search_history(
        &mut self,
        backwards: bool,
        looping: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(search) = &mut self.searching {
            search.backwards = backwards;
            search.looping = looping;
            let found = self.history.search_step(backwards, looping);
            let (message, status) = shown(found);
            search.status = status;
            if let Some(message) = message {
                self.input
                    .update(cx, |input, cx| input.set_text(&message, window, cx));
            }
        } else {
            self.history.start_search();
            self.searching = Some(HistorySearch {
                backwards,
                looping,
                query: String::new(),
                status: String::new(),
            });
            self.history_search
                .update(cx, |input, cx| input.reset(window, cx));
            let focus = self.history_search.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The search box changed, or only blinked.
    pub(super) fn history_query_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.history_search.read(cx).content.to_string();
        let Some(search) = &mut self.searching else {
            return;
        };
        if search.query == text {
            return;
        }
        let found = self.history.search(&text, search.backwards, search.looping);
        let (message, status) = shown(found);
        search.status = if text.is_empty() {
            String::new()
        } else {
            status
        };
        search.query = text;
        if let Some(message) = message {
            self.input
                .update(cx, |input, cx| input.set_text(&message, window, cx));
        }
        cx.notify();
    }

    /// Closes the search box and leaves the message found in the input box.
    pub(super) fn end_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.take().is_none() {
            return;
        }
        if self.history_search.read(cx).focus_handle.is_focused(window) {
            let typing = self.input.read(cx).focus_handle.clone();
            window.focus(&typing, cx);
        }
        cx.notify();
    }
}

/// What to put in the input box, and the status next to the search box.
fn shown(found: Option<Found<'_>>) -> (Option<String>, String) {
    match found {
        Some(found) => (
            Some(found.message.to_owned()),
            format!("{}/{}", found.number, found.total),
        ),
        None => (None, "no match".to_owned()),
    }
}
