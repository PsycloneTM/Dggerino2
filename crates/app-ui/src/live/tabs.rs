// SPDX-License-Identifier: MIT
//! The tab strip: the main window's tabs from `window-layout.json`. Every tab shows the same
//! chat so far, and nothing is written back.

use app_core::{
    notebook::Notebook,
    window_layout::{LayoutNode, Node, TabDescriptor, WindowLayout, WindowType},
};
use chat_images::{ImagePtr, ImageSet};
use dgg::channel::DggChannel;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, div};

use super::ChatWindow;
use crate::appearance::Saved;

const LAYOUT_FILE: &str = "window-layout.json";

/// The saved tabs of the main window, or one empty tab if there are none.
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
        book.add(TabDescriptor {
            custom_title: None,
            selected: true,
            highlights_enabled: true,
            always_show: false,
            root: None,
        });
    }
    if let Some(id) = selected {
        book.select(id);
    }
    book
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
    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.tabs.selected();
        let tabs: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let id = tab.id;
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
                    .px(self.scaled(10.0))
                    .py(self.scaled(2.0))
                    .border_t_2()
                    .border_color(self.color(line))
                    .bg(self.color(background))
                    .text_color(self.color(text))
                    .child(title(&tab.content))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tabs.select(id);
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(1.0))
            .border_b_1()
            .border_color(self.color("tabs.dividerLine"))
            .children(tabs)
    }
}
