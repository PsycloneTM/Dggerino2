// SPDX-License-Identifier: MIT
//! The tab strip: the main window's tabs from `window-layout.json`, which is written when a tab
//! is added, closed or renamed, and as `geometry` says. Every tab shows the same chat so far.

use crate::appearance::TabPosition;
use std::{io::ErrorKind, path::Path};

use app_core::{
    closed_splits::ClosedSplit,
    notebook::{Notebook, TabId},
    split_tree::{Direction, SplitTree},
    window_layout::{
        LayoutNode, Node, Rect, SplitDescriptor, TabDescriptor, WindowDescriptor, WindowLayout,
        WindowState, WindowType,
    },
};
use chat_images::{ImagePtr, ImageSet};
use dgg::channel::DggChannel;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Entity, Focusable, KeyDownEvent, PromptLevel, SharedString, Window, div,
};

use super::{ChatWindow, geometry::Placement, input_style};
use crate::{appearance::Saved, input};

pub(super) const LAYOUT_FILE: &str = "window-layout.json";

/// A tab without splits, as `Notebook::addPage` makes it.
fn empty_tab() -> TabDescriptor {
    TabDescriptor {
        custom_title: None,
        selected: false,
        highlights_enabled: true,
        always_show: false,
        root: None,
    }
}

