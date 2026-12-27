// SPDX-License-Identifier: MIT
//! Each destiny.gg split has its own view, input box and sent messages. `ChatWindow::view`,
//! `input` and `history` are those of the split last selected, so what acts on "the chat" acts
//! there.

use app_core::{input_history::InputHistory, notebook::TabId};
use gpui::{Context, Entity, Subscription, Window};

use super::{BannerView, ChatMessage, ChatWindow, SCROLLBACK, chat_input_style, chat_view, tabs};
use crate::input;

pub(super) struct Pane {
    pub(super) view: Entity<BannerView>,
    pub(super) input: Entity<input::TextInput>,
    /// Swapped into the window while this split is the selected one.
    history: InputHistory,
    _events: [Subscription; 2],
}

/// The input box's hint for the account `name`.
pub(super) fn placeholder(name: &str) -> String {
    if name == "anonymous" {
        "Log in to send messages...".to_owned()
    } else {
        format!("Send message as {name}...")
    }
}

impl ChatWindow {
    /// Every split's view, on any tab.
    pub(super) fn chat_views(&self) -> Vec<Entity<BannerView>> {
        let panes = self.panes.values().flatten().flatten();
        panes.map(|pane| pane.view.clone()).collect()
    }

    /// Every split's input box, on any tab.
    pub(super) fn chat_inputs(&self) -> Vec<Entity<input::TextInput>> {
        let panes = self.panes.values().flatten().flatten();
        panes.map(|pane| pane.input.clone()).collect()
    }

    /// The pane of the split at `index` in the open tab.
    pub(super) fn pane(&self, index: usize) -> Option<&Pane> {
        let panes = self.panes.get(&self.tabs.selected()?)?;
        panes.get(index)?.as_ref()
    }

    /// The pane at `index` in a particular tab, whether or not that tab is selected in the main
    /// window. Detached tab windows use the same pane entities as the main notebook.
    pub(super) fn pane_in_tab(&self, tab: TabId, index: usize) -> Option<&Pane> {
        self.panes.get(&tab)?.get(index)?.as_ref()
    }

    /// Adds a message to every split, and keeps it for splits added later.
    pub(super) fn push_message(&mut self, message: ChatMessage, cx: &mut Context<Self>) {
        if self.backlog.len() == SCROLLBACK {
            self.backlog.pop_front();
        }
        self.backlog.push_back(message.clone());
        self.push_card_message(&message, cx);
        for view in self.chat_views() {
            view.update(cx, |view, cx| view.push(message.clone(), cx));
        }
    }

    pub(super) fn replace_message(
        &mut self,
        previous: &ChatMessage,
        replacement: ChatMessage,
        cx: &mut Context<Self>,
    ) {
        self.card_view.update(cx, |view, cx| {
            view.replace(previous, replacement.clone(), cx);
        });
        for view in self.chat_views() {
            view.update(cx, |view, cx| {
                view.replace(previous, replacement.clone(), cx);
            });
        }
        let held = self
            .backlog
            .iter_mut()
            .find(|held| std::sync::Arc::ptr_eq(held, previous));
        if let Some(held) = held {
            *held = replacement;
        }
    }

    /// A split was put in at `index` of the tab, so those after it moved down.
    pub(super) fn pane_inserted(&mut self, tab: TabId, index: usize) {
        if let Some(panes) = self.panes.get_mut(&tab) {
            panes.insert(index.min(panes.len()), None);
        }
    }

    /// The split at `index` of the tab went.
    pub(super) fn pane_removed(&mut self, tab: TabId, index: usize) {
        if let Some(panes) = self.panes.get_mut(&tab)
            && index < panes.len()
        {
            panes.remove(index);
        }
    }

    /// The tab's splits changed places; `order` has where each one was.
    pub(super) fn panes_reordered(&mut self, tab: TabId, order: &[usize]) {
        if let Some(panes) = self.panes.get_mut(&tab) {
            let mut old = std::mem::take(panes);
            *panes = order
                .iter()
                .map(|&at| old.get_mut(at).and_then(Option::take))
                .collect();
        }
    }

