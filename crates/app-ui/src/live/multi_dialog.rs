// SPDX-License-Identifier: MIT
//! The "Multi" tab of the dialog that picks a split's channel: the channels of a combined split
//! and how it marks their messages. The C++ asks for a new channel in a dialog of its own; here
//! the boxes stand in the tab.

use app_core::window_layout::{ChildChannel, SplitDescriptor};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, HighlightStyle, InteractiveText, KeyDownEvent, Stateful,
    StyledText, UnderlineStyle, Window, div, px, rgb,
};
use kick::api::clean_slug;

use super::{
    ChatWindow,
    multi::{self, Indicator},
    panes::Source,
    settings_input_style,
};
use crate::input::{self, TextInput};

/// The services a channel can be of, with the start of its row.
const SERVICES: [(&str, &str, &str); 3] = [
    ("twitch", "Twitch", "[T] "),
    ("kick", "Kick", "[K] "),
    ("dgg", "Destiny.gg", "[D] "),
];

/// What the tab holds until the dialog is confirmed.
pub(super) struct MultiPage {
    /// The channels, as their service and name.
    channels: Vec<Source>,
    picked: Option<usize>,
    indicator: Indicator,
    /// The channel typed into before the dialog was opened.
    active: u64,
    /// The service of the channel being added, while its boxes show.
    adding: Option<&'static str>,
    name: Entity<TextInput>,
    /// Whether the indicator's choices are listed.
    choosing: bool,
}

/// A row of the list, dragged to another place.
struct Dragged(usize);

struct DraggedLabel(String);

impl Render for DraggedLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().text_color(rgb(0xff_ff_ff)).child(self.0.clone())
    }
}

fn row_text(source: &Source) -> String {
    let prefix = SERVICES.iter().find(|(kind, _, _)| *kind == source.kind);
    let prefix = prefix.map_or("", |(_, _, prefix)| prefix);
    format!("{prefix}{}", multi::channel_name(source))
}

impl MultiPage {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let name = input::new("", "Name", "Channel name", settings_input_style(), cx);
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        Self {
            channels: Vec::new(),
            picked: None,
            indicator: Indicator::default(),
            active: 0,
            adding: None,
            name,
            choosing: false,
        }
    }

    /// Starts from what the split shows now.
    pub(super) fn fill(&mut self, current: Option<&SplitDescriptor>) {
        let current = current.filter(|split| split.kind == "multi");
        self.channels = current.map(multi::parts_of).unwrap_or_default();
        self.picked = None;
        self.indicator = current.map_or_else(Indicator::default, |split| {
            Indicator::read(&split.indicator_mode)
        });
        self.active = current.map_or(0, |split| split.active_index);
        self.adding = None;
        self.choosing = false;
    }

    /// The split that the tab describes.
    pub(super) fn split(&self) -> SplitDescriptor {
        let children = self.channels.iter().map(|source| ChildChannel {
            platform: multi::platform_name(&source.kind).to_owned(),
            channel: multi::channel_name(source),
        });
        SplitDescriptor {
            kind: "multi".to_owned(),
            children: children.collect(),
            indicator_mode: self.indicator.saved().to_owned(),
            active_index: self.active,
            ..SplitDescriptor::default()
        }
    }

    pub(super) fn is_adding(&self) -> bool {
        self.adding.is_some()
    }

    /// Takes the channel in the boxes, unless it has no name.
    fn add(&mut self, typed: &str) {
        let Some(kind) = self.adding.take() else {
            return;
        };
        let typed = typed.trim();
        let source = match kind {
            "dgg" => Source::dgg(),
            "kick" => Source::kick(&clean_slug(typed)),
            _ => Source::twitch(&twitch_chat::names::clean_channel_name(typed)),
        };
        let named = source.is_dgg() || !source.channel.is_empty();
        if named && !self.channels.contains(&source) {
            self.channels.push(source);
        }
    }

    fn remove(&mut self) {
        if let Some(at) = self.picked.take()
            && at < self.channels.len()
        {
            self.channels.remove(at);
        }
    }

    fn move_row(&mut self, from: usize, to: usize) {
        if from < self.channels.len() && to < self.channels.len() {
            let moved = self.channels.remove(from);
            self.channels.insert(to, moved);
            self.picked = Some(to);
        }
    }
}

/// What the tab says about itself, with its link.
fn description() -> InteractiveText {
    let text = "Show multiple channels in one split. From the input box, you can select an \
                active/context channel to send messages in. Report issues here.";
    let at = text.rfind("here").unwrap_or_default();
    let link = HighlightStyle {
        color: Some(rgb(0x4a_9e_ff).into()),
        underline: Some(UnderlineStyle {
            thickness: px(1.0),
            ..UnderlineStyle::default()
        }),
        ..HighlightStyle::default()
    };
    let words = StyledText::new(text).with_highlights([(at..at + 4, link)]);
    InteractiveText::new("multi-about", words).on_click(
        std::iter::once(at..at + 4).collect(),
        |_, _, cx| {
            cx.open_url("https://github.com/PsycloneTM/dggerino/issues");
        },
    )
}

