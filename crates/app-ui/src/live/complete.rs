// SPDX-License-Identifier: MIT
//! The list of emotes or users that `:` or `@` opens above the input box. Replaces
//! `src/widgets/splits/InputCompletionPopup.*`, `InputCompletionItem.*` and the popup handling of
//! `SplitInput.cpp`. Owner: WP-302.
//!
//! The names are asked for when the list opens and narrowed here as the word is typed. It shows
//! a few rows at a time, each a passive view, so that emotes draw and animate as in the chat.

use std::{ops::Range, sync::Arc};

use app_core::completion::{Cycle, NameKind, listed_names, name_query};
use chat_images::ImageSet;
use chat_model::{
    element::{MessageColor, MessageElement},
    emote::EmotePtr,
    message::Message,
};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Entity, ScrollWheelEvent, Stateful, Window, div, px};

use super::{
    BannerView, ChatWindow, Command, Flags, banner_text, banner_view, lists::text_element,
};

/// The names of one kind, each with the image of an emote.
pub(super) type Names = Vec<(String, Option<EmotePtr<ImageSet>>)>;

/// Rows on screen at once.
const SHOWN: usize = 6;

pub(super) struct NameList {
    kind: NameKind,
    /// The bytes of the input that a choice replaces.
    range: Range<usize>,
    /// Those bytes.
    query: String,
    /// `None` until the chat thread has sent them.
    names: Option<Names>,
    /// The positions in `names` that fit the query.
    found: Vec<usize>,
    /// Which of `found` is selected.
    selected: usize,
    /// The first of `found` on screen.
    first: usize,
    rows: Vec<Entity<BannerView>>,
}

impl NameList {
    /// The views on screen, which need the animation clock.
    pub(super) fn rows(&self) -> impl Iterator<Item = &Entity<BannerView>> {
        self.rows.iter()
    }
}

impl ChatWindow {
    /// Opens, narrows or closes the list after the input changed or its cursor moved.
    pub(super) fn update_names(&mut self, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let now = input
            .cursor()
            .map(|cursor| (input.content.to_string(), cursor));
        let Some((text, cursor)) = now else {
            // Text is selected or being composed.
            self.names_for = Default::default();
            if self.names.take().is_some() {
                cx.notify();
            }
            return;
        };
        // The input also notifies to blink, and a list closed with Escape must stay closed.
        if self.names_for.0 == text && self.names_for.1 == cursor {
            return;
        }
        // Not while Tab goes through candidates.
        let cycling = self
            .cycle
            .as_ref()
            .is_some_and(|cycle| cycle.continues(&text, cursor));
        let asked = name_query(&text, cursor, self.completion).filter(|_| !cycling);
        let asked = asked.map(|(kind, range)| (kind, text[range.clone()].to_owned(), range));
        self.names_for = (text, cursor);
        let Some((kind, query, range)) = asked else {
            if self.names.take().is_some() {
                cx.notify();
            }
            return;
        };
        match &mut self.names {
            Some(list) if list.kind == kind => {
                list.query = query;
                list.range = range;
                self.filter_names(cx);
            }
            _ => {
                // Fails only if the chat thread is gone.
                let _ = self.typed.send(Command::Names(kind));
                self.names = Some(NameList {
                    kind,
                    range,
                    query,
                    names: None,
                    found: Vec::new(),
                    selected: 0,
                    first: 0,
                    rows: Vec::new(),
                });
                cx.notify();
            }
        }
    }

    pub(super) fn names_arrived(&mut self, kind: NameKind, names: Names, cx: &mut Context<Self>) {
        if let Some(list) = self.names.as_mut().filter(|list| list.kind == kind) {
            list.names = Some(names);
            self.filter_names(cx);
        }
    }

    fn filter_names(&mut self, cx: &mut Context<Self>) {
        let Some(list) = &mut self.names else {
            return;
        };
        let Some(names) = &list.names else {
            return;
        };
        let words: Vec<&str> = names.iter().map(|(name, _)| name.as_str()).collect();
        list.found = listed_names(list.kind, &list.query, &words, self.completion);
        list.selected = 0;
        list.first = 0;
        self.fill_name_rows(cx);
    }