    fn new_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> Pane {
        let (view, view_events) = chat_view(&self.appearance, window, cx);
        view.update(cx, |view, cx| {
            for message in &self.backlog {
                view.push(message.clone(), cx);
            }
        });
        let input = input::new(
            "",
            "Send a message",
            "Chat message",
            chat_input_style(&self.appearance),
            cx,
        );
        input.update(cx, |input, _| input.set_multiline());
        let hint = placeholder(&self.user_name);
        input.update(cx, |input, cx| input.set_placeholder(hint, cx));
        let input_events = cx.observe(&input, |this: &mut Self, input, cx| {
            if input == this.input {
                this.update_names(cx);
            }
        });
        Pane {
            view,
            input,
            history: InputHistory::default(),
            _events: [view_events, input_events],
        }
    }

    /// Makes the panes of `tab` and returns the selected split's view and input. Does not change
    /// the active input, so it can also prepare a detached tab window.
    pub(super) fn sync_tab_panes(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Entity<BannerView>, Entity<input::TextInput>)> {
        let root = self
            .tabs
            .tabs()
            .iter()
            .find(|item| item.id == tab)?
            .content
            .root
            .clone();
        let (_, splits) = tabs::indexed(root);
        let mut panes = self.panes.remove(&tab).unwrap_or_default();
        panes.resize_with(splits.len(), || None);
        for (pane, split) in panes.iter_mut().zip(&splits) {
            if split.kind == "dgg" && pane.is_none() {
                *pane = Some(self.new_pane(window, cx));
            }
        }
        let selected = self
            .selections
            .get(&tab)
            .map_or(0, |selection| selection.current());
        // A split without chat leaves typing where it was, or in the tab's first chat.
        let found = panes
            .get(selected)
            .and_then(Option::as_ref)
            .or_else(|| panes.iter().flatten().find(|pane| pane.view == self.view))
            .or_else(|| panes.iter().flatten().next())
            .map(|pane| (pane.view.clone(), pane.input.clone()));
        self.panes.insert(tab, panes);
        found
    }

    /// Makes the panes of the open tab, and turns to that of the selected split.
    pub(super) fn sync_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panes.retain(|&tab, _| self.tabs.contains(tab));
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        if let Some((view, input)) = self.sync_tab_panes(tab, window, cx) {
            self.activate(view, input, window, cx);
        }
    }

    pub(super) fn activate(
        &mut self,
        view: Entity<BannerView>,
        input: Entity<input::TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input == input {
            return;
        }
        let typing = self.input.read(cx).focus_handle.is_focused(window)
            || self.history_search.read(cx).focus_handle.is_focused(window);
        // what belongs to the box left behind
        self.end_history_search(window, cx);
        self.cycle = None;
        self.names = None;
        self.names_for = Default::default();
        for pane in self.panes.values_mut().flatten().flatten() {
            if pane.view == self.view {
                std::mem::swap(&mut self.history, &mut pane.history);
            }
        }
        for pane in self.panes.values_mut().flatten().flatten() {
            if pane.view == view {
                std::mem::swap(&mut self.history, &mut pane.history);
            }
        }
        self.view = view;
        self.input = input;
        if typing {
            let focus = self.input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
        }
    }

    /// Selects the split that `view` is in, for what was clicked in it.
    pub(super) fn select_view(
        &mut self,
        view: &Entity<BannerView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.panes.iter().find_map(|(&tab, panes)| {
            panes.iter().enumerate().find_map(|(index, pane)| {
                pane.as_ref()
                    .filter(|pane| pane.view == *view)
                    .map(|pane| (tab, index, pane.input.clone()))
            })
        });
        let Some((tab, index, input)) = found else {
            return;
        };
        if self.is_popped_tab(tab) {
            // A detached tab is not the main notebook's selection. Keep its split selection
            // local to that tab while routing message actions to its own input pane.
            self.select_split_for_tab(tab, index, cx);
            self.activate((*view).clone(), input, window, cx);
        } else if self.tabs.selected() == Some(tab) {
            self.select_split(index, cx);
            self.sync_panes(window, cx);
        }
    }
}
