// SPDX-License-Identifier: MIT
//! What moderators have in a split: the buttons before messages and the header's button that shows
//! them, the menu of the chat's modes, and the question some of its entries ask. Ports of
//! `SplitHeader::createChatModeMenu`, `SplitHeader::updateIcons` and `ModerationAction::getImage`.
//! Owner: WP-410.

use chat_images::{Image, ImagePtr};
use chat_layout::ModerationButton;
use chat_rules::moderation::{ModerationAction, ModerationActionType};
use chat_util::aliases::Url;
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, Entity, MouseButton, MouseDownEvent, Window, div,
    px, rgb,
};
use serde_json::Value;

use super::{
    ChatWindow, Page, Place, PopupKind, menus::MenuKind, panes::Pane, settings_input_style, twitch,
};
use crate::icons::sharp_svg;
use crate::input;
use crate::twitch::{Chat, ban_icon, delete_icon};

/// The table of the settings that holds the buttons.
pub(super) const ACTIONS: &str = "/moderation/actions";
/// The tab of the Moderation page with that table.
const ACTIONS_TAB: usize = 1;

/// The buttons as saved, ready to draw.
pub(super) fn buttons(saved: &[Value]) -> Vec<ModerationButton<ImagePtr>> {
    let actions = saved.iter();
    let actions = actions.filter_map(|row| serde_json::from_value(row.clone()).ok());
    let buttons = actions.map(|action: ModerationAction| ModerationButton {
        image: match (action.icon_url(), action.action_type()) {
            (Some(url), _) => Some(Image::from_url(&Url::from(url.as_str()), 1.0, None)),
            (None, ModerationActionType::Ban) => Some(ban_icon()),
            (None, ModerationActionType::Delete) => Some(delete_icon()),
            _ => None,
        },
        line1: action.line1().to_owned(),
        line2: action.line2().to_owned(),
        action: action.pattern().to_owned(),
    });
    buttons.collect()
}

/// A chat mode that can only be turned on with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TimedMode {
    Slow,
    Followers,
}

impl TimedMode {
    fn question(self) -> &'static str {
        match self {
            Self::Slow => "Seconds:",
            Self::Followers => "Time:",
        }
    }

    fn suggestion(self) -> &'static str {
        match self {
            Self::Slow => "10",
            Self::Followers => "15m",
        }
    }

    /// The command that turns it on. `None` if `answer` is no answer.
    fn command(self, answer: &str) -> Option<String> {
        let answer = answer.trim();
        match self {
            Self::Slow => {
                let seconds: u32 = answer.parse().ok()?;
                Some(format!("/slow {}", seconds.min(500)))
            }
            Self::Followers => Some(format!("/followers {answer}")),
        }
    }
}

/// The dialog that asks for the value of a [`TimedMode`] (`QInputDialog`).
pub(super) struct ModeQuestion {
    /// The mode, and the chat it is for.
    asked: Option<(TimedMode, Chat)>,
    input: Entity<input::TextInput>,
}

impl ModeQuestion {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        Self {
            asked: None,
            input: input::new("", "", "Answer", settings_input_style(), cx),
        }
    }

    pub(super) fn input(&self) -> Entity<input::TextInput> {
        self.input.clone()
    }

    /// What the box starts with.
    pub(super) fn texts(&self) -> Vec<(Entity<input::TextInput>, String)> {
        let asked = self.asked.as_ref();
        let text = asked.map_or("", |(mode, _)| mode.suggestion());
        vec![(self.input(), text.to_owned())]
    }
}

impl ChatWindow {
    /// Whether any moderation button is set up.
    fn has_moderation_buttons(&self) -> bool {
        crate::images::has_moderation_buttons()
    }

