// SPDX-License-Identifier: MIT
//! The quick switcher (`widgets/dialogs/switcher/QuickSwitcherPopup`), drawn over the window.
//! With nothing typed it lists the tabs visited before, the latest first, followed by New tab;
//! otherwise it lists matching tabs, and offers the Twitch channel of that name in a new tab or
//! popup. Text that is part of "destiny.gg" offers that channel too.

use app_core::{notebook::TabId, window_layout::TabDescriptor};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, Focusable, KeyDownEvent, MouseButton, ScrollEvent,
    Subscription, Window, div,
};

use super::{ChatWindow, change_channel::named_split, input_style, tabs};
use crate::input;

/// The box's width at scale 1.
const WIDTH: f32 = 360.0;
/// The rows drawn at once.
const ROWS: usize = 10;
/// The wheel's travel that scrolls one row, at scale 1.
const ROW_HEIGHT: f32 = 20.0;
const CHANNEL: &str = "destiny.gg";

pub(super) struct Switcher {
    input: Entity<input::TextInput>,
    query: String,
    /// The entry Enter takes.
    at: usize,
    /// The first entry drawn.
    first: usize,
    /// Wheel travel that has not made up a row yet.
    wheel: f32,
    _events: Subscription,
}

/// One entry in the quick switcher. The new-tab action is always available when the search is
/// empty, and appears for queries that mention a new tab.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Tab {
        tab: TabId,
        split: Option<usize>,
    },
    NewTab,
    /// A channel in a new tab, or in a popup window.
    NewChannel {
        name: String,
        popup: bool,
    },
}

/// A tab as it is searched.
struct Searched {
    id: TabId,
    title: String,
    splits: Vec<String>,
}

/// The entries for `query`. `visited` is used while nothing is typed.
fn entries(tabs: &[Searched], visited: &[TabId], query: &str) -> Vec<Entry> {
    let mut found: Vec<Entry> = if query.is_empty() {
        visited
            .iter()
            .map(|&tab| Entry::Tab { tab, split: None })
            .collect()
    } else {
        let query = query.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        tabs.iter()
            .filter_map(|tab| {
                let split = tab.splits.iter().position(|name| has(name));
                (split.is_some() || has(&tab.title)).then_some(Entry::Tab { tab: tab.id, split })
            })
            .collect()
    };

    let asked = query.trim().to_lowercase();
    if "new tab".contains(&asked) {
        found.push(Entry::NewTab);
    }
    if !asked.is_empty() {
        let dgg = CHANNEL.contains(&asked).then_some(CHANNEL);
        let twitch = (asked != CHANNEL).then_some(query);
        for name in twitch.into_iter().chain(dgg) {
            found.extend([false, true].map(|popup| Entry::NewChannel {
                name: name.to_owned(),
                popup,
            }));
        }
    }
    found
}

fn searched(id: TabId, tab: &TabDescriptor) -> Searched {
    let (_, splits) = tabs::indexed(tab.root.clone());
    Searched {
        id,
        title: tabs::title(tab),
        splits: splits
            .iter()
            .map(|split| tabs::split_name(split).to_owned())
            .collect(),
    }
}

