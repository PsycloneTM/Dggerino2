// SPDX-License-Identifier: MIT
//! What the hotkeys do in the chat window.
//!
//! Ported from the action tables of `Window::addShortcuts`, `Split::addShortcuts` and
//! `SplitInput::addShortcuts`. An action that the application has nothing for leaves its key
//! alone.

use app_core::split_tree::Direction;
use chat_rules::{
    commands::Variables,
    hotkeys::{Hotkey, HotkeyCategory},
    keymap::Press,
};
use gpui::{Context, Keystroke, Window};

use super::{
    ChatWindow, Command, PanelKind, PopupKind,
    tabs::{TabChoice, Visibility},
};

/// `keystroke` as the keymap reads it.
pub(super) fn press(keystroke: &Keystroke) -> Press<'_> {
    let modifiers = keystroke.modifiers;
    Press {
        key: keystroke.key.as_str(),
        control: modifiers.control,
        shift: modifiers.shift,
        alt: modifiers.alt,
        platform: modifiers.platform,
    }
}

impl ChatWindow {
    fn bound(&self, category: HotkeyCategory, keystroke: &Keystroke) -> Vec<Hotkey> {
        self.rules
            .hotkeys()
            .pressed(category, press(keystroke), cfg!(target_os = "macos"))
            .cloned()
            .collect()
    }

    /// The input box's hotkeys. Returns whether `keystroke` was one.
    pub(super) fn input_hotkey(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.bound(HotkeyCategory::SplitInput, keystroke)
            .iter()
            .any(|hotkey| self.input_action(hotkey, window, cx))
    }

    /// The split's and the window's hotkeys, from whatever has the focus.
    pub(super) fn window_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // C++ renames in a dialog, so nothing else happens meanwhile.
        if self.renaming.is_some() || self.switcher.is_some() {
            return false;
        }
        self.bound(HotkeyCategory::Split, keystroke)
            .iter()
            .any(|hotkey| self.split_action(hotkey, cx))
            || self
                .bound(HotkeyCategory::Window, keystroke)
                .iter()
                .any(|hotkey| self.window_action(hotkey, window, cx))
    }

    fn input_action(
        &mut self,
        hotkey: &Hotkey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = hotkey.arguments.first().map(String::as_str);
        // As in C++, using the input box any other way ends a history search.
        if matches!(
            hotkey.action.as_str(),
            "sendMessage"
                | "previousMessage"
                | "nextMessage"
                | "clear"
                | "cursorToStart"
                | "cursorToEnd"
        ) {
            self.end_history_search(window, cx);
        }
        match hotkey.action.as_str() {
            "incremental-search-history" => {
                let second = hotkey.arguments.get(1).map(String::as_str);
                let backwards = second.is_some() && first == Some("backward");
                let looping = second == Some("loop");
                self.search_history(backwards, looping, window, cx);
            }
            "sendMessage" => self.send(first == Some("keepInput"), window, cx),
            "previousMessage" => self.recall(true, window, cx),
            "nextMessage" => self.recall(false, window, cx),
            "clear" => {
                self.cycle = None;
                self.input.update(cx, |input, cx| input.reset(window, cx));
            }
            "cursorToStart" | "cursorToEnd" => {
                let select = match first {
                    Some("withSelection") => true,
                    Some("withoutSelection") => false,
                    _ => return false,
                };
                let start = hotkey.action == "cursorToStart";
                self.input.update(cx, |input, cx| {
                    input.move_to_edge(start, select, window, cx);
                });
            }
            "openEmotesPopup" => self.open_list(PanelKind::Emotes, cx),
            _ => return false,
        }
        true
    }

    fn split_action(&mut self, hotkey: &Hotkey, cx: &mut Context<Self>) -> bool {
        let first = hotkey.arguments.first().map(String::as_str);
        match hotkey.action.as_str() {
            "delete" => self.close_split(cx),
            "focus" => {
                let direction = match first {
                    Some("left") => Direction::Left,
                    Some("right") => Direction::Right,
                    Some("up") => Direction::Above,
                    Some("down") => Direction::Below,
                    _ => return false,
                };
                self.focus_neighbour(direction, cx);
            }
            "scrollPage" => {
                let up = match first {
                    Some("up") => true,
                    Some("down") => false,
                    _ => return false,
                };
                self.view.update(cx, |view, cx| view.scroll_page(up, cx));
            }
            "scrollToTop" | "scrollToBottom" => {
                let top = hotkey.action == "scrollToTop";
                self.view.update(cx, |view, cx| view.scroll_to_end(top, cx));
            }
            "clearMessages" => self.view.update(cx, |view, cx| view.clear_messages(cx)),
            "reconnect" => self.request_reconnect(cx),
            "openViewerList" => self.open_list(PanelKind::Viewers, cx),
            "showSearch" => self.open_popup(PopupKind::Search, cx),
            "pickFilters" => self.open_filters(cx),
            "runCommand" => return self.run_command(first, cx),
            _ => return false,
        }
        true
    }

    fn window_action(
        &mut self,
        hotkey: &Hotkey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = hotkey.arguments.first().map(String::as_str);
        match hotkey.action.as_str() {
            "openSettings" => self.open_popup(PopupKind::Settings, cx),
            "newSplit" => self.add_split(window, cx),
            "openQuickSwitcher" => self.open_switcher(window, cx),
            "newTab" => self.add_tab(cx),
            "popup" => match first {
                Some("split") => self.popup_split(cx),
                Some("window") => {
                    if let Some(id) = self.tabs.selected() {
                        self.popup_tab(id, cx);
                    }
                }
                _ => return false,
            },
            "removeTab" => {
                if let Some(id) = self.tabs.selected() {
                    self.close_tab(id, cx);
                }
            }
            "reopenSplit" => self.reopen_split(cx),
            "openTab" => {
                let Some(choice) = first.and_then(TabChoice::parse) else {
                    return false;
                };
                self.open_shown_tab(choice, cx);
            }
            "setTabVisibility" => {
                let visibility = match first.unwrap_or("toggle") {
                    "on" => Visibility::All,
                    "off" => Visibility::Hidden,
                    "liveOnly" => Visibility::LiveOnly,
                    "toggle" if self.tabs_hidden => Visibility::All,
                    "toggle" => Visibility::Hidden,
                    _ => return false,
                };
                self.set_tab_visibility(visibility, window, cx);
            }
            "zoom" => {
                // `Settings::setClampedUiScale`
                let scale = match first {
                    Some("in") => self.appearance.scale + 0.1,
                    Some("out") => self.appearance.scale - 0.1,
                    Some("reset") => 1.0,
                    _ => return false,
                };
                self.set_zoom(scale.clamp(0.2, 10.0), cx);
            }
            _ => return false,
        }
        true
    }

    /// `runCommand`: the argument with its variables filled in, sent as if typed. The box
    /// keeps its text.
    fn run_command(&mut self, command: Option<&str>, cx: &mut Context<Self>) -> bool {
        let Some(command) = command else {
            return false;
        };
        let command = command.replace('\n', " ");
        let input = self.input.read(cx).content.clone();
        let account = self.accounts.current();
        let variables = Variables {
            channel: "destiny.gg",
            my_name: (!account.is_anonymous()).then(|| account.username()),
            input_text: Some(&input),
            ..Default::default()
        };
        let words: Vec<&str> = command.split(' ').collect();
        let message = self.commands().expand(&words, &command, &variables);
        // Fails only if the chat thread is gone.
        if !message.is_empty()
            && let Some(message) = self.execute(&message, cx)
        {
            let _ = self.typed.send(Command::Say(message));
        }
        true
    }
}
