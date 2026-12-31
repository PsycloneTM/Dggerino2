// SPDX-License-Identifier: MIT
//! The tab strip: the main window's tabs from `window-layout.json`, which is written when a tab
//! is added, closed or renamed, and as `geometry` says. Every tab shows the same chat so far.

use crate::appearance::TabPosition;
use std::{io::ErrorKind, path::Path};

use app_core::{
    closed_splits::ClosedSplit,
    notebook::{Notebook, TabId},
    settings::SettingsStore,
    split_tree::{Direction, SplitTree},
    window_layout::{
        LayoutNode, Node, Rect, SplitDescriptor, TabDescriptor, WindowDescriptor, WindowLayout,
        WindowState, WindowType,
    },
};
use chat_images::{ImagePtr, ImageSet};
use chat_model::{flags::MessageFlags, font_style::FontStyle};
use dgg::channel::DggChannel;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, PathBuilder, ScrollDelta, ScrollEvent, SharedString, TextRun,
    Window, canvas, div, px, rgb,
};

use super::menus::MenuKind;
use super::{
    ChatMessage, ChatWindow,
    filters::SplitFilters,
    geometry::Placement,
    panes::{Pane, Source},
    popup::PopupKind,
    settings_input_style,
    splits::DragLabel,
    tab_look::TabLook,
};
use crate::{appearance::Saved, input};

pub(crate) const LAYOUT_FILE: &str = "window-layout.json";

/// Which tabs an entry of \"Close Multiple Tabs\" closes, counted from the tab whose menu it is
/// (`NotebookTab::recreateCloseMultipleTabsMenu`). Only tabs that are shown count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseTabs {
    All,
    Before,
    After,
    Others,
}

impl CloseTabs {
    pub(super) const ALL: [Self; 4] = [Self::All, Self::Before, Self::After, Self::Others];

    /// The entry's text. The sides follow where the tab strip is.
    pub(super) fn title(self, position: TabPosition) -> String {
        let (before, after) = match position {
            TabPosition::Top | TabPosition::Bottom => ("Left", "Right"),
            TabPosition::Left | TabPosition::Right => ("Top", "Bottom"),
        };
        match self {
            Self::All => "Close All Visible Tabs".to_owned(),
            Self::Before => format!("Close Visible Tabs to {before}"),
            Self::After => format!("Close Visible Tabs to {after}"),
            Self::Others => "Close Other Visible Tabs".to_owned(),
        }
    }

    /// The question asked before closing.
    fn question(self, position: TabPosition) -> String {
        let (before, after) = match position {
            TabPosition::Top | TabPosition::Bottom => ("left", "right"),
            TabPosition::Left | TabPosition::Right => ("top", "bottom"),
        };
        let what = match self {
            Self::All => "all visible tabs".to_owned(),
            Self::Before => format!("all visible tabs to the {before}"),
            Self::After => format!("all visible tabs to the {after}"),
            Self::Others => "all other visible tabs".to_owned(),
        };
        format!("Are you sure you want to close {what}?")
    }

    /// The tabs to close, last first as C++ removes them. None if `at` has gone.
    pub(super) fn targets(self, tabs: &[TabId], at: TabId) -> Vec<TabId> {
        let Some(index) = tabs.iter().position(|&id| id == at) else {
            return Vec::new();
        };
        let closes = |place: usize| match self {
            Self::All => true,
            Self::Before => place < index,
            Self::After => place > index,
            Self::Others => place != index,
        };
        let places = (0..tabs.len()).rev().filter(|&place| closes(place));
        places.map(|place| tabs[place]).collect()
    }
}

/// Which tabs the strip shows (`Window`'s `setTabVisibility`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Visibility {
    All,
    LiveOnly,
    Hidden,
}

impl Visibility {
    pub(super) const ALL: [Self; 3] = [Self::All, Self::LiveOnly, Self::Hidden];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::All => "Show all tabs",
            Self::LiveOnly => "Only show live tabs",
            Self::Hidden => "Hide all tabs",
        }
    }
}

/// The argument of the `openTab` hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TabChoice {
    Next,
    Previous,
    Last,
    /// Counted from 0.
    At(usize),
}

impl TabChoice {
    pub(super) fn parse(argument: &str) -> Option<Self> {
        match argument {
            "next" => Some(Self::Next),
            "previous" => Some(Self::Previous),
            "last" => Some(Self::Last),
            number => number.parse().ok().map(Self::At),
        }
    }

    /// The tab among those `shown`, when `current` is open.
    fn pick(self, shown: &[TabId], current: Option<TabId>) -> Option<TabId> {
        let at = || shown.iter().position(|&id| Some(id) == current);
        let place = match self {
            Self::Next => (at()? + 1) % shown.len(),
            Self::Previous => (at()? + shown.len() - 1) % shown.len(),
            Self::Last => shown.len().checked_sub(1)?,
            Self::At(place) => place,
        };
        shown.get(place).copied()
    }
}

/// How many splits of all the tabs show the chat.
pub(super) fn count_chats(book: &Notebook<TabDescriptor>) -> usize {
    let roots = book
        .tabs()
        .iter()
        .filter_map(|tab| tab.content.root.as_ref());
    roots.map(super::splits::count_chats).sum()
}

/// A tab without splits, as `Notebook::addPage` makes it.
pub(super) fn empty_tab() -> TabDescriptor {
    TabDescriptor {
        custom_title: None,
        selected: false,
        highlights_enabled: true,
        always_show: false,
        root: None,
    }
}

/// The saved window layout, if there is one that can be read, changed as the arguments of the
/// application say.
pub(super) fn layout(saved: Option<&Saved>) -> Option<WindowLayout> {
    let saved = saved?;
    let mut layout = saved_layout(saved);
    if !saved.channels.is_empty() {
        layout = Some(WindowLayout::of_channels(&saved.channels, layout.as_ref()));
    }
    if let Some(channel) = &saved.activate {
        layout.get_or_insert_default().activate_or_add(channel);
    }
    layout
}

fn saved_layout(saved: &Saved) -> Option<WindowLayout> {
    let file = saved.settings.file().with_file_name(LAYOUT_FILE);
    match WindowLayout::load(&file) {
        Ok(layout) => Some(layout),
        Err(error) => {
            if file.exists() {
                tracing::warn!(%error, "could not read the window layout");
            }
            None
        }
    }
}

