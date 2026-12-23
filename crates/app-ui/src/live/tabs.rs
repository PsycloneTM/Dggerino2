// SPDX-License-Identifier: MIT
//! The tab strip: the main window's tabs from `window-layout.json`, which is written when a tab
//! is added, closed or renamed. Every tab shows the same chat so far.

use std::{io::ErrorKind, path::Path};

use app_core::{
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
use gpui::{ClickEvent, Context, Entity, Focusable, KeyDownEvent, SharedString, Window, div};

use super::{ChatWindow, input_style};
use crate::{appearance::Saved, input};

const LAYOUT_FILE: &str = "window-layout.json";

/// A tab with one destiny.gg split.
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

/// Puts `book`'s tabs into the main window of the layout beside `settings_file`, leaving the
/// other windows as they are. A layout that can't be read is not overwritten.
fn save(settings_file: &Path, book: &Notebook<TabDescriptor>) {
    let file = settings_file.with_file_name(LAYOUT_FILE);
    let mut layout = match WindowLayout::load(&file) {
        Ok(layout) => layout,
        Err(error) if error.kind() == ErrorKind::NotFound => WindowLayout::default(),
        Err(error) => {
            tracing::warn!(%error, "the window layout can't be read, so tabs are not saved");
            return;
        }
    };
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
    if let Err(error) = layout.save(&file) {
        tracing::warn!(%error, "could not save the window layout");
    }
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
    fn start_rename(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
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
    fn change_tabs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        self.renaming = None;
        change(&mut self.tabs);
        if let Some(file) = &self.settings_file {
            save(file, &self.tabs);
        }
        cx.notify();
    }

    fn add_tab(&mut self, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let id = tabs.add(empty_tab());
            tabs.select(id);
        });
    }

    /// Adds a destiny.gg split at the right of the open tab, making a tab if there is none
    /// (`newSplit`, `SplitContainer::appendNewSplit`).
    pub(super) fn add_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let id = match tabs.selected() {
                Some(id) => id,
                None => tabs.add(empty_tab()),
            };
            if let Some(tab) = tabs.content_mut(id) {
                let mut tree = SplitTree::from_layout(tab.root.take(), |split| split);
                let split = SplitDescriptor {
                    kind: "dgg".to_owned(),
                    ..SplitDescriptor::default()
                };
                tree.insert(split, Direction::Right);
                tab.root = tree.to_layout(SplitDescriptor::clone);
            }
        });
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Closes the split the chat is in (`delete`, `SplitContainer::deleteSplit`).
    pub(super) fn close_chat_split(&mut self, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let Some(id) = tabs.selected() else {
                return;
            };
            if let Some(tab) = tabs.content_mut(id) {
                let mut tree = SplitTree::from_layout(tab.root.take(), |split| split);
                let chat = tree
                    .splits()
                    .into_iter()
                    .find(|split| split.kind == "dgg")
                    .cloned();
                if let Some(chat) = chat {
                    tree.remove(&chat);
                }
                tab.root = tree.to_layout(SplitDescriptor::clone);
            }
        });
    }

    fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| tabs.close(id));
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
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // not also a click on the tab
                        cx.stop_propagation();
                        this.close_tab(id, cx);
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
                    .child(close)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        // clicking another tab drops an unfinished name
                        if this.renaming.take().is_some() {
                            let focus = this.input.focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                        this.tabs.select(id);
                        if event.click_count() == 2 {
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
        div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(1.0))
            .border_b_1()
            .border_color(self.color("tabs.dividerLine"))
            .children(tabs)
            .child(add)
    }
}
