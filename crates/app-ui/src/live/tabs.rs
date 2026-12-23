// SPDX-License-Identifier: MIT
//! The tab strip: the main window's tabs from `window-layout.json`, which is written when a tab
//! is added, closed or brought back. Every tab shows the same chat so far.

use std::{io::ErrorKind, path::Path};

use app_core::{
    notebook::{Notebook, TabId},
    window_layout::{
        LayoutNode, Node, Rect, SplitDescriptor, TabDescriptor, WindowDescriptor, WindowLayout,
        WindowState, WindowType,
    },
};
use chat_images::{ImagePtr, ImageSet};
use dgg::channel::DggChannel;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, SharedString, div};

use super::ChatWindow;
use crate::appearance::Saved;

const LAYOUT_FILE: &str = "window-layout.json";

/// A tab with one destiny.gg split.
fn chat_tab() -> TabDescriptor {
    TabDescriptor {
        custom_title: None,
        selected: false,
        highlights_enabled: true,
        always_show: false,
        root: Some(LayoutNode {
            flex_h: 1.0,
            flex_v: 1.0,
            node: Node::Split(SplitDescriptor {
                kind: "dgg".to_owned(),
                ..SplitDescriptor::default()
            }),
        }),
    }
}

/// The saved tabs of the main window, or one chat tab if there are none.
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
        .unwrap_or_default();
    let mut book = Notebook::default();
    let mut selected = None;
    for tab in tabs {
        let was_selected = tab.selected;
        let id = book.add(tab);
        if was_selected {
            selected = Some(id);
        }
    }
    if book.tabs().is_empty() {
        book.add(chat_tab());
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

/// The names of the splits' channels, in order.
fn channel_names(node: &LayoutNode, names: &mut Vec<String>) {
    match &node.node {
        Node::Split(split) => {
            let name = if split.kind == "dgg" {
                DggChannel::<ImagePtr, ImageSet>::channel_name()
            } else if split.channel.is_empty() {
                &split.kind
            } else {
                &split.channel
            };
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

impl ChatWindow {
    /// Changes which tabs there are, and saves them.
    fn change_tabs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Notebook<TabDescriptor>),
    ) {
        change(&mut self.tabs);
        if let Some(file) = &self.settings_file {
            save(file, &self.tabs);
        }
        cx.notify();
    }

    fn add_tab(&mut self, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let id = tabs.add(chat_tab());
            tabs.select(id);
        });
    }

    fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| tabs.close(id));
    }

    fn reopen_tab(&mut self, cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            tabs.reopen();
        });
    }

    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.tabs.selected();
        // the last tab stays
        let closable = self.tabs.tabs().len() > 1;
        let tabs: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let id = tab.id;
                let close = closable.then(|| {
                    div()
                        .id(("close-tab", index))
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            // not also a click on the tab
                            cx.stop_propagation();
                            this.close_tab(id, cx);
                        }))
                });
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
                div()
                    .id(("tab", index))
                    .cursor_pointer()
                    .flex()
                    .gap(self.scaled(6.0))
                    .px(self.scaled(10.0))
                    .py(self.scaled(2.0))
                    .border_t_2()
                    .border_color(self.color(line))
                    .bg(self.color(background))
                    .text_color(self.color(text))
                    .child(SharedString::from(title(&tab.content)))
                    .children(close)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tabs.select(id);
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
        let reopen = self.tabs.can_reopen().then(|| {
            button("reopen-tab", "↶")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reopen_tab(cx)))
        });
        div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(1.0))
            .border_b_1()
            .border_color(self.color("tabs.dividerLine"))
            .children(tabs)
            .child(add)
            .children(reopen)
    }
}