impl ChatWindow {
    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.end_history_search(window, cx);
        let hint = "Jump to a channel or open a new one";
        let input = input::new("", hint, hint, input_style(&self.appearance), cx);
        // The box also notifies to blink, so compare the text.
        let events = cx.observe(&input, |this: &mut Self, input, cx| {
            let text = input.read(cx).content.to_string();
            if let Some(switcher) = &mut this.switcher
                && switcher.input == input
                && switcher.query != text
            {
                switcher.query = text;
                switcher.at = 0;
                switcher.first = 0;
                cx.notify();
            }
        });
        window.focus(&input.focus_handle(cx), cx);
        self.switcher = Some(Switcher {
            input,
            query: String::new(),
            at: 0,
            first: 0,
            wheel: 0.0,
            _events: events,
        });
        cx.notify();
    }

    fn close_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        let typing = self.input.focus_handle(cx);
        window.focus(&typing, cx);
        cx.notify();
    }

    /// The tabs as they are searched, and the entries `query` finds among them.
    fn switcher_entries(&self, query: &str) -> (Vec<Searched>, Vec<Entry>) {
        let tabs: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| searched(tab.id, &tab.content))
            .collect();
        let visited = self.tabs.visited();
        let found = entries(&tabs, &visited, query);
        (tabs, found)
    }

    /// Takes a tab or action from the quick switcher.
    fn take_entry(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        match entry {
            Entry::NewTab => self.add_tab(cx),
            Entry::NewChannel { name, popup } => {
                let split = named_split(name);
                if *popup {
                    self.popup_channel(split, cx);
                } else {
                    self.add_tab(cx);
                    self.add_split(split, cx);
                }
            }
            &Entry::Tab { tab, split } => {
                self.switch_tab(cx, |tabs| tabs.select(tab));
                if let Some(split) = split {
                    self.select_split(split, cx);
                }
                self.sync_panes(window, cx);
            }
        }
        self.close_switcher(window, cx);
    }

    fn switcher_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(switcher) = &self.switcher else {
            return;
        };
        let (at, (_, found)) = (switcher.at, self.switcher_entries(&switcher.query));
        let back = event.keystroke.modifiers.shift;
        let next = match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.close_switcher(window, cx);
                return;
            }
            "enter" => {
                cx.stop_propagation();
                if let Some(entry) = found.get(at) {
                    self.take_entry(entry, window, cx);
                }
                return;
            }
            "down" => at + 1,
            "up" => at + found.len().saturating_sub(1),
            "tab" if back => at + found.len().saturating_sub(1),
            "tab" => at + 1,
            _ => return,
        };
        cx.stop_propagation();
        if let Some(switcher) = &mut self.switcher {
            switcher.at = next.checked_rem(found.len()).unwrap_or(0);
            // keeps the chosen row in sight
            switcher.first = switcher
                .first
                .min(switcher.at)
                .max(switcher.at.saturating_sub(ROWS - 1));
            cx.notify();
        }
    }

    fn switcher_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(switcher) = &self.switcher else {
            return;
        };
        let last = self
            .switcher_entries(&switcher.query)
            .1
            .len()
            .saturating_sub(ROWS);
        let row = self.scaled(ROW_HEIGHT);
        let travel = f32::from(event.delta.pixel_delta(row).y);
        if let Some(switcher) = &mut self.switcher {
            switcher.wheel += travel;
            let rows = (switcher.wheel / f32::from(row)).trunc();
            switcher.wheel -= rows * f32::from(row);
            // the wheel turned towards the user is negative, and goes down the list
            #[allow(clippy::cast_possible_truncation)]
            let down = -(rows as isize);
            switcher.first = switcher.first.saturating_add_signed(down).min(last);
            cx.notify();
        }
    }

    /// The open switcher. A click anywhere else closes it.
    pub(super) fn switcher_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let switcher = self.switcher.as_ref()?;
        let (tabs, found) = self.switcher_entries(&switcher.query);
        let first = switcher.first.min(found.len().saturating_sub(ROWS));
        let rows: Vec<_> = found
            .into_iter()
            .enumerate()
            .skip(first)
            .take(ROWS)
            .filter_map(|(index, entry)| {
                let (name, beside) = match &entry {
                    Entry::NewTab => ("New tab".to_owned(), None),
                    Entry::NewChannel { name, popup } => {
                        let place = if *popup { "popup" } else { "tab" };
                        (format!("Open channel \"{name}\" in new {place}"), None)
                    }
                    &Entry::Tab { tab, split } => {
                        let tab = tabs.iter().find(|item| item.id == tab)?;
                        match split.and_then(|at| tab.splits.get(at)) {
                            Some(split) => (split.clone(), Some(tab.title.clone())),
                            None => (tab.title.clone(), None),
                        }
                    }
                };
                let row = self
                    .account_row(
                        format!("switcher-{index}").into(),
                        name,
                        index == switcher.at,
                    )
                    .flex()
                    .justify_between()
                    .children(beside)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.take_entry(&entry, window, cx);
                    }));
                Some(row)
            })
            .collect();
        let panel = div()
            .w(self.scaled(WIDTH))
            .p(self.scaled(4.0))
            .flex()
            .flex_col()
            .bg(self.color("splits.header.background"))
            .border_1()
            .border_color(self.color("splits.messageSeperator"))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::switcher_key))
            .on_scroll(cx.listener(Self::switcher_wheel))
            .child(switcher.input.clone())
            .children(rows);
        let outside = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(self.scaled(80.0))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_switcher(window, cx)),
            )
            .child(panel);
        Some(outside)
    }
}

#[cfg(test)]
mod tests {
    use app_core::notebook::Notebook;

    use super::*;

    #[test]
    fn typing_finds_splits_then_titles_and_nothing_typed_lists_visits() {
        let mut book = Notebook::default();
        let [a, b] = [1, 2].map(|content| book.add(content));
        let tab = |id, title: &str, splits: &[&str]| Searched {
            id,
            title: title.to_owned(),
            splits: splits.iter().map(|&name| name.to_owned()).collect(),
        };
        let open = |name: &str, popup| Entry::NewChannel {
            name: name.to_owned(),
            popup,
        };
        let tabs = [
            tab(a, "Main", &["twitch", "destiny.gg"]),
            tab(b, "Destiny clips", &[]),
        ];
        assert_eq!(
            entries(&tabs, &[], "DESTINY"),
            [
                Entry::Tab {
                    tab: a,
                    split: Some(1)
                },
                Entry::Tab {
                    tab: b,
                    split: None
                },
                open("DESTINY", false),
                open("DESTINY", true),
                open("destiny.gg", false),
                open("destiny.gg", true),
            ]
        );
        assert_eq!(
            entries(&tabs, &[], "nothing"),
            [open("nothing", false), open("nothing", true)]
        );
        assert_eq!(
            entries(&tabs, &[b], ""),
            [
                Entry::Tab {
                    tab: b,
                    split: None
                },
                Entry::NewTab,
            ]
        );
        assert_eq!(entries(&tabs, &[], ""), [Entry::NewTab]);
        for query in ["new", "tab", "ew t"] {
            let found = [Entry::NewTab, open(query, false), open(query, true)];
            assert_eq!(entries(&tabs, &[], query), found);
        }
    }
}