/// A window's saved tabs, the selected one open.
pub(super) fn book(tabs: Vec<TabDescriptor>) -> Notebook<TabDescriptor> {
    let mut book = Notebook::default();
    let mut selected = None;
    for tab in tabs {
        let was_selected = tab.selected;
        let id = book.add(tab);
        if was_selected {
            selected = Some(id);
        }
    }
    if let Some(id) = selected {
        book.select(id);
    }
    book
}

/// The saved tabs of the main window, or one empty tab if no main window is saved.
pub(super) fn load(saved: Option<&Saved>) -> Notebook<TabDescriptor> {
    let tabs = layout(saved)
        .into_iter()
        .flat_map(|layout| layout.windows)
        .find(|window| window.kind == WindowType::Main)
        .map(|window| window.tabs)
        // a saved window with no tabs stays empty
        .unwrap_or_else(|| vec![empty_tab()]);
    book(tabs)
}

/// The tabs of `book` as saved.
fn descriptors(book: &Notebook<TabDescriptor>) -> Vec<TabDescriptor> {
    let selected = book.selected();
    book.tabs()
        .iter()
        .map(|tab| TabDescriptor {
            selected: selected == Some(tab.id),
            ..tab.content.clone()
        })
        .collect()
}

/// Where a window is not known to be.
const UNKNOWN: Rect = Rect {
    x: -1,
    y: -1,
    width: -1,
    height: -1,
};

/// Puts `book`'s tabs, and `placement` if known, into the main window of the layout beside
/// `settings_file`, and makes `popups`, by number, its popup windows. A layout that can't be read is not
/// overwritten, and one that would not change is not rewritten, to keep its backups.
pub(super) fn save(
    settings_file: &Path,
    book: &Notebook<TabDescriptor>,
    placement: Option<Placement>,
    popups: &[(u64, &Notebook<TabDescriptor>, Option<Placement>)],
    emote_popup: Option<Rect>,
) {
    let file = settings_file.with_file_name(LAYOUT_FILE);
    let mut layout = match WindowLayout::load(&file) {
        Ok(layout) => layout,
        Err(error) if error.kind() == ErrorKind::NotFound => WindowLayout::default(),
        Err(error) => {
            tracing::warn!(%error, "the window layout can't be read, so tabs are not saved");
            return;
        }
    };
    let before = layout.clone();
    if let Some(place) = emote_popup {
        layout.emote_popup = place;
    }
    let tabs = descriptors(book);
    let main = layout
        .windows
        .iter_mut()
        .find(|window| window.kind == WindowType::Main);
    if let Some(main) = main {
        main.tabs = tabs;
    } else {
        layout.windows.push(WindowDescriptor {
            kind: WindowType::Main,
            state: WindowState::Normal,
            geometry: UNKNOWN,
            popup_id: None,
            tabs,
        });
    }
    let main = layout
        .windows
        .iter_mut()
        .find(|window| window.kind == WindowType::Main);
    if let (Some(main), Some(placement)) = (main, placement) {
        main.state = placement.state;
        main.geometry = placement.geometry;
    }
    layout
        .windows
        .retain(|window| window.kind == WindowType::Main);
    for &(id, book, placement) in popups {
        let number = i64::try_from(id).ok();
        // a popup not moved since the start keeps its saved place
        let old = before
            .windows
            .iter()
            .find(|window| window.kind == WindowType::Popup && window.popup_id == number)
            .map(|window| (window.state, window.geometry));
        let (state, geometry) = placement
            .map(|placement| (placement.state, placement.geometry))
            .or(old)
            .unwrap_or((WindowState::Normal, UNKNOWN));
        layout.windows.push(WindowDescriptor {
            kind: WindowType::Popup,
            state,
            geometry,
            popup_id: number,
            tabs: descriptors(book),
        });
    }
    if layout == before {
        return;
    }
    if let Err(error) = layout.save(&file) {
        tracing::warn!(%error, "could not save the window layout");
    }
}

/// The splits of a saved layout, each named by its place, as two can be alike.
pub(super) fn indexed(root: Option<LayoutNode>) -> (SplitTree<usize>, Vec<SplitDescriptor>) {
    let mut splits = Vec::new();
    let tree = SplitTree::from_layout(root, |split| {
        splits.push(split);
        splits.len() - 1
    });
    (tree, splits)
}

/// Puts `split` at the right of the tab `id`. Returns its place among the tab's splits.
pub(super) fn insert_split(
    tabs: &mut Notebook<TabDescriptor>,
    id: TabId,
    split: SplitDescriptor,
) -> Option<usize> {
    let tab = tabs.content_mut(id)?;
    let (mut tree, mut splits) = indexed(tab.root.take());
    let index = splits.len();
    splits.push(split);
    tree.insert(index, Direction::Right);
    tab.root = tree.to_layout(|&at| splits[at].clone());
    Some(index)
}

/// The name of a split's channel; its kind where it has none.
pub(super) fn split_name(split: &SplitDescriptor) -> &str {
    if split.kind == "dgg" {
        DggChannel::<ImagePtr, ImageSet>::channel_name()
    } else if split.channel.is_empty() {
        &split.kind
    } else {
        &split.channel
    }
}

/// The Twitch channels below `node`.
pub(super) fn twitch_channels<'a>(node: &'a LayoutNode, names: &mut Vec<&'a str>) {
    match &node.node {
        Node::Split(split) if split.kind == "twitch" => names.push(&split.channel),
        Node::Split(_) => {}
        Node::Container { items, .. } => {
            for item in items {
                twitch_channels(item, names);
            }
        }
    }
}

/// The names of the splits' channels, in order.
fn channel_names(
    node: &LayoutNode,
    names: &mut Vec<String>,
    display_name: &impl Fn(&SplitDescriptor) -> String,
) {
    match &node.node {
        Node::Split(split) => {
            let name = display_name(split);
            if !name.is_empty() {
                names.push(name);
            }
        }
        Node::Container { items, .. } => {
            for item in items {
                channel_names(item, names, display_name);
            }
        }
    }
}

/// The user's title, or one made of the channel names (`refreshTabTitle`).
fn title(tab: &TabDescriptor, display_name: impl Fn(&SplitDescriptor) -> String) -> String {
    if let Some(title) = tab.custom_title.as_ref().filter(|title| !title.is_empty()) {
        return title.clone();
    }
    let mut names = Vec::new();
    if let Some(root) = &tab.root {
        channel_names(root, &mut names, &display_name);
    }
    if names.is_empty() {
        "empty".to_owned()
    } else {
        names.join(", ")
    }
}