/// The saved tabs of the main window, or one empty tab if no main window is saved.
pub(super) fn load(saved: Option<&Saved>) -> Notebook<TabDescriptor> {
    let layout = saved.and_then(|saved| {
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
    });
    let tabs = layout
        .into_iter()
        .flat_map(|layout| layout.windows)
        .find(|window| window.kind == WindowType::Main)
        .map(|window| window.tabs)
        // a saved window with no tabs stays empty
        .unwrap_or_else(|| vec![empty_tab()]);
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

/// Puts `book`'s tabs, and `placement` if known, into the main window of the layout beside
/// `settings_file`, leaving the other windows as they are. A layout that can't be read is not
/// overwritten, and one that would not change is not rewritten, to keep its backups.
pub(super) fn save(
    settings_file: &Path,
    book: &Notebook<TabDescriptor>,
    placement: Option<Placement>,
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
    let selected = book.selected();
    let tabs = book
        .tabs()
        .iter()
        .map(|tab| TabDescriptor {
            selected: selected == Some(tab.id),
            ..tab.content.clone()
        })
        .collect();
    let main = layout
        .windows
        .iter_mut()
        .find(|window| window.kind == WindowType::Main);
    if let Some(main) = main {
        main.tabs = tabs;
    } else {
        let unknown = Rect {
            x: -1,
            y: -1,
            width: -1,
            height: -1,
        };
        layout.windows.push(WindowDescriptor {
            kind: WindowType::Main,
            state: WindowState::Normal,
            geometry: unknown,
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
fn insert_split(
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

/// The names of the splits' channels, in order.
fn channel_names(node: &LayoutNode, names: &mut Vec<String>) {
    match &node.node {
        Node::Split(split) => {
            let name = split_name(split);
            if !name.is_empty() {
                names.push(name.to_owned());
            }
        }
        Node::Container { items, .. } => {
            for item in items {
                channel_names(item, names);
            }
        }
    }
}

/// The user's title, or one made of the channel names (`refreshTabTitle`).
fn title(tab: &TabDescriptor) -> String {
    if let Some(title) = tab.custom_title.as_ref().filter(|title| !title.is_empty()) {
        return title.clone();
    }
    let mut names = Vec::new();
    if let Some(root) = &tab.root {
        channel_names(root, &mut names);
    }
    if names.is_empty() {
        "empty".to_owned()
    } else {
        names.join(", ")
    }
}

/// The box in place of the title of the tab being renamed.
pub(super) struct Rename {
    id: TabId,
    input: Entity<input::TextInput>,
}

impl ChatWindow {
    /// Puts a box with the tab's own title in its place.
    pub(super) fn start_rename(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.tabs().iter().find(|tab| tab.id == id) else {
            return;
        };
        let title = tab.content.custom_title.clone().unwrap_or_default();
        let style = input_style(&self.appearance);
        let input = input::new("", "Tab name", "Tab name", style, cx);
        input.update(cx, |input, cx| input.set_text(&title, window, cx));
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
        self.renaming = Some(Rename { id, input });
        cx.notify();
    }

    /// Enter keeps the new name, Escape drops it. An empty name brings the default back.
    fn rename_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keep = match event.keystroke.key.as_str() {
            "enter" => true,
            "escape" => false,
            _ => return,
        };
        cx.stop_propagation();
        let Some(Rename { id, input }) = self.renaming.take() else {
            return;
        };
        if keep {
            let name = input.read(cx).content.trim().to_owned();
            self.change_tabs(cx, |tabs| {
                if let Some(tab) = tabs.content_mut(id) {
                    tab.custom_title = (!name.is_empty()).then_some(name);
                }
            });
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Changes which tabs there are, and saves them.
    pub(super) fn change_tabs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        self.renaming = None;
        // the splits may no longer be where the drag started; what it did so far is saved here
        self.resizing = None;
        change(&mut self.tabs);
        self.save_layout();
        cx.notify();
    }

    /// Changes which tab is open. That is saved with the next change, or at quit.
    pub(super) fn switch_tab(
        &mut self,
        cx: &mut Context<Self>,
        switch: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        self.renaming = None;
        switch(&mut self.tabs);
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

    /// Adds a destiny.gg split at the right of the open tab, making a tab if there is none
    /// (`newSplit`, `SplitContainer::appendNewSplit`).
    pub(super) fn add_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut added = None;
        self.change_tabs(cx, |tabs| {
            let id = match tabs.selected() {
                Some(id) => id,
                None => tabs.add(empty_tab()),
            };
            let split = SplitDescriptor {
                kind: "dgg".to_owned(),
                ..SplitDescriptor::default()
            };
            added = insert_split(tabs, id, split);
        });
        if let Some(index) = added {
            self.select_split(index, cx);
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Adds a destiny.gg split on one side of the split at `index` in the open tab
    /// (`SplitOverlay::createSplitPressed`, `SplitContainer::insertSplit`).
    pub(super) fn add_split_beside(
        &mut self,
        index: usize,
        direction: Direction,
        window: &mut Window,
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
                splits.push(SplitDescriptor {
                    kind: "dgg".to_owned(),
                    ..SplitDescriptor::default()
                });
                if tree.insert_beside(new, &index, direction).is_ok() {
                    let place = tree.splits().iter().position(|&&split| split == new);
                    added = place.map(|place| (id, place));
                }
                tab.root = tree.to_layout(|&at| splits[at].clone());
            }
        });
        if let Some((tab, place)) = added {
            self.selections.entry(tab).or_default().inserted(place);
            self.select_split(place, cx);
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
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
        }
    }

    /// Puts a copy of the tab `id` after it, without opening it (`Notebook::duplicatePage`).
    pub(super) fn duplicate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let found = tabs.tabs().iter().enumerate().find(|(_, tab)| tab.id == id);
            let Some((at, content)) = found.map(|(at, tab)| (at, tab.content.clone())) else {
                return;
            };
            let copy = tabs.add(content);
            tabs.move_tab(copy, at + 1);
        });
    }

    pub(super) fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| tabs.close(id));
    }

    /// Closes a tab once the user agrees, for the × and the middle button
    /// (`NotebookTab::mouseReleaseEvent`). As in C++, the hotkey doesn't ask.
    fn confirm_close_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            "Remove this tab",
            Some("Are you sure that you want to remove this tab?"),
            &["Yes", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                // fails only once the window is gone
                let _ = this.update(cx, |this: &mut Self, cx| this.close_tab(id, cx));
            }
        })
        .detach();
    }

    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.tabs.selected();
        let tabs: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let id = tab.id;
                let close = div()
                    .id(("close-tab", index))
                    .child("×")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // not also a click on the tab
                        cx.stop_propagation();
                        this.confirm_close_tab(id, window, cx);
                    }));
                let (line, background, text) = if selected == Some(id) {
                    (
                        "tabs.selected.line.regular",
                        "tabs.selected.backgrounds.regular",
                        "tabs.selected.text",
                    )
                } else {
                    (
                        "tabs.regular.line.regular",
                        "tabs.regular.backgrounds.regular",
                        "tabs.regular.text",
                    )
                };
                let renaming = self.renaming.as_ref().filter(|rename| rename.id == id);
                let element = div()
                    .id(("tab", index))
                    .cursor_pointer()
                    .flex()
                    .gap(self.scaled(6.0))
                    .px(self.scaled(10.0))
                    .py(self.scaled(2.0))
                    .border_t_2()
                    .border_color(self.color(line))
                    .bg(self.color(background))
                    .text_color(self.color(text));
                if let Some(rename) = renaming {
                    return element
                        .w(self.scaled(160.0))
                        .on_key_down(cx.listener(Self::rename_key))
                        .child(rename.input.clone());
                }
                element
                    .child(SharedString::from(title(&tab.content)))
                    .children(self.appearance.tabs.close_button.then_some(close))
                    .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            this.confirm_close_tab(id, window, cx);
                        } else if event.is_right_click() {
                            this.open_tab_menu(id, event.position(), window, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        // clicking another tab drops an unfinished name
                        if this.renaming.take().is_some() {
                            let focus = this.input.focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                        this.tabs.select(id);
                        if event.click_count() == 2 && this.appearance.tabs.rename_on_click {
                            this.start_rename(id, window, cx);
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let button = |name: &'static str, label: &'static str| {
            div()
                .id(name)
                .cursor_pointer()
                .px(self.scaled(8.0))
                .py(self.scaled(2.0))
                .text_color(self.color("tabs.regular.text"))
                .child(label)
        };
        let add = button("add-tab", "+")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_tab(cx)));
        let position = self.appearance.tabs.position;
        div()
            .id("tab-strip")
            .flex()
            .flex_none()
            .gap(self.scaled(1.0))
            .border_color(self.color("tabs.dividerLine"))
            // a column at a side, else a row that wraps
            .when(position.is_side(), |strip| {
                strip.flex_col().overflow_y_scroll()
            })
            .when(!position.is_side(), |strip| strip.flex_wrap())
            .map(|strip| match position {
                TabPosition::Top => strip.border_b_1(),
                TabPosition::Bottom => strip.border_t_1(),
                TabPosition::Left => strip.border_r_1(),
                TabPosition::Right => strip.border_l_1(),
            })
            .children(tabs)
            .child(add)
    }
}
