// SPDX-License-Identifier: MIT
//! The splits of the selected tab, laid out as saved. Each destiny.gg split shows the chat (see
//! `panes`); the pin and poll banners are in the first. Others only show their names. One split is selected, by a click
//! or with Alt and an arrow. With Ctrl+Alt held, arrows on a split add another beside it, and the
//! button between them can be dragged onto an arrow of another split to move it there
//! (`SplitOverlay`).

use app_core::{
    notebook::TabId,
    split_tree::{Direction, usable},
    window_layout::{LayoutNode, Node, SplitDescriptor},
};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, MouseDownEvent, Rgba, SharedString, Stateful, Window,
    div, img, px, rgba,
};

use super::{ChatWindow, header_color, panes::Pane, tabs};

/// The split being dragged.
struct SplitDrag {
    tab: TabId,
    index: usize,
}

/// What follows the pointer while a split or a tab is dragged.
pub(super) struct DragLabel {
    pub(super) text: SharedString,
    pub(super) background: Rgba,
    pub(super) foreground: Rgba,
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .bg(self.background)
            .text_color(self.foreground)
            .child(self.text.clone())
    }
}

pub(super) fn has_chat(node: &LayoutNode) -> bool {
    match &node.node {
        Node::Split(split) => split.kind == "dgg",
        Node::Container { items, .. } => items.iter().any(has_chat),
    }
}

/// The weight of a node in a column or a row.
fn weight(node: &LayoutNode, vertical: bool) -> f64 {
    usable(if vertical { node.flex_v } else { node.flex_h })
}

impl ChatWindow {
    pub(super) fn selected_root(&self) -> Option<&LayoutNode> {
        let selected = self.tabs.selected();
        self.tabs
            .tabs()
            .iter()
            .find(|tab| selected == Some(tab.id))
            .and_then(|tab| tab.content.root.as_ref())
    }

    /// The place of the selected split among those of the open tab.
    pub(super) fn selected_split(&self) -> usize {
        self.tabs
            .selected()
            .and_then(|tab| self.selections.get(&tab))
            .map_or(0, |selection| selection.current())
    }

    /// The selected split of `tab`, including tabs detached into their own windows.
    pub(super) fn selected_split_for_tab(&self, tab: TabId) -> usize {
        self.selections
            .get(&tab)
            .map_or(0, |selection| selection.current())
    }

    /// Selects a split of the open tab.
    pub(super) fn select_split(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.selected() {
            self.selections.entry(tab).or_default().select(index);
            cx.notify();
        }
    }

    /// Selects the split `direction` of the selected one, if there is one
    /// (`SplitContainer::selectNextSplit`).
    pub(super) fn focus_neighbour(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let (tree, _) = tabs::indexed(self.selected_root().cloned());
        let current = self.selected_split();
        let recent = self
            .tabs
            .selected()
            .and_then(|tab| self.selections.get(&tab))
            .map_or(&[][..], |selection| selection.recent());
        let next = tree.neighbour(&current, direction, recent).copied();
        if let Some(next) = next {
            // so that coming back finds the split left
            self.select_split(current, cx);
            self.select_split(next, cx);
        }
    }

    /// Whether the open tab has a split the chat is drawn in.
    pub(super) fn shows_chat(&self) -> bool {
        self.selected_root().is_some_and(has_chat)
    }

    /// Everything between the tabs and the input box. With no tabs it is blank. `handles` is
    /// whether the dividers can be dragged.
    pub(super) fn split_area(&self, handles: bool, cx: &mut Context<Self>) -> AnyElement {
        if self.tabs.tabs().is_empty() {
            return div().flex_1().into_any_element();
        }
        match self.selected_root() {
            Some(root) => {
                let handles = handles || self.resizing.is_some();
                self.split_node(root, &mut Vec::new(), handles, &mut 0, &mut false, cx)
            }
            None => self.empty_page(cx),
        }
    }

    /// Draws a tab's split tree in a separate popup window. Split geometry and pane entities are
    /// shared with the main notebook; only the native window is separate.
    pub(super) fn popup_tab_area(&self, tab: TabId, cx: &mut Context<Self>) -> AnyElement {
        let root = self
            .tabs
            .tabs()
            .iter()
            .find(|item| item.id == tab)
            .and_then(|item| item.content.root.as_ref());
        let Some(root) = root else {
            return div()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(self.color("messages.textColors.system"))
                .child("This tab has no splits.")
                .into_any_element();
        };
        self.popup_split_node(tab, root, &mut 0, &mut false, cx)
    }