impl ChatWindow {
    pub(super) fn split_display_name(&self, split: &SplitDescriptor) -> String {
        if !split.channel.is_empty() {
            let name = match split.kind.as_str() {
                "twitch" => self
                    .twitch
                    .as_ref()
                    .and_then(|twitch| twitch.server.channel(&split.channel))
                    .map(|channel| channel.channel().localized_name()),
                "kick" => Some(self.kick.display_name(&split.channel)),
                _ => None,
            };
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                return name;
            }
        }
        if split.kind == "multi" {
            return super::multi::title(&super::multi::parts_of(split));
        }
        split_name(split).to_owned()
    }

    pub(super) fn tab_display_title(&self, tab: &TabDescriptor) -> String {
        title(tab, |split| self.split_display_name(split))
    }
}

/// Why a tab that isn't open stands out. A highlight goes before a new message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TabMark {
    NewMessage,
    Highlighted,
}

fn tab_wheel_choice(accumulated: &mut f32, delta: f32) -> Option<TabChoice> {
    if delta.abs() >= 120.0 {
        return Some(if delta > 0.0 {
            TabChoice::Previous
        } else {
            TabChoice::Next
        });
    }
    *accumulated += delta;
    if accumulated.abs() < 120.0 {
        return None;
    }
    let direction = *accumulated;
    *accumulated = 0.0;
    Some(if direction > 0.0 {
        TabChoice::Previous
    } else {
        TabChoice::Next
    })
}

fn mark_should_replace(previous: Option<TabMark>, incoming: TabMark) -> bool {
    previous.is_none_or(|old| old < incoming)
}

/// The tab being dragged.
struct TabDrag(TabId);

/// The "Rename Tab" dialog (`NotebookTab::showRenameDialog`).
pub(super) struct Rename {
    /// The window and the tab being renamed.
    target: Option<(u64, TabId)>,
    input: Entity<input::TextInput>,
}

impl Rename {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let input = input::new("", "", "Tab name", settings_input_style(), cx);
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            target: None,
            input,
        }
    }

    pub(super) fn input(&self) -> Entity<input::TextInput> {
        self.input.clone()
    }
}

impl ChatWindow {
    fn scroll_tab_strip(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI reports discrete Windows wheel notches in lines and precise trackpad motion in
        // pixels. Match Qt's 120-unit wheel notch and retain sub-notch pixel movement.
        let delta = match event.delta {
            ScrollDelta::Pixels(point) => f32::from(point.y),
            ScrollDelta::Lines(point) => point.y * 120.0,
        };
        if let Some(choice) = tab_wheel_choice(&mut self.tab_wheel_delta, delta) {
            self.open_shown_tab(choice, cx);
        }
    }

    /// Opens the dialog that renames a tab, with its own title as the hint.
    pub(super) fn start_rename(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.tabs().iter().find(|tab| tab.id == id) else {
            return;
        };
        let mut untitled = tab.content.clone();
        untitled.custom_title = None;
        let default_title = self.tab_display_title(&untitled);
        self.rename.target = Some((self.current, id));
        self.rename
            .input
            .update(cx, |input, cx| input.set_placeholder(default_title, cx));
        // a dialog that is still open was for another tab
        self.close_popup(PopupKind::RenameTab, cx);
        self.open_popup(PopupKind::RenameTab, cx);
    }

    /// What the box starts with: the name the tab was given, if any.
    pub(super) fn rename_texts(&self) -> Vec<(Entity<input::TextInput>, String)> {
        let custom = self.rename.target.and_then(|(surface, id)| {
            let tabs = if surface == self.current {
                &self.tabs
            } else {
                &self.parked.iter().find(|parked| parked.id == surface)?.tabs
            };
            let tab = tabs.tabs().iter().find(|tab| tab.id == id)?;
            tab.content.custom_title.clone()
        });
        vec![(self.rename.input(), custom.unwrap_or_default())]
    }

    /// Keeps the name in the box. An empty name brings the default back.
    pub(super) fn confirm_rename(&mut self, cx: &mut Context<Self>) {
        let Some((surface, id)) = self.rename.target.take() else {
            return;
        };
        let name = self.rename.input.read(cx).content.trim().to_owned();
        self.in_window(surface, |this| {
            this.change_tabs(cx, |tabs| {
                if let Some(tab) = tabs.content_mut(id) {
                    tab.custom_title = (!name.is_empty()).then_some(name);
                }
            });
        });
        cx.notify();
    }

