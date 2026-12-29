// SPDX-License-Identifier: MIT
//! The list of emotes or users that `:` or `@` opens above the input box. Replaces
//! `src/widgets/splits/InputCompletionPopup.*`, `InputCompletionItem.*` and the popup handling of
//! `SplitInput.cpp`. Owner: WP-302.
//!
//! The names are asked for when the list opens and narrowed here as the word is typed. It looks
//! as the C++ popup does: a box of a fixed size above the middle of the input, with four rows.

use std::{cell::RefCell, ops::Range, rc::Rc};

use app_core::completion::{Cycle, NameKind, Options, is_first_word, listed_names, name_query};
use chat_images::ImageSet;
use chat_model::emote::EmotePtr;
use chat_rules::completion::{EmoteItem, UserItem};
use gpui::prelude::*;
use gpui::{
    Bounds, ClickEvent, Context, Div, ScrollEvent, Stateful, Window, canvas, div, point, px, rgb,
    size,
};

use super::{ChatWindow, Command, replies::Reply};
use crate::{
    images::{PaintImage, RenderCache},
    twitch::Chat,
};

/// One name that a word can complete to: an emote, an emoji or a user.
#[derive(Debug, Clone)]
pub(super) struct Name {
    /// What the word is compared with.
    pub(super) search: String,
    /// What Tab puts in the box.
    pub(super) tab: String,
    pub(super) shown: String,
    /// Whose emote it is.
    pub(super) provider: &'static str,
    pub(super) emoji: bool,
    pub(super) emote: Option<EmotePtr<ImageSet>>,
}

impl Name {
    /// An emote of destiny.gg.
    pub(super) fn dgg((name, emote): (String, EmotePtr<ImageSet>)) -> Self {
        Self {
            provider: "Destiny.gg",
            emote: Some(emote),
            ..Self::user(name)
        }
    }

    /// An emote of Kick.
    pub(super) fn kick(name: String, emote: EmotePtr<ImageSet>) -> Self {
        Self {
            provider: "Kick Emote",
            emote: Some(emote),
            ..Self::user(name)
        }
    }

    pub(super) fn user(name: String) -> Self {
        Self {
            search: name.clone(),
            tab: name.clone(),
            shown: name,
            provider: "",
            emoji: false,
            emote: None,
        }
    }

    pub(super) fn emote_item(&self) -> EmoteItem<'_> {
        EmoteItem {
            search_name: &self.search,
            tab_name: &self.tab,
            display_name: &self.shown,
            provider: self.provider,
            is_emoji: self.emoji,
            zero_width: self.emote.as_ref().is_some_and(|emote| emote.zero_width),
        }
    }

    /// `InputCompletionItem::insertionText`: an emoji is put in as itself.
    fn inserted(&self) -> &str {
        match &self.emote {
            Some(emote) if self.emoji => &emote.name.0,
            _ => &self.shown,
        }
    }
}

/// The names of one kind.
pub(super) type Names = Vec<Name>;

/// How the name of a user is written on Twitch and Kick. destiny.gg uses the bare name.
#[derive(Debug, Clone, Copy)]
struct Mention {
    comma: bool,
}

/// Rows on screen at once.
const SHOWN: usize = 4;
/// `GenericListItem::ICON_SIZE`, the height of a row.
const ROW: f32 = 32.0;
/// The room round an emote, and left of a name.
const MARGIN: f32 = 4.0;
/// The size of the popup, which the zoom leaves alone.
const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 150.0;
/// The margins of its layout.
const PADDING: f32 = 11.0;
const LIST_WIDTH: f32 = WIDTH - 2.0 * PADDING;
/// The scroll bar and the gap left of it.
const BAR: f32 = 10.0;
const BAR_GAP: f32 = 4.0;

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
    /// Rows of wheel movement not yet scrolled.
    wheel: f32,
    /// `None` on destiny.gg.
    mention: Option<Mention>,
    /// The mention that a reply begins with.
    reply: String,
    images: Rc<RefCell<RenderCache>>,
}