    fn popup_split_node(
        &self,
        tab: TabId,
        node: &LayoutNode,
        next: &mut usize,
        banners_placed: &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &node.node {
            Node::Split(split) => {
                let index = *next;
                *next += 1;
                let selected = index == self.selected_split_for_tab(tab);
                let pane = self.pane_in_tab(tab, index);
                let content = match pane.filter(|_| split.kind == "dgg") {
                    Some(pane) => {
                        let banners = !std::mem::replace(banners_placed, true);
                        self.popup_chat_split(pane, selected, banners, cx)
                    }
                    None => self.other_split(split, selected),
                };
                let cell = div()
                    .id(("popup-tab-split", index))
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(content);
                if let Some(pane) = pane.filter(|_| split.kind == "dgg") {
                    let view = pane.view.clone();
                    let input = pane.input.clone();
                    cell.capture_any_mouse_down(cx.listener(
                        move |this, _: &MouseDownEvent, window, cx| {
                            this.select_split_for_tab(tab, index, cx);
                            this.activate(view.clone(), input.clone(), window, cx);
                        },
                    ))
                    .into_any_element()
                } else {
                    cell.into_any_element()
                }
            }
            Node::Container { vertical, items } => {
                let vertical = *vertical;
                let total: f64 = items
                    .iter()
                    .map(|item| weight(item, vertical))
                    .sum::<f64>()
                    .max(0.0001);
                let smallest = self.scaled(48.0);
                let cells = items
                    .iter()
                    .map(|item| {
                        let share = (weight(item, vertical) / total) as f32;
                        let content =
                            self.popup_split_node(tab, item, next, banners_placed, cx);
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_grow(share)
                            .flex_basis(px(0.0))
                            .when(vertical, |cell| cell.min_w_0().min_h(smallest))
                            .when(!vertical, |cell| cell.min_h_0().min_w(smallest))
                            .overflow_hidden()
                            .child(content)
                    })
                    .collect::<Vec<_>>();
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

    /// Focuses and selects a split in a detached tab without changing the main notebook's tab.
    pub(super) fn select_split_for_tab(
        &mut self,
        tab: TabId,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.selections.entry(tab).or_default().select(index);
        cx.notify();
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

    /// A split's room. Pressing anywhere in it selects it.
    fn split_cell(&self, index: usize, content: Div, cx: &mut Context<Self>) -> AnyElement {
        div()
            // keeps the ids of the buttons in one split apart from those in another
            .id(("split", index))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.select_split(index, cx);
            }))
            .child(content)
            .children(self.adding.then(|| self.add_buttons(index, cx)))
            .into_any_element()
    }

    /// The shade over the split at `index`, with an arrow for each side of it.
    fn add_buttons(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let shade = if self.appearance.theme.is_light() {
            rgba(0xffff_ffc8)
        } else {
            rgba(0x0000_0096)
        };
        let up = self.add_button("add-above", "split/up.png", index, Direction::Above, cx);
        let left = self.add_button("add-left", "split/left.png", index, Direction::Left, cx);
        let right = self.add_button("add-right", "split/right.png", index, Direction::Right, cx);
        let down = self.add_button("add-below", "split/down.png", index, Direction::Below, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(shade)
            // nothing under the shade is hovered or clicked
            .occlude()
            .child(up)
            .child(
                div()
                    .flex()
                    .child(left)
                    .child(self.move_button(index, cx))
                    .child(right),
            )
            .child(down)
    }

    /// The button that the split at `index` is dragged by.
    fn move_button(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let chat = cx.weak_entity();
        let background = self.color("splits.background");
        let foreground = self.color("messages.textColors.regular");
        div()
            .id(("move", index))
            .flex_none()
            .cursor_pointer()
            .opacity(0.7)
            .hover(|button| button.opacity(1.0))
            .child(img("split/move.png").size(self.scaled(30.0)))
            .when_some(self.tabs.selected(), |button, tab| {
                button.on_drag(SplitDrag { tab, index }, move |_, _, _, cx| {
                    // fails only once the window is gone
                    let _ = chat.update(cx, |this: &mut Self, _| this.moving_split = true);
                    cx.new(|_| DragLabel {
                        text: "Move split".into(),
                        background,
                        foreground,
                    })
                })
            })
    }

    fn add_button(
        &self,
        id: &'static str,
        icon: &'static str,
        index: usize,
        direction: Direction,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id((id, index))
            .flex_none()
            .cursor_pointer()
            .opacity(0.7)
            .hover(|button| button.opacity(1.0))
            .child(img(icon).size(self.scaled(30.0)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.add_split_beside(index, direction, window, cx);
            }))
            .drag_over::<SplitDrag>(|style, _, _, _| style.opacity(1.0))
            .on_drop(cx.listener(move |this, drag: &SplitDrag, window, cx| {
                this.move_split(drag.tab, drag.index, index, direction, window, cx);
            }))
    }

    /// `node`, at `path`, and what is in it. `next` counts the splits, and `banners_placed` is set by
    /// the one that takes the banners.
    fn split_node(
        &self,
        node: &LayoutNode,
        path: &mut Vec<usize>,
        handles: bool,
        next: &mut usize,
        banners_placed: &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &node.node {
            Node::Split(split) => {
                let index = *next;
                *next += 1;
                let selected = index == self.selected_split();
                let content = match self.pane(index).filter(|_| split.kind == "dgg") {
                    Some(pane) => {
                        let banners = !std::mem::replace(banners_placed, true);
                        self.chat_split(pane, selected, banners, cx)
                    }
                    None => self.other_split(split, selected),
                };
                self.split_cell(index, content, cx)
            }
            Node::Container { vertical, items } => {
                let vertical = *vertical;
                let total: f64 = items
                    .iter()
                    .map(|item| weight(item, vertical))
                    .sum::<f64>()
                    .max(0.0001);
                // the smallest a split is drawn (`SplitContainer::Node::layout`)
                let smallest = self.scaled(48.0);
                let mut cells = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    let share = (weight(item, vertical) / total) as f32;
                    path.push(index);
                    let content = self.split_node(item, path, handles, next, banners_placed, cx);
                    let measure = self.measure_cell(path.clone());
                    path.pop();
                    let cell = div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_grow(share)
                        .flex_basis(px(0.0))
                        .when(vertical, |cell| cell.min_w_0().min_h(smallest))
                        .when(!vertical, |cell| cell.min_h_0().min_w(smallest))
                        .overflow_hidden()
                        .border_color(self.color("splits.messageSeperator"))
                        .when(index > 0 && vertical, |cell| cell.border_t_1())
                        .when(index > 0 && !vertical, |cell| cell.border_l_1())
                        .child(measure)
                        .child(content)
                        .when(handles && index > 0, |cell| {
                            cell.child(self.resize_handle(path, index, vertical, false, cx))
                        })
                        .when(handles && index + 1 < items.len(), |cell| {
                            cell.child(self.resize_handle(path, index + 1, vertical, true, cx))
                        });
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

    /// The header, the banners, the messages and the input box.
    fn chat_split(
        &self,
        pane: &Pane,
        selected: bool,
        banners: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = pane.input == self.input;
        div()
            // `Split` keeps its parts 1 px in from its edges
            .p(px(1.0))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // Without the keyboard no split looks focused, as in C++.
            .child(self.header(selected && self.window_active, cx))
            .children(self.status_bar(cx))
            .children(banners.then(|| self.pin_banner(cx)).flatten())
            .children(banners.then(|| self.poll_banner(cx)).flatten())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(pane.view.clone())
                    .children(active.then(|| self.names_layer(cx)).flatten()),
            )
            .child(self.input_row(pane, cx))
    }

    /// The chat content inside a detached tab. It intentionally omits the main-window split
    /// header/menu, whose actions are scoped to the main notebook's selected split.
    fn popup_chat_split(
        &self,
        pane: &Pane,
        _selected: bool,
        banners: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = pane.input == self.input;
        div()
            .p(px(1.0))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(self.status_bar(cx))
            .children(banners.then(|| self.pin_banner(cx)).flatten())
            .children(banners.then(|| self.poll_banner(cx)).flatten())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(pane.view.clone())
                    .children(active.then(|| self.names_layer(cx)).flatten()),
            )
            .child(self.input_row(pane, cx))
    }

    /// A split the chat isn't drawn in.
    fn other_split(&self, split: &SplitDescriptor, selected: bool) -> Div {
        let reason = "Only destiny.gg chat can be shown so far.";
        div()
            .p(px(1.0))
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
                    .border_color(self.color(header_color(selected, "border")))
                    .bg(self.color(header_color(selected, "background")))
                    .text_color(self.color(header_color(selected, "text")))
                    .truncate()
                    .text_center()
                    .child(tabs::split_name(split).to_owned()),
            )
            .child(div().p(self.scaled(8.0)).text_center().child(reason))
    }
}