    pub(super) fn rename_body(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p(px(11.0))
            .pt(px(9.0))
            .bg(rgb(0x0016_1616))
            .text_color(rgb(0xff_ff_ff))
            .child("Name:")
            .child(self.input_box(&self.rename.input, cx))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        // ringed, as the button Enter presses
                        self.dialog_button("rename-ok", "OK", "buttons/dialog-ok.svg")
                            .border_1()
                            .border_color(rgb(0x2a_82_da))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_rename(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.dialog_button("rename-cancel", "Cancel", "buttons/dialog-cancel.svg")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    /// Marks the other tabs with chat for a new message.
    pub(super) fn mark_dgg_tabs(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        let flags = message.flags.get();
        // not for the history shown on connecting
        if flags
            .intersects(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION)
        {
            return;
        }
        let mark = if flags.contains(MessageFlags::HIGHLIGHTED) {
            TabMark::Highlighted
        } else {
            TabMark::NewMessage
        };
        self.mark_tabs(&Source::dgg(), message, mark, cx);
    }

    /// Marks the tabs that have the chat `source`, for a new message there.
    pub(super) fn mark_tabs(
        &mut self,
        source: &Source,
        message: &ChatMessage,
        mark: TabMark,
        cx: &mut Context<Self>,
    ) {
        // the filters of the chats on screen, in any window
        let mut on_screen = Vec::new();
        for id in self.window_ids() {
            self.in_window(id, |this| {
                let (_, splits) = indexed(this.selected_root().cloned());
                let chats = splits
                    .into_iter()
                    .filter(|split| Source::of(split).receives(source));
                on_screen.extend(chats.map(|split| split.filters));
            });
        }
        for id in self.window_ids() {
            self.in_window(id, |this| {
                this.mark_tabs_here(source, mark, message, &on_screen, cx);
            });
        }
    }

    fn mark_tabs_here(
        &mut self,
        source: &Source,
        mark: TabMark,
        message: &ChatMessage,
        on_screen: &[Vec<String>],
        cx: &mut Context<Self>,
    ) {
        let user = self.user_of(source);
        let selected = self.tabs.selected();
        for tab in self.tabs.tabs() {
            if selected == Some(tab.id) || !tab.content.highlights_enabled {
                continue;
            }
            if !mark_should_replace(self.marks.get(&tab.id).copied(), mark) {
                continue;
            }
            // a message that every split of the tab filters out doesn't mark it
            let (_, splits) = indexed(tab.content.root.clone());
            // nor one that is on screen already (`NotebookTab::shouldMessageHighlight`)
            let shown = splits.iter().any(|split| {
                Source::of(split).receives(source)
                    && !on_screen.contains(&split.filters)
                    && SplitFilters::new(&self.rules, &user, &split.filters).shows(message)
            });
            if shown {
                self.marks.insert(tab.id, mark);
                cx.notify();
            }
        }
    }

    /// Marks the tab with this view for a message there, unless a split on screen shows the same
    /// (`NotebookTab::updateHighlightState`).
    pub(super) fn mark_tab_of(
        &mut self,
        view: gpui::EntityId,
        mark: TabMark,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane_of(view) else {
            return;
        };
        let (source, filters) = (pane.shown().clone(), pane.filter_ids.clone());
        for id in self.window_ids() {
            let on_screen = self.in_window(id, |this| {
                let (_, splits) = indexed(this.selected_root().cloned());
                splits
                    .iter()
                    .any(|split| Source::of(split) == source && split.filters == filters)
            });
            if on_screen == Some(true) {
                return;
            }
        }
        for id in self.window_ids() {
            self.in_window(id, |this| {
                let holds = |panes: &Vec<Option<Pane>>| {
                    let mut panes = panes.iter().flatten();
                    panes.any(|pane| pane.view.entity_id() == view)
                };
                let tab = this.panes.iter().find(|(_, panes)| holds(panes));
                let Some((&id, _)) = tab else {
                    return;
                };
                let mut tabs = this.tabs.tabs().iter();
                if tabs.any(|tab| tab.id == id && tab.content.highlights_enabled)
                    && mark_should_replace(this.marks.get(&id).copied(), mark)
                {
                    this.marks.insert(id, mark);
                    cx.notify();
                }
            });
        }
    }

    /// The open tab has been seen.
    pub(super) fn clear_marks(&mut self) {
        if let Some(tab) = self.tabs.selected() {
            self.marks.remove(&tab);
        }
    }

    /// Turns a tab's marks for new messages on or off (`Enable highlights on new messages`).
    pub(super) fn toggle_highlights(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.marks.remove(&id);
        self.change_tabs(cx, |tabs| {
            if let Some(tab) = tabs.content_mut(id) {
                tab.highlights_enabled = !tab.highlights_enabled;
            }
        });
    }

    /// Changes which tabs there are, and saves them.
    pub(super) fn change_tabs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        // the splits may no longer be where the drag started; what it did so far is saved here
        self.resizing = None;
        change(&mut self.tabs);
        self.update_chat_shown(cx);
        self.save_layout();
        cx.notify();
    }

    /// Changes which tab is open. Saved at once, as in C++.
    pub(super) fn switch_tab(
        &mut self,
        cx: &mut Context<Self>,
        switch: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        switch(&mut self.tabs);
        self.save_layout();
        cx.notify();
    }

    /// Brings back the split closed last, in its old tab if that is still there
    /// (`reopenSplit` in `Window.cpp`).
    pub(super) fn reopen_split(&mut self, cx: &mut Context<Self>) {
        let Some(ClosedSplit { split, tab }) = self.closed_splits.pop() else {
            return;
        };
        let mut added = None;
        self.change_tabs(cx, |tabs| {
            let id = if tabs.contains(tab) {
                tab
            } else {
                match tabs.selected() {
                    Some(id) => id,
                    None => tabs.add(empty_tab()),
                }
            };
            added = insert_split(tabs, id, split);
            tabs.select(id);
        });
        if let Some(index) = added {
            self.select_split(index, cx);
        }
    }

    pub(super) fn add_tab(&mut self, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let id = tabs.add(empty_tab());
            tabs.select(id);
        });
    }

    /// Adds a split at the right of the open tab, making a tab if there is none
    /// (`SplitContainer::appendNewSplit`). It gets the keyboard once it is drawn.
    pub(super) fn add_split(&mut self, split: SplitDescriptor, cx: &mut Context<Self>) {
        let mut added = None;
        self.change_tabs(cx, |tabs| {
            let id = match tabs.selected() {
                Some(id) => id,
                None => tabs.add(empty_tab()),
            };
            added = insert_split(tabs, id, split);
        });
        if let Some(index) = added {
            self.select_split(index, cx);
        }
    }

    /// Adds a split on one side of the split at `index` in the open tab
    /// (`SplitOverlay::createSplitPressed`, `SplitContainer::insertSplit`).
    pub(super) fn add_split_beside(
        &mut self,
        split: SplitDescriptor,
        index: usize,
        direction: Direction,
        cx: &mut Context<Self>,
    ) {
        let mut added = None;
        self.change_tabs(cx, |tabs| {
            let Some(id) = tabs.selected() else {
                return;
            };
            if let Some(tab) = tabs.content_mut(id) {
                let (mut tree, mut splits) = indexed(tab.root.take());
                let new = splits.len();
                splits.push(split);
                if tree.insert_beside(new, &index, direction).is_ok() {
                    let place = tree.splits().iter().position(|&&split| split == new);
                    added = place.map(|place| (id, place));
                }
                tab.root = tree.to_layout(|&at| splits[at].clone());
            }
        });
        if let Some((tab, place)) = added {
            self.selections.entry(tab).or_default().inserted(place);
            self.pane_inserted(tab, place);
            self.select_split(place, cx);
        }
    }

    /// Puts the split at `from` on one side of the split at `to`, both in the open tab `tab`.
    pub(super) fn move_split(
        &mut self,
        tab: TabId,
        from: usize,
        to: usize,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from == to || self.tabs.selected() != Some(tab) {
            return;
        }
        // where each split was, in their new order
        let mut order = None;
        self.change_tabs(cx, |tabs| {
            let Some(content) = tabs.content_mut(tab) else {
                return;
            };
            let (mut tree, splits) = indexed(content.root.take());
            if tree.remove(&from).is_some() && tree.insert_beside(from, &to, direction).is_err() {
                tree.insert(from, direction);
            }
            order = Some(tree.splits().into_iter().copied().collect::<Vec<usize>>());
            content.root = tree.to_layout(|&at| splits[at].clone());
        });
        let Some(order) = order else {
            return;
        };
        self.panes_reordered(tab, &order);
        let place = order.iter().position(|&old| old == from).unwrap_or(0);
        self.selections.remove(&tab);
        self.select_split(place, cx);
        self.sync_panes(window, cx);
    }

    /// Closes the selected split (`delete`, `SplitContainer::deleteSplit`).
    pub(super) fn close_split(&mut self, cx: &mut Context<Self>) {
        let index = self.selected_split();
        let mut closed = None;
        self.change_tabs(cx, |tabs| {
            let Some(id) = tabs.selected() else {
                return;
            };
            if let Some(tab) = tabs.content_mut(id) {
                let (mut tree, splits) = indexed(tab.root.take());
                closed = tree.remove(&index).map(|_| (splits[index].clone(), id));
                tab.root = tree.to_layout(|&at| splits[at].clone());
            }
        });
        if let Some((split, tab)) = closed {
            self.closed_splits.push(&split, tab);
            self.selections.entry(tab).or_default().removed(index);
            self.pane_removed(tab, index);
        }
    }

    /// Puts a copy of the tab `id` after it, without opening it (`Notebook::duplicatePage`).
    pub(super) fn duplicate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let found = tabs.tabs().iter().enumerate().find(|(_, tab)| tab.id == id);
            let Some((at, mut content)) = found.map(|(at, tab)| (at, tab.content.clone())) else {
                return;
            };
            content.always_show = false;
            let copy = tabs.add(content);
            tabs.move_tab(copy, at + 1);
        });
    }

    pub(super) fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| tabs.close(id));
    }

    /// Closes several tabs once the user agrees. Which ones is decided after the answer, from
    /// the tabs there are then.
    pub(super) fn confirm_close_tabs(
        &mut self,
        at: TabId,
        which: CloseTabs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = self.appearance.tabs.position;
        let answer = self.ask(
            &which.title(position),
            &which.question(position),
            ["Yes", "Cancel"],
            window,
            cx,
        );
        let asked = self.current;
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                // fails only once the window is gone
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.in_window(asked, |this| {
                        let ids = this.shown_tabs();
                        let closing = which.targets(&ids, at);
                        this.change_tabs(cx, |tabs| {
                            for id in closing {
                                tabs.close(id);
                            }
                        });
                    });
                });
            }
        })
        .detach();
    }

    /// Closes a tab once the user agrees, for the × and the middle button
    /// (`NotebookTab::mouseReleaseEvent`). As in C++, the hotkey doesn't ask.
    fn confirm_close_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let answer = self.ask(
            "Remove this tab",
            "Are you sure that you want to remove this tab?",
            ["Yes", "Cancel"],
            window,
            cx,
        );
        let asked = self.current;
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                // fails only once the window is gone
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.in_window(asked, |this| this.close_tab(id, cx));
                });
            }
        })
        .detach();
    }

    fn is_live(&self, tab: &TabDescriptor) -> bool {
        let Some(root) = &tab.root else {
            return false;
        };
        if self.stream.is_live && super::splits::count_chats(root) > 0 {
            return true;
        }
        let mut channels = Vec::new();
        twitch_channels(root, &mut channels);
        let twitch = self.twitch.as_ref();
        twitch.is_some_and(|twitch| {
            let mut open = channels
                .iter()
                .filter_map(|name| twitch.server.channel(name));
            open.any(|channel| channel.is_live())
        })
    }

    /// Whether the strip shows the tab. The open one always is.
    fn is_shown(&self, id: TabId, tab: &TabDescriptor) -> bool {
        !self.appearance.tabs.live_only
            || self.tabs.selected() == Some(id)
            || tab.always_show
            || self.is_live(tab)
    }

    pub(super) fn shown_tabs(&self) -> Vec<TabId> {
        let tabs = self.tabs.tabs().iter();
        let shown = tabs.filter(|tab| self.is_shown(tab.id, &tab.content));
        shown.map(|tab| tab.id).collect()
    }

    /// Opens a tab by its place among those shown, as C++ skips hidden ones.
    pub(super) fn open_shown_tab(&mut self, choice: TabChoice, cx: &mut Context<Self>) {
        if let Some(id) = choice.pick(&self.shown_tabs(), self.tabs.selected()) {
            self.switch_tab(cx, |tabs| tabs.select(id));
        }
    }

    /// \"Show tab while offline\", saved with the tab.
    pub(super) fn toggle_always_show(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            if let Some(tab) = tabs.content_mut(id) {
                tab.always_show = !tab.always_show;
            }
        });
    }

    /// \"Sort Tabs Alphabetically\", by title and ignoring case. Not while the layout is locked.
    pub(super) fn sort_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.appearance.tabs.locked {
            let titles: std::collections::HashMap<_, _> = self
                .tabs
                .tabs()
                .iter()
                .map(|tab| (tab.id, self.tab_display_title(&tab.content).to_lowercase()))
                .collect();
            self.change_tabs(cx, |tabs| {
                tabs.sort_by_key(|tab| titles.get(&tab.id).cloned().unwrap_or_default());
            });
        }
    }

    pub(super) fn toggle_tab_lock(&mut self, cx: &mut Context<Self>) {
        let locked = !self.appearance.tabs.locked;
        self.appearance.tabs.locked = locked;
        self.save("/misc/lockNotebookLayout", locked.into());
        cx.notify();
    }

    pub(super) fn tab_visibility(&self) -> Visibility {
        if self.tabs_hidden {
            Visibility::Hidden
        } else if self.appearance.tabs.live_only {
            Visibility::LiveOnly
        } else {
            Visibility::All
        }
    }

    pub(super) fn set_tab_visibility(
        &mut self,
        visibility: Visibility,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let newly_hidden = visibility == Visibility::Hidden && !self.tabs_hidden;
        self.tabs_hidden = visibility == Visibility::Hidden;
        self.appearance.tabs.live_only = visibility == Visibility::LiveOnly;
        // As in C++, hiding all tabs is saved as showing all.
        let saved = u8::from(self.appearance.tabs.live_only);
        self.save("/appearance/tabVisibility", saved.into());
        if newly_hidden {
            self.explain_hidden_tabs(window, cx);
        }
        cx.notify();
    }

    /// Says how to get the tabs back (`SplitNotebook::showTabVisibilityInfoPopup`), unless
    /// the user has had enough of that.
    fn explain_hidden_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const ASK: &str = "/misc/askOnTabVisibilityToggle";
        let asks = self
            .settings_file
            .as_ref()
            .and_then(|file| SettingsStore::load(file).ok())
            .and_then(|store| store.value(ASK))
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        if !asks {
            return;
        }
        let answer = self.ask(
            "Tabs hidden",
            "Press the tab visibility hotkey (Ctrl+U by default) to show them again.",
            ["OK", "Don't show again"],
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(1)) {
                // fails only once the window is gone
                let _ = this.update(cx, |this: &mut Self, _| this.save(ASK, false.into()));
            }
        })
        .detach();
    }

    pub(super) fn tab_strip(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let buttons = self.tab_row_buttons(cx);
        if self.tabs_hidden && buttons.is_empty() {
            return div().id("tab-strip");
        }
        // where the first tab starts, right of the buttons
        let buttons_width = buttons.len() as f32 * super::chrome::ROW_BUTTON.0;
        let selected = self.tabs.selected();
        let position = self.appearance.tabs.position;
        let scale = self.appearance.scale;
        let has_close = self.appearance.tabs.close_button;
        let (font, font_size) = self.appearance.fonts.resolve(FontStyle::UiTabs, scale);
        // The C++ measures every title, then sizes the tab to it.
        let mut measured: Vec<(SharedString, f32, f32)> = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| {
                let name = SharedString::from(self.tab_display_title(&tab.content));
                let run = TextRun {
                    len: name.len(),
                    font: font.clone(),
                    color: self.color("tabs.regular.text").into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(name.clone(), px(font_size), &[run], None);
                let advance = f32::from(line.width());
                let look = TabLook::new(selected == Some(tab.id), scale)
                    .compact(self.appearance.compact_tabs);
                (name, advance, look.width(advance, has_close, scale))
            })
            .collect();
        // tabs in a column are all as wide as the widest
        if position.is_side() {
            let least = buttons_width * scale;
            let widest = measured.iter().map(|m| m.2).fold(least, f32::max);
            for tab in &mut measured {
                tab.2 = widest;
            }
        }
        let grows = self.appearance.grow_tabs && !position.is_side();
        if grows {
            let (shown, widths): (Vec<usize>, Vec<f32>) = self
                .tabs
                .tabs()
                .iter()
                .zip(&measured)
                .enumerate()
                .filter(|(_, (tab, _))| self.is_shown(tab.id, &tab.content))
                .map(|(index, (_, measured))| (index, measured.2))
                .unzip();
            // the sizes of the strip's padding, gap and add button below
            let right = f32::from(window.viewport_size().width);
            let left = 2.0 * scale;
            let first = left + buttons_width * scale;
            let widths = grow_wrapped(&widths, (first, left), right, scale, 28.0 * scale);
            for (index, width) in shown.into_iter().zip(widths) {
                if let Some(tab) = measured.get_mut(index) {
                    tab.2 = width;
                }
            }
        }
        let focused = crate::owned::is_active(window);
        let tabs: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .zip(measured)
            .enumerate()
            // the place among all the tabs stays, for dropping a dragged one
            .filter(|(_, (tab, _))| self.is_shown(tab.id, &tab.content))
            .map(|(index, (tab, (name, advance, width)))| {
                let id = tab.id;
                let is_selected = selected == Some(id);
                let look = TabLook::new(is_selected, scale).compact(self.appearance.compact_tabs);
                let state = if focused { "regular" } else { "unfocused" };
                let kind = match self.marks.get(&id) {
                    _ if is_selected => "selected",
                    Some(TabMark::Highlighted) => "highlighted",
                    Some(TabMark::NewMessage) => "newMessage",
                    None => "regular",
                };
                let line = self.color(&format!("tabs.{kind}.line.{state}"));
                let line_hover = self.color(&format!("tabs.{kind}.line.hover"));
                let background = self.color(&format!("tabs.{kind}.backgrounds.{state}"));
                let text = self.color(&format!("tabs.{kind}.text"));

                // the part that is filled: the tab less the inset on the line's side
                let (box_width, box_height) = if position.is_side() {
                    (width - look.inset, look.height)
                } else {
                    (width, look.height - look.inset)
                };
                let element = div()
                    .id(("tab", index))
                    .debug_selector(|| format!("tab-{index}"))
                    .group("tab")
                    .relative()
                    .flex_none()
                    .cursor_pointer()
                    .w(px(box_width))
                    .h(px(box_height))
                    .map(|filled| match position {
                        TabPosition::Top => filled.mt(px(look.inset)),
                        TabPosition::Bottom => filled.mb(px(look.inset)),
                        TabPosition::Left => filled.ml(px(look.inset)),
                        TabPosition::Right => filled.mr(px(look.inset)),
                    })
                    .bg(background)
                    .text_color(text)
                    .font(font.clone())
                    .text_size(px(font_size));
                let indicator = div()
                    .absolute()
                    .bg(line)
                    .group_hover("tab", move |style| style.bg(line_hover))
                    .map(|bar| match position {
                        TabPosition::Top => bar.top_0().left_0().right_0().h(px(look.line)),
                        TabPosition::Bottom => bar.bottom_0().left_0().right_0().h(px(look.line)),
                        TabPosition::Left => bar.left_0().top_0().bottom_0().w(px(look.line)),
                        TabPosition::Right => bar.right_0().top_0().bottom_0().w(px(look.line)),
                    });
                // Where the full tab's left and top are, seen from the filled part.
                let (full_x, full_y) = match position {
                    TabPosition::Top => (0.0, -look.inset),
                    TabPosition::Left => (-look.inset, 0.0),
                    TabPosition::Bottom | TabPosition::Right => (0.0, 0.0),
                };
                let (move_x, move_y) = match position {
                    TabPosition::Top => (0.0, look.shift),
                    TabPosition::Bottom => (0.0, -look.shift),
                    TabPosition::Left => (look.shift, 0.0),
                    TabPosition::Right => (-look.shift, 0.0),
                };
                // A title of `close_shown` tabs leaves room for the button.
                let label = |close_shown: bool| {
                    let (left, right) = look.text_margins(close_shown);
                    let room = width - left - right;
                    div()
                        .absolute()
                        .left(px(full_x + move_x + left))
                        .top(px(full_y + move_y))
                        .w(px(room.max(0.0)))
                        .h(px(look.height))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        // a title that doesn't fit shows its start
                        .when(advance <= room, |label| label.justify_center())
                        .child(name.clone())
                };
                // The button shows on the selected tab, and on the one under the pointer.
                let labels = if !has_close {
                    vec![label(false)]
                } else if is_selected {
                    vec![label(true)]
                } else {
                    vec![
                        label(false).group_hover("tab", |style| style.invisible()),
                        label(true)
                            .invisible()
                            .group_hover("tab", |style| style.visible()),
                    ]
                };
                let close = has_close.then(|| {
                    let (x, y) = look.close_origin(position, width, is_selected, scale);
                    let cross = (4.0 * scale).floor();
                    div()
                        .id(("close-tab", index))
                        .absolute()
                        .left(px(full_x + x))
                        .top(px(full_y + y))
                        .size(px(look.close_size))
                        .hover(|style| style.bg(gpui::rgba(0x00_00_00_40)))
                        .active(|style| style.bg(gpui::rgba(0x00_00_00_80)))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, (), window, _| {
                                    let inner = bounds.dilate(px(-cross));
                                    for (from, to) in [
                                        (inner.origin, inner.bottom_right()),
                                        (inner.top_right(), inner.bottom_left()),
                                    ] {
                                        let mut path = PathBuilder::stroke(px(1.0));
                                        path.move_to(from);
                                        path.line_to(to);
                                        if let Ok(path) = path.build() {
                                            window.paint_path(path, text);
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        )
                        .when(!is_selected, |close| {
                            close
                                .invisible()
                                .group_hover("tab", |style| style.visible())
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            // not also a click on the tab
                            cx.stop_propagation();
                            this.confirm_close_tab(id, window, cx);
                        }))
                });
                let drag_name = name.clone();
                let live = self.appearance.mark_live_tabs && self.is_live(&tab.content);
                let dot = live.then(|| {
                    div()
                        .absolute()
                        .right(px(3.0 * scale))
                        .top(px(4.0 * scale))
                        .size(px(4.0 * scale))
                        .rounded_full()
                        .bg(self.color("tabs.liveIndicator"))
                });
                // the light under the pointer (`Button::fancyPaint`), on a tab that isn't open
                let light = (!is_selected).then(|| {
                    let hover = self.hover_fill();
                    div()
                        .absolute()
                        .size_full()
                        .invisible()
                        .bg(hover)
                        .group_hover("tab", |style| style.visible())
                });
                element
                    .child(indicator)
                    .children(labels)
                    .children(close)
                    .children(dot)
                    .children(light)
                    .on_drag(TabDrag(id), move |_, _, _, cx| {
                        cx.new(|_| DragLabel {
                            text: drag_name.clone(),
                            background,
                            foreground: text,
                        })
                    })
                    .drag_over::<TabDrag>(move |style, _, _, _| style.bg(line_hover))
                    // the dragged tab takes this one's place, and this one moves over
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        let dragged = drag.0;
                        if !this.appearance.tabs.locked {
                            this.change_tabs(cx, |tabs| tabs.move_tab(dragged, index));
                        }
                    }))
                    .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            this.confirm_close_tab(id, window, cx);
                        } else if event.is_right_click() {
                            this.open_menu(MenuKind::Tab(id), event.position(), window, cx);
                        }
                        // not also a click on the strip
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.tabs.select(id);
                        if event.click_count() == 2 && this.appearance.tabs.rename_on_click {
                            this.start_rename(id, cx);
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let surface = self.current;
        // the C++ button lights up and its plus brightens (`Button::fancyPaint`, `DrawnButton`)
        let hover = self.hover_fill();
        let add = div()
            .id("add-tab")
            .group("add-tab")
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(self.scaled(28.0))
            .h(self.scaled(28.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(super::plus(
                self.scaled(13.0),
                self.color("messages.textColors.system"),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .invisible()
                    .group_hover("add-tab", |style| style.visible())
                    .child(super::plus(
                        self.scaled(13.0),
                        self.color("messages.textColors.regular"),
                    )),
            )
            .child(super::ripple::ripple(self.appearance.theme.is_light()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_tab(cx)));
        div()
            .id("tab-strip")
            .debug_selector(|| "tab-strip".to_owned())
            .flex()
            .flex_none()
            .gap(self.scaled(1.0))
            .border_color(self.color("tabs.dividerLine"))
            .bg(self.color("window.background"))
            // a column at a side, else a row that wraps
            .when(position.is_side(), |strip| {
                strip.flex_col().overflow_y_scroll()
            })
            .when(!position.is_side(), |strip| {
                strip.flex_wrap().pl(self.scaled(2.0))
            })
            .map(|strip| match position {
                TabPosition::Top => strip.border_b_2(),
                TabPosition::Bottom => strip.border_t_1(),
                TabPosition::Left => strip.border_r_1(),
                TabPosition::Right => strip.border_l_1(),
            })
            .on_scroll(cx.listener(move |this, event, window, cx| {
                this.in_window(surface, |chat| chat.scroll_tab_strip(event, window, cx));
            }))
            .on_aux_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.is_right_click() {
                    this.open_menu(MenuKind::Strip, event.position(), window, cx);
                }
            }))
            .when(!buttons.is_empty(), |strip| {
                let row = div().flex().flex_none().children(buttons);
                if position.is_side() {
                    // the line below them is part of the column
                    strip.child(
                        row.pl(self.scaled(2.0))
                            .h(self.scaled(30.0))
                            .border_b_2()
                            .border_color(self.color("tabs.dividerLine"))
                            .when(position == TabPosition::Right, |row| row.justify_end()),
                    )
                } else {
                    // one after the other, and no gap to the first tab
                    strip.child(row.h(self.scaled(28.0)).mr(self.scaled(-1.0)))
                }
            })
            .when(!self.tabs_hidden, |strip| strip.children(tabs).child(add))
    }
}

