// SPDX-License-Identifier: MIT
//! The "Change channel" dialog of a split (`SelectChannelDialog`). There is no Twitch chat yet,
//! so that tab and "Multi" can't be chosen.

use app_core::notebook::TabId;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, FontWeight, HighlightStyle, StyledText, div, px, rgb,
};

use super::{ChatWindow, popup::PopupKind, tabs};
use crate::input;
use kick::api::clean_slug;

/// The tabs that can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Kick,
    Dgg,
}

/// The box for a Kick channel's name.
pub(super) fn new_input(name: &str, cx: &mut Context<ChatWindow>) -> Entity<input::TextInput> {
    input::new(
        name,
        "Channel name",
        "Kick channel",
        super::settings_input_style(),
        cx,
    )
}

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

impl ChatWindow {
    /// Opens the dialog for the selected split.
    pub(super) fn change_channel(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let index = self.selected_split();
        self.channel_target = Some((self.current, tab, index));
        let split = self
            .selected_root()
            .and_then(|root| tabs::indexed(Some(root.clone())).1.into_iter().nth(index));
        let (chosen, name) = match split {
            Some(split) if split.kind == "kick" => (Tab::Kick, split.channel),
            _ => (Tab::Dgg, String::new()),
        };
        self.channel_tab = chosen;
        // a new box each time, as the dialog is a new window
        self.channel_input = new_input(&name, cx);
        self.open_popup(PopupKind::ChangeChannel, cx);
    }

    /// Gives the split the chosen chat. A Kick tab without a name changes nothing.
    pub(super) fn confirm_channel(&mut self, cx: &mut Context<Self>) {
        let Some((surface, tab, index)) = self.channel_target.take() else {
            return;
        };
        let chosen = self.channel_tab;
        let name = clean_slug(&self.channel_input.read(cx).content);
        if chosen == Tab::Kick && name.is_empty() {
            return;
        }
        self.in_window(surface, |this| {
            this.change_tabs(cx, |all| {
                if let Some(content) = all.content_mut(tab) {
                    let (tree, mut splits) = tabs::indexed(content.root.take());
                    if let Some(split) = splits.get_mut(index) {
                        match chosen {
                            Tab::Kick => {
                                split.kind = "kick".to_owned();
                                split.channel = name;
                                // the saved ids are another channel's
                                split.kick_ids = Default::default();
                            }
                            Tab::Dgg => {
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
        let current = self.channel_tab;
        let tab = |label: &'static str| {
            let opens = match label {
                "Kick" => Some(Tab::Kick),
                "DGG" => Some(Tab::Dgg),
                _ => None,
            };
            let chosen = opens == Some(current);
            div()
                .id(label)
                .when_some(opens, |tab, opens| {
                    tab.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.channel_tab = opens;
                            if opens == Tab::Kick {
                                let focus = this.channel_input.read(cx).focus_handle.clone();
                                window.focus(&focus, cx);
                            }
                            cx.notify();
                        },
                    ))
                })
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
                } else if opens.is_some() {
                    rgb(0xcc_cc_cc)
                } else {
                    rgb(0x6a_6a_6a)
                })
                .child(label)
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
            .child(div().px(px(9.0)).py(px(11.0)).map(|body| {
                match current {
                    Tab::Dgg => body.child(about()),
                    Tab::Kick => body
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child("Join a Kick channel's chat. Reading only so far.")
                        .child(self.channel_input.clone()),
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
