// SPDX-License-Identifier: MIT
//! The splits of the selected tab, laid out as saved. Those of destiny.gg, Twitch and Kick show a
//! chat (see `panes`); the pin and poll banners are in the first of destiny.gg. Others only show
//! their names. One split is selected, by a click or with Alt and an arrow. With Ctrl+Alt held, arrows on a split add another beside it, and the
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

use super::{
    ChatWindow, header_color,
    panes::{Pane, Source},
    parts::Part,
    tabs,
};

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
        Node::Split(split) => Source::of(split).has_chat(),
        Node::Container { items, .. } => items.iter().any(has_chat),
    }
}

/// How many splits below `node` show the chat of destiny.gg.
pub(super) fn count_chats(node: &LayoutNode) -> usize {
    match &node.node {
        // a combined split shows it too if it has it
        Node::Split(split) => usize::from(Source::of(split).receives(&Source::dgg())),
        Node::Container { items, .. } => items.iter().map(count_chats).sum(),
    }
}

/// The weight of a node in a column or a row.
fn weight(node: &LayoutNode, vertical: bool) -> f64 {
    usable(if vertical { node.flex_v } else { node.flex_h })
}

/// Turns the moderation mode of a split on or off; `None` toggles it.
fn moderate(root: &mut Option<LayoutNode>, index: usize, on: Option<bool>) -> bool {
    let (tree, mut splits) = tabs::indexed(root.take());
    let Some(split) = splits.get_mut(index) else {
        *root = tree.to_layout(|&at| splits[at].clone());
        return false;
    };
    split.moderation_mode = on.unwrap_or(!split.moderation_mode);
    *root = tree.to_layout(|&at| splits[at].clone());
    true
}