/// The widths of tabs `widths` wide once every row but the last is stretched from its start (that
/// of the first row, and of the others) to `right`, as `Notebook::performHorizontalLayout` does. `add` is the button after the last tab.
fn grow_wrapped(
    widths: &[f32],
    (mut start, left): (f32, f32),
    right: f32,
    gap: f32,
    add: f32,
) -> Vec<f32> {
    let mut grown = widths.to_vec();
    let mut row = 0;
    let mut x = start;
    for (index, &width) in widths.iter().enumerate() {
        let after = if index + 1 == widths.len() { add } else { 0.0 };
        if index > row && x + width + after > right {
            if let Some(line) = grown.get_mut(row..index) {
                // `x` is past the row's last tab and its gap
                let count = line.len() as f32;
                let extra = ((right - x) / count).floor().max(0.0);
                let mut left = right - start - gap * (count - 1.0);
                if let Some((last, others)) = line.split_last_mut() {
                    for tab in others {
                        *tab += extra;
                        left -= *tab;
                    }
                    // a hair short, so that rounding doesn't push it to the next row
                    *last = (left - 0.5).max(*last);
                }
            }
            row = index;
            start = left;
            x = left;
        }
        x += width + gap;
    }
    grown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_marks_upgrade_without_downgrading_or_repeating() {
        assert!(mark_should_replace(None, TabMark::NewMessage));
        assert!(mark_should_replace(None, TabMark::Highlighted));
        assert!(mark_should_replace(
            Some(TabMark::NewMessage),
            TabMark::Highlighted
        ));
        assert!(!mark_should_replace(
            Some(TabMark::NewMessage),
            TabMark::NewMessage
        ));
        assert!(!mark_should_replace(
            Some(TabMark::Highlighted),
            TabMark::NewMessage
        ));
        assert!(!mark_should_replace(
            Some(TabMark::Highlighted),
            TabMark::Highlighted
        ));
    }

    #[test]
    fn tab_wheel_notches_switch_and_precise_deltas_accumulate() {
        let mut accumulated = 0.0;
        assert_eq!(
            tab_wheel_choice(&mut accumulated, 120.0),
            Some(TabChoice::Previous)
        );
        assert_eq!(
            tab_wheel_choice(&mut accumulated, -120.0),
            Some(TabChoice::Next)
        );
        assert_eq!(tab_wheel_choice(&mut accumulated, 60.0), None);
        assert_eq!(accumulated, 60.0);
        assert_eq!(
            tab_wheel_choice(&mut accumulated, 60.0),
            Some(TabChoice::Previous)
        );
        assert_eq!(accumulated, 0.0);
    }

    #[test]
    fn wrapped_rows_fill_the_width() {
        let widths = grow_wrapped(&[40.0, 40.0, 40.0], (0.0, 0.0), 100.0, 0.0, 0.0);
        assert_eq!(widths, [50.0, 49.5, 40.0]);
        // the first row has less room where the buttons are
        let widths = grow_wrapped(&[40.0, 40.0, 40.0], (30.0, 0.0), 100.0, 0.0, 0.0);
        assert_eq!(widths, [69.5, 40.0, 40.0]);
    }

    #[test]
    fn hotkeys_pick_among_the_shown_tabs() {
        let mut book = Notebook::default();
        let [a, b, c] = [1, 2, 3].map(|content| book.add(content));
        let shown = [a, c];
        assert_eq!(TabChoice::Next.pick(&shown, Some(a)), Some(c));
        assert_eq!(TabChoice::Next.pick(&shown, Some(c)), Some(a));
        assert_eq!(TabChoice::Previous.pick(&shown, Some(a)), Some(c));
        assert_eq!(TabChoice::Last.pick(&shown, Some(a)), Some(c));
        assert_eq!(TabChoice::At(1).pick(&shown, Some(a)), Some(c));
        assert_eq!(TabChoice::At(2).pick(&shown, Some(a)), None);
        assert_eq!(TabChoice::Next.pick(&shown, Some(b)), None);
        assert_eq!(TabChoice::Last.pick(&[], None), None);
    }

    #[test]
    fn close_multiple_tabs_picks_by_the_menu_tab() {
        let mut book = Notebook::default();
        let ids = [1, 2, 3, 4].map(|content| book.add(content));
        let [a, b, c, d] = ids;
        let targets = |which: CloseTabs| which.targets(&ids, b);
        assert_eq!(targets(CloseTabs::All), [d, c, b, a]);
        assert_eq!(targets(CloseTabs::Before), [a]);
        assert_eq!(targets(CloseTabs::After), [d, c]);
        assert_eq!(targets(CloseTabs::Others), [d, c, a]);
        assert!(CloseTabs::All.targets(&ids[2..], a).is_empty());
    }

    #[test]
    fn popup_windows_are_saved_with_their_tabs_and_places() {
        let folder = std::env::temp_dir().join(format!("dgg-popups-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let settings = folder.join("settings.json");
        let main = book(vec![empty_tab()]);
        let mut named = empty_tab();
        named.custom_title = Some("popped".to_owned());
        let popup = book(vec![named]);
        let placement = Placement {
            state: WindowState::Normal,
            geometry: Rect {
                x: 10,
                y: 20,
                width: 300,
                height: 500,
            },
        };
        let saved = || {
            WindowLayout::load(&folder.join(LAYOUT_FILE))
                .unwrap()
                .windows
        };

        save(
            &settings,
            &main,
            None,
            &[(2, &popup, Some(placement))],
            None,
        );
        let windows = saved();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[1].kind, WindowType::Popup);
        assert_eq!(windows[1].popup_id, Some(2));
        assert_eq!(windows[1].geometry, placement.geometry);
        assert_eq!(windows[1].tabs[0].custom_title.as_deref(), Some("popped"));

        // not moved since the start: the place is kept
        let place = placement.geometry;
        save(&settings, &main, None, &[(2, &popup, None)], Some(place));
        assert_eq!(saved()[1].geometry, placement.geometry);

        // closed: gone from the layout
        save(&settings, &main, None, &[], None);
        let layout = WindowLayout::load(&settings.with_file_name(LAYOUT_FILE)).unwrap();
        assert_eq!(layout.emote_popup, place);
        assert_eq!(saved().len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