    /// Makes the views of the rows on screen.
    fn fill_name_rows(&mut self, cx: &mut Context<Self>) {
        let Some(list) = &mut self.names else {
            return;
        };
        let Some(names) = &list.names else {
            return;
        };
        list.rows = list
            .found
            .iter()
            .skip(list.first)
            .take(SHOWN)
            .filter_map(|&at| names.get(at))
            .map(|(name, emote)| {
                let mut message = Message::new();
                let label = match emote {
                    Some(emote) => {
                        message.elements.push(MessageElement::emote(
                            emote.clone(),
                            Flags::EMOTE_IMAGE,
                            MessageColor::Text,
                        ));
                        format!("{name} - Destiny.gg")
                    }
                    None => name.clone(),
                };
                message.message_text.clone_from(&label);
                message
                    .elements
                    .push(text_element(&label, MessageColor::Text));
                let view = cx.new(|_| banner_view(&self.appearance, 1.0));
                view.update(cx, |view, cx| {
                    // The row takes the click.
                    view.set_passive();
                    view.push(Arc::new(message), cx);
                });
                view
            })
            .collect();
        cx.notify();
    }

    /// Moves the selection, wrapping around, and scrolls to keep it on screen.
    fn move_name(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(list) = &mut self.names else {
            return;
        };
        let count = list.found.len();
        if count == 0 {
            return;
        }
        list.selected = (list.selected + if down { 1 } else { count - 1 }) % count;
        let first = list
            .first
            .clamp(list.selected.saturating_sub(SHOWN - 1), list.selected);
        if first == list.first {
            cx.notify();
        } else {
            list.first = first;
            self.fill_name_rows(cx);
        }
    }

    /// A key while the list shows names. False if it is for the input.
    pub(super) fn names_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(list) = self.names.as_ref().filter(|list| !list.found.is_empty()) else {
            return false;
        };
        let selected = list.selected;
        match key {
            "up" => self.move_name(false, cx),
            "down" => self.move_name(true, cx),
            "enter" | "tab" => self.choose_name(selected, window, cx),
            "escape" => {
                self.names = None;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// Puts the name at `index` of the list in place of the word. Further Tabs go through the
    /// list, as `continueCompletion` does.
    fn choose_name(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.names.take() else {
            return;
        };
        let Some(names) = &list.names else {
            return;
        };
        let candidates = list
            .found
            .iter()
            .filter_map(|&at| names.get(at))
            .map(|(name, _)| format!("{name} "))
            .collect();
        let text = self.input.read(cx).content.to_string();
        self.cycle = Cycle::chosen(&text, list.range.clone(), candidates, index);
        self.apply_completion(window, cx);
        cx.notify();
    }

    fn name_row(
        &self,
        index: usize,
        view: &Entity<BannerView>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self
            .names
            .as_ref()
            .is_some_and(|list| list.selected == index);
        let accent = self.color("accent");
        div()
            .id(("name", index))
            .px(self.scaled(4.0))
            .cursor_pointer()
            .when(selected, |row| row.bg(accent))
            .child(banner_text(view, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose_name(index, window, cx);
            }))
    }

    /// The list, over the bottom of the chat.
    pub(super) fn names_layer(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let list = self.names.as_ref().filter(|list| !list.found.is_empty())?;
        let rows: Vec<_> = list
            .rows
            .iter()
            .enumerate()
            .map(|(at, view)| self.name_row(list.first + at, view, cx))
            .collect();
        Some(
            div()
                .id("names")
                .absolute()
                .bottom_0()
                .left(px(8.0))
                .right(px(8.0))
                .occlude()
                .border_1()
                .border_color(self.color("splits.messageSeperator"))
                .bg(self.color("splits.background"))
                .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                    let down = event.delta.pixel_delta(px(18.0)).y;
                    if down != px(0.0) {
                        this.move_name(down < px(0.0), cx);
                    }
                }))
                .children(rows),
        )
    }
}