    /// Opens the settings where the moderation buttons are.
    fn open_moderation_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_page = Page::Moderation;
        self.settings_tab = ACTIONS_TAB;
        self.table_row = None;
        self.open_popup(PopupKind::Settings, cx);
    }

    /// The header's button that shows the moderation buttons. destiny.gg has none.
    pub(super) fn moderation_button(
        &self,
        pane: &Pane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Chat::Twitch(channel) = &pane.twitch.as_ref()?.chat else {
            return None;
        };
        let on = pane.moderation && self.has_moderation_buttons();
        if !on && !channel.has_mod_rights() {
            return None;
        }
        let icon = if on {
            self.themed_icon(
                "buttons/moderationEnabled-darkMode.svg",
                "buttons/moderationEnabled-lightMode.svg",
            )
        } else {
            self.themed_icon(
                "buttons/moderationDisabled-darkMode.svg",
                "buttons/moderationDisabled-lightMode.svg",
            )
        };
        let icon = div()
            .flex_none()
            .p(self.scaled(2.0))
            .child(sharp_svg(icon, self.scaled(18.0)));
        let settings = |button: MouseButton| {
            (
                button,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
                    // not the split's menu too
                    cx.stop_propagation();
                    this.open_moderation_settings(cx);
                }),
            )
        };
        let (right, on_right) = settings(MouseButton::Right);
        let (middle, on_middle) = settings(MouseButton::Middle);
        let button = self
            .header_button("header-moderation", icon, (3.0, 3.0), 4.0)
            .debug_selector(|| "header-moderation".to_owned())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.has_moderation_buttons() {
                    this.set_moderation_mode(None, cx);
                } else {
                    this.open_moderation_settings(cx);
                    this.set_moderation_mode(Some(true), cx);
                }
            }))
            .on_mouse_down(right, on_right)
            .on_mouse_down(middle, on_middle);
        Some(button.into_any_element())
    }

    /// The modes of a pane's chat in its header. Moderators change them in its menu.
    pub(super) fn room_modes(&self, pane: &Pane, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Chat::Twitch(channel) = &pane.twitch.as_ref()?.chat else {
            return None;
        };
        let moderates = channel.has_mod_rights();
        let text = twitch::room_mode_text(&channel.room_modes(), moderates);
        if text.is_empty() {
            return None;
        }
        let lines = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .children(text.lines().map(str::to_owned));
        if !moderates {
            return Some(lines.into_any_element());
        }
        let button = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let place = button.clone();
        Some(
            self.header_button("header-modes", lines, (3.0, 3.0), 4.0)
                .debug_selector(|| "header-modes".to_owned())
                .relative()
                .child(
                    gpui::canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_menu_under(MenuKind::RoomModes, button.get(), window, cx);
                }))
                .into_any_element(),
        )
    }

    /// Runs a command in the selected split, as if typed there.
    pub(super) fn run_line(&mut self, line: &str, cx: &mut Context<Self>) {
        if let Some(line) = self.execute(line, cx)
            && !line.is_empty()
        {
            self.say(line, None, cx);
        }
    }

    /// Asks for how long the mode is to be, then turns it on.
    pub(super) fn ask_mode(&mut self, mode: TimedMode, cx: &mut Context<Self>) {
        let Some(chat) = self.split_chat() else {
            return;
        };
        self.mode_question.asked = Some((mode, chat));
        self.close_popup(PopupKind::ModeQuestion, cx);
        self.open_popup(PopupKind::ModeQuestion, cx);
    }

    /// Turns the mode on with what is in the box.
    pub(super) fn confirm_mode(&mut self, cx: &mut Context<Self>) {
        let Some((mode, chat)) = self.mode_question.asked.take() else {
            return;
        };
        let answer = self.mode_question.input.read(cx).content.clone();
        if let Some(command) = mode.command(&answer) {
            // the split may show another chat by now
            self.acting_in = Some(Place::Twitch(chat));
            self.run_line(&command, cx);
            self.acting_in = None;
        }
    }

    pub(super) fn mode_question_body(&self, cx: &mut Context<Self>) -> Div {
        let asked = self.mode_question.asked.as_ref();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p(px(11.0))
            .pt(px(9.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .child(asked.map_or("", |(mode, _)| mode.question()))
            .child(self.input_box(&self.mode_question.input, cx))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        self.settings_button("mode-ok", "OK", true)
                            .border_1()
                            .border_color(rgb(0x2a_82_da))
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window: &mut Window, cx| {
                                    this.confirm_mode(cx);
                                    window.remove_window();
                                },
                            )),
                    )
                    .child(
                        self.settings_button("mode-cancel", "Cancel", true)
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_actions_become_buttons() {
        let saved = [
            json!({"pattern": "/ban {user.name}", "icon": ""}),
            json!({"pattern": "/timeout {user.name} 600", "icon": ""}),
            json!({"pattern": "/w someone hi", "icon": "https://example.com/a.png"}),
            json!("not one"),
        ];
        let buttons = buttons(&saved);
        assert_eq!(buttons.len(), 3);
        assert!(buttons[0].image.is_some() && buttons[1].image.is_none());
        assert_eq!((&*buttons[1].line1, &*buttons[1].line2), ("10", "m"));
        assert_eq!(buttons[1].action, "/timeout {user.name} 600");
        assert!(buttons[2].image.is_some());
    }

    #[test]
    fn answers_become_commands() {
        let command = |mode: TimedMode, answer| mode.command(answer);
        assert_eq!(command(TimedMode::Slow, " 30").as_deref(), Some("/slow 30"));
        assert_eq!(
            command(TimedMode::Slow, "900").as_deref(),
            Some("/slow 500")
        );
        assert_eq!(command(TimedMode::Slow, "soon"), None);
        assert_eq!(
            command(TimedMode::Followers, "15m").as_deref(),
            Some("/followers 15m")
        );
    }
}
