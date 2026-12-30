// SPDX-License-Identifier: MIT
//! The search popup (`SearchPopup`): the recent messages that match what is typed, with the
//! filters of the C++ (`from:`, `has:link`, `is:`, `regex:` and the rest).

use chat_rules::predicates::parse_search;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, Window, div};

use super::{BannerView, ChatWindow, PopupKind};
use crate::channel_view::message_key;

impl ChatWindow {
    /// Searches the selected split, or with `everywhere` all of them (`showSearch`).
    pub(super) fn open_search(&mut self, everywhere: bool, cx: &mut Context<Self>) {
        self.search_everywhere = everywhere;
        self.open_popup(PopupKind::Search, cx);
    }

    /// Selects the split that holds the message named `key` and scrolls to it
    /// (`goToMessage`). The split that was searched, or behind the user card, is tried first.
    pub(super) fn go_to_message(
        &mut self,
        key: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let holds = |view: &Entity<BannerView>, cx: &Context<Self>| {
            view.read(cx)
                .messages()
                .any(|message| message_key(message) == key)
        };
        let first = std::iter::once(self.view.clone()).chain(self.search_sources.clone());
        let Some(view) = first.chain(self.split_views()).find(|view| holds(view, cx)) else {
            return;
        };
        let place = self.panes.iter().find_map(|(&tab, panes)| {
            let index = panes
                .iter()
                .position(|pane| pane.as_ref().is_some_and(|pane| pane.view == view))?;
            Some((tab, index))
        });
        if let Some((tab, index)) = place {
            if self.tabs.selected() != Some(tab) {
                self.switch_tab(cx, |tabs| tabs.select(tab));
            }
            self.select_split(index, cx);
            self.sync_panes(window, cx);
        }
        view.update(cx, |view, cx| view.scroll_to_message(key, cx));
        window.activate_window();
    }

    /// Shows the messages that match the search box.
    pub(super) fn fill_search(&mut self, cx: &mut Context<Self>) {
        let predicates = parse_search(&self.search_query);
        // what the splits hold, so their filters and "Clear Messages" count (`SearchPopup`).
        // Splits share their messages, so each is taken once.
        let mut seen = std::collections::HashSet::new();
        let mut found: Vec<_> = self
            .search_sources
            .iter()
            .flat_map(|source| source.read(cx).messages())
            .filter(|message| seen.insert(message_key(message)))
            .filter(|message| {
                predicates
                    .iter()
                    .all(|predicate| predicate.applies_to(message))
            })
            .cloned()
            .collect();
        found.sort_by_key(|message| message.timestamp_ms);
        self.search_view.update(cx, |view, cx| {
            view.clear_messages(cx);
            for message in found {
                view.push(message, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn search_body(&self, cx: &mut Context<Self>) -> Div {
        let input = if self.appearance.theme.is_light() {
            div().child(self.search_input.clone())
        } else {
            self.clearable_box("clear-search", &self.search_input, cx)
        };
        // the palette's window colour, unlike the theme's, unless that is light
        let dark = !self.appearance.theme.is_light();
        div()
            .when(dark, |body| body.bg(gpui::rgb(0x0016_1616)))
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_none().p(self.scaled(8.0)).child(input))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.search_view.clone()),
            )
    }
}