impl ChatWindow {
    /// Adds what the boxes hold.
    fn add_typed_channel(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.channel_dialog.multi;
        let typed = page.name.read(cx).content.clone();
        page.add(&typed);
        cx.notify();
    }

    /// Return and Escape belong to the boxes of a new channel while they show.
    pub(super) fn multi_dialog_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.channel_dialog.multi.is_adding() || event.keystroke.modifiers.modified() {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.add_typed_channel(cx),
            "escape" => {
                self.channel_dialog.multi.adding = None;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    fn multi_button(&self, id: &'static str, label: &'static str) -> Stateful<Div> {
        self.settings_button(id, label, true)
            .debug_selector(move || id.to_owned())
            .flex_1()
            .justify_center()
    }

    /// The boxes for a new channel: its service, and its name unless it has only one chat.
    fn new_channel_boxes(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let page = &self.channel_dialog.multi;
        let adding = page.adding?;
        let services = SERVICES.iter().map(|&(kind, label, _)| {
            self.settings_button(label, label, true)
                .debug_selector(move || format!("multi-service-{kind}"))
                .when(kind == adding, |button| {
                    button.border_1().border_color(rgb(0x2a_82_da))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let page = &mut this.channel_dialog.multi;
                    page.adding = Some(kind);
                    let focus = page.name.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                    cx.notify();
                }))
        });
        let name = (adding != "dgg").then(|| self.channel_name_frame(&page.name, window, cx));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().flex().gap(px(6.0)).children(services))
                .children(name)
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(self.multi_button("multi-add-ok", "OK").on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.add_typed_channel(cx)),
                        ))
                        .child(self.multi_button("multi-add-cancel", "Cancel").on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.channel_dialog.multi.adding = None;
                                cx.notify();
                            }),
                        )),
                ),
        )
    }

    fn indicator_box(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.channel_dialog.multi;
        let choice = |mode: Indicator, id: String| {
            div()
                .id(gpui::SharedString::from(id.clone()))
                .debug_selector(move || id)
                .px(px(6.0))
                .py(px(3.0))
                .cursor_pointer()
                .child(mode.label())
        };
        let current = choice(page.indicator, "multi-indicator".to_owned())
            .flex()
            .justify_between()
            .border_1()
            .border_color(rgb(0x26_26_26))
            .bg(rgb(0x33_33_33))
            .child("▾")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let page = &mut this.channel_dialog.multi;
                page.choosing = !page.choosing;
                cx.notify();
            }));
        let choices = page.choosing.then(|| {
            let choices = Indicator::ALL.into_iter().map(|mode| {
                choice(mode, format!("indicator-{}", mode.saved()))
                    .hover(|style| style.bg(rgb(0x2a_82_da)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let page = &mut this.channel_dialog.multi;
                        page.indicator = mode;
                        page.choosing = false;
                        cx.notify();
                    }))
            });
            div()
                .flex()
                .flex_col()
                .bg(rgb(0x33_33_33))
                .children(choices)
        });
        div().flex().flex_col().child(current).children(choices)
    }

    pub(super) fn multi_page(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let page = &self.channel_dialog.multi;
        let rows = page.channels.iter().enumerate().map(|(index, source)| {
            let text = row_text(source);
            let label = text.clone();
            div()
                .id(("multi-channel", index))
                .debug_selector(move || format!("multi-channel-{index}"))
                .px(px(4.0))
                .h(px(16.0))
                .flex_none()
                .flex()
                .items_center()
                .when(page.picked == Some(index), |row| row.bg(rgb(0x2a_82_da)))
                .child(text)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.channel_dialog.multi.picked = Some(index);
                    cx.notify();
                }))
                .on_drag(Dragged(index), move |_, _, _, cx| {
                    let label = label.clone();
                    cx.new(|_| DraggedLabel(label))
                })
                .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                    this.channel_dialog.multi.move_row(dragged.0, index);
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        let buttons = div()
            .flex()
            .gap(px(6.0))
            .mx(px(9.0))
            .child(self.multi_button("multi-add", "Add").on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    let page = &mut this.channel_dialog.multi;
                    page.adding = Some("twitch");
                    page.name
                        .update(cx, |name, cx| name.set_text("", window, cx));
                    let focus = page.name.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                    cx.notify();
                },
            )))
            .child(
                self.multi_button("multi-remove", "Remove")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.channel_dialog.multi.remove();
                        cx.notify();
                    })),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(description())
            .child(buttons)
            .children(self.new_channel_boxes(window, cx))
            .child(
                div()
                    .id("multi-channels")
                    .flex()
                    .flex_col()
                    .h(px(54.0))
                    .bg(rgb(0x33_33_33))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child("Channel indicator:")
            .child(self.indicator_box(cx))
    }
}
