// SPDX-License-Identifier: MIT
//! The dialog that picks the channel of a split (`SelectChannelDialog`), for "Change channel" and
//! for new splits. A new split is added once a channel is picked; the C++ adds it empty first.

use app_core::{notebook::TabId, split_tree::Direction, window_layout::SplitDescriptor};
use chat_model::font_style::FontStyle;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent,
    Stateful, StyledText, Window, div, linear_color_stop, linear_gradient, px, rgb,
};

use super::{
    ChatWindow, PanelKind, multi_dialog::MultiPage, popup::PopupKind, settings_input_style, tabs,
};
use crate::input::{self, TextInput};
use kick::api::clean_slug;

/// Which split the picked channel goes to, and in which window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The split at this place of the tab.
    Split(u64, TabId, usize),
    /// A new one at the right of the open tab.
    New(u64),
    /// A new one on this side of the split at this place of the open tab.
    Beside(u64, usize, Direction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Twitch,
    Kick,
    Dgg,
    Multi,
}

/// The choices of the Twitch tab: the kind of split, its name and what it says about itself.
const CHOICES: [(&str, &str, &str); 6] = [
    (
        "twitch",
        "Channel",
        "Join a Twitch channel by its channel name",
    ),
    (
        "whispers",
        "Whispers",
        "Shows the whispers that you receive while Chatterino is running",
    ),
    (
        "mentions",
        "Mentions",
        "Shows all the messages that highlight you from any channel",
    ),
    (
        "watching",
        "Watching",
        "Requires the Chatterino browser extension",
    ),
    ("live", "Live", "Shows when channels go live"),
    (
        "automod",
        "AutoMod",
        "Shows when AutoMod catches a message in any channel you moderate.",
    ),
];

/// The state of the dialog.
pub(super) struct ChannelDialog {
    target: Option<Target>,
    page: Page,
    /// The place in [`CHOICES`].
    choice: usize,
    name: Entity<TextInput>,
    /// The box of the Kick tab.
    kick: Entity<TextInput>,
    /// The channels that the two boxes start with.
    text: String,
    kick_text: String,
    pub(super) multi: MultiPage,
}

impl ChannelDialog {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let name = input::new("", "", "Channel name", settings_input_style(), cx);
        let kick = input::new(
            "",
            "Channel name",
            "Kick channel",
            settings_input_style(),
            cx,
        );
        for name in [&name, &kick] {
            cx.observe(name, |_, _, cx| cx.notify()).detach();
        }
        Self {
            target: None,
            page: Page::Twitch,
            choice: 0,
            name,
            kick,
            text: String::new(),
            kick_text: String::new(),
            multi: MultiPage::new(cx),
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match self.target {
            Some(Target::Split(..)) | None => "Change channel",
            _ => "Open channel",
        }
    }

    /// What the name boxes start with.
    pub(super) fn texts(&self) -> Vec<(Entity<TextInput>, String)> {
        vec![
            (self.name.clone(), self.text.clone()),
            (self.kick.clone(), self.kick_text.clone()),
        ]
    }

    /// The box, if the dialog opens with the choice that has it.
    pub(super) fn typed_in(&self) -> Option<Entity<TextInput>> {
        match self.page {
            Page::Twitch if self.choice == 0 => Some(self.name.clone()),
            Page::Kick => Some(self.kick.clone()),
            Page::Twitch | Page::Dgg | Page::Multi => None,
        }
    }

    /// Picks the Kick channel `name` for the split at `at`, as a user would.
    #[cfg(test)]
    pub(super) fn pick_kick(
        &mut self,
        (surface, tab, index): (u64, TabId, usize),
        name: &str,
        window: &mut Window,
        cx: &mut Context<ChatWindow>,
    ) {
        self.target = Some(Target::Split(surface, tab, index));
        self.page = Page::Kick;
        self.kick
            .update(cx, |kick, cx| kick.set_text(name, window, cx));
    }
}

/// A split that shows the Twitch channel `name`, or the special one that has this name
/// (`TwitchIrcServer::getOrAddChannel`).
pub(super) fn twitch_split(name: &str) -> SplitDescriptor {
    let name = twitch_chat::names::clean_channel_name(name);
    let special = CHOICES[1..].iter().map(|(kind, _, _)| *kind);
    let mut special = special.filter(|kind| *kind != "watching");
    match special.find(|kind| name.strip_prefix('/') == Some(*kind)) {
        Some(kind) => split_of(kind, String::new()),
        None => split_of("twitch", name),
    }
}