impl NameList {
    // `SplitInput::insertCompletionText` drops the @ on destiny.gg. A click can arrive before
    // the observer has refreshed the popup for a changed draft.
    fn choice(&self, text: &str, cursor: Option<usize>, index: usize) -> Option<Cycle> {
        if cursor != Some(self.range.end) || text.get(self.range.clone())? != self.query {
            return None;
        }
        let names = self.names.as_ref()?;
        let mention = self.mention.filter(|_| self.kind == NameKind::User);
        let first = is_first_word(text.get(..self.range.end)?, &self.reply);
        let written = |name: &Name| match mention {
            Some(mention) if mention.comma && first => format!("@{}, ", name.shown),
            Some(_) => format!("@{} ", name.shown),
            None => format!("{} ", name.inserted()),
        };
        let candidates = self
            .found
            .iter()
            .map(|&at| names.get(at).map(written))
            .collect::<Option<Vec<_>>>()?;
        Cycle::chosen(text, self.range.clone(), candidates, index)
    }
}

#[derive(Debug, PartialEq)]
enum PopupAction {
    MoveUp,
    MoveDown,
    Choose(usize),
    Dismiss,
}

impl NameList {
    fn action(&self, key: &str) -> Option<PopupAction> {
        self.found.get(self.selected)?;
        match key {
            "up" => Some(PopupAction::MoveUp),
            "down" => Some(PopupAction::MoveDown),
            "enter" | "tab" => Some(PopupAction::Choose(self.selected)),
            "escape" => Some(PopupAction::Dismiss),
            _ => None,
        }
    }
}

