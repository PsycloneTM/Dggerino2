// SPDX-License-Identifier: MIT
//! The "Change channel" dialog of a split (`SelectChannelDialog`). The chat here is
//! destiny.gg's only, so the tabs of the other services can't be chosen.

use app_core::notebook::TabId;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FontWeight, HighlightStyle, StyledText, div, px, rgb};

use super::{ChatWindow, popup::PopupKind, tabs};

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
        self.channel_target = Some((self.current, tab, self.selected_split()));
        self.open_popup(PopupKind::ChangeChannel, cx);
    }

    /// Joins destiny.gg's chat in the split, which does nothing to one that is in it.
    pub(super) fn confirm_channel(&mut self, cx: &mut Context<Self>) {
        let Some((surface, tab, index)) = self.channel_target.take() else {
            return;
        };
        self.in_window(surface, |this| {
            this.change_tabs(cx, |all| {
                if let Some(content) = all.content_mut(tab) {
                    let (tree, mut splits) = tabs::indexed(content.root.take());
                    if let Some(split) = splits.get_mut(index) {
                        split.kind = "dgg".to_owned();
                    }
                    content.root = tree.to_layout(|&at| splits[at].clone());
                }
            });
        });
        cx.notify();
    }

    pub(super) fn change_channel_body(&self, cx: &mut Context<Self>) -> Div {
        let line = rgb(0x3a_3a_3a);
        let tab = |label: &'static str| {
            let chosen = label == "DGG";
            div()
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
            .child(div().px(px(9.0)).py(px(11.0)).child(about()))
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