fn split_of(kind: &str, channel: String) -> SplitDescriptor {
    SplitDescriptor {
        kind: kind.to_owned(),
        channel,
        ..SplitDescriptor::default()
    }
}

/// A split with the channel that a command or the quick switcher names.
pub(super) fn named_split(name: &str) -> SplitDescriptor {
    if name.eq_ignore_ascii_case("destiny.gg") {
        dgg_split()
    } else {
        twitch_split(name)
    }
}

/// A split with the Kick channel `slug`.
pub(super) fn kick_split(slug: String) -> SplitDescriptor {
    split_of("kick", slug)
}

/// A split with destiny.gg.
pub(super) fn dgg_split() -> SplitDescriptor {
    split_of("dgg", String::new())
}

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
        let at = self.selected_split();
        let (_, splits) = tabs::indexed(self.selected_root().cloned());
        let Some(split) = splits.get(at) else {
            return;
        };
        let target = Target::Split(self.current, tab, at);
        self.ask_channel(target, Some(split), cx);
    }

    /// Asks for the channel of a new split at the right of the open tab.
    pub(super) fn ask_new_split(&mut self, cx: &mut Context<Self>) {
        self.ask_channel(Target::New(self.current), None, cx);
    }

    /// Asks for the channel of a new split on one side of the one at `index` in the open tab.
    pub(super) fn ask_split_beside(
        &mut self,
        index: usize,
        direction: Direction,
        cx: &mut Context<Self>,
    ) {
        let target = Target::Beside(self.current, index, direction);
        self.ask_channel(target, None, cx);
    }

    /// `current` is what the split shows now (`SelectChannelDialog::setSelectedChannel`).
    fn ask_channel(
        &mut self,
        target: Target,
        current: Option<&SplitDescriptor>,
        cx: &mut Context<Self>,
    ) {
        let kind = current.map_or("twitch", |split| split.kind.as_str());
        let dialog = &mut self.channel_dialog;
        dialog.target = Some(target);
        dialog.page = match kind {
            "dgg" => Page::Dgg,
            "kick" => Page::Kick,
            "multi" => Page::Multi,
            _ => Page::Twitch,
        };
        dialog.multi.fill(current);
        let choice = CHOICES.iter().position(|(choice, _, _)| *choice == kind);
        dialog.choice = choice.unwrap_or(0);
        let channel = |kind| {
            let split = current.filter(|split| split.kind == kind);
            split.map_or_else(String::new, |split| split.channel.clone())
        };
        dialog.text = channel("twitch");
        dialog.kick_text = channel("kick");
        // a dialog that is still open was for another split
        self.close_popup(PopupKind::ChangeChannel, cx);
        self.open_popup(PopupKind::ChangeChannel, cx);
    }

    /// Shows what was picked in the split that the dialog is for. A Kick tab without a name
    /// changes nothing.
    pub(super) fn confirm_channel(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.channel_dialog.target.take() else {
            return;
        };
        let picked = match (self.channel_dialog.page, self.channel_dialog.choice) {
            (Page::Dgg, _) => dgg_split(),
            (Page::Multi, _) => self.channel_dialog.multi.split(),
            (Page::Kick, _) => {
                let slug = clean_slug(&self.channel_dialog.kick.read(cx).content);
                if slug.is_empty() {
                    return;
                }
                kick_split(slug)
            }
            (Page::Twitch, 0) => twitch_split(self.channel_dialog.name.read(cx).content.trim()),
            (Page::Twitch, choice) => split_of(CHOICES[choice].0, String::new()),
        };
        let (Target::Split(surface, ..) | Target::New(surface) | Target::Beside(surface, ..)) =
            target;
        if matches!(target, Target::Split(..)) {
            // it is for the channel before
            self.close_popup(PopupKind::List(PanelKind::Viewers), cx);
        }
        self.in_window(surface, |this| match target {
            Target::Split(_, tab, index) => this.change_tabs(cx, |all| {
                if let Some(content) = all.content_mut(tab) {
                    let (tree, mut splits) = tabs::indexed(content.root.take());
                    if let Some(split) = splits.get_mut(index) {
                        split.kind = picked.kind;
                        split.channel = picked.channel;
                        // the saved ids are another channel's
                        split.kick_ids = Default::default();
                        split.children = picked.children;
                        split.indicator_mode = picked.indicator_mode;
                        split.active_index = picked.active_index;
                    }
                    content.root = tree.to_layout(|&at| splits[at].clone());
                }
            }),
            Target::New(_) => this.add_split(picked, cx),
            Target::Beside(_, index, direction) => {
                this.add_split_beside(picked, index, direction, cx);
            }
        });
        cx.notify();
    }

    fn pick_choice(&mut self, choice: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.channel_dialog.choice = choice;
        if choice == 0 {
            self.channel_dialog.name.update(cx, |name, cx| {
                window.focus(&name.focus_handle, cx);
                name.select_everything(window, cx);
            });
        }
        cx.notify();
    }

    /// Goes through the choices of the Twitch tab (`EventFilter::eventFilter`). `own` takes the
    /// keys while there is no box. Returns whether the key does that.
    pub(super) fn channel_dialog_key(
        &mut self,
        event: &KeyDownEvent,
        own: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.channel_dialog.page == Page::Multi {
            return self.multi_dialog_key(event, cx);
        }
        let modifiers = event.keystroke.modifiers;
        let next = match event.keystroke.key.as_str() {
            "tab" if modifiers.shift && modifiers.number_of_modifiers() == 1 => false,
            "tab" | "down" if !modifiers.modified() => true,
            "up" if !modifiers.modified() => false,
            _ => return false,
        };
        if self.channel_dialog.page == Page::Twitch {
            let count = CHOICES.len();
            let step = if next { 1 } else { count - 1 };
            let choice = (self.channel_dialog.choice + step) % count;
            if choice != 0 {
                window.focus(own, cx);
            }
            self.pick_choice(choice, window, cx);
        }
        true
    }

    /// A channel input with the focused frame used by the C++ dialog.
    pub(super) fn channel_name_frame(
        &self,
        input: &Entity<TextInput>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let focused = input.read(cx).focus_handle.is_focused(window);
        self.input_frame(input.clone()).when(focused, |frame| {
            frame.shadow(super::settings::ring(px(1.0), 0x2a_82_da))
        })
    }

    /// The Twitch tab: a round button for each choice, and what the picked one is.
    fn twitch_choices(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let picked = self.channel_dialog.choice;
        let choices = CHOICES.iter().enumerate();
        let rows = choices.map(|(index, &(kind, name, about))| {
            let on = index == picked;
            let button = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(13.0))
                .rounded_full()
                .border_1()
                .border_color(rgb(0x26_26_26))
                .bg(rgb(0x33_33_33))
                .children(on.then(|| div().size(px(5.0)).rounded_full().bg(rgb(0xff_ff_ff))));
            let row = div()
                .id(("channel-choice", index))
                .debug_selector(move || format!("choice-{kind}"))
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .child(button)
                .child(name)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick_choice(index, window, cx);
                }));
            let name_box = (on && index == 0).then(|| {
                let name = self.channel_dialog.name.clone();
                let margin = if super::settings::UNIX_CONTROLS {
                    0.0
                } else {
                    1.0
                };
                self.channel_name_frame(&name, window, cx)
                    .flex_none()
                    .when(super::settings::UNIX_CONTROLS, |frame| frame.h(px(20.0)))
                    .m(px(margin))
            });
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(row)
                .children(on.then_some(about))
                .children(name_box)
        });
        let gap = if super::settings::UNIX_CONTROLS {
            9.0
        } else {
            6.0
        };
        div().flex().flex_col().gap(px(gap)).children(rows)
    }

    /// A button of a `QDialogButtonBox`, which has icons only on the Unix desktops.
    pub(super) fn dialog_button(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
    ) -> Stateful<Div> {
        let contents = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .when(super::settings::UNIX_CONTROLS, |contents| {
                contents.child(crate::icons::sharp_svg(icon, px(16.0)))
            })
            .child(label);
        self.settings_button(id, contents, true)
            .when(super::settings::UNIX_CONTROLS, |button| button.px(px(8.0)))
            // the buttons of a `QDialogButtonBox` are 80 by 26 on Windows
            .when(cfg!(windows), |button| {
                button.min_w(self.scaled(80.0)).py(self.scaled(3.0))
            })
    }

    pub(super) fn change_channel_body(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let line = self.color("tabs.dividerLine");
        let (tab_font, tab_size) = self.appearance.fonts.resolve(FontStyle::UiTabs, 1.0);
        let open = self.channel_dialog.page;
        let tabs = [
            ("Twitch", Some(Page::Twitch)),
            ("Kick", Some(Page::Kick)),
            ("DGG", Some(Page::Dgg)),
            ("Multi", Some(Page::Multi)),
        ];
        let tabs = tabs.map(|(label, page)| {
            let chosen = page == Some(open);
            let (edge, background) = if chosen {
                (
                    self.color("tabs.selected.line.regular"),
                    self.color("tabs.selected.backgrounds.regular"),
                )
            } else {
                (
                    self.color("tabs.regular.line.regular"),
                    self.color("tabs.regular.backgrounds.regular"),
                )
            };
            let text = match page {
                Some(_) if chosen => self.color("tabs.selected.text"),
                _ => self.color("tabs.regular.text"),
            };
            div()
                .id(label)
                .debug_selector(move || format!("service-{label}"))
                .px(px(7.5))
                // as the tabs of the main window: the open one is a little taller
                .h(px(if chosen { 28.0 } else { 26.0 }))
                .mb(px(if chosen { 0.0 } else { 1.0 }))
                // the words are centred in the tab and the room below it
                .pt(px(if chosen { 4.0 } else { 7.0 }))
                .flex()
                .items_center()
                .map(|tab| match chosen {
                    true => tab.border_t_2(),
                    false => tab.border_t_1(),
                })
                .border_color(edge)
                .bg(background)
                .text_color(text)
                .child(label)
                .when_some(page, |tab, page| {
                    tab.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.channel_dialog.page = page;
                            let choice = this.channel_dialog.choice;
                            if page == Page::Twitch && choice == 0 {
                                this.pick_choice(choice, window, cx);
                            } else if page == Page::Kick {
                                let focus = this.channel_dialog.kick.read(cx).focus_handle.clone();
                                window.focus(&focus, cx);
                            }
                            cx.notify();
                        },
                    ))
                })
        });
        let page = match open {
            Page::Twitch => self.twitch_choices(window, cx),
            Page::Kick => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child("Join a Kick channel's chat.")
                .child(self.channel_name_frame(&self.channel_dialog.kick, window, cx)),
            // a paragraph has the lines of the font, and starts a little higher than a choice
            Page::Dgg => div()
                .when(super::settings::UNIX_CONTROLS, |page| {
                    page.mt(px(-1.5)).line_height(px(14.0))
                })
                .child(about()),
            Page::Multi => self.multi_page(window, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0016_1616))
            .text_color(rgb(0xff_ff_ff))
            .text_size(px(12.0))
            .line_height(px(16.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(1.0))
                    .pl(px(2.0))
                    .font(tab_font)
                    .text_size(px(tab_size))
                    .border_b_2()
                    .border_color(line)
                    .children(tabs),
            )
            .child(div().px(px(9.0)).py(px(11.0)).child(page))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.0))
                    .p(px(11.0))
                    .child(
                        self.dialog_button("channel-ok", "OK", "buttons/dialog-ok.svg")
                            // Fusion tints the default button
                            .bg(linear_gradient(
                                180.0,
                                linear_color_stop(rgb(0x67_6c_73), 0.0),
                                linear_color_stop(rgb(0x57_5c_62), 1.0),
                            ))
                            .border_1()
                            .border_color(rgb(0x2a_82_da))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_channel(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.dialog_button("channel-cancel", "Cancel", "buttons/dialog-cancel.svg")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_names_become_channels_or_special_splits() {
        let split = twitch_split("#ForSen");
        assert_eq!(
            (split.kind.as_str(), split.channel.as_str()),
            ("twitch", "forsen")
        );
        let split = twitch_split("/mentions");
        assert_eq!(
            (split.kind.as_str(), split.channel.as_str()),
            ("mentions", "")
        );
    }
}
