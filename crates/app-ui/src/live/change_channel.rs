// SPDX-License-Identifier: MIT
//! The "Change channel" dialog of a split (`SelectChannelDialog`), with its tabs for Twitch and
//! destiny.gg. Those of Kick and of several chats in one can't be chosen yet.

use app_core::notebook::TabId;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, FontWeight, HighlightStyle, StyledText, div, px, rgb,
};
use twitch_chat::names::clean_channel_name;

use super::{ChatWindow, popup::PopupKind, settings_input_style, tabs};
use crate::input;

/// The window, the tab and the split the dialog was opened for.
pub(super) type Target = (u64, TabId, usize);

/// What the DGG tab says, in the words of the C++.
fn about() -> StyledText {
    let text =
        "Join the destiny.gg (DGG) chat.\nThis is very experimental. It shows DGG emotes only.";
    let strong = "very experimental";
    let at = text.find(strong).unwrap_or_default();
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    StyledText::new(text).with_highlights([(at..at + strong.len(), bold)])
}

/// What the dialog holds.
pub(super) struct Dialog {
    /// The split it was opened for.
    target: Option<Target>,
    /// The Twitch tab is the chosen one, not the DGG tab.
    twitch: bool,
    input: Entity<input::TextInput>,
}

impl Dialog {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let input = input::new(
            "",
            "Channel name",
            "Channel name",
            settings_input_style(),
            cx,
        );
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            target: None,
            twitch: false,
            input,
        }
    }

    pub(super) fn input(&self) -> Entity<input::TextInput> {
        self.input.clone()
    }

    /// Chooses the tab, as a click does.
    #[cfg(test)]
    pub(super) fn set_twitch(&mut self, twitch: bool) {
        self.twitch = twitch;
    }
}

impl ChatWindow {
    /// The Twitch channel of the split the dialog was opened for, if it shows one.
    fn channel_of_target(&self) -> Option<String> {
        let (surface, tab, index) = self.channel.target?;
        let book = if surface == self.current {
            &self.tabs
        } else {
            &self.parked.iter().find(|parked| parked.id == surface)?.tabs
        };
        let tab = book.tabs().iter().find(|item| item.id == tab)?;
        let (_, splits) = tabs::indexed(tab.content.root.clone());
        let split = splits.get(index)?;
        (split.kind == "twitch").then(|| split.channel.clone())
    }

    /// What the box starts with.
    pub(super) fn channel_texts(&self) -> Vec<(Entity<input::TextInput>, String)> {
        let channel = self.channel_of_target().unwrap_or_default();
        vec![(self.channel.input(), channel)]
    }

    /// Opens the dialog for the selected split.
    pub(super) fn change_channel(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        self.channel.target = Some((self.current, tab, self.selected_split()));
        // the tab of what the split shows now, and Twitch for any other split
        self.channel.twitch = self
            .selected_root()
            .map(|root| tabs::indexed(Some(root.clone())).1)
            .and_then(|splits| {
                splits
                    .get(self.selected_split())
                    .map(|split| split.kind != "dgg")
            })
            .unwrap_or(true);
        // a dialog that is still open was for another split
        self.close_popup(PopupKind::ChangeChannel, cx);
        self.open_popup(PopupKind::ChangeChannel, cx);
    }

    /// Puts the chat of the chosen tab into the split. A Twitch tab without a name changes
    /// nothing.
    pub(super) fn confirm_channel(&mut self, cx: &mut Context<Self>) {
        let Some((surface, tab, index)) = self.channel.target.take() else {
            return;
        };
        let channel = if self.channel.twitch {
            let name = clean_channel_name(self.channel.input.read(cx).content.trim());
            if name.is_empty() {
                return;
            }
            Some(name)
        } else {
            None
        };
        self.in_window(surface, |this| {
            this.change_tabs(cx, |all| {
                if let Some(content) = all.content_mut(tab) {
                    let (tree, mut splits) = tabs::indexed(content.root.take());
                    if let Some(split) = splits.get_mut(index) {
                        match channel {
                            Some(name) => {
                                split.kind = "twitch".to_owned();
                                split.channel = name;
                            }
                            None => {
                                split.kind = "dgg".to_owned();
                                split.channel.clear();
                            }
                        }
                    }
                    content.root = tree.to_layout(|&at| splits[at].clone());
                }
            });
        });
        cx.notify();
    }

    pub(super) fn change_channel_body(&self, cx: &mut Context<Self>) -> Div {
        let line = rgb(0x3a_3a_3a);
        let twitch = self.channel.twitch;
        let tab = |label: &'static str| {
            let chosen = label == if twitch { "Twitch" } else { "DGG" };
            let choice = match label {
                "Twitch" => Some(true),
                "DGG" => Some(false),
                _ => None,
            };
            div()
                .id(("channel-tab", label.len()))
                .debug_selector(move || format!("channel-tab-{label}"))
                .px(px(8.0))
                .h(px(if chosen { 29.0 } else { 27.0 }))
                .flex()
                .items_center()
                .border_t_2()
                .border_color(if chosen {
                    rgb(0x2a_82_da)
                } else {
                    rgb(0x2a_2a_2a)
                })
                .bg(if chosen {
                    rgb(0x3a_3a_3a)
                } else {
                    rgb(0x2a_2a_2a)
                })
                .text_color(if chosen {
                    rgb(0xff_ff_ff)
                } else {
                    rgb(0x9a_9a_9a)
                })
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(twitch) = choice {
                        this.channel.twitch = twitch;
                        cx.notify();
                    }
                }))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .text_size(px(12.0))
            .line_height(px(16.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(1.0))
                    .border_b_1()
                    .border_color(line)
                    .children(["Twitch", "Kick", "DGG", "Multi"].map(tab)),
            )
            .child(div().px(px(9.0)).py(px(11.0)).map(|page| {
                if twitch {
                    page.flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child("Join a Twitch channel by its name.")
                        .child(self.input_box(&self.channel.input))
                } else {
                    page.child(about())
                }
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.0))
                    .p(px(11.0))
                    .child(
                        self.settings_button("channel-ok", "OK", true)
                            .border_1()
                            .border_color(rgb(0x2a_82_da))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_channel(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.settings_button("channel-cancel", "Cancel", true)
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}
