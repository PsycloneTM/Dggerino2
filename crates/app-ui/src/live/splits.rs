// SPDX-License-Identifier: MIT
//! The splits of the selected tab, laid out as saved. The chat can be drawn once so far: in the
//! first destiny.gg split. The others only show their names.

use app_core::window_layout::{LayoutNode, Node, SplitDescriptor};
use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, div, px};

use super::{ChatWindow, tabs};

fn has_chat(node: &LayoutNode) -> bool {
    match &node.node {
        Node::Split(split) => split.kind == "dgg",
        Node::Container { items, .. } => items.iter().any(has_chat),
    }
}

/// The weight of a node in a column or a row; 1 if the saved one is unusable.
fn weight(node: &LayoutNode, vertical: bool) -> f64 {
    let weight = if vertical { node.flex_v } else { node.flex_h };
    if weight.is_finite() && weight > 0.0 {
        weight
    } else {
        1.0
    }
}

impl ChatWindow {
    fn selected_root(&self) -> Option<&LayoutNode> {
        let selected = self.tabs.selected();
        self.tabs
            .tabs()
            .iter()
            .find(|tab| selected == Some(tab.id))
            .and_then(|tab| tab.content.root.as_ref())
    }

    /// Whether the open tab has a split the chat is drawn in.
    pub(super) fn shows_chat(&self) -> bool {
        self.selected_root().is_some_and(has_chat)
    }

    /// Everything between the tabs and the input box. With no tabs it is blank.
    pub(super) fn split_area(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.tabs.tabs().is_empty() {
            return div().flex_1().into_any_element();
        }
        match self.selected_root() {
            Some(root) => self.split_node(root, &mut false, cx),
            None => self.empty_page(cx),
        }
    }

    /// A tab without splits (`SplitContainer::paintEvent` and `mouseReleaseEvent`).
    fn empty_page(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("add-split")
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_color(self.color("splits.header.text"))
            .child("Click to add a split")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_split(window, cx)))
            .into_any_element()
    }

    /// `node` and what is in it. `chat_placed` is set by the split that takes the chat.
    fn split_node(
        &self,
        node: &LayoutNode,
        chat_placed: &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &node.node {
            Node::Split(split) if split.kind == "dgg" && !*chat_placed => {
                *chat_placed = true;
                self.chat_split(cx).into_any_element()
            }
            Node::Split(split) => self.other_split(split).into_any_element(),
            Node::Container { vertical, items } => {
                let vertical = *vertical;
                let total: f64 = items.iter().map(|item| weight(item, vertical)).sum();
                let mut cells = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    let share = (weight(item, vertical) / total) as f32;
                    let cell = div()
                        .flex()
                        .flex_col()
                        .flex_grow(share)
                        .flex_basis(px(0.0))
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .border_color(self.color("splits.messageSeperator"))
                        .when(index > 0 && vertical, |cell| cell.border_t_1())
                        .when(index > 0 && !vertical, |cell| cell.border_l_1())
                        .child(self.split_node(item, chat_placed, cx));
                    cells.push(cell);
                }
                div()
                    .flex()
                    .when(vertical, |area| area.flex_col())
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .children(cells)
                    .into_any_element()
            }
        }
    }

    /// The header, the banners and the messages.
    fn chat_split(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.header(cx))
            .children(self.status_bar(cx))
            .children(self.pin_banner(cx))
            .children(self.poll_banner(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(self.view.clone())
                    .children(self.names_layer(cx)),
            )
    }

    /// A split the chat isn't drawn in.
    fn other_split(&self, split: &SplitDescriptor) -> Div {
        let reason = if split.kind == "dgg" {
            "The chat is already shown in another split."
        } else {
            "Only destiny.gg chat can be shown so far."
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .px(self.scaled(8.0))
                    .py(self.scaled(2.0))
                    .border_b_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .truncate()
                    .text_center()
                    .child(tabs::split_name(split).to_owned()),
            )
            .child(div().p(self.scaled(8.0)).text_center().child(reason))
    }
}