/// The positions in `names` that fit `query`.
fn found(kind: NameKind, query: &str, names: &[Name], options: Options) -> Vec<usize> {
    match kind {
        NameKind::Emote => {
            let emotes: Vec<_> = names.iter().map(Name::emote_item).collect();
            listed_names(kind, query, &emotes, &[], options)
        }
        NameKind::User => {
            let lower: Vec<_> = names.iter().map(|name| name.shown.to_lowercase()).collect();
            let users: Vec<_> = names
                .iter()
                .zip(&lower)
                .map(|(name, lower)| UserItem {
                    lower,
                    display: &name.shown,
                })
                .collect();
            listed_names(kind, query, &[], &users, options)
        }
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
        let twitch = self.active_twitch();
        let mut options = self.completion;
        // `/mentions` and the like have no users to list
        options.user_popup &= !matches!(twitch, Some(Chat::Special(_)));
        let asked = name_query(&text, cursor, options).filter(|_| !cycling);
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
                let kick = self.active_kick();
                if twitch.is_none() && kick.is_none() {
                    // Fails only if the chat thread is gone.
                    let _ = self.typed.send(Command::Names(kind));
                }
                let mention = if kick.is_some() {
                    Some(Mention { comma: false })
                } else {
                    twitch.as_ref().map(|_| Mention {
                        comma: self.mentions_with_comma(),
                    })
                };
                self.names = Some(NameList {
                    kind,
                    range,
                    query,
                    names: None,
                    found: Vec::new(),
                    selected: 0,
                    first: 0,
                    wheel: 0.0,
                    mention,
                    reply: self.reply().map(Reply::mention).unwrap_or_default(),
                    images: Default::default(),
                });
                if let Some(chat) = twitch {
                    let names = self.twitch_names(kind, &chat);
                    self.names_arrived(kind, names, cx);
                } else if let Some(slug) = kick {
                    let names = self.kick.names(&slug, kind);
                    self.names_arrived(kind, names, cx);
                }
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
        list.found = found(list.kind, &list.query, names, self.completion);
        list.selected = 0;
        list.first = 0;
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
        list.first = list
            .first
            .clamp(list.selected.saturating_sub(SHOWN - 1), list.selected);
        cx.notify();
    }

    /// The wheel scrolls the list and leaves the selection where it is.
    fn scroll_names(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(list) = &mut self.names else {
            return;
        };
        list.wheel -= f32::from(event.delta.pixel_delta(px(ROW)).y) / ROW;
        let rows = list.wheel.trunc();
        list.wheel -= rows;
        let last = list.found.len().saturating_sub(SHOWN);
        list.first = list.first.saturating_add_signed(rows as isize).min(last);
        cx.stop_propagation();
        cx.notify();
    }

    /// A key while the list shows names. False if it is for the input.
    pub(super) fn names_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.names.as_ref().and_then(|list| list.action(key)) {
            Some(PopupAction::MoveUp) => self.move_name(false, cx),
            Some(PopupAction::MoveDown) => self.move_name(true, cx),
            Some(PopupAction::Choose(index)) => self.choose_name(index, window, cx),
            Some(PopupAction::Dismiss) => {
                self.names = None;
                cx.notify();
            }
            None => return false,
        }
        true
    }

    /// Puts the name at `index` of the list in place of the word. Further Tabs go through the
    /// list, as `continueCompletion` does.
    fn choose_name(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.names.take() else {
            return;
        };
        let input = self.input.read(cx);
        self.cycle = list.choice(&input.content, input.cursor(), index);
        self.apply_completion(window, cx);
        cx.notify();
    }

    /// `InputCompletionItem::paint`.
    fn name_row(&self, list: &NameList, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let names = list.names.as_deref().unwrap_or_default();
        let name = list.found.get(index).and_then(|&at| names.get(at));
        let emote = name.and_then(|name| name.emote.as_ref());
        let (name, provider) = name.map_or(("", ""), |name| (&name.shown, name.provider));
        let mut selection = self.color("accent");
        selection.a = 100.0 / 255.0;
        let row = div()
            .id(("name", index))
            .debug_selector(|| format!("name-{index}"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW))
            .whitespace_nowrap()
            .when(index == list.selected, |row| row.bg(selection))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose_name(index, window, cx);
            }));
        let Some(emote) = emote else {
            return row.pl(px(MARGIN)).child(name.to_owned());
        };
        let image = emote.images.get_image(2.0).clone();
        let height = ROW - 2.0 * MARGIN;
        let width = image
            .bitmap_or_load()
            .filter(|bitmap| bitmap.height() > 0)
            .map_or(height, |bitmap| {
                (height * bitmap.width() as f32 / bitmap.height() as f32).floor()
            });
        let images = list.images.clone();
        let picture = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let bitmap = image.current_bitmap();
                // until it is loaded, and while it moves
                if bitmap.is_none() || image.animated() {
                    window.request_animation_frame();
                }
                let Some(data) = bitmap.and_then(|bitmap| images.borrow_mut().get(bitmap)) else {
                    return;
                };
                let area = Bounds::new(
                    point(bounds.origin.x, bounds.origin.y),
                    size(bounds.size.width, bounds.size.height),
                );
                if let Err(error) =
                    window.paint_image(area, area, Default::default(), data, 0, false)
                {
                    tracing::warn!(%error, "could not paint an image");
                }
            },
        )
        .absolute()
        .left(px(MARGIN))
        .top(px(MARGIN))
        .w(px(width))
        .h(px(height));
        // `topRight` of the picture is its last column
        row.pl(px(MARGIN + width - 1.0 + MARGIN))
            .child(picture)
            .child(format!("{name} - {provider}"))
    }

    /// The popup, above the middle of the input box.
    pub(super) fn names_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.names.as_ref().filter(|list| !list.found.is_empty())?;
        let count = list.found.len();
        let rows: Vec<_> = (list.first..count.min(list.first + SHOWN))
            .map(|index| self.name_row(list, index, cx))
            .collect();
        let inside = HEIGHT - 2.0 * PADDING;
        let bar = (count > SHOWN).then(|| {
            let mut handle = self.color("accent");
            handle.a = 100.0 / 255.0;
            let length = (inside * SHOWN as f32 / count as f32).max(8.0);
            let top = (inside - length) * list.first as f32 / (count - SHOWN) as f32;
            div()
                .absolute()
                // the border takes the first pixel of the margin
                .right(px(PADDING - 1.0))
                .top(px(PADDING - 1.0 + top))
                .w(px(BAR))
                .h(px(length))
                .rounded(px(4.0))
                .bg(handle)
        });
        let width = match bar {
            Some(_) => LIST_WIDTH - BAR - BAR_GAP,
            None => LIST_WIDTH,
        };
        let popup = div()
            .id("names")
            .debug_selector(|| "names".to_owned())
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .occlude()
            .border_1()
            .border_color(rgb(0x99_99_99))
            .bg(self.color("window.background"))
            .text_color(self.color("window.text"))
            .font_family(crate::fonts::DEFAULT_FAMILY)
            .text_size(self.scaled(12.0))
            .line_height(self.scaled(16.0))
            .on_scroll(cx.listener(|this, event, _, cx| this.scroll_names(event, cx)))
            .child(
                div()
                    .absolute()
                    .left(px(PADDING - 1.0))
                    .top(px(PADDING - 1.0))
                    .w(px(width))
                    .h(px(inside))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .children(bar);
        Some(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(popup),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup(text: &str, words: &[&str]) -> NameList {
        let options = Options::default();
        let (kind, range) = name_query(text, text.len(), options).unwrap();
        let query = text[range.clone()].to_owned();
        let names: Names = words
            .iter()
            .map(|name| Name::user((*name).to_owned()))
            .collect();
        NameList {
            kind,
            range,
            found: found(kind, &query, &names, options),
            query,
            names: Some(names),
            mention: None,
            reply: String::new(),
            selected: 0,
            first: 0,
            wheel: 0.0,
            images: Default::default(),
        }
    }

    #[test]
    fn popup_selection_cycles_in_place() {
        for (text, words, index, expected) in [
            ("@zz", ["zzfirst", "zzsecond"], 1, ["zzsecond ", "zzfirst "]),
            (
                "previous\n@zz",
                ["zzfirst", "zzsecond"],
                0,
                ["previous\nzzfirst ", "previous\nzzsecond "],
            ),
            (":⚽", ["⚽", "⚽more"], 0, ["⚽ ", "⚽more "]),
        ] {
            let list = popup(text, &words);
            let mut draft = text.to_owned();
            let mut cycle = list.choice(text, Some(text.len()), index).unwrap();
            for value in expected {
                let (range, word) = cycle.apply();
                draft.replace_range(range, &word);
                assert_eq!(draft, value);
                assert!(cycle.continues(&draft, draft.len()));
                cycle.step(false);
            }
        }
    }

    #[test]
    fn twitch_mentions_keep_the_at() {
        for (text, comma, expected) in [
            ("@paj", true, "@pajlada, "),
            ("@paj", false, "@pajlada "),
            ("hi @paj", true, "hi @pajlada "),
            ("@forsen @paj", true, "@forsen @pajlada, "),
            ("@forsen test @paj", true, "@forsen test @pajlada "),
        ] {
            let mut list = popup(text, &["pajlada"]);
            list.reply = "@forsen ".to_owned();
            list.mention = Some(Mention { comma });
            let mut cycle = list.choice(text, Some(text.len()), 0).unwrap();
            let mut draft = text.to_owned();
            let (range, word) = cycle.apply();
            draft.replace_range(range, &word);
            assert_eq!(draft, expected);
        }
    }

    #[test]
    fn stale_selection_leaves_the_draft_alone() {
        let list = popup("@zz", &["zzfirst"]);
        assert!(list.choice("@xx", Some(3), 0).is_none());
        assert!(list.choice("@zz", Some(1), 0).is_none());
        assert!(list.choice("@zz", None, 0).is_none());
    }

    #[test]
    fn empty_name_popup_leaves_input_keys_available() {
        let users = ["pajlada"];
        let empty = popup("@nothing", &users);
        assert_eq!(empty.action("enter"), None);
        assert_eq!(empty.action("f6"), None);
        let matching = popup("@paj", &users);
        for key in ["enter", "tab"] {
            assert_eq!(matching.action(key), Some(PopupAction::Choose(0)));
        }
        assert_eq!(matching.action("escape"), Some(PopupAction::Dismiss));
    }
}
