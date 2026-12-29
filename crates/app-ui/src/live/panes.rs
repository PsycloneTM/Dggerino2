// SPDX-License-Identifier: MIT
//! Each destiny.gg split has its own view, input box and sent messages. `ChatWindow::view`,
//! `input` and `history` are those of the split last selected, so what acts on "the chat" acts
//! there.

use app_core::{input_history::InputHistory, notebook::TabId};
use gpui::{Context, Entity, Subscription, Window};

use super::{
    BannerView, ChatMessage, ChatWindow, chat_input_style, chat_view, filters::SplitFilters,
    menu_commands, scrollback, tabs,
};
use crate::input;

pub(super) struct Pane {
    /// The Kick channel the split shows; `None` for destiny.gg.
    pub(super) source: Option<String>,
    pub(super) view: Entity<BannerView>,
    pub(super) input: Entity<input::TextInput>,
    /// The ids of the split's filters, as saved.
    pub(super) filter_ids: Vec<String>,
    pub(super) filters: SplitFilters,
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
    /// The panes of every tab of every window.
    fn all_panes(&self) -> impl Iterator<Item = &Pane> {
        std::iter::once(&self.panes)
            .chain(self.parked.iter().map(|surface| &surface.panes))
            .flat_map(|panes| panes.values().flatten().flatten())
    }

    /// Every split's view, on any tab, and every overlay's.
    pub(super) fn chat_views(&self) -> Vec<Entity<BannerView>> {
        let overlays = self.overlays.iter().map(|overlay| overlay.view.clone());
        self.all_panes()
            .map(|pane| pane.view.clone())
            .chain(overlays)
            .collect()
    }

    /// The views that show destiny.gg's chat.
    pub(super) fn dgg_views(&self) -> Vec<Entity<BannerView>> {
        let overlays = self.overlays.iter();
        let overlays = overlays.filter(|overlay| overlay.source.is_none());
        self.all_panes()
            .filter(|pane| pane.source.is_none())
            .map(|pane| pane.view.clone())
            .chain(overlays.map(|overlay| overlay.view.clone()))
            .collect()
    }

    /// The input boxes of Kick splits.
    pub(super) fn kick_inputs(&self) -> Vec<Entity<input::TextInput>> {
        self.all_panes()
            .filter(|pane| pane.source.is_some())
            .map(|pane| pane.input.clone())
            .collect()
    }

    /// The input boxes of destiny.gg's splits.
    pub(super) fn dgg_inputs(&self) -> Vec<Entity<input::TextInput>> {
        self.all_panes()
            .filter(|pane| pane.source.is_none())
            .map(|pane| pane.input.clone())
            .collect()
    }

    /// The Kick channel of the selected split's chat, if it is one.
    pub(super) fn active_kick(&self) -> Option<String> {
        self.all_panes()
            .find(|pane| pane.input == self.input)
            .and_then(|pane| pane.source.clone())
    }

    /// Every split's input box, on any tab.
    pub(super) fn chat_inputs(&self) -> Vec<Entity<input::TextInput>> {
        self.all_panes().map(|pane| pane.input.clone()).collect()
    }

    /// The pane of the split at `index` in the open tab.
    pub(super) fn pane(&self, index: usize) -> Option<&Pane> {
        let panes = self.panes.get(&self.tabs.selected()?)?;
        panes.get(index)?.as_ref()
    }

    /// Adds a message to every split, and keeps it for splits added later.
    pub(super) fn push_message(&mut self, message: ChatMessage, cx: &mut Context<Self>) {
        if self.backlog.len() >= scrollback() {
            self.backlog.pop_front();
        }
        self.backlog.push_back(message.clone());
        self.push_card_message(&message, cx);
        self.show_message(None, &message, cx);
    }

    /// Puts a message of the chat `source` in the splits and overlays that show it.
    pub(super) fn show_message(
        &mut self,
        source: Option<&str>,
        message: &ChatMessage,
        cx: &mut Context<Self>,
    ) {
        let shown: Vec<_> = self
            .all_panes()
            .filter(|pane| pane.source.as_deref() == source && pane.filters.shows(message))
            .map(|pane| pane.view.clone())
            .collect();
        let overlaid = self.overlays.iter();
        let overlaid = overlaid.filter(|overlay| {
            overlay.source.as_deref() == source && overlay.filters.shows(message)
        });
        for view in shown
            .into_iter()
            .chain(overlaid.map(|overlay| overlay.view.clone()))
        {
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
        // a split whose filters reject the new version keeps the old one
        let overlaid = self.overlays.iter();
        let overlaid = overlaid.filter(|overlay| overlay.filters.shows(&replacement));
        let views: Vec<_> = self
            .all_panes()
            .filter(|pane| pane.filters.shows(&replacement))
            .map(|pane| pane.view.clone())
            .chain(overlaid.map(|overlay| overlay.view.clone()))
            .collect();
        for view in views {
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

    /// The messages kept of the chat `source`.
    pub(super) fn backlog_of<'a>(
        &'a self,
        source: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ChatMessage> {
        let messages = match source {
            None => Some(&self.backlog),
            Some(slug) => self.kick.backlog(slug),
        };
        messages.into_iter().flatten()
    }

    fn new_pane(
        &self,
        source: Option<String>,
        filter_ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        let filters = SplitFilters::new(&self.rules, &self.user_name, filter_ids);
        let (view, view_events) = chat_view(&self.appearance, window, cx);
        let hide = self.hide_settings();
        view.update(cx, |view, cx| {
            view.set_hide(hide, cx);
            view.set_menu_commands(menu_commands(self.rules.clone()));
            let kept = self.backlog_of(source.as_deref());
            for message in kept.filter(|message| filters.shows(message)) {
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
        input.update(cx, |input, _| input.set_chat_draft());
        let hint = match source {
            Some(_) => self.kick_input_hint(),
            None => placeholder(&self.user_name),
        };
        input.update(cx, |input, cx| input.set_placeholder(hint, cx));
        let input_events = cx.observe(&input, |this: &mut Self, input, cx| {
            if input == this.input {
                this.update_names(cx);
            }
        });
        Pane {
            source,
            view,
            input,
            filter_ids: filter_ids.to_vec(),
            filters,
            history: InputHistory::default(),
            _events: [view_events, input_events],
        }
    }

    /// Makes the panes of `tab` and returns the selected split's view and input. Does not change
    /// the active input.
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
            let source = super::kick_chat::source_of(split);
            // a split that was given another channel starts again
            if pane.as_ref().is_some_and(|pane| pane.source != source) {
                *pane = None;
            }
            if (split.kind == "dgg" || source.is_some()) && pane.is_none() {
                *pane = Some(self.new_pane(source, &split.filters, window, cx));
            }
        }
        // a pane kept from before may be given other filters
        let mut stale = false;
        for (pane, split) in panes.iter_mut().zip(&splits) {
            if let Some(pane) = pane
                && pane.filter_ids != split.filters
            {
                pane.filter_ids.clone_from(&split.filters);
                stale = true;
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
        if stale {
            self.refresh_filters(cx);
        }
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
                    .map(|_| (tab, index))
            })
        });
        let Some((tab, index)) = found else {
            return;
        };
        if self.tabs.selected() == Some(tab) {
            self.select_split(index, cx);
            self.sync_panes(window, cx);
        }
    }
}