impl ChatWindow {
    /// Changes the moderation mode of the selected split and saves the layout. `None` toggles it.
    pub(super) fn set_moderation_mode(&mut self, on: Option<bool>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let index = self.selected_split();
        self.change_tabs(cx, |tabs| {
            let Some(content) = tabs.content_mut(tab) else {
                return;
            };
            moderate(&mut content.root, index, on);
        });
    }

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
            // with no tab at all, the C++ notebook leaves the window's own background
            let background = self.color("window.background");
            return div().flex_1().bg(background).into_any_element();
        }
        match self.selected_root() {
            Some(root) => {
                let handles = handles || self.resizing.is_some();
                self.split_node(root, &mut Vec::new(), handles, &mut 0, &mut false, cx)
            }
            None => self.empty_page(cx),
        }
    }

    /// A tab without splits (`SplitContainer::paintEvent` and `mouseReleaseEvent`).
    fn empty_page(&self, cx: &mut Context<Self>) -> AnyElement {
        // SplitContainer::paintEvent uses ChatMedium, including the user's chat size.
        let (font, size) = self.appearance.fonts.resolve(
            chat_model::font_style::FontStyle::ChatMedium,
            self.appearance.scale,
        );
        div()
            .id("add-split")
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .flex_col()
            .font_family(font.family)
            .font_weight(font.weight)
            .text_size(px(size))
            .text_color(self.color("splits.header.text"))
            .child(
                div()
                    .debug_selector(|| "add-split-prompt".to_owned())
                    .child("Click to add a split"),
            )
            // as in the C++ once there is another tab to move to; a line apart
            .children((self.tabs.tabs().len() > 1).then(|| {
                div()
                    .mt_4()
                    .child("After adding hold <Ctrl+Alt> to move or split it.")
            }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_new_split(cx)))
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
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.ask_split_beside(index, direction, cx);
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
        if path.is_empty() {
            // each header asks whether it is this one
            self.plus_split.set(top_right(node));
        }
        match &node.node {
            Node::Split(split) => {
                let index = *next;
                *next += 1;
                let selected = index == self.selected_split();
                self.drawn_split.set(index);
                let pane = self.pane(index).filter(|pane| {
                    let source = &pane.source;
                    pane.multi.is_some()
                        || pane.is_dgg()
                        || pane.twitch.is_some()
                        || source.kick_slug().is_some()
                });
                let content = match pane {
                    Some(pane) => {
                        // the pin and the poll are destiny.gg's
                        let banners = pane.is_dgg() && !std::mem::replace(banners_placed, true);
                        self.check_input(pane, split.spell_check, cx);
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
                        // `paintSplitBorder` strokes each split with the tabs' line
                        .border_color(self.color("tabs.dividerLine"))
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
        let target = pane.input.clone();
        div()
            .when(self.upload_enabled(), |split| {
                split.on_drop(
                    cx.listener(move |this, paths: &gpui::ExternalPaths, window, cx| {
                        let source = platform::uploader::Source {
                            paths: paths.paths().to_vec(),
                            ..Default::default()
                        };
                        #[cfg(windows)]
                        let source = if !source.has_image() {
                            gpui_platform_windows::dropped_image()
                                .and_then(|entry| super::upload::clipboard(entry.into()))
                                .unwrap_or(source)
                        } else {
                            source
                        };
                        this.upload_images(&target, source, window, cx);
                    }),
                )
            })
            // `Split` keeps its parts 1 px in from its edges
            .p(px(1.0))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // Without the keyboard no split looks focused, as in C++.
            .child(self.part(
                Part::Header {
                    view: pane.view.entity_id(),
                    selected: selected && self.window_active,
                    filtered: pane.filters.is_active(),
                    plus: self.drawn_split.get() == self.plus_split.get(),
                },
                cx,
            ))
            .child({
                // where the chatter list opens (`user_list_bounds`)
                let bottom = self.header_bottom.clone();
                gpui::canvas(
                    move |bounds, _, _| {
                        if active {
                            bottom.set(bounds.top());
                        }
                    },
                    |_, (), _, _| {},
                )
                .flex_none()
                .h(px(0.0))
            })
            .children(pane.is_dgg().then(|| self.perf_bar()).flatten())
            .children(banners.then(|| self.pin_banner(cx)).flatten())
            .children(self.twitch_pin_banner(pane, cx))
            .children(banners.then(|| self.poll_banner(cx)).flatten())
            .children(
                pane.source
                    .kick_slug()
                    .and_then(|slug| self.prediction_banner(slug)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(pane.view.clone())
                    .children(active.then(|| self.names_layer(cx)).flatten()),
            )
            .child(self.part(Part::Input(pane.view.entity_id()), cx))
    }

    /// A split without a chat.
    fn other_split(&self, split: &SplitDescriptor, selected: bool) -> Div {
        let reason = match split.kind.as_str() {
            "watching" => "Requires the Chatterino browser extension",
            _ => "",
        };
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
                    .child(if split.kind == "twitch" {
                        "<empty>".to_owned()
                    } else {
                        tabs::split_name(split).to_owned()
                    }),
            )
            .child(div().p(self.scaled(8.0)).text_center().child(reason))
    }
}

/// How many splits `node` holds.
fn leaves(node: &LayoutNode) -> usize {
    match &node.node {
        Node::Split(_) => 1,
        Node::Container { items, .. } => items.iter().map(leaves).sum(),
    }
}

/// The place of the split at the top right (`SplitContainer::getTopRightSplit`): the first of
/// splits one above another, the last of splits side by side.
fn top_right(node: &LayoutNode) -> usize {
    match &node.node {
        Node::Split(_) => 0,
        Node::Container { vertical, items } => {
            let Some((last, before)) = items.split_last() else {
                return 0;
            };
            if *vertical {
                top_right(items.first().unwrap_or(last))
            } else {
                before.iter().map(leaves).sum::<usize>() + top_right(last)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(moderation_mode: bool) -> LayoutNode {
        LayoutNode {
            flex_h: 1.0,
            flex_v: 1.0,
            node: Node::Split(SplitDescriptor {
                kind: "dgg".to_owned(),
                moderation_mode,
                ..SplitDescriptor::default()
            }),
        }
    }

    fn modes(root: &Option<LayoutNode>) -> Vec<bool> {
        tabs::indexed(root.clone())
            .1
            .iter()
            .map(|split| split.moderation_mode)
            .collect()
    }

    #[test]
    fn moderation_toggle_changes_only_the_selected_split() {
        let mut root = Some(LayoutNode {
            flex_h: 1.0,
            flex_v: 1.0,
            node: Node::Container {
                vertical: false,
                items: vec![split(false), split(false)],
            },
        });
        assert!(moderate(&mut root, 1, None));
        assert_eq!(modes(&root), [false, true]);
        assert!(moderate(&mut root, 1, Some(true)));
        assert_eq!(modes(&root), [false, true]);
        assert!(moderate(&mut root, 1, None));
        assert_eq!(modes(&root), [false, false]);
    }

    #[test]
    fn moderation_toggle_ignores_a_missing_split() {
        let mut root = Some(split(false));
        assert!(!moderate(&mut root, 1, None));
        assert_eq!(modes(&root), [false]);
    }
}
