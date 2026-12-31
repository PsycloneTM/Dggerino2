// SPDX-License-Identifier: MIT
//! Scrolls, clicks and keys sent through GPUI to a whole chat window that is never online:
//! the interaction cases of `tests/src/NotebookTab.cpp` and `tests/src/SplitInput.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use app_core::{
    SettingsStore,
    window_layout::{LayoutNode, Node, SplitDescriptor},
};
use chat_model::flags::MessageFlags;
use gpui::{
    Bounds, Entity, Modifiers, MouseExitEvent, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point,
};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;

mod uploader;

struct Chat<'a> {
    window: Entity<ChatWindow>,
    asked: UnboundedReceiver<Command>,
    cx: &'a mut VisualTestContext,
}

/// SplitContainer draws its empty prompt with ChatMedium; UiTabs keeps its own size.
#[gpui::test]
fn an_empty_split_uses_the_chat_font_size(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, cx| {
        chat.tabs = tabs::book(vec![tabs::empty_tab()]);
        chat.appearance.fonts.size = 10;
        cx.notify();
    });
    chat.cx.run_until_parked();
    let small = chat.bounds("add-split-prompt");
    let tab = chat.bounds("tab-0");
    chat.window.update(chat.cx, |chat, cx| {
        chat.appearance.fonts.size = 20;
        cx.notify();
    });
    chat.cx.run_until_parked();
    let large = chat.bounds("add-split-prompt");
    assert!(large.size.width > small.size.width * 1.8);
    assert_eq!(chat.bounds("tab-0").size.height, tab.size.height);
}

/// Fixed-width headers must fit the actual UI font, including explicit two-line labels.
#[gpui::test]
fn table_headings_fit_without_clipping_their_labels(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    for (page, cell, label) in [
        (
            Page::Nicknames,
            "table-heading-isRegex",
            "table-heading-label-isRegex-0",
        ),
        (
            Page::Ignores,
            "table-heading-caseSensitive",
            "table-heading-label-caseSensitive-0",
        ),
        (
            Page::Commands,
            "table-heading-showInMsgContextMenu",
            "table-heading-label-showInMsgContextMenu-1",
        ),
    ] {
        chat.window.update(chat.cx, |chat, cx| {
            chat.settings_page = page;
            chat.open_popup(PopupKind::Settings, cx);
            cx.notify();
        });
        chat.cx.run_until_parked();
        let handle = chat.window.read_with(chat.cx, |chat, _| {
            chat.popups
                .iter()
                .find(|(kind, _)| *kind == PopupKind::Settings)
                .unwrap()
                .1
                .unwrap()
        });
        let popup = VisualTestContext::from_window(handle.into(), chat.cx).into_mut();
        popup.run_until_parked();
        let frame = popup.debug_bounds(cell).expect(cell);
        let text = popup.debug_bounds(label).expect(label);
        assert!(
            text.left() >= frame.left() && text.right() <= frame.right(),
            "{label}: {text:?} outside {frame:?}"
        );
        assert!(
            text.top() >= frame.top() && text.bottom() <= frame.bottom(),
            "{label}: {text:?} outside {frame:?}"
        );
    }
}

#[gpui::test]
fn general_navigation_keeps_readable_line_spacing(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, cx| {
        chat.settings_page = Page::General;
        chat.open_popup(PopupKind::Settings, cx);
    });
    chat.cx.run_until_parked();
    let handle = chat.window.read_with(chat.cx, |chat, _| {
        chat.popups
            .iter()
            .find(|(kind, _)| *kind == PopupKind::Settings)
            .unwrap()
            .1
            .unwrap()
    });
    let popup = VisualTestContext::from_window(handle.into(), chat.cx).into_mut();
    popup.run_until_parked();
    let first = popup.debug_bounds("settings-section-0").unwrap();
    let second = popup.debug_bounds("settings-section-1").unwrap();
    assert!(first.size.height >= px(18.0));
    assert!(second.top() >= first.bottom() + px(6.0));
    let previews = popup.debug_bounds("settings-section-5").unwrap();
    let beta = popup.debug_bounds("settings-section-6").unwrap();
    assert!(beta.top() >= previews.bottom() + px(30.0));
}

/// Keyboard focus must reach the controls and activate the same handlers as the mouse.
#[gpui::test]
fn settings_controls_can_be_reached_and_activated_by_keyboard(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, cx| {
        chat.settings_page = Page::General;
        chat.open_popup(PopupKind::Settings, cx);
    });
    chat.cx.run_until_parked();
    let handle = chat.window.read_with(chat.cx, |chat, _| {
        chat.popups
            .iter()
            .find(|(kind, _)| *kind == PopupKind::Settings)
            .unwrap()
            .1
            .unwrap()
    });
    let popup = VisualTestContext::from_window(handle.into(), chat.cx).into_mut();
    let search = chat.window.read_with(popup, |chat, cx| {
        chat.settings_search.read(cx).focus_handle.clone()
    });
    handle
        .update(popup, |_, window, cx| window.focus(&search, cx))
        .unwrap();
    popup.run_until_parked();
    popup.simulate_keystrokes("tab");
    popup.refresh().unwrap();
    popup.simulate_keystrokes("space");
    popup.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse_with_os("space", popup.read(|cx| cx.platform_info().os))
            .unwrap(),
    });
    popup.run_until_parked();
    assert_eq!(
        chat.window.read_with(popup, |chat, _| chat.dropdown),
        Some("Theme")
    );
    popup.simulate_keystrokes("down enter");
    popup.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse_with_os("enter", popup.read(|cx| cx.platform_info().os))
            .unwrap(),
    });
    popup.run_until_parked();
    assert_eq!(chat.window.read_with(popup, |chat, _| chat.dropdown), None);
    assert_eq!(
        chat.window
            .read_with(popup, |chat, _| chat.theme_name.clone()),
        "Black"
    );
    // A closed combo changes with arrows; Escape dismisses only its open list.
    popup.simulate_keystrokes("up space escape");
    popup.run_until_parked();
    assert_eq!(chat.window.read_with(popup, |chat, _| chat.dropdown), None);
    assert_eq!(
        chat.window
            .read_with(popup, |chat, _| chat.theme_name.clone()),
        "Dark"
    );
    popup.simulate_keystrokes("space");
    popup.simulate_keystrokes("tab");
    popup.run_until_parked();
    assert_eq!(chat.window.read_with(popup, |chat, _| chat.dropdown), None);
    let check = popup.debug_bounds("checkbox-tab-close").unwrap();
    let original = chat
        .window
        .read_with(popup, |chat, _| chat.appearance.tabs.close_button);
    popup.simulate_click(check.center(), Modifiers::default());
    popup.run_until_parked();
    assert_ne!(
        chat.window
            .read_with(popup, |chat, _| chat.appearance.tabs.close_button),
        original
    );
    popup.simulate_keystrokes("space");
    popup.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse_with_os("space", popup.read(|cx| cx.platform_info().os))
            .unwrap(),
    });
    popup.run_until_parked();
    assert_eq!(
        chat.window
            .read_with(popup, |chat, _| chat.appearance.tabs.close_button),
        original
    );
}

/// The window of a dialog that was just asked for.
fn dialog<'a>(chat: &mut Chat<'a>, kind: PopupKind) -> &'a mut VisualTestContext {
    chat.cx.run_until_parked();
    let handle = chat.window.read_with(chat.cx, |chat, _| {
        chat.popups
            .iter()
            .find(|(open, _)| *open == kind)
            .unwrap()
            .1
            .unwrap()
    });
    let popup = VisualTestContext::from_window(handle.into(), chat.cx).into_mut();
    popup.run_until_parked();
    popup.refresh().unwrap();
    popup
}

/// A key press and its release, which is what clicks a focused control.
fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    let keystroke = gpui::Keystroke::parse_with_os(key, cx.read(|cx| cx.platform_info().os));
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: keystroke.unwrap(),
    });
    cx.run_until_parked();
    cx.refresh().unwrap();
}

/// The colour swatches and the lists of "Pick Font" work without the mouse.
#[gpui::test]
fn pickers_can_be_used_by_keyboard(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, cx| {
        chat.open_color_dialog(super::dialogs::ColorTarget::Highlight, "#ff000000", cx);
    });
    let popup = dialog(&mut chat, PopupKind::ColorPicker);
    let first = popup.debug_bounds("default-color-0").unwrap();
    popup.simulate_click(first.center(), Modifiers::default());
    popup.run_until_parked();
    let clicked = chat.window.read_with(popup, |chat, _| chat.picked().0);
    press(popup, "tab");
    press(popup, "space");
    assert_ne!(
        chat.window.read_with(popup, |chat, _| chat.picked().0),
        clicked
    );
    popup.update(|window, _| window.remove_window());
    chat.window
        .update(chat.cx, |chat, cx| chat.open_font_dialog(cx));
    let popup = dialog(&mut chat, PopupKind::FontPicker);
    let sizes = popup.debug_bounds("font-sizes").unwrap();
    popup.simulate_click(sizes.center(), Modifiers::default());
    popup.run_until_parked();
    press(popup, "home");
    let smallest = chat.window.read_with(popup, |chat, _| chat.picked().1);
    press(popup, "down");
    assert!(chat.window.read_with(popup, |chat, _| chat.picked().1) > smallest);
    press(popup, "up");
    assert_eq!(
        chat.window.read_with(popup, |chat, _| chat.picked().1),
        smallest
    );
    // the box before the list is a spin box, which the arrows step too
    press(popup, "shift-tab");
    press(popup, "up");
    assert_eq!(
        chat.window.read_with(popup, |chat, _| chat.picked().1),
        smallest + 1
    );
}

/// As in Qt, Tab leaves a shortcut box instead of becoming the shortcut.
#[gpui::test]
fn tab_leaves_the_shortcut_box(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window
        .update(chat.cx, |chat, cx| chat.edit_hotkey(None, cx));
    let popup = dialog(&mut chat, PopupKind::Hotkey);
    let keys = popup.debug_bounds("hotkey-keys").unwrap();
    popup.simulate_click(keys.center(), Modifiers::default());
    popup.run_until_parked();
    let in_box = popup.update(|window, cx| window.focused(cx));
    press(popup, "tab");
    assert_ne!(popup.update(|window, cx| window.focused(cx)), in_box);
    press(popup, "shift-tab");
    assert_eq!(popup.update(|window, cx| window.focused(cx)), in_box);
}

/// Opens the window with two destiny.gg tabs, the first one open. Nothing is read or saved.
fn open<'a>(cx: &'a mut TestAppContext, hotkeys: serde_json::Value) -> Chat<'a> {
    let root = std::env::temp_dir().join("dggerino-ui-tests-never-written");
    let settings = SettingsStore::empty(&root.join("Settings").join("settings.json"));
    settings.set_value("/sound/backend", json!("Null")).unwrap();
    settings.set_value("/hotkeys", hotkeys).unwrap();
    let saved = Saved {
        settings,
        file: None,
        themes: root.join("Themes"),
        channels: Vec::new(),
        activate: None,
    };
    cx.update(|cx| {
        input::bind(cx);
        open_chat(Some(saved), None, cx);
    });
    cx.run_until_parked();
    let handle = cx.windows()[0].downcast::<ChatWindow>().unwrap();
    let window = handle.root(cx).unwrap();
    let cx = VisualTestContext::from_window(handle.into(), cx).into_mut();
    let (typed, asked) = unbounded_channel();
    window.update(cx, |chat, cx| {
        chat.typed = typed;
        // the same on every system; `the_buttons_are_in_the_tab_row` has the other one
        chat.own_bar = true;
        let tab = |title: &str, selected| app_core::window_layout::TabDescriptor {
            custom_title: Some(title.to_owned()),
            selected,
            root: Some(LayoutNode {
                flex_h: 1.0,
                flex_v: 1.0,
                node: Node::Split(SplitDescriptor {
                    kind: "dgg".to_owned(),
                    ..SplitDescriptor::default()
                }),
            }),
            ..tabs::empty_tab()
        };
        chat.tabs = tabs::book(vec![tab("first", true), tab("second", false)]);
        chat.chat_shown = true;
        cx.notify();
    });
    cx.run_until_parked();
    Chat { window, asked, cx }
}

impl Chat<'_> {
    fn has_tooltip(&mut self) -> bool {
        self.window
            .read_with(self.cx, |chat, cx| chat.view.read(cx).has_tooltip())
    }

    fn selected_tab(&mut self) -> usize {
        self.window.read_with(self.cx, |chat, _| {
            let selected = chat.tabs.selected();
            let tabs = chat.tabs.tabs();
            tabs.iter()
                .position(|tab| Some(tab.id) == selected)
                .unwrap()
        })
    }

    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx.debug_bounds(selector).expect(selector)
    }

    /// The strip's right end, past the last tab and the add button.
    fn strip_background(&mut self) -> Point<Pixels> {
        let strip = self.bounds("tab-strip");
        let place = point(strip.right() - px(5.0), strip.center().y);
        assert!(strip.contains(&place));
        for tab in ["tab-0", "tab-1"] {
            assert!(!self.bounds(tab).contains(&place));
        }
        place
    }

    fn scroll(&mut self, position: Point<Pixels>, delta: ScrollDelta) {
        self.cx.simulate_event(ScrollEvent {
            position,
            delta,
            ..Default::default()
        });
    }

    fn text(&mut self) -> String {
        self.window
            .read_with(self.cx, |chat, cx| chat.input.read(cx).content.to_string())
    }

    /// Puts `text` in the box in one edit, as `insertText` does.
    fn insert(&mut self, text: &str) {
        let window = self.window.clone();
        self.cx.update(|gpui_window, cx| {
            let input = window.read(cx).input.clone();
            input.update(cx, |input, cx| {
                let end = input.content.len();
                input.replace(end..end, text, gpui_window, cx);
            });
        });
        self.cx.run_until_parked();
    }

    fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    /// Presses a hotkey with `Ctrl`, which means Cmd on macOS, as in Qt.
    fn press_ctrl(&mut self, key: &str) {
        let ctrl = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        self.press(&format!("{ctrl}-{key}"));
    }

    fn update(&mut self, update: Update) {
        let window = self.window.clone();
        self.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| chat.apply(update, gpui_window, cx));
        });
        self.cx.run_until_parked();
    }

    /// Types `text`, and answers the popup's question with `names`.
    fn popup(&mut self, text: &str, kind: NameKind, names: &[&str]) {
        self.insert(text);
        assert!(
            self.requests()
                .iter()
                .any(|asked| matches!(asked, Command::Names(asked) if *asked == kind))
        );
        let names = names
            .iter()
            .map(|name| Name::user((*name).to_owned()))
            .collect();
        self.update(Update::Names(kind, names));
    }

    fn requests(&mut self) -> Vec<Command> {
        std::iter::from_fn(|| self.asked.try_recv().ok()).collect()
    }

    fn sent(&mut self) -> Vec<String> {
        self.requests()
            .into_iter()
            .filter_map(|command| match command {
                Command::Say(line) => Some(line),
                _ => None,
            })
            .collect()
    }
}

fn notch_down() -> ScrollDelta {
    ScrollDelta::Lines(point(0.0, -1.0))
}

fn half_notch_down() -> ScrollDelta {
    ScrollDelta::Pixels(point(px(0.0), px(-60.0)))
}

#[gpui::test]
fn scroll_on_tab(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    assert_eq!(chat.selected_tab(), 0);
    let tab = chat.bounds("tab-0").center();
    chat.scroll(tab, notch_down());
    assert_eq!(chat.selected_tab(), 1);
}

#[gpui::test]
fn scroll_on_tab_strip_background(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let background = chat.strip_background();
    chat.scroll(background, notch_down());
    assert_eq!(chat.selected_tab(), 1);
}

#[gpui::test]
fn scroll_over_page_does_not_change_tab(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let page = chat.bounds("page").center();
    chat.scroll(page, notch_down());
    assert_eq!(chat.selected_tab(), 0);
}

#[gpui::test]
fn small_deltas_accumulate_across_tab_strip(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let tab = chat.bounds("tab-0").center();
    chat.scroll(tab, half_notch_down());
    assert_eq!(chat.selected_tab(), 0);
    let background = chat.strip_background();
    chat.scroll(background, half_notch_down());
    assert_eq!(chat.selected_tab(), 1);
}

#[gpui::test]
fn set_whisper_target(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    chat.insert("please stop whispering me");
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        let input = window.read(cx).input.clone();
        let text = input::whisper_text(&input.read(cx).content, "forsen");
        input.update(cx, |input, cx| input.set_text(&text, gpui_window, cx));
    });
    assert_eq!(chat.text(), "/w forsen please stop whispering me");
    chat.press(undo);
    assert_eq!(chat.text(), "please stop whispering me");
    chat.press(undo);
    assert_eq!(chat.text(), "");
}

/// The emote, username and Tab completion undo cases. destiny.gg names lose their `@`.
#[gpui::test]
fn completion_preserves_undo_history(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    for (typed, kind, name, completed) in [
        (
            "don't ping him :paja",
            NameKind::Emote,
            "pajaGIGA",
            "don't ping him pajaGIGA ",
        ),
        (
            "boring game @fors",
            NameKind::User,
            "forsen",
            "boring game forsen ",
        ),
    ] {
        chat.popup(typed, kind, &[name]);
        chat.press("enter");
        assert_eq!(chat.text(), completed);
        chat.press(undo);
        assert_eq!(chat.text(), typed);
        chat.press(undo);
        assert_eq!(chat.text(), "");
    }

    chat.insert("UR DONE BA");
    chat.press("tab");
    let asked = chat
        .requests()
        .into_iter()
        .find_map(|command| match command {
            Command::Complete { text, cursor } => Some((text, cursor)),
            _ => None,
        });
    let (text, cursor) = asked.expect("Tab asks for names");
    chat.update(Update::Completion {
        text,
        cursor,
        emotes: vec!["BAND".to_owned()],
        nicks: Vec::new(),
    });
    assert_eq!(chat.text(), "UR DONE BAND ");
    chat.press(undo);
    assert_eq!(chat.text(), "UR DONE BA");
    chat.press(undo);
    assert_eq!(chat.text(), "");
}

#[gpui::test]
fn empty_popup_does_not_block_send_shortcut(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.popup("@nothing", NameKind::User, &["pajlada"]);
    chat.press("enter");
    assert_eq!(chat.sent(), ["@nothing"]);
    assert_eq!(chat.text(), "");

    chat.popup("@paj", NameKind::User, &["pajlada"]);
    chat.press("enter");
    assert!(chat.sent().is_empty());
    assert_eq!(chat.text(), "pajlada ");
}

#[gpui::test]
fn custom_send_shortcut_works_with_empty_popup(cx: &mut TestAppContext) {
    let hotkeys = json!({"send message": {
        "category": "splitInput", "keySequence": "F6", "action": "sendMessage", "arguments": []
    }});
    let mut chat = open(cx, hotkeys);
    chat.insert("hello");
    chat.press("f6");
    assert_eq!(chat.sent(), ["hello"]);
    assert_eq!(chat.text(), "");

    chat.popup("@zznothingmatches", NameKind::User, &["pajlada"]);
    chat.press("f6");
    assert_eq!(chat.sent(), ["@zznothingmatches"]);
    assert_eq!(chat.text(), "");
}

#[gpui::test]
fn popup_selection_cycles_with_tab(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    for accept in ["tab", "enter"] {
        chat.popup(
            "@zzpopup",
            NameKind::User,
            &["zzpopupfirst", "zzpopupsecond"],
        );
        chat.press("down");
        chat.press(accept);
        assert_eq!(chat.text(), "zzpopupsecond ");
        chat.press("tab");
        assert_eq!(chat.text(), "zzpopupfirst ");
        chat.press("tab");
        assert_eq!(chat.text(), "zzpopupsecond ");
        chat.press("shift-tab");
        assert_eq!(chat.text(), "zzpopupfirst ");
        chat.press("enter");
        assert_eq!(chat.sent(), ["zzpopupfirst "]);
    }
}

#[gpui::test]
fn one_character_selection_cycles_after_click(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.popup(":⚽", NameKind::Emote, &["⚽", "⚽more"]);
    let row = chat.bounds("name-0").center();
    chat.cx.simulate_click(row, Modifiers::default());
    assert_eq!(chat.text(), "⚽ ");
    chat.press("tab");
    assert_eq!(chat.text(), "⚽more ");
}

#[gpui::test]
fn completion_after_newline_keeps_previous_line(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let names = ["zzpopupfirst", "zzpopupsecond"];
    chat.popup("previous\n@zzpopup", NameKind::User, &names);
    chat.press("tab");
    assert_eq!(chat.text(), "previous\nzzpopupfirst ");
    chat.press("tab");
    assert_eq!(chat.text(), "previous\nzzpopupsecond ");
}

#[gpui::test]
fn duplicate_emote_names_cycle_once(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.popup(
        ":zzdup",
        NameKind::Emote,
        &["zzdupone", "zzdupone", "zzduptwo"],
    );
    chat.press("down");
    chat.press("tab");
    assert_eq!(chat.text(), "zzdupone ");
    chat.press("tab");
    assert_eq!(chat.text(), "zzduptwo ");
}

/// `EscapeClosesCompletionWithoutCancellingReply`, without the reply.
#[gpui::test]
fn escape_closes_the_popup_and_keeps_the_text(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.popup(":fors", NameKind::Emote, &["forsenE"]);
    assert!(chat.cx.debug_bounds("name-0").is_some());
    chat.press("escape");
    assert!(chat.cx.debug_bounds("name-0").is_none());
    assert_eq!(chat.text(), ":fors");
}

/// `Button::showMenu`: the menu drops from the dots, so a second click is not on its first item.
#[gpui::test]
fn the_split_menu_opens_under_its_button(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let button = chat.bounds("header-menu");
    chat.cx
        .simulate_click(button.center(), Modifiers::default());
    let (left, top) = chat.window.read_with(chat.cx, |chat, _| {
        let Some(chrome::Menu::List { left, top, .. }) = chat.menu else {
            panic!("the menu is open");
        };
        (left, top + chat.bar_height())
    });
    assert_eq!(top, button.bottom());
    assert_eq!(left + px(253.0), button.right());
}

#[gpui::test]
fn embed_rows_have_the_height_of_qts(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    let embed = |id: &str| dgg::DggLiveEmbed {
        platform: "kick".to_owned(),
        id: id.to_owned(),
        live: true,
        ..Default::default()
    };
    chat.window.update(chat.cx, |chat, cx| {
        chat.embeds = Some(vec![embed("one"), embed("two")]);
        chat.open_popup(PopupKind::Embeds, cx);
    });
    chat.cx.run_until_parked();
    let popup = chat.cx.windows().pop().unwrap();
    let popup = VisualTestContext::from_window(popup, chat.cx).into_mut();
    popup.run_until_parked();
    let first = popup.debug_bounds("embed-0").unwrap();
    let second = popup.debug_bounds("embed-1").unwrap();
    assert_eq!(first.size.height, px(30.0));
    assert_eq!(second.top(), first.bottom());
}

/// The captured C++ card of a user without a subscription or a bio is 418 by 492.
#[gpui::test]
fn the_user_card_is_as_high_as_the_cpp_one(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window
        .update(chat.cx, |chat, cx| chat.open_user_card("Fshi", cx));
    chat.cx.run_until_parked();
    let user = dgg::DggUser {
        id: 216_937,
        nick: "Fshi".to_owned(),
        created: Some(1_748_433_600),
        watching_platform: "kick".to_owned(),
        watching_id: "dggjams".to_owned(),
        ..Default::default()
    };
    chat.update(Update::UserProfile {
        nick: "Fshi".to_owned(),
        profile: Ok(Box::new(dgg::DggProfile {
            user,
            ..Default::default()
        })),
        photo: None,
    });
    let popup = chat.cx.windows().pop().unwrap();
    let popup = VisualTestContext::from_window(popup, chat.cx).into_mut();
    popup.run_until_parked();
    // the test window's `viewport_size` doesn't follow `resize`
    let size = popup.update(|window, _| window.bounds().size);
    assert_eq!((size.width, size.height), (px(418.0), px(492.0)));
}

/// `ChannelView::updateScrollbar`: messages that fit have no scrollbar beside them.
#[gpui::test]
fn the_scrollbar_waits_for_more_messages_than_fit(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let shown = |chat: &mut Chat| {
        chat.window
            .read_with(chat.cx, |chat, cx| chat.view.read(cx).shows_scrollbar())
    };
    chat.update(Update::Add(Arc::new(Messages.system_message("one"))));
    assert!(!shown(&mut chat));
    for _ in 0..200 {
        chat.update(Update::Add(Arc::new(Messages.system_message("more"))));
    }
    assert!(shown(&mut chat));
}

/// `ChannelView::mouseMoveEvent`: the tooltip is there at once and goes with the pointer. That
/// of a link is about its page, and isn't shown.
#[gpui::test]
fn hovering_shows_a_tooltip_at_once_but_not_for_links(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let page = chat.bounds("page");
    let hovered = |chat: &mut Chat, link: bool| {
        let mut message = Messages.system_message("wwwwwwwwwwwwwwwwwwww");
        message.elements[0].set_tooltip("about it");
        if link {
            message.elements[0].set_link(chat_model::link::Link::new(
                chat_model::link::LinkType::Url,
                "https://example.com",
            ));
        }
        chat.window.update(chat.cx, |chat, cx| {
            chat.view.update(cx, |view, cx| view.clear_messages(cx));
        });
        chat.update(Update::Add(Arc::new(message)));
        let mut found = false;
        let mut y = page.top();
        while y < page.bottom() {
            let at = point(page.left() + px(60.0), y);
            chat.cx.simulate_mouse_move(at, None, Modifiers::default());
            if chat.has_tooltip() {
                found = true;
                // straight out of the window, without a move over something else
                chat.cx.simulate_event(MouseExitEvent::default());
                assert!(!chat.has_tooltip());
                chat.cx.simulate_mouse_move(at, None, Modifiers::default());
                assert!(chat.has_tooltip());
            }
            y += px(6.0);
        }
        // leaving it hides the tooltip
        chat.cx
            .simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::default());
        assert!(!chat.has_tooltip());
        found
    };
    assert!(hovered(&mut chat, false));
    assert!(!hovered(&mut chat, true));
}

/// All tabs of `LoginDialog` open; Enter checks a key only on the tab that has one.
#[gpui::test]
fn every_login_tab_opens(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    chat.window
        .update(chat.cx, |chat, cx| chat.open_popup(PopupKind::Login, cx));
    chat.cx.run_until_parked();
    let popup = chat.cx.windows().pop().unwrap();
    let popup = VisualTestContext::from_window(popup, chat.cx).into_mut();
    popup.run_until_parked();
    let key = chat
        .window
        .read_with(popup, |chat, _| chat.login.key_input());
    popup.update(|window, cx| {
        key.update(cx, |key, cx| {
            key.set_text("not a real key, it has spaces", window, cx)
        });
    });
    let selectors = ["login-Basic", "login-Advanced", "login-Kick", "login-Dgg"];
    for selector in selectors {
        let tab = popup.debug_bounds(selector).unwrap();
        popup.simulate_click(tab.center(), Modifiers::default());
        // the open tab is higher than the others
        for other in selectors {
            let height = popup.debug_bounds(other).unwrap().size.height;
            assert_eq!(height > px(27.0), other == selector, "{other}");
        }
        chat.window.update(popup, |chat, cx| chat.verify_login(cx));
        let answered = chat
            .window
            .read_with(popup, |chat, _| chat.login.has_status());
        assert_eq!(answered, selector == "login-Dgg");
    }
}

/// `WindowManager::showAccountSelectPopup`: below the name, a little to its left, with pages
/// for the sites once there is an account.
#[gpui::test]
fn the_account_menu_opens_below_the_name(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    // drawn in the window, where it can be looked at
    chat.window
        .update(chat.cx, |chat, _| chat.menu_native_ok = false);
    let name = chat.bounds("user");
    chat.cx.simulate_click(name.center(), Modifiers::default());
    let line = chat.bounds("account  - anonymous - ");
    let manage = chat.bounds("manage-accounts");
    assert!(chat.cx.debug_bounds("accounts-Dgg").is_none());
    // inside the border and the margin of the window
    // Drawn in the window it stays inside it; fonts decide how far right the name is.
    let room = chat.cx.update(|window, _| window.viewport_size());
    let left = (name.left() + px(4.0 - 30.0)).min(room.width - px(200.0));
    assert_eq!(line.left() - px(12.0), left);
    let bar = chat.window.read_with(chat.cx, |chat, _| chat.bar_height());
    assert_eq!(manage.bottom() + px(12.0), bar + px(200.0));

    chat.window.update(chat.cx, |chat, cx| {
        let data = dgg::DggAccountData {
            username: "Someone".to_owned(),
            user_id: 1,
            login_key: "k".into(),
        };
        chat.accounts.add_and_activate(&data);
        cx.notify();
    });
    chat.cx.run_until_parked();
    assert!(chat.cx.debug_bounds("account Someone").is_none());
    assert!(chat.cx.debug_bounds("account  - anonymous - ").is_some());
    let dgg = chat.bounds("accounts-Dgg");
    chat.cx.simulate_click(dgg.center(), Modifiers::default());
    assert!(chat.cx.debug_bounds("account Someone").is_some());
}

/// `BasicLoginWidget` and `AccountSwitchWidget`.
#[gpui::test]
fn pasted_login_info_logs_in_to_twitch(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window
        .update(chat.cx, |chat, cx| chat.open_popup(PopupKind::Login, cx));
    chat.cx.run_until_parked();
    let handle = chat.cx.windows().pop().unwrap();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    let info = "username=tester;user_id=12;client_id=client;oauth_token=synthetic;";
    popup.run_until_parked();
    popup.write_to_clipboard(ClipboardItem::new_string(info.to_owned()));
    let paste = popup.debug_bounds("twitch-paste").unwrap();
    popup.simulate_click(paste.center(), Modifiers::default());
    popup.run_until_parked();
    let left = popup.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(left.as_deref().unwrap_or_default(), "");
    let names = |chat: &mut Chat<'_>| {
        chat.window.read_with(chat.cx, |chat, _| {
            (chat.shown_name(), chat.twitch_accounts())
        })
    };
    let accounts = vec!["tester".to_owned()];
    assert_eq!(names(&mut chat), ("tester".to_owned(), accounts.clone()));

    chat.window
        .update(chat.cx, |chat, _| chat.menu_native_ok = false);
    let name = chat.bounds("user");
    chat.cx.simulate_click(name.center(), Modifiers::default());
    let nobody = chat.bounds("account  - anonymous - ");
    chat.cx
        .simulate_click(nobody.center(), Modifiers::default());
    assert_eq!(names(&mut chat), ("anonymous".to_owned(), accounts));
}

/// `SplitNotebook::addCustomButtons`: the icon shows even if the button is hidden, until another
/// login is in use. The window's own title bar has only the name, which can't be hidden.
#[gpui::test]
fn an_expired_twitch_login_shows_at_the_account(cx: &mut TestAppContext) {
    expired_login_shows(cx, false);
}

#[gpui::test]
fn an_expired_twitch_login_leaves_the_own_title_bar_alone(cx: &mut TestAppContext) {
    expired_login_shows(cx, true);
}

fn expired_login_shows(cx: &mut TestAppContext, own_bar: bool) {
    let mut chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, _| {
        chat.own_bar = own_bar;
        chat.appearance.hide_user_button = true;
    });
    let account = |token: &str| twitch_chat::accounts::TwitchAccount {
        username: "tester".to_owned(),
        user_id: "12".to_owned(),
        client_id: "client".to_owned(),
        oauth_token: token.to_owned(),
    };
    let log_in = |chat: &mut Chat<'_>, token| {
        chat.window.update(chat.cx, |chat, cx| {
            chat.change_twitch_accounts(cx, |accounts| {
                accounts.add(account(token));
                accounts.set_current("tester");
            });
            cx.notify();
        });
        chat.cx.run_until_parked();
    };
    let shown = |chat: &mut Chat<'_>| {
        let mut is_shown = |name| chat.cx.debug_bounds(name).is_some();
        (is_shown("user"), is_shown("login-expired"))
    };
    let normal = (own_bar, false);
    log_in(&mut chat, "old");
    assert_eq!(shown(&mut chat), normal);

    let window = chat.window.clone();
    let expire = |chat: &mut Chat<'_>, token| {
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                let update = crate::twitch::TwitchUpdate::LoginExpired(account(token));
                chat.apply_twitch(update, gpui_window, cx);
            });
        });
        chat.cx.run_until_parked();
    };
    expire(&mut chat, "old");
    assert_eq!(shown(&mut chat), (true, !own_bar));
    log_in(&mut chat, "new");
    assert_eq!(shown(&mut chat), normal);
    // A late answer about the login before changes nothing.
    expire(&mut chat, "old");
    assert_eq!(shown(&mut chat), normal);
}

/// `SplitNotebook::addCustomButtons`: without a title bar of its own the window starts with the
/// tab row, and the settings and the account are its first buttons.
#[gpui::test]
fn the_buttons_are_in_the_tab_row(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, cx| {
        chat.own_bar = false;
        chat.menu_native_ok = false;
        cx.notify();
    });
    chat.cx.run_until_parked();
    let bounds = |left: f32| Bounds::new(point(px(left), px(0.0)), gpui::size(px(28.0), px(27.0)));
    assert_eq!(chat.bounds("tab-strip").top(), px(0.0));
    assert_eq!(chat.bounds("settings"), bounds(2.0));
    assert_eq!(chat.bounds("user"), bounds(30.0));
    assert_eq!(chat.bounds("tab-0").left(), px(58.0));
    assert!(chat.cx.debug_bounds("streamer-mode").is_none());

    // the account's menu opens below its button
    let user = chat.bounds("user");
    chat.cx.simulate_click(user.center(), Modifiers::default());
    let manage = chat.bounds("manage-accounts");
    assert_eq!(manage.bottom() + px(12.0), px(26.0 + 200.0));
    chat.window.update(chat.cx, |chat, cx| {
        chat.menu = None;
        chat.streaming = true;
        cx.notify();
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.bounds("streamer-mode"), bounds(58.0));
    let streamer = chat.bounds("streamer-mode");
    // twice: with the settings closed, and with them open
    for _ in 0..2 {
        chat.cx
            .simulate_click(streamer.center(), Modifiers::default());
        chat.cx.run_until_parked();
        let searched = chat.window.update(chat.cx, |chat, _| {
            chat.settings_wanted.is_none() && chat.settings_query == "Streamer Mode"
        });
        assert!(searched);
    }

    // the buttons stay when the tabs are hidden, and can be hidden themselves
    chat.window.update(chat.cx, |chat, cx| {
        chat.tabs_hidden = true;
        chat.appearance.hide_user_button = true;
        cx.notify();
    });
    chat.cx.run_until_parked();
    assert!(chat.cx.debug_bounds("tab-0").is_none());
    assert!(chat.cx.debug_bounds("user").is_none());
    assert_eq!(chat.bounds("settings"), bounds(2.0));

    // beside the page they are above the column of tabs
    chat.window.update(chat.cx, |chat, cx| {
        chat.tabs_hidden = false;
        chat.streaming = false;
        chat.appearance.tabs.position = crate::appearance::TabPosition::Left;
        cx.notify();
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.bounds("settings"), bounds(2.0));
    assert_eq!(chat.bounds("tab-0").top(), px(31.0));
}

/// `InputCompletionPopup`: 300 by 150 above the middle of the input, showing four names; the
/// wheel scrolls without moving the selection.
#[gpui::test]
fn the_name_list_has_the_cpp_popups_size(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let names = ["zza", "zzb", "zzc", "zzd", "zze", "zzf", "zzg", "zzh"];
    chat.popup("@zz", NameKind::User, &names);
    let list = chat.bounds("names");
    let page = chat.bounds("page");
    assert_eq!(list.size, gpui::size(px(300.0), px(150.0)));
    assert!((list.center().x - page.center().x).abs() <= px(1.0));
    let first = chat.bounds("name-0");
    assert_eq!(first.size, gpui::size(px(264.0), px(32.0)));
    assert!(chat.cx.debug_bounds("name-3").is_some());
    assert!(chat.cx.debug_bounds("name-4").is_none());
    chat.scroll(first.center(), notch_down());
    assert!(chat.cx.debug_bounds("name-0").is_none());
    chat.press("tab");
    assert_eq!(chat.text(), "zza ");
}

/// `showGlobalSearch` and `goToMessage`: a message found in another tab's split is gone to.
#[gpui::test]
fn global_search_finds_and_goes_to_a_message_of_another_tab(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    // a split is made when its tab is first opened
    let window = chat.window.clone();
    for tab in [1, 0] {
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                chat.open_shown_tab(tabs::TabChoice::At(tab), cx);
                chat.sync_panes(gpui_window, cx);
            });
        });
        chat.cx.run_until_parked();
    }
    chat.update(Update::Add(Arc::new(Messages.system_message("needle"))));
    let found = chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            // only the second tab keeps it
            let first = chat.view.clone();
            first.update(cx, |view, cx| view.clear_messages(cx));
            chat.open_search(false, cx);
            let alone = chat.search_view.read(cx).messages().count();
            chat.open_search(true, cx);
            chat.fill_search(cx);
            let key = chat
                .search_view
                .read(cx)
                .messages()
                .find(|message| message.message_text == "needle")
                .map(crate::channel_view::message_key);
            if let Some(key) = key {
                chat.go_to_message(key, gpui_window, cx);
            }
            (alone, key.is_some())
        })
    });
    chat.cx.run_until_parked();
    assert_eq!(found, (0, true));
    assert_eq!(chat.selected_tab(), 1);
}

/// `moveTab` and `selectTabHistoryBack` of the window's hotkeys.
#[gpui::test]
fn hotkeys_move_tabs_and_go_back_through_them(cx: &mut TestAppContext) {
    let bind = |keys: &str, action: &str, arguments: &[&str]| json!({ "category": "window", "keySequence": keys, "action": action, "arguments": arguments });
    let mut chat = open(
        cx,
        json!({
            "move": bind("Ctrl+M", "moveTab", &["next"]),
            "second": bind("Ctrl+J", "openTab", &["0"]),
            "back": bind("Ctrl+B", "selectTabHistoryBack", &[]),
        }),
    );
    let titles = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, _| {
            let tabs = chat.tabs.tabs().iter();
            tabs.filter_map(|tab| tab.content.custom_title.clone())
                .collect::<Vec<_>>()
        })
    };
    // `Ctrl` in a saved hotkey means Cmd on macOS, as in Qt
    let [move_tab, second, back] = if cfg!(target_os = "macos") {
        ["cmd-m", "cmd-j", "cmd-b"]
    } else {
        ["ctrl-m", "ctrl-j", "ctrl-b"]
    };
    chat.press(move_tab);
    assert_eq!(titles(&mut chat), ["second", "first"]);
    assert_eq!(chat.selected_tab(), 1);
    // past the end, it stays
    chat.press(move_tab);
    assert_eq!(titles(&mut chat), ["second", "first"]);
    chat.press(second);
    assert_eq!(chat.selected_tab(), 0);
    chat.press(back);
    assert_eq!(chat.selected_tab(), 1);
}

/// `DggChatServer::getOrCreate` and `DggChannel`'s `aboutToClose`: connected from the first split
/// with the chat to the last one, in any window.
#[gpui::test]
fn the_chat_is_connected_only_while_a_split_shows_it(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let shown = |chat: &mut Chat| {
        chat.requests()
            .into_iter()
            .filter_map(|command| match command {
                Command::ChatShown(shown) => Some(shown),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let window = chat.window.clone();
    window.update(chat.cx, |chat, cx| chat.close_split(cx));
    assert!(shown(&mut chat).is_empty(), "the other tab shows it");
    window.update(chat.cx, |chat, cx| {
        let last = chat.tabs.tabs()[1].id;
        chat.close_tab(last, cx);
    });
    assert_eq!(shown(&mut chat), [false]);

    window.update(chat.cx, |chat, cx| chat.add_tab(cx));
    assert!(shown(&mut chat).is_empty(), "an empty tab needs no chat");
    window.update(chat.cx, |chat, cx| chat.reopen_split(cx));
    assert_eq!(shown(&mut chat), [true]);

    window.update(chat.cx, |chat, cx| chat.popup_split(cx));
    chat.cx.run_until_parked();
    window.update(chat.cx, |chat, cx| {
        chat.in_window(surfaces::MAIN, |chat| chat.close_split(cx));
    });
    assert!(shown(&mut chat).is_empty(), "the popup still shows it");
    window.update(chat.cx, |chat, cx| {
        let popup = chat
            .window_ids()
            .into_iter()
            .find(|&id| id != surfaces::MAIN);
        chat.popup_closed(popup.unwrap(), gpui::size(px(300.0), px(500.0)), cx);
    });
    assert_eq!(shown(&mut chat), [false]);
}

/// A split opened after the last one was closed starts empty.
#[gpui::test]
fn closing_the_chat_forgets_it(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let line = Arc::new(Messages.system_message("before"));
    chat.update(Update::Add(line));
    chat.update(Update::Connection(Connection::Connected));
    chat.update(Update::Stream(DggStreamInfo {
        is_live: true,
        ..DggStreamInfo::default()
    }));
    chat.update(Update::ChatClosed);
    chat.window.read_with(chat.cx, |chat, _| {
        assert!(chat.backlog.is_empty());
        assert_eq!(chat.connection, Connection::Connecting);
        assert!(!chat.stream.is_live);
    });
}

/// SpellChecker and SplitInput use the same dictionary for markup and corrections.
#[gpui::test]
fn spelling_marks_a_typo_and_the_menu_corrects_it(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let dir = std::env::temp_dir().join(format!("dggerino-spell-ui-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("test.aff"), "SET UTF-8\n").unwrap();
    std::fs::write(dir.join("test.dic"), "2\ncat\ndog\n").unwrap();
    chat.window.update(chat.cx, |chat, cx| {
        chat.menu_native_ok = false;
        chat.spelling.directory = dir.clone();
        chat.put(pages::DICTIONARY, json!("test"), cx);
        chat.put(pages::SUGGESTIONS, json!(1), cx);
        assert!(!chat.spelling_enabled());
        chat.put(pages::SPELLING, json!(true), cx);
        assert!(chat.spelling_enabled());
        chat.toggle_spelling(cx);
        assert!(!chat.spelling_enabled());
        chat.toggle_spelling(cx);
        assert!(chat.spelling_enabled());
    });
    chat.cx.run_until_parked();
    std::fs::remove_dir_all(dir).unwrap();
    chat.insert("dog cta");
    chat.window.read_with(chat.cx, |chat, cx| {
        assert_eq!(chat.input.read(cx).spelling.as_ref().unwrap().2, vec![4..7]);
    });
    let row = chat.bounds("input-row");
    chat.cx
        .simulate_mouse_down(row.center(), gpui::MouseButton::Right, Modifiers::default());
    chat.cx.run_until_parked();
    let at = chat.window.read_with(chat.cx, |chat, _| {
        assert_eq!(chat.spelling.suggestions.as_ref().unwrap().2, ["cat"]);
        let Some(chrome::Menu::List { left, top, .. }) = chat.menu else {
            panic!("missing input menu")
        };
        point(left + px(60.), top + chat.bar_height() + px(12.))
    });
    chat.cx.simulate_click(at, Modifiers::default());
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "dog cat");
    chat.press(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    assert_eq!(chat.text(), "dog cta");
    chat.window.update(chat.cx, |chat, cx| {
        chat.put(pages::SUGGESTIONS, json!(0), cx);
        chat.prepare_suggestions(row.center(), cx);
        assert!(chat.spelling.suggestions.is_none());
        chat.toggle_spelling(cx);
    });
    chat.cx.run_until_parked();
    chat.window.read_with(chat.cx, |chat, cx| {
        assert!(chat.input.read(cx).spelling.is_none())
    });
}

/// `QTextEdit`'s own context menu, which the box of the C++ shows.
#[gpui::test]
fn the_input_menu_selects_all_of_the_text(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.insert("hello");
    // the menu is drawn in the window, where the test can click it
    chat.window
        .update(chat.cx, |chat, _| chat.menu_native_ok = false);
    let row = chat.bounds("input-row");
    chat.cx
        .simulate_mouse_down(row.center(), gpui::MouseButton::Right, Modifiers::default());
    chat.cx.run_until_parked();
    let at = chat.window.read_with(chat.cx, |chat, _| {
        let Some(chrome::Menu::List { left, top, .. }) = chat.menu else {
            panic!("the menu is open");
        };
        // the middle of "Select All", six entries and two lines down
        let down = if super::settings::UNIX_CONTROLS {
            147.0
        } else {
            160.0
        };
        point(left + px(60.0), top + chat.bar_height() + px(down))
    });
    chat.cx.simulate_click(at, Modifiers::default());
    chat.cx.run_until_parked();
    chat.press("backspace");
    assert_eq!(chat.text(), "");
}

/// `Button::addClickEffect`: a press on a header button starts a ripple there.
#[gpui::test]
fn pressing_a_header_button_starts_a_ripple(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    for (before, name) in ["header-menu", "header-viewers"].into_iter().enumerate() {
        let button = chat.bounds(name);
        assert_eq!(ripple::spreading(), before);
        chat.cx.simulate_mouse_down(
            button.center(),
            gpui::MouseButton::Left,
            Modifiers::default(),
        );
        // one only, though the icon is a button within the button
        assert_eq!(ripple::spreading(), before + 1);
    }
}

/// `initUpdateButton` and `UpdateDialog`: the button is there only while there is an update, its
/// box opens under it, and both go once dismissed.
#[gpui::test]
fn an_update_shows_a_button_that_asks(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    assert!(chat.cx.debug_bounds("update").is_none());
    chat.window.update(chat.cx, |chat, cx| {
        // drawn in the window, where it can be looked at
        chat.menu_native_ok = false;
        chat.update_state = Some(update::UpdateState::Available(crate::updates::Offer {
            version: "0.0.2".to_owned(),
            page: "https://github.com/PsycloneTM/Dggerino2/releases".to_owned(),
            installer: None,
            portable: None,
        }));
        cx.notify();
    });
    chat.cx.run_until_parked();
    let button = chat.bounds("update");
    assert_eq!(button.size, gpui::size(px(30.0), px(30.0)));
    chat.cx
        .simulate_click(button.center(), Modifiers::default());
    let yes = chat.bounds("update-yes");
    let dismiss = chat.bounds("update-dismiss");
    // Drawn in the window it stays inside it: without buttons of its own for the window, as on
    // Linux, the button is too far right for the box.
    let room = chat.cx.update(|window, _| window.viewport_size());
    let left = (button.left() - px(100.0)).min(room.width - px(250.0));
    assert_eq!(
        yes.origin,
        point(left + px(73.0), button.bottom() + px(115.0))
    );
    assert_eq!(dismiss.left(), left + px(159.0));
    chat.cx
        .simulate_click(dismiss.center(), Modifiers::default());
    chat.cx.run_until_parked();
    assert!(chat.cx.debug_bounds("update-dismiss").is_none());
    assert!(chat.cx.debug_bounds("update").is_none());
}

/// `DggChatServer::onMe`: an account saved in lower case is shown as the site spells it.
#[gpui::test]
fn the_name_is_shown_as_the_site_spells_it(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.window.update(chat.cx, |chat, _| {
        chat.accounts.add_and_activate(&DggAccountData {
            username: "tester".to_owned(),
            user_id: 7,
            login_key: "a".repeat(64),
        });
    });
    chat.update(Update::NameConfirmed("Tester".to_owned()));
    // a late answer about another account changes nothing
    chat.update(Update::NameConfirmed("Someone".to_owned()));
    chat.window.read_with(chat.cx, |chat, _| {
        assert_eq!(chat.accounts.current().display_name(), "Tester");
        assert_eq!(chat.user_name, "Tester");
    });
}

/// `DggChatServer::ensureConnected`: a chat that gave up is tried again when a split asks for it.
#[gpui::test]
fn another_split_retries_a_refused_chat(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let window = chat.window.clone();
    window.update(chat.cx, |chat, cx| chat.update_chat_shown(cx));
    chat.update(Update::Connection(Connection::Refused));
    let retried = |chat: &mut Chat| {
        let retry = |command: &Command| matches!(command, Command::Reconnect);
        chat.requests().iter().any(retry)
    };
    window.update(chat.cx, |chat, cx| chat.close_split(cx));
    assert!(!retried(&mut chat), "a closed split asks for nothing");
    window.update(chat.cx, |chat, cx| chat.reopen_split(cx));
    assert!(retried(&mut chat));
}

fn running_poll() -> dgg::DggPoll {
    let now = jiff::Timestamp::now().as_millisecond();
    dgg::DggPoll {
        id: "poll".to_owned(),
        question: "Which?".to_owned(),
        options: vec!["one\ntwo".to_owned(), "three".to_owned()],
        totals: vec![0, 0],
        started_at_ms: now,
        ends_at_ms: now + 60_000,
        duration_ms: 60_000,
        ..Default::default()
    }
}

/// A click is sent even after voting, as the chat answers "You have already voted!".
#[gpui::test]
fn a_poll_option_votes_and_copies(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.update(Update::Poll(Some(running_poll())));
    let option = chat.bounds("poll-option-0").center();
    chat.cx.simulate_click(option, Modifiers::default());
    let voted = |command: &Command| matches!(command, Command::Vote(1));
    assert!(chat.requests().iter().any(voted));

    chat.window
        .update(chat.cx, |chat, _| chat.menu_native_ok = false);
    chat.cx
        .simulate_mouse_down(option, gpui::MouseButton::Right, Modifiers::default());
    chat.cx.run_until_parked();
    chat.window.read_with(chat.cx, |chat, _| {
        assert_eq!(chat.poll_option, "one two");
        let Some(chrome::Menu::List { kind, .. }) = chat.menu else {
            panic!("the menu is open");
        };
        assert_eq!(kind, menus::MenuKind::PollOption);
    });
}

#[gpui::test]
fn parts_are_kept_until_the_window_changes(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    let (window, cx) = (chat.window, chat.cx);
    let kept = |cx: &mut VisualTestContext| window.read_with(cx, |chat, _| chat.parts_kept);
    let view = window.read_with(cx, |chat, _| chat.view.clone());
    for _ in 0..2 {
        // as for the next frame of an emote
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(kept(cx));
    }
    window.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(!kept(cx));

    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(kept(cx));
    let input = window.read_with(cx, |chat, _| chat.input.clone());
    input.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(!kept(cx));
}

/// A rainbow nick scrolls in the frame on screen, without the chat being painted.
#[gpui::test]
fn a_rainbow_nick_moves_without_a_paint(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let mut message = Messages.system_message("rainbow");
    message.elements[0]
        .add_flags(chat_model::element_flags::MessageElementFlags::DGG_RAINBOW_USERNAME);
    chat.update(Update::Add(Arc::new(message)));
    let view = chat.window.read_with(chat.cx, |chat, _| chat.view.clone());
    view.update(chat.cx, |view, _| view.take_paint_stats());
    view.update(chat.cx, |view, cx| view.step(true, cx));
    chat.cx.run_until_parked();
    let stats = view.update(chat.cx, |view, _| view.take_paint_stats());
    assert_eq!((stats.frames, stats.touch_ups), (0, 1));

    // nothing moves with animations off
    view.update(chat.cx, |view, cx| view.step(false, cx));
    let stats = view.update(chat.cx, |view, _| view.take_paint_stats());
    assert_eq!((stats.frames, stats.touch_ups), (0, 0));
}

/// The splatter of a finished combo is stretched behind its text, unless another one covers it.
#[gpui::test]
fn a_combo_has_its_splatter(cx: &mut TestAppContext) {
    use chat_model::{element::MessageElement, element_flags::MessageElementFlags as Flags};

    let mut chat = open(cx, json!({}));
    let mut message = Messages.system_message("combo");
    message.elements[0].add_flags(Flags::DGG_COMBO_BODY);
    for shade in [1, 2] {
        let pixels = chat_images::Bitmap::new(2, 2, vec![shade; 16]).unwrap();
        let image = chat_images::Image::from_bitmap(Arc::new(pixels), 1.0);
        let flags = Flags::TEXT | Flags::DGG_COMBO_SPLAT;
        message.elements.push(MessageElement::image(image, flags));
    }
    chat.update(Update::Add(Arc::new(message)));
    let painted = chat.cx.update(|window, _| {
        let sprites = &window.rendered_scene().polychrome_sprites;
        let sizes = sprites.iter().map(|sprite| sprite.bounds.size);
        sizes.collect::<Vec<_>>()
    });
    assert_eq!(painted.len(), 1);
    assert!(painted[0].width > painted[0].height);

    // a selection stays in sight over it
    let selected = |chat: &mut Chat| {
        chat.cx.update(|window, _| {
            let scene = window.rendered_scene();
            let splat = &scene.polychrome_sprites[0];
            let over = |quad: &&gpui::Quad| {
                quad.order > splat.order
                    && quad.bounds.left() == splat.bounds.left()
                    && quad.bounds.right() == splat.bounds.right()
            };
            let at = splat
                .bounds
                .center()
                .map(|at| px(at.as_f32() / window.scale_factor()));
            (scene.quads.iter().filter(over).count(), at)
        })
    };
    let (before, at) = selected(&mut chat);
    assert_eq!(before, 0);
    for click_count in [1, 2] {
        chat.cx.simulate_event(gpui::MouseDownEvent {
            position: at,
            button: gpui::MouseButton::Left,
            click_count,
            ..Default::default()
        });
        chat.cx.simulate_event(gpui::MouseUpEvent {
            position: at,
            button: gpui::MouseButton::Left,
            click_count,
            ..Default::default()
        });
    }
    chat.cx.run_until_parked();
    assert_eq!(selected(&mut chat).0, 1);
}

/// The performance check tells what the window was drawn for.
#[gpui::test]
fn draws_have_reasons(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    gpui::record_draw_reasons();
    chat.update(Update::Add(Arc::new(Messages.system_message("one"))));
    let reasons = |why: Vec<(Vec<gpui::DrawReason>, u32)>| {
        let names = |why: Vec<gpui::DrawReason>| why.iter().map(ToString::to_string).collect();
        why.into_iter()
            .map(|(why, draws)| (names(why), draws))
            .collect::<Vec<(Vec<_>, _)>>()
    };
    assert_eq!(
        reasons(gpui::take_draw_reasons()),
        [(vec!["new message".to_owned()], 1)]
    );

    // code without a name is given by its place
    chat.window.update(chat.cx, |_, cx| cx.notify());
    let line = line!() - 1;
    chat.cx.run_until_parked();
    assert_eq!(
        reasons(gpui::take_draw_reasons()),
        [(vec![format!("ui_tests.rs:{line}")], 1)]
    );
}

/// Turns the first tab into the Twitch channel `forsen`.
fn show_forsen(chat: &mut Chat<'_>) -> crate::twitch::Chat {
    chat.window.update(chat.cx, |chat, cx| {
        chat.change_channel(cx);
    });
    chat.cx.run_until_parked();
    let handle = chat.cx.windows()[1];
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    let tab = popup.debug_bounds("service-Twitch").unwrap();
    popup.simulate_click(tab.center(), Modifiers::default());
    popup.simulate_input("Forsen");
    popup.simulate_keystrokes("enter");
    popup.run_until_parked();
    chat.window
        .read_with(chat.cx, |chat, _| chat.active_twitch())
        .unwrap()
}

#[gpui::test]
fn a_split_shows_a_twitch_channel(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    assert_eq!(twitch.channel().name(), "forsen");
    let server = chat.window.read_with(chat.cx, |chat, _| {
        chat.twitch.as_ref().unwrap().server.clone()
    });
    server.channel("forsen").unwrap().set_display_name("Forsen");
    assert_eq!(
        chat.window.read_with(chat.cx, |chat, _| {
            let mut tab = chat.tabs.tabs()[0].content.clone();
            tab.custom_title = None;
            chat.tab_display_title(&tab)
        }),
        "Forsen"
    );
    twitch.channel().add_system_message("before");
    chat.cx.run_until_parked();
    // destiny.gg's lines stay out of it
    chat.update(Update::Add(Arc::new(Messages.system_message("dgg"))));
    chat.window
        .update(chat.cx, |chat, cx| chat.notice("own", cx));
    chat.cx.run_until_parked();
    let texts = |chat: &mut Chat<'_>| {
        chat.window.read_with(chat.cx, |chat, cx| {
            let view = chat.view.read(cx);
            let texts = view.messages().map(|line| line.message_text.clone());
            texts.collect::<Vec<_>>()
        })
    };
    assert_eq!(texts(&mut chat), ["before", "own"]);

    // nobody is logged in
    chat.insert("hello");
    chat.press("enter");
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "");
    assert_eq!(texts(&mut chat).len(), 3);
    chat.insert("/clearmessages");
    chat.press("enter");
    chat.cx.run_until_parked();
    assert!(texts(&mut chat).is_empty());
    assert!(chat.sent().is_empty());
}

#[gpui::test]
fn a_message_marks_the_tab_of_its_twitch_channel(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    let marks = |chat: &mut Chat<'_>| chat.window.read_with(chat.cx, |chat, _| chat.marks.len());
    twitch.channel().add_system_message("on screen");
    chat.cx.run_until_parked();
    assert_eq!(marks(&mut chat), 0);
    chat.window.update(chat.cx, |chat, cx| {
        let second = chat.tabs.tabs()[1].id;
        chat.switch_tab(cx, |tabs| tabs.select(second));
    });
    chat.cx.run_until_parked();
    // system messages mark nothing
    twitch.channel().add_system_message("not on screen");
    chat.cx.run_until_parked();
    assert_eq!(marks(&mut chat), 0);
    let line = Arc::new(Messages.system_message("somebody wrote"));
    let context = chat_model::message_sink::MessageContext::Original;
    let flags = Some(chat_model::flags::MessageFlags::empty());
    twitch.channel().add_message(line, context, flags);
    chat.cx.run_until_parked();
    assert_eq!(marks(&mut chat), 1);
}

#[gpui::test]
fn twitch_completes_users_commands_and_emojis(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    let crate::twitch::Chat::Twitch(channel) = &twitch else {
        panic!("not a Twitch channel");
    };
    channel.chatters().add_recent_chatter("Pajlada");
    for (typed, key, expected) in [
        ("@paj", "enter", "@Pajlada, "),
        ("hi @fors", "enter", "hi @forsen "),
        (":thinking", "enter", "\u{1f914} "),
        ("/clearmess", "tab", "/clearmessages "),
        ("paj", "tab", "Pajlada, "),
    ] {
        chat.insert(typed);
        chat.cx.run_until_parked();
        chat.press(key);
        assert_eq!(chat.text(), expected, "{typed}");
        let end = expected.len();
        let window = chat.window.clone();
        chat.cx.update(|gpui_window, cx| {
            let input = window.read(cx).input.clone();
            input.update(cx, |input, cx| input.replace(0..end, "", gpui_window, cx));
        });
        chat.cx.run_until_parked();
    }
    // nothing of this is asked of destiny.gg
    assert!(chat.requests().is_empty());
}

#[gpui::test]
fn the_general_page_changes_twitch_settings(cx: &mut TestAppContext) {
    use crate::more_settings as more;
    let mut chat = open(cx, hotkeys_macos_lacks());
    let hidden = |chat: &mut Chat<'_>| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.hide_settings().similar)
    };
    assert!(!hidden(&mut chat));
    chat.press_ctrl("h");
    assert!(hidden(&mut chat));
    chat.window.update(chat.cx, |chat, cx| {
        let checked = |chat: &ChatWindow, label| chat.display_check(label).map(|(_, on)| on);
        assert_eq!(checked(chat, "Authority"), Some(true));
        assert_eq!(
            checked(chat, "Show deletions of single messages"),
            Some(true)
        );
        chat.set_display_option(more::AUTHORITY_BADGES, false.into(), cx);
        assert_eq!(checked(chat, "Authority"), Some(false));
        let badge = Flags::BADGE_GLOBAL_AUTHORITY;
        assert!(!super::display::chat_flags(&chat.appearance).contains(badge));
        assert!(super::display::chat_flags(&chat.appearance).contains(Flags::BADGE_FFZ));
    });
}

/// Adds a message of `author` that can be replied to.
fn write_line(
    twitch: &crate::twitch::Chat,
    author: &str,
    text: &str,
    change: impl FnOnce(&mut crate::twitch::ChatLine),
) -> ChatMessage {
    let mut line = Messages.system_message(text);
    line.flags.set(chat_model::flags::MessageFlags::empty());
    line.id = format!("{author}-{text}");
    author.clone_into(&mut line.login_name);
    author.clone_into(&mut line.display_name);
    "forsen".clone_into(&mut line.channel_name);
    line.timestamp_ms = crate::channel_view::now_ms();
    change(&mut line);
    let line = Arc::new(line);
    let context = chat_model::message_sink::MessageContext::Repost;
    twitch.channel().add_message(line.clone(), context, None);
    line
}

/// The saved hotkeys for tests of defaults that macOS does not have: there they are bound by
/// hand, to the keys they have elsewhere.
fn hotkeys_macos_lacks() -> serde_json::Value {
    if !cfg!(target_os = "macos") {
        return json!([]);
    }
    let hotkey = |category: &str, keys: &str, action: &str, arguments: &[&str]| {
        json!({
            "category": category,
            "keySequence": keys,
            "action": action,
            "arguments": arguments,
        })
    };
    json!({
        "addedDefaults": [
            "select older reply target",
            "select newer reply target",
            "toggle local r9k",
        ],
        "older": hotkey("splitInput", "Ctrl+Up", "selectReplyTarget", &["older"]),
        "newer": hotkey("splitInput", "Ctrl+Down", "selectReplyTarget", &["newer"]),
        "r9k": hotkey("window", "Ctrl+H", "toggleLocalR9K", &[]),
    })
}

fn reply_to(chat: &mut Chat<'_>, message: &ChatMessage) {
    let window = chat.window.clone();
    let key = crate::channel_view::message_key(message);
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| chat.reply_to(key, false, gpui_window, cx));
    });
    chat.cx.run_until_parked();
}

/// Replaces the text of the input box, with the cursor at its end.
fn set_input(chat: &mut Chat<'_>, text: &str) {
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        let input = window.read(cx).input.clone();
        input.update(cx, |input, cx| input.set_text(text, gpui_window, cx));
    });
    chat.cx.run_until_parked();
}

// SelectReplyTarget
#[gpui::test]
fn the_reply_hotkeys_go_through_the_messages(cx: &mut TestAppContext) {
    let mut chat = open(cx, hotkeys_macos_lacks());
    let twitch = show_forsen(&mut chat);
    write_line(&twitch, "older", "1", |_| ());
    write_line(&twitch, "system", "2", |line| {
        line.flags.set(chat_model::flags::MessageFlags::SYSTEM);
    });
    write_line(&twitch, "newer", "3", |_| ());
    chat.cx.run_until_parked();
    for (key, expected) in [
        ("down", ""),
        ("up", "@newer "),
        ("up", "@older "),
        ("up", "@older "),
        ("down", "@newer "),
        ("down", ""),
    ] {
        chat.press_ctrl(key);
        chat.cx.run_until_parked();
        assert_eq!(chat.text(), expected, "{key}");
    }
}

// ReplyTargetScrolling
#[gpui::test]
fn choosing_a_reply_scrolls_the_chat(cx: &mut TestAppContext) {
    let mut chat = open(cx, hotkeys_macos_lacks());
    let twitch = show_forsen(&mut chat);
    for number in 0..100 {
        write_line(&twitch, "user", &number.to_string(), |_| ());
    }
    chat.cx.run_until_parked();
    let state = |chat: &mut Chat<'_>| {
        chat.cx.run_until_parked();
        chat.window
            .read_with(chat.cx, |chat, cx| chat.view.read(cx).scroll_state())
    };
    let (start, _, bottom) = state(&mut chat);
    assert!(start >= bottom && bottom > 0.0);
    for _ in 0..80 {
        chat.press_ctrl("up");
        chat.cx.run_until_parked();
    }
    let (mut now, _, bottom) = state(&mut chat);
    assert!(now < bottom);
    let mut adjusted = false;
    for newer in 21..99 {
        chat.press_ctrl("down");
        let (next, ..) = state(&mut chat);
        if next > now {
            adjusted = true;
            assert!(next < f64::from(newer));
        }
        now = next;
    }
    assert!(adjusted);

    // the chat was at its end before
    chat.press("escape");
    let (now, _, bottom) = state(&mut chat);
    assert!(now >= bottom);

    // scrolled away, it stays there
    chat.press_ctrl("up");
    chat.cx.run_until_parked();
    chat.window.update(chat.cx, |chat, cx| {
        chat.view
            .update(cx, |view, cx| view.scroll_to_end(true, cx));
    });
    let (now, minimum, _) = state(&mut chat);
    assert_eq!(now, minimum);
    chat.press("escape");
    assert_eq!(chat.text(), "");
    let (now, minimum, _) = state(&mut chat);
    assert_eq!(now, minimum);
}

// EscapeCancelsReply, EscapeClosesCompletionWithoutCancellingReply, ReplyPrefixFormatting
#[gpui::test]
fn escape_cancels_a_reply_after_the_popup(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    let line = write_line(&twitch, "forsen", "hello", |_| ());
    chat.cx.run_until_parked();
    let replies = |chat: &mut Chat<'_>| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.reply().is_some())
    };
    reply_to(&mut chat, &line);
    chat.bounds("reply-box");
    chat.insert("FeelsWeirdMan");
    assert_eq!(chat.text(), "@forsen FeelsWeirdMan");
    chat.press("escape");
    assert_eq!(chat.text(), "FeelsWeirdMan");
    assert!(!replies(&mut chat));

    set_input(&mut chat, "");
    reply_to(&mut chat, &line);
    chat.insert(":thinking");
    chat.press("escape");
    assert_eq!(chat.text(), "@forsen :thinking");
    chat.press("escape");
    assert_eq!(chat.text(), ":thinking");

    // another name ends the reply, and writing the old one again does not bring it back
    reply_to(&mut chat, &line);
    set_input(&mut chat, "@forsenX hi");
    assert!(!replies(&mut chat));
    set_input(&mut chat, "@forsen hi");
    assert!(!replies(&mut chat));

    set_input(&mut chat, "");
    reply_to(&mut chat, &line);
    let button = chat.bounds("cancel-reply").center();
    chat.cx.simulate_click(button, Modifiers::default());
    assert_eq!(chat.text(), "");
    assert!(!replies(&mut chat));

    // sending ends it too, and the history has the text alone
    reply_to(&mut chat, &line);
    chat.insert("sent");
    chat.press("enter");
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "");
    assert!(!replies(&mut chat));
    chat.press("up");
    assert_eq!(chat.text(), "sent");
}

// ReboundCancelReplyShortcut
#[gpui::test]
fn cancelling_a_reply_can_have_another_key(cx: &mut TestAppContext) {
    let hotkeys = json!({"addedDefaults": ["cancel reply"], "cancel reply": {
        "category": "splitInput",
        "keySequence": "Ctrl+Alt+Y",
        "action": "cancelReply",
        "arguments": [],
    }});
    let mut chat = open(cx, hotkeys);
    let twitch = show_forsen(&mut chat);
    let line = write_line(&twitch, "forsen", "hello", |_| ());
    chat.cx.run_until_parked();
    reply_to(&mut chat, &line);
    chat.insert("FeelsWeirdMan");
    chat.press("escape");
    assert_eq!(chat.text(), "@forsen FeelsWeirdMan");
    chat.press_ctrl("alt-y");
    assert_eq!(chat.text(), "FeelsWeirdMan");
}

// ReplyCommandCompletion, EmptyReplyUsernameCompletion, ReplyBodyUsernameCompletion
#[gpui::test]
fn the_text_of_a_reply_completes_as_if_alone(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    let line = write_line(&twitch, "forsen", "hello", |_| ());
    let crate::twitch::Chat::Twitch(channel) = &twitch else {
        panic!("not a Twitch channel");
    };
    channel.chatters().add_recent_chatter("pajlada");
    chat.cx.run_until_parked();
    reply_to(&mut chat, &line);
    chat.press("tab");
    assert_eq!(chat.text(), "@forsen ");
    for (typed, expected) in [
        ("@forsen /clearmess", "@forsen /clearmessages "),
        ("@forsen test /clearmess", "@forsen test /clearmess"),
        ("@forsen paj", "@forsen pajlada, "),
        ("@forsen @paj", "@forsen @pajlada, "),
        ("@forsen test @paj", "@forsen test @pajlada "),
    ] {
        set_input(&mut chat, typed);
        chat.press("tab");
        assert_eq!(chat.text(), expected, "{typed}");
    }
}

#[gpui::test]
fn a_thread_opens_in_a_window_and_follows_its_replies(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    let root = write_line(&twitch, "forsen", "hello", |_| ());
    let thread = Arc::new(chat_model::message_thread::MessageThread::new(root.clone()));
    let answer = |text: &str| {
        let line = write_line(&twitch, "pajlada", text, |line| {
            line.reply_thread = Some(thread.clone());
        });
        thread.add_to_thread(&line);
        line
    };
    let first = answer("first");
    chat.cx.run_until_parked();
    let windows = chat.cx.windows().len();
    let window = chat.window.clone();
    let key = crate::channel_view::message_key(&first);
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| chat.view_thread(key, gpui_window, cx));
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.cx.windows().len(), windows + 1);
    let handle = *chat.cx.windows().last().unwrap();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    let shown = |chat: &ChatWindow, cx: &gpui::App| {
        let view = chat.thread_pane(0).unwrap().view.read(cx);
        let texts = view.messages().map(|line| line.message_text.clone());
        texts.collect::<Vec<_>>()
    };
    let texts = window.read_with(&popup, shown);
    assert_eq!(texts, ["hello", "first"]);
    write_line(&twitch, "somebody", "else", |_| ());
    answer("second");
    popup.run_until_parked();
    let texts = window.read_with(&popup, shown);
    assert_eq!(texts, ["hello", "first", "second"]);

    let subscribe = popup.debug_bounds("subscribe-to-thread").unwrap().center();
    popup.simulate_click(subscribe, Modifiers::default());
    assert!(thread.subscribed());

    // what is typed there is a reply, without the name of the author
    popup.simulate_input("hi");
    popup.run_until_parked();
    let (text, id) = window.read_with(&popup, |chat, cx| {
        let pane = chat.thread_pane(0).unwrap();
        let id = pane.reply.as_ref().map(|reply| reply.id().to_owned());
        (pane.input.read(cx).content.to_string(), id)
    });
    assert_eq!((text.as_str(), id), ("hi", Some(root.id.clone())));

    // Escape closes the window, and the split has its input box again
    popup.simulate_keystrokes("escape");
    popup.run_until_parked();
    assert_eq!(chat.cx.windows().len(), windows);
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "");
    chat.window.read_with(chat.cx, |chat, _| {
        assert!(chat.threads.is_empty());
        assert!(chat.pane(0).is_some_and(|pane| pane.input == chat.input));
    });
}

#[gpui::test]
fn a_card_shows_a_user_of_twitch(cx: &mut TestAppContext) {
    use crate::twitch::CardFact;

    // the changed rights are reported by another thread
    cx.executor().allow_parking();
    let mut chat = open(cx, json!([]));
    let twitch = show_forsen(&mut chat);
    write_line(&twitch, "somebody", "else", |_| ());
    write_line(&twitch, "fan", "hello", |_| ());
    chat.window.update(chat.cx, |chat, cx| {
        let view = chat.view.entity_id();
        chat.open_twitch_card("id:7", "forsen", view, cx);
    });
    chat.cx.run_until_parked();
    let handle = *chat.cx.windows().last().unwrap();
    let window = chat.window.clone();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    let card = |chat: &ChatWindow, cx: &gpui::App| {
        let card = chat.user_card.as_ref().unwrap();
        let view = chat.card_view.read(cx);
        let texts = view.messages().map(|line| line.message_text.clone());
        (card.title(), texts.collect::<Vec<_>>())
    };
    let (title, messages) = window.read_with(&popup, card);
    assert_eq!(title, "id:7's Usercard - #forsen");
    assert!(messages.is_empty());

    let user = twitch_helix::User {
        id: "7".to_owned(),
        login: "fan".to_owned(),
        display_name: "Fan".to_owned(),
        created_at: "2020-02-03T12:00:00Z".to_owned(),
        ..Default::default()
    };
    window.update(&mut popup, |chat, cx| {
        // an answer for a card before this one
        let other = twitch_helix::User {
            login: "other".to_owned(),
            ..Default::default()
        };
        chat.card_fact(99, CardFact::User(Some(Box::new(other))), cx);
        chat.card_fact(0, CardFact::User(Some(Box::new(user))), cx);
        chat.card_fact(0, CardFact::Live(Some(12)), cx);
        chat.card_fact(0, CardFact::Followers(1234), cx);
    });
    write_line(&twitch, "fan", "again", |_| ());
    popup.run_until_parked();
    let (title, messages) = window.read_with(&popup, card);
    assert_eq!(title, "Fan's Usercard - #forsen");
    assert_eq!(messages, ["hello", "again"]);
    let width =
        |popup: &mut VisualTestContext| popup.update(|window, _| window.bounds().size.width);
    assert_eq!(width(&mut popup), px(418.0));

    // moderators have more buttons, which need more room
    let crate::twitch::Chat::Twitch(channel) = &twitch else {
        panic!("not a channel");
    };
    channel.update_user_state(|user| user.is_mod = true);
    window.update(&mut popup, |_, cx| cx.notify());
    popup.run_until_parked();
    assert_eq!(width(&mut popup), px(434.0));

    let whisper = popup.debug_bounds("usercard-whisper").unwrap().center();
    popup.simulate_click(whisper, Modifiers::default());
    popup.run_until_parked();
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "/w fan ");
}

#[gpui::test]
fn the_lists_show_a_twitch_channel(cx: &mut TestAppContext) {
    use chat_model::emote::{Emote, EmoteMap};
    use twitch_chat::server::ChatterLine;

    // the changed rights are reported by another thread
    cx.executor().allow_parking();
    let mut chat = open(cx, json!([]));
    let crate::twitch::Chat::Twitch(channel) = show_forsen(&mut chat) else {
        panic!("not a channel");
    };
    let emotes = |names: &[&str]| {
        let emotes = names.iter().map(|name| {
            let emote = Emote::new(*name, chat_images::ImageSet::default());
            (emote.name.clone(), Arc::new(emote))
        });
        Arc::new(EmoteMap(emotes.collect()))
    };
    channel.update_emotes(|own| {
        own.twitch = emotes(&["forsenE"]);
        own.seventv = emotes(&["zulul", "forsenPls"]);
    });
    let texts = |chat: &mut Chat<'_>| {
        chat.window.read_with(chat.cx, |chat, cx| {
            let lines = chat.emote_view.read(cx).messages();
            lines
                .map(|line| match line.message_text.as_str() {
                    "" => format!("{} emotes", line.elements.len()),
                    text => text.to_owned(),
                })
                .collect::<Vec<_>>()
        })
    };
    chat.window.update(chat.cx, |chat, cx| {
        chat.open_list(PanelKind::Emotes, cx);
    });
    chat.cx.run_until_parked();
    assert_eq!(texts(&mut chat), ["forsen (Follower)", "1 emotes"]);
    chat.window
        .update(chat.cx, |chat, cx| chat.emote_tab_hotkey("2", cx));
    let none = "No emotes available";
    assert_eq!(
        texts(&mut chat),
        ["BetterTTV", none, "FrankerFaceZ", none, "7TV", "2 emotes"]
    );
    chat.window.update(chat.cx, |chat, cx| {
        "forsen".clone_into(&mut chat.emote_query);
        chat.fill_emotes(cx);
    });
    let found = ["forsen (Follower)", "1 emotes", "7TV (Channel)", "1 emotes"];
    assert_eq!(texts(&mut chat), found);

    // only moderators have the button of the chatter list
    assert!(chat.cx.debug_bounds("header-viewers").is_none());
    channel.update_user_state(|user| user.is_mod = true);
    chat.window.update(chat.cx, |_, cx| cx.notify());
    chat.cx.run_until_parked();
    let viewers = chat.bounds("header-viewers").center();
    chat.cx.simulate_click(viewers, Modifiers::default());
    chat.cx.run_until_parked();
    chat.window.update(chat.cx, |chat, cx| {
        let list = PopupKind::List(PanelKind::Viewers);
        let title = chat.list_title(list);
        assert_eq!(title.as_deref(), Some("Chatter List - forsen"));
        assert!(chat.user_list.chatters.as_ref().unwrap().are_loading());
        let name = |name: &str| ChatterLine::Name(name.to_owned());
        // an answer for a list before this one
        chat.chatters_arrived(99, vec![name("other")], cx);
        assert!(chat.user_list.chatters.as_ref().unwrap().are_loading());
        chat.chatters_arrived(0, vec![name("fan")], cx);
        let rows = chat.user_list.chatters.as_ref().unwrap().rows("");
        assert_eq!(rows, [lists::UserRow::Name("fan".to_owned())]);
        assert!(chat.user_card.is_none());
        chat.open_card_of_chatter("fan", cx);
        assert_eq!(
            chat.user_card.as_ref().unwrap().title(),
            "fan's Usercard - #forsen"
        );
    });
}

#[gpui::test]
fn moderators_have_their_menus_and_buttons(cx: &mut TestAppContext) {
    use super::menus::{MenuKind, Submenu};

    // the changed rights are reported by another thread
    cx.executor().allow_parking();
    let mut chat = open(cx, json!([]));
    let labels = |chat: &mut Chat<'_>, kind, submenu| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.labels(kind, submenu))
    };
    let dgg = labels(&mut chat, MenuKind::Split, None);
    assert!(dgg.contains(&"DGG embeds".to_owned()) && dgg.contains(&"Reconnect".to_owned()));

    let twitch = show_forsen(&mut chat);
    let crate::twitch::Chat::Twitch(channel) = &twitch else {
        panic!("not a channel");
    };
    let menu = labels(&mut chat, MenuKind::Split, None);
    assert_eq!(
        menu[7..],
        [
            "-",
            "Open stream in browser",
            "Open player in browser",
            "Open in streamlink",
            "Followed channels",
            "-",
            "Reconnect",
            "Reload channel emotes",
            "Reload subscriber emotes",
            "-",
            "How to...",
            "-",
            "More"
        ]
    );
    let more = Some(Submenu::More);
    let expected = [
        "Toggle moderation mode",
        "Subscribe",
        "Notify when live",
        "Mute highlight sounds",
        "-",
        "Clear messages",
    ];
    assert_eq!(labels(&mut chat, MenuKind::Split, more), expected);
    chat.window.update(chat.cx, |chat, cx| {
        chat.set_notified(None, cx);
        chat.set_muted(None);
        assert!(chat.rules.is_muted("Forsen"));
    });
    let ticked = labels(&mut chat, MenuKind::Split, more);
    assert_eq!(
        ticked[2..4],
        ["*Notify when live", "*Mute highlight sounds"]
    );

    assert!(chat.cx.debug_bounds("header-moderation").is_none());
    channel.update_user_state(|user| user.is_mod = true);
    write_line(&twitch, "fan", "hello", |line| {
        let element = chat_model::element::MessageElement::twitch_moderation();
        line.elements.insert(0, element);
    });
    chat.window.update(chat.cx, |_, cx| cx.notify());
    chat.cx.run_until_parked();
    let menu = labels(&mut chat, MenuKind::Split, None);
    assert!(menu.contains(&"Open mod view in browser".to_owned()));

    // without any button set up, the settings for them open
    let button = chat.bounds("header-moderation").center();
    let mode = |chat: &mut Chat<'_>| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.split_pane().unwrap().moderation)
    };
    assert!(!mode(&mut chat));
    chat.cx.simulate_click(button, Modifiers::default());
    chat.cx.run_until_parked();
    assert!(mode(&mut chat));
    chat.window.update(chat.cx, |chat, cx| {
        assert!(chat.settings_page == super::Page::Moderation);
        let mut open = chat.popups.iter();
        assert!(open.any(|(kind, _)| *kind == PopupKind::Settings));
        let actions = json!([{"pattern": "/timeout {user.name} 600", "icon": ""}]);
        chat.put(super::moderation::ACTIONS, actions, cx);
    });
    chat.cx.run_until_parked();
    let button = chat.bounds("header-moderation").center();
    chat.cx.simulate_click(button, Modifiers::default());
    chat.cx.run_until_parked();
    assert!(!mode(&mut chat));

    let button = chat.bounds("header-modes").center();
    chat.cx.simulate_click(button, Modifiers::default());
    chat.cx.run_until_parked();
    let modes = labels(&mut chat, MenuKind::RoomModes, None);
    assert_eq!(modes[..2], ["Emote only", "Subscriber only"]);
}

#[gpui::test]
fn a_pinned_message_shows_for_a_while(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut chat = open(cx, json!([]));
    let crate::twitch::Chat::Twitch(channel) = show_forsen(&mut chat) else {
        panic!("not a channel");
    };
    let shown = |chat: &mut Chat<'_>| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.split_pane().unwrap().shows_pin())
    };
    // told directly, as an event from the other thread could come late and show the pin again
    chat.window.read_with(chat.cx, |chat, _| {
        let pane = chat.split_pane().unwrap();
        pane.twitch.as_ref().unwrap().stop_forwarding();
    });
    let pin = |chat: &mut Chat<'_>, text: &str| {
        let pin = twitch_helix::PinnedChatMessage {
            message_id: "1".to_owned(),
            text: text.to_owned(),
            starts_at: "2026-01-01T00:00:00Z".to_owned(),
            ends_at: Some("2999-01-01T00:00:00Z".to_owned()),
            ..Default::default()
        };
        channel.set_pinned_message(channel.start_loading_pin(), Some(pin));
        chat.window.update(chat.cx, |chat, cx| {
            let view = chat.split_pane().unwrap().view.entity_id();
            chat.pin_changed(view, cx);
        });
        chat.cx.run_until_parked();
    };
    pin(&mut chat, "first");
    assert!(shown(&mut chat));
    chat.cx.executor().advance_clock(Duration::from_secs(31));
    chat.cx.run_until_parked();
    assert!(!shown(&mut chat));
    // opened by the user, it stays
    let button = chat.bounds("header-pin").center();
    chat.cx.simulate_click(button, Modifiers::default());
    chat.cx.executor().advance_clock(Duration::from_secs(31));
    chat.cx.run_until_parked();
    assert!(shown(&mut chat));
    // closed by the user, the next one stays closed too
    let button = chat.bounds("header-pin").center();
    chat.cx.simulate_click(button, Modifiers::default());
    pin(&mut chat, "second");
    assert!(!shown(&mut chat));
    channel.clear_pinned_message();
    chat.window.update(chat.cx, |chat, cx| {
        let view = chat.split_pane().unwrap().view.entity_id();
        chat.pin_changed(view, cx);
    });
    pin(&mut chat, "third");
    assert!(shown(&mut chat));
}

#[gpui::test]
fn followed_channels_open_in_tabs(cx: &mut TestAppContext) {
    use crate::twitch::Followed;
    use twitch_helix::{FollowedChannel, Stream};

    let mut chat = open(cx, json!([]));
    chat.window
        .update(chat.cx, |chat, cx| chat.open_followed(cx));
    chat.cx.run_until_parked();
    let handle = chat.cx.windows()[1];
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    // no one is logged in, so nothing was asked for
    assert!(popup.debug_bounds("followed-0").is_none());

    let channel = |name: &str| FollowedChannel {
        broadcaster_id: name.to_owned(),
        broadcaster_login: name.to_lowercase(),
        broadcaster_name: name.to_owned(),
        ..Default::default()
    };
    let stream = |name: &str, viewer_count| Stream {
        user_id: name.to_owned(),
        user_login: name.to_lowercase(),
        user_name: name.to_owned(),
        viewer_count,
        ..Default::default()
    };
    chat.window.update(chat.cx, |chat, cx| {
        chat.followed.expect_answers();
        let all = ["Beta", "Alpha", "Few", "Many"].map(channel).to_vec();
        chat.followed_arrived(1, Followed::Channels(Ok(all)), cx);
        let live = vec![stream("Few", 5), stream("Many", 1000)];
        chat.followed_arrived(2, Followed::Streams(Ok(live)), cx);
        assert_eq!(chat.followed.logins(), ["many", "few", "alpha", "beta"]);
        // an answer to an older question
        chat.followed_arrived(1, Followed::Channels(Ok(Vec::new())), cx);
        assert_eq!(chat.followed.logins().len(), 4);
    });
    chat.cx.run_until_parked();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.simulate_input("F");
    popup.run_until_parked();
    // only that one has it
    assert!(popup.debug_bounds("followed-1").is_none());
    popup.simulate_keystrokes("backspace");
    popup.run_until_parked();
    assert!(popup.debug_bounds("followed-3").is_some());
    let offline = popup.debug_bounds("followed-offline").unwrap();
    popup.simulate_click(
        offline.origin + point(px(5.0), px(5.0)),
        Modifiers::default(),
    );
    popup.run_until_parked();
    assert!(popup.debug_bounds("followed-2").is_none());
    popup.simulate_keystrokes("down down enter");
    popup.run_until_parked();
    let shown = |chat: &mut Chat<'_>| {
        chat.window.read_with(chat.cx, |chat, _| {
            let open = chat
                .active_twitch()
                .map(|open| open.channel().name().to_owned());
            (chat.tabs.tabs().len(), open)
        })
    };
    let (tabs, name) = shown(&mut chat);
    assert_eq!(name.as_deref(), Some("few"));
    assert!(tabs > 1);

    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    let row = popup.debug_bounds("followed-0").unwrap().center();
    popup.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    popup.run_until_parked();
    let split = popup.debug_bounds("Open in new split").unwrap().center();
    popup.simulate_click(split, Modifiers::default());
    popup.run_until_parked();
    assert!(popup.debug_bounds("Open in new split").is_none());
    assert_eq!(shown(&mut chat).0, tabs);
}

#[gpui::test]
fn streamlink_asks_for_the_quality_and_tells_of_errors(cx: &mut TestAppContext) {
    use platform::streamlink::Failure;

    let chat = open(cx, json!([]));
    let url = || "twitch.tv/forsen".to_owned();
    chat.window.update(chat.cx, |chat, cx| {
        chat.ask_quality(url(), vec!["1080p60".to_owned(), "720p".to_owned()], cx);
        let output = "[cli][info] Found it\n\nerror: no".to_owned();
        chat.streamlink_failed(url(), Failure::Output(output), cx);
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.cx.windows().len(), 3);
    for handle in chat.cx.windows().split_off(1) {
        let mut popup = VisualTestContext::from_window(handle, chat.cx);
        popup.run_until_parked();
        popup.simulate_keystrokes("escape");
        popup.run_until_parked();
    }
    assert_eq!(chat.cx.windows().len(), 1);
}

#[gpui::test]
fn channels_that_go_live_are_listed_in_the_live_split(cx: &mut TestAppContext) {
    use chat_model::flags::MessageFlags;
    use twitch_chat::host::LiveChange;

    let chat = open(cx, serde_json::json!({}));
    let change = |stream_id: Option<&str>| LiveChange {
        channel: twitch_helix::MinimalUser {
            id: "22484632".to_owned(),
            login: "forsen".to_owned(),
            display_name: "Forsen".to_owned(),
        },
        stream_id: stream_id.map(str::to_owned),
        title: "Playing games".to_owned(),
        is_initial: false,
    };
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let lines = |chat: &ChatWindow| {
                let server = &chat.twitch.as_ref().unwrap().server;
                let messages = server.special_channels().live.message_snapshot();
                let line = |message: &super::ChatMessage| {
                    let offline = message.flags.contains(MessageFlags::DISABLED);
                    (message.message_text.clone(), offline)
                };
                messages.iter().map(line).collect::<Vec<_>>()
            };
            let live = |offline| ("Forsen is live!".to_owned(), offline);
            chat.stream_changed(change(Some("1")), gpui_window, cx);
            // the same stream is told of once
            chat.stream_changed(change(Some("1")), gpui_window, cx);
            assert_eq!(lines(chat), [live(false)]);
            chat.stream_changed(change(None), gpui_window, cx);
            assert_eq!(lines(chat), [live(true)]);
            chat.stream_changed(change(Some("2")), gpui_window, cx);
            assert_eq!(lines(chat), [live(true), live(false)]);

            // Only the newest 200 lines are searched.
            let other = twitch_helix::MinimalUser {
                id: "1".to_owned(),
                login: "other".to_owned(),
                display_name: "Other".to_owned(),
            };
            let add_others = |chat: &ChatWindow, count| {
                (0..count).for_each(|_| chat.add_live_message(&other, ""));
            };
            add_others(chat, 200);
            chat.stream_changed(change(None), gpui_window, cx);
            assert_eq!(lines(chat)[1], live(false));
            chat.stream_changed(change(Some("3")), gpui_window, cx);
            add_others(chat, 199);
            chat.stream_changed(change(None), gpui_window, cx);
            assert_eq!(lines(chat)[202], live(true));
        });
    });
}

#[gpui::test]
fn prevent_overflow_only_cuts_messages_for_twitch(cx: &mut TestAppContext) {
    let mut chat = open(cx, serde_json::json!({}));
    let long = "é".repeat(501);
    chat.window
        .update(chat.cx, |chat, _| chat.appearance.message_overflow = 1);
    // destiny.gg has no such limit here
    chat.insert(&long);
    assert_eq!(chat.text().chars().count(), 501);

    chat.window.update(chat.cx, |chat, cx| {
        let mut tab = tabs::empty_tab();
        tab.selected = true;
        tab.root = Some(LayoutNode {
            flex_h: 1.0,
            flex_v: 1.0,
            node: Node::Split(SplitDescriptor {
                kind: "twitch".to_owned(),
                channel: "forsen".to_owned(),
                ..SplitDescriptor::default()
            }),
        });
        chat.tabs = tabs::book(vec![tab]);
        cx.notify();
    });
    chat.cx.run_until_parked();
    chat.insert("");
    chat.press_ctrl("a");
    chat.insert(&long);
    assert_eq!(chat.text().chars().count(), 500);
}

/// The overlay gets the backlog and later messages, and both hotkeys' actions reach it.
#[gpui::test]
fn overlay_follows_the_chat(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.update(Update::Add(Arc::new(Messages.system_message("before"))));
    let window = chat.window.clone();
    window.update(chat.cx, |chat, cx| chat.popup_overlay(cx));
    chat.cx.run_until_parked();
    // a second time only brings it forward
    window.update(chat.cx, |chat, cx| chat.popup_overlay(cx));
    chat.cx.run_until_parked();
    chat.update(Update::Add(Arc::new(Messages.system_message("after"))));

    window.read_with(chat.cx, |chat, cx| {
        assert_eq!(chat.overlays.len(), 1);
        assert_eq!(chat.overlays[0].view.read(cx).messages().count(), 2);
    });
    window.update(chat.cx, |chat, cx| {
        assert!(chat.toggle_overlay_inertia("this", cx));
        assert!(chat.toggle_overlay_inertia("all", cx));
        assert!(!chat.toggle_overlay_inertia("nonsense", cx));
    });
    chat.cx.run_until_parked();
    let id = window.read_with(chat.cx, |chat, _| chat.overlays[0].id);
    window.update(chat.cx, |chat, cx| chat.overlay_closed(id, cx));
    window.read_with(chat.cx, |chat, _| assert!(chat.overlays.is_empty()));
}

/// What the split at `index` of the open tab shows.
fn split_lines(chat: &mut Chat<'_>, index: usize) -> Vec<String> {
    chat.window.read_with(chat.cx, |chat, cx| {
        let pane = chat.pane(index).expect("a chat split");
        let view = pane.view.read(cx);
        view.messages()
            .map(|message| message.message_text.clone())
            .collect()
    })
}

/// With no destiny.gg split beside it, the box still takes what is typed.
#[gpui::test]
fn a_tab_with_only_a_kick_split_can_be_typed_in(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let at = (chat.current, chat.tabs.selected().unwrap(), 0);
            chat.channel_dialog
                .pick_kick(at, "streamer", gpui_window, cx);
            chat.confirm_channel(cx);
            chat.sync_panes(gpui_window, cx);
        });
    });
    chat.cx.run_until_parked();
    chat.cx.simulate_input("hello");
    assert_eq!(chat.text(), "hello");
}

#[gpui::test]
fn a_kick_split_shows_its_own_chat(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    chat.update(Update::Add(Arc::new(Messages.system_message("dgg line"))));
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            chat.add_split(change_channel::dgg_split(), cx);
            let at = (chat.current, chat.tabs.selected().unwrap(), 1);
            chat.channel_dialog
                .pick_kick(at, " Streamer ", gpui_window, cx);
            chat.confirm_channel(cx);
            chat.sync_panes(gpui_window, cx);
        });
    });
    chat.cx.run_until_parked();
    assert!(split_lines(&mut chat, 1).is_empty());

    let info = kick::api::parse_channel(
        r#"{"id":1,"user_id":2,"slug":"streamer","user":{"username":"Streamer"},
            "chatroom":{"id":3}}"#,
    )
    .unwrap();
    let said = json!({
        "id": "a", "content": "kick line", "type": "message",
        "created_at": "2026-12-29T02:05:38+00:00",
        "sender": {"id": 7, "username": "Someone"},
    });
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let slug = || "streamer".to_owned();
            let found = kick::client::Event::Found { slug: slug(), info };
            chat.kick_event(found, gpui_window, cx);
            let event = kick::client::Event::Chat {
                slug: slug(),
                name: "ChatMessageEvent".to_owned(),
                data: said,
            };
            chat.kick_event(event, gpui_window, cx);
        });
    });
    chat.cx.run_until_parked();
    assert_eq!(split_lines(&mut chat, 1), ["kick line"]);
    assert_eq!(split_lines(&mut chat, 0), ["dgg line"]);

    // nothing is sent to destiny.gg from a Kick split
    chat.insert("hello");
    chat.press("enter");
    while let Ok(command) = chat.asked.try_recv() {
        assert!(!matches!(command, Command::Say(_)));
    }
    assert_eq!(chat.text(), "hello");

    // signed in, it goes to the channel
    let (commands, mut sent) = unbounded_channel();
    let account = kick::account::Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: String::new(),
        public_proxy: "https://proxy.test".to_owned(),
        auth_token: "made-up".to_owned(),
        refresh_token: "made-up-too".to_owned(),
        expires_at: 0,
    };
    window.update(chat.cx, |chat, cx| {
        let signed = kick::worker::Event::SignedIn(Ok(Box::new(account)));
        chat.kick_account_event(signed, cx);
        chat.kick_accounts.set_worker(commands);
    });
    chat.press("enter");
    let kick::worker::Command::Send {
        broadcaster,
        content,
        slug,
        ..
    } = sent.try_recv().expect("a message")
    else {
        panic!("not a message");
    };
    assert_eq!((broadcaster, &*content, &*slug), (2, "hello", "streamer"));
    assert_eq!(chat.text(), "");
    // a command is not said for all to read
    chat.insert("/nonsense");
    chat.press("enter");
    assert!(sent.try_recv().is_err());
    assert_eq!(chat.text(), "/nonsense");
    for _ in 0.."/nonsense".len() {
        chat.press("backspace");
    }
    chat.insert("/ban someone being rude");
    chat.press("enter");
    let Ok(kick::worker::Command::Moderate { action, .. }) = sent.try_recv() else {
        panic!("not moderated");
    };
    let ban = kick::moderation::Action::Ban {
        user: "someone".to_owned(),
        minutes: None,
        reason: "being rude".to_owned(),
    };
    assert_eq!(action, ban);

    // an emote is offered by its name and sent as Kick writes it
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let emotes = vec![("7".to_owned(), "catKISS".to_owned())];
            chat.kick_event(kick::client::Event::Emotes(emotes), gpui_window, cx);
        });
    });
    // messages have to be some time apart
    chat.cx.executor().advance_clock(Duration::from_millis(100));
    chat.insert("hi catK");
    chat.press("tab");
    assert_eq!(chat.text(), "hi catKISS ");
    chat.press("enter");
    let Ok(kick::worker::Command::Send { content, .. }) = sent.try_recv() else {
        panic!("not sent");
    };
    assert_eq!(content, "hi [emote:7:catKISS]");
    // it works in every channel, so the menu has it at Global
    chat.window.update(chat.cx, |chat, cx| {
        chat.open_list(PanelKind::Emotes, cx);
        assert_eq!(chat.emote_tab, lists::EmoteTab::Global);
        // under the headings of Kick, BetterTTV, FrankerFaceZ and 7TV
        assert_eq!(chat.free_emotes(lists::EmoteTab::Global).len(), 8);
        assert!(chat.free_emotes(lists::EmoteTab::Channel).is_empty());
    });

    // a prediction is shown until its button hides it
    let event = json!({"prediction": {
        "id": "p", "title": "Win?", "state": "ACTIVE",
        "outcomes": [{"id": "y", "title": "Yes", "total_vote_amount": 3, "vote_count": 1}],
    }});
    chat.insert(&format!("/debug-kick-raw-event PredictionCreated {event}"));
    chat.press("enter");
    chat.cx.run_until_parked();
    let shown = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, _| {
            let shown = chat.kick.prediction("streamer").unwrap();
            shown.visible().is_some()
        })
    };
    assert!(shown(&mut chat));
    let button = chat.bounds("header-prediction");
    chat.cx
        .simulate_click(button.center(), Modifiers::default());
    assert!(!shown(&mut chat));
}

/// A Kick split as the first one, with "somebody" (5) signed in.
fn open_kick(cx: &mut TestAppContext) -> Chat<'_> {
    let chat = open(cx, json!({}));
    let window = chat.window.clone();
    let info = kick::api::parse_channel(
        r#"{"id":1,"user_id":2,"slug":"streamer","user":{"username":"Streamer"},
            "chatroom":{"id":3}}"#,
    )
    .unwrap();
    let account = kick::account::Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: String::new(),
        public_proxy: "https://proxy.test".to_owned(),
        auth_token: "made-up".to_owned(),
        refresh_token: "made-up-too".to_owned(),
        expires_at: 0,
    };
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let at = (chat.current, chat.tabs.selected().unwrap(), 0);
            chat.channel_dialog
                .pick_kick(at, "streamer", gpui_window, cx);
            chat.confirm_channel(cx);
            chat.sync_panes(gpui_window, cx);
            let slug = "streamer".to_owned();
            chat.kick_event(kick::client::Event::Found { slug, info }, gpui_window, cx);
            let signed = kick::worker::Event::SignedIn(Ok(Box::new(account)));
            chat.kick_account_event(signed, cx);
        });
    });
    chat.cx.run_until_parked();
    chat
}

fn kick_event(chat: &mut Chat, name: &str, data: serde_json::Value) {
    let window = chat.window.clone();
    let (slug, name) = ("streamer".to_owned(), name.to_owned());
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let event = kick::client::Event::Chat { slug, name, data };
            chat.kick_event(event, gpui_window, cx);
        });
    });
    chat.cx.run_until_parked();
}

fn kick_says(chat: &mut Chat, id: &str, user: &str, text: &str) {
    let said = json!({
        "id": id, "content": text, "type": "message",
        "created_at": jiff::Timestamp::now().to_string(),
        "sender": {"id": 7, "username": user},
    });
    kick_event(chat, "ChatMessageEvent", said);
}

/// The flags of the line at `index` of the Kick chat.
fn kick_flags(chat: &mut Chat, index: usize) -> MessageFlags {
    chat.window.read_with(chat.cx, |chat, _| {
        chat.kick.backlog("streamer").unwrap()[index].flags.get()
    })
}

#[gpui::test]
fn a_kick_timeout_is_counted_and_counted_down(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let start = split_lines(&mut chat, 0).len();
    let ban = |id: u64, name: &str| {
        json!({"user": {"id": id, "username": name}, "banned_by": {"username": "Mod"},
               "permanent": false, "duration": 10})
    };
    kick_says(&mut chat, "a", "Someone", "hello");
    kick_event(&mut chat, "UserBannedEvent", ban(7, "Someone"));
    kick_event(&mut chat, "UserBannedEvent", ban(7, "Someone"));
    let lines = split_lines(&mut chat, 0);
    assert_eq!(
        lines[start..],
        ["hello", "Mod timed out Someone for 10m. (2 times)"]
    );
    let gone = MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET;
    assert!(kick_flags(&mut chat, start).contains(gone));

    let wait = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, _| {
            chat.kick.send_wait("streamer").map(str::to_owned)
        })
    };
    // only the signed-in user's own timeout counts down
    assert_eq!(wait(&mut chat), None);
    kick_event(&mut chat, "UserBannedEvent", ban(5, "somebody"));
    assert!(wait(&mut chat).is_some());
    let unban = json!({"user": {"id": 5, "username": "somebody"}, "permanent": false});
    kick_event(&mut chat, "UserUnbannedEvent", unban);
    assert_eq!(wait(&mut chat), None);

    kick_event(&mut chat, "ChatroomClearEvent", json!({}));
    kick_event(&mut chat, "ChatroomClearEvent", json!({}));
    assert_eq!(
        split_lines(&mut chat, 0).last().unwrap(),
        "Chat has been cleared by a moderator. (2 times)"
    );
}

#[gpui::test]
fn a_deleted_kick_message_is_no_reply_target_and_may_go_unsaid(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let start = split_lines(&mut chat, 0).len();
    kick_says(&mut chat, "a", "Someone", "one");
    kick_says(&mut chat, "b", "Someone", "two");
    let before = split_lines(&mut chat, 0).len();
    kick_event(
        &mut chat,
        "MessageDeletedEvent",
        json!({"message": {"id": "a"}}),
    );
    assert_eq!(split_lines(&mut chat, 0).len(), before + 1);
    chat.window.update(chat.cx, |chat, _| {
        set_more(chat, crate::more_settings::HIDE_DELETIONS, true);
    });
    kick_event(
        &mut chat,
        "MessageDeletedEvent",
        json!({"message": {"id": "b"}}),
    );
    assert_eq!(split_lines(&mut chat, 0).len(), before + 1);
    let gone = MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET;
    for index in [start, start + 1] {
        assert!(kick_flags(&mut chat, index).contains(gone));
    }
}

#[gpui::test]
fn own_and_repeated_kick_messages_are_told_apart(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let start = split_lines(&mut chat, 0).len();
    chat.window.update(chat.cx, |chat, _| {
        let own = json!({"id": "yourmessages", "enabled": true});
        chat.rules.set_list("/highlighting/highlights2", &[own]);
    });
    kick_says(&mut chat, "a", "Somebody", "mine");
    kick_says(&mut chat, "b", "Someone", "the very same words");
    assert!(kick_flags(&mut chat, start).contains(MessageFlags::HIGHLIGHTED));
    assert!(!kick_flags(&mut chat, start + 1).contains(MessageFlags::HIGHLIGHTED));

    // off unless it is asked for
    kick_says(&mut chat, "c", "Someone", "the very same words");
    assert!(!kick_flags(&mut chat, start + 2).contains(MessageFlags::SIMILAR));
    chat.window.update(chat.cx, |chat, _| {
        set_more(chat, "/similarity/similarityEnabled", true);
    });
    kick_says(&mut chat, "d", "Someone", "the very same words");
    kick_says(&mut chat, "e", "Another", "the very same words");
    assert!(kick_flags(&mut chat, start + 3).contains(MessageFlags::SIMILAR));
    assert!(!kick_flags(&mut chat, start + 4).contains(MessageFlags::SIMILAR));
}

/// Gives all channels the emotes "bttvNice", "ffzNice" and "stvNice".
fn set_global_emotes(chat: &mut Chat) {
    use chat_model::emote::{Emote, EmoteMap};
    let emotes = ["bttvNice", "ffzNice", "stvNice"].map(|name| {
        let emote = Emote::new(name, chat_images::ImageSet::default());
        let emotes = std::iter::once((emote.name.clone(), Arc::new(emote)));
        Arc::new(EmoteMap(emotes.collect()))
    });
    chat.window.read_with(chat.cx, |chat, _| {
        let twitch = chat.twitch.as_ref().unwrap();
        twitch.server.providers().set_global_emotes(emotes);
    });
}

#[gpui::test]
fn a_kick_chat_has_the_emotes_that_all_channels_have(cx: &mut TestAppContext) {
    use chat_model::element::ElementKind;

    let mut chat = open_kick(cx);
    set_global_emotes(&mut chat);
    let start = split_lines(&mut chat, 0).len();
    kick_says(&mut chat, "a", "Someone", "so ffzNice and nice");
    let shown = chat.window.read_with(chat.cx, |chat, _| {
        let line = &chat.kick.backlog("streamer").unwrap()[start];
        let mut kinds = line.elements.iter().map(|element| &element.kind);
        kinds.any(|kind| matches!(kind, ElementKind::Emote { emote, .. } if emote.name.as_str() == "ffzNice"))
    });
    assert!(shown);

    // the input box offers them, whoever has written, the streamer and the commands
    for (typed, key, expected) in [
        ("hi bttvN", "tab", "hi bttvNice "),
        (":stvN", "enter", "stvNice "),
        ("@some", "enter", "@Someone, "),
        ("hi @strea", "enter", "hi @Streamer "),
        ("/clearmess", "tab", "/clearmessages "),
    ] {
        chat.insert(typed);
        chat.cx.run_until_parked();
        chat.press(key);
        assert_eq!(chat.text(), expected, "{typed}");
        for _ in 0..expected.len() {
            chat.press("backspace");
        }
    }

    chat.window.update(chat.cx, |chat, cx| {
        for (word, known) in [
            ("ffzNice", true),
            ("someone", true),
            ("STREAMER", true),
            ("nicee", false),
        ] {
            assert_eq!(chat.is_kick_name("streamer", word), known, "{word}");
        }
        chat.open_list(PanelKind::Emotes, cx);
        chat.emote_query = "nice".to_owned();
        chat.fill_emotes(cx);
        let lines = chat.emote_view.read(cx).messages();
        let headings: Vec<_> = lines
            .map(|line| line.message_text.clone())
            .filter(|text| !text.is_empty())
            .collect();
        assert_eq!(
            headings[..3],
            [
                "BetterTTV (Global)",
                "FrankerFaceZ (Global)",
                "7TV (Global)"
            ]
        );
    });
}

#[gpui::test]
fn a_kick_message_marks_its_tab_and_is_listed_if_it_mentions(cx: &mut TestAppContext) {
    use super::tabs::TabMark;

    let mut chat = open_kick(cx);
    let marks = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, _| {
            chat.marks.values().copied().collect::<Vec<_>>()
        })
    };
    let mentions = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, _| {
            let server = &chat.twitch.as_ref().unwrap().server;
            let lines = server.special_channels().mentions.message_snapshot();
            let texts = lines.iter().map(|line| line.message_text.clone());
            texts.collect::<Vec<_>>()
        })
    };
    chat.window.update(chat.cx, |chat, _| {
        let row = json!({"id": "a", "type": "message", "pattern": "ping"});
        chat.rules.set_list("/highlighting/highlights2", &[row]);
    });
    kick_says(&mut chat, "a", "Someone", "ping on screen");
    assert_eq!(marks(&mut chat), []);
    assert_eq!(mentions(&mut chat), ["ping on screen"]);

    let kick_tab = chat.window.update(chat.cx, |chat, cx| {
        let kick_tab = chat.tabs.selected().unwrap();
        let second = chat.tabs.tabs()[1].id;
        chat.switch_tab(cx, |tabs| tabs.select(second));
        kick_tab
    });
    chat.cx.run_until_parked();
    // what the window itself says marks nothing
    chat.window
        .update(chat.cx, |chat, cx| chat.kick_notice("streamer", "own", cx));
    assert_eq!(marks(&mut chat), []);
    kick_says(&mut chat, "b", "Someone", "hi");
    assert_eq!(marks(&mut chat), [TabMark::NewMessage]);
    kick_says(&mut chat, "c", "Someone", "ping again");
    assert_eq!(marks(&mut chat), [TabMark::Highlighted]);
    assert_eq!(mentions(&mut chat), ["ping on screen", "ping again"]);

    // the name of the channel leads there, and not to one of Twitch
    let link = chat.window.read_with(chat.cx, |chat, _| {
        let server = &chat.twitch.as_ref().unwrap().server;
        let lines = server.special_channels().mentions.message_snapshot();
        let mut links = lines[0].elements.iter().map(|element| element.link.clone());
        let is_jump =
            |link: &chat_model::link::Link| link.kind == chat_model::link::LinkType::JumpToChannel;
        links.find(is_jump).unwrap()
    });
    assert_eq!(link.value, ":kick:streamer");
    chat.window
        .update(chat.cx, |chat, cx| chat.follow_link(&link, 0, cx));
    chat.cx.run_until_parked();
    let selected = chat
        .window
        .read_with(chat.cx, |chat, _| chat.tabs.selected());
    assert_eq!(selected, Some(kick_tab));
}

#[gpui::test]
fn kick_messages_are_not_sent_faster_than_allowed(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let (commands, mut sent) = unbounded_channel();
    chat.window.update(chat.cx, |chat, _| {
        chat.kick_accounts.set_worker(commands);
    });
    let send = |chat: &mut Chat| {
        let window = chat.window.clone();
        window.update(chat.cx, |chat, cx| chat.say("hello".to_owned(), None, cx))
    };
    let wait = |chat: &mut Chat, millis| {
        let executor = chat.cx.executor();
        executor.advance_clock(Duration::from_millis(millis));
    };
    let warnings = |chat: &mut Chat| {
        let lines = split_lines(chat, 0);
        let count = |text: &str| lines.iter().filter(|line| line.contains(text)).count();
        (count("too quickly"), count("too many messages"))
    };
    assert!(send(&mut chat));
    // said once, and what was typed is not sent
    assert!(!send(&mut chat));
    assert!(!send(&mut chat));
    assert_eq!(warnings(&mut chat), (1, 0));
    for _ in 0..4 {
        wait(&mut chat, 100);
        assert!(send(&mut chat));
    }
    wait(&mut chat, 100);
    assert!(!send(&mut chat));
    assert_eq!(warnings(&mut chat), (1, 1));

    // a moderator may send more, until the badge is gone
    let said = |badges: serde_json::Value| {
        json!({
            "id": "a", "content": "hi", "type": "message",
            "created_at": jiff::Timestamp::now().to_string(),
            "sender": {"id": 5, "username": "Somebody", "identity": {
                "color": "#ffffff", "badges": badges}},
        })
    };
    let badge = json!([{"type": "moderator", "text": "Moderator"}]);
    kick_event(&mut chat, "ChatMessageEvent", said(badge));
    assert!(send(&mut chat));
    wait(&mut chat, 50);
    assert!(send(&mut chat));
    kick_event(&mut chat, "ChatMessageEvent", said(json!([])));
    wait(&mut chat, 100);
    assert!(!send(&mut chat));
    assert_eq!(std::iter::from_fn(|| sent.try_recv().ok()).count(), 7);
}

#[gpui::test]
fn a_kick_live_message_has_the_title_if_asked_for(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let window = chat.window.clone();
    let start = split_lines(&mut chat, 0).len();
    let stream = kick::api::Stream {
        title: "Chess & chat".to_owned(),
        category: String::new(),
        viewers: 1,
        ..Default::default()
    };
    for (with_title, stream) in [
        (false, Some(stream.clone())),
        (false, None),
        (true, Some(stream)),
    ] {
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                let label = "Show stream title in live message";
                assert!(chat.display_check(label).is_some());
                set_more(chat, crate::more_settings::LIVE_TITLE, with_title);
                let slug = "streamer".to_owned();
                let mut info = kick::api::parse_channel(
                    r#"{"id":1,"user_id":2,"slug":"streamer","user":{"username":"Streamer"},
                        "chatroom":{"id":3}}"#,
                )
                .unwrap();
                info.stream = stream;
                chat.kick_event(kick::client::Event::Found { slug, info }, gpui_window, cx);
            });
        });
        chat.cx.run_until_parked();
    }
    assert_eq!(
        split_lines(&mut chat, 0)[start..],
        [
            "Streamer is live!",
            "Streamer is now offline.",
            "Streamer is live: Chess & chat",
        ]
    );
}

/// What the chat of the Kick split was asked to send.
fn kick_sent(sent: &mut UnboundedReceiver<kick::worker::Command>) -> Option<String> {
    match sent.try_recv().ok()? {
        kick::worker::Command::Send { content, slug, .. } => Some(format!("{slug}: {content}")),
        _ => None,
    }
}

#[gpui::test]
fn commands_in_a_kick_split_are_about_its_channel(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let (commands, mut sent) = unbounded_channel();
    let wait = |chat: &mut Chat| chat.cx.executor().advance_clock(Duration::from_secs(6));
    chat.window.update(chat.cx, |chat, cx| {
        chat.kick_accounts.set_worker(commands);
        let func = "{channel.name} {my.name} {user.name} {msg.id}";
        let run = MessageCommand {
            command: chat_rules::commands::Command {
                name: "/about".to_owned(),
                func: func.to_owned(),
                show_in_msg_context_menu: true,
            },
            text: "hello".to_owned(),
            user_name: "someone".to_owned(),
            message_id: "a".to_owned(),
            message_text: "hello".to_owned(),
            element_copy_text: String::new(),
        };
        chat.run_message_command(&run, cx);
    });
    assert_eq!(
        kick_sent(&mut sent).as_deref(),
        Some("streamer: streamer somebody someone a")
    );
    wait(&mut chat);
    chat.window.update(chat.cx, |chat, cx| {
        assert!(chat.run_command(Some("{channel.name} {my.name}"), cx));
    });
    assert_eq!(
        kick_sent(&mut sent).as_deref(),
        Some("streamer: streamer somebody")
    );
}

fn split_hotkey(action: &str) -> chat_rules::hotkeys::Hotkey {
    chat_rules::hotkeys::Hotkey {
        category: chat_rules::hotkeys::HotkeyCategory::Split,
        key_sequence: String::new(),
        action: action.to_owned(),
        arguments: Vec::new(),
        name: String::new(),
    }
}

#[gpui::test]
fn a_kick_split_leaves_destiny_gg_alone(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    assert_eq!(
        chat.window.read_with(chat.cx, |chat, _| {
            let mut tab = chat.tabs.tabs()[0].content.clone();
            tab.custom_title = None;
            chat.tab_display_title(&tab)
        }),
        "Streamer"
    );
    let labels = chat
        .window
        .read_with(chat.cx, |chat, _| chat.split_menu_labels());
    let has = |label: &str| labels.iter().any(|shown| shown == label);
    assert!(has("Open stream in browser") && has("Open in streamlink"));
    assert!(!has("Reconnect") && !has("Show viewer list") && !has("Open bigscreen in browser"));

    while chat.asked.try_recv().is_ok() {}
    chat.window.update(chat.cx, |chat, cx| {
        for action in ["reconnect", "openViewerList"] {
            let hotkey = split_hotkey(action);
            assert!(chat.split_action(&hotkey, cx));
        }
    });
    assert!(chat.asked.try_recv().is_err());
    let page = |chat: &mut Chat, action: &str| {
        let hotkey = split_hotkey(action);
        chat.window
            .update(chat.cx, |chat, cx| assert!(chat.split_action(&hotkey, cx)));
        chat.cx.opened_url()
    };
    assert_eq!(
        page(&mut chat, "openInBrowser").as_deref(),
        Some("https://kick.com/streamer")
    );
}

#[gpui::test]
fn the_users_name_on_kick_is_highlighted_there(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let start = split_lines(&mut chat, 0).len();
    kick_says(&mut chat, "a", "Someone", "hello Somebody!");
    kick_says(&mut chat, "b", "Someone", "hello others");
    assert!(kick_flags(&mut chat, start).contains(MessageFlags::HIGHLIGHTED));
    assert!(!kick_flags(&mut chat, start + 1).contains(MessageFlags::HIGHLIGHTED));
    // signed out, it is a word as any other
    chat.window
        .update(chat.cx, |chat, _| chat.kick_accounts.list.clear());
    kick_says(&mut chat, "c", "Someone", "hello somebody");
    assert!(!kick_flags(&mut chat, start + 2).contains(MessageFlags::HIGHLIGHTED));
}

#[gpui::test]
fn emoji_on_kick_are_images(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let start = split_lines(&mut chat, 0).len();
    kick_says(&mut chat, "a", "Someone", "good😀 day");
    chat.window.read_with(chat.cx, |chat, _| {
        let line = &chat.kick.backlog("streamer").unwrap()[start];
        assert_eq!(line.message_text, "good😀 day");
        let emoji = line
            .elements
            .iter()
            .filter(|element| element.flags.intersects(Flags::EMOJI_ALL));
        assert_eq!(emoji.count(), 1);
    });
}

#[gpui::test]
fn a_kick_header_shows_the_modes_and_the_picture(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let modes = |chat: &mut Chat| {
        chat.window
            .read_with(chat.cx, |chat, _| chat.kick_modes("streamer"))
    };
    assert_eq!(modes(&mut chat), "");
    let slow = json!({"slow_mode": {"enabled": true, "message_interval": 5}});
    kick_event(&mut chat, "ChatroomUpdatedEvent", slow);
    assert_eq!(modes(&mut chat), "slow(5)");
    assert!(chat.bounds("header-modes").size.width > px(0.0));

    while chat.asked.try_recv().is_ok() {}
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let info = kick::api::parse_channel(
                r#"{"id":1,"user_id":2,"slug":"streamer","user":{"username":"Streamer"},
                    "chatroom":{"id":3},"livestream":{"is_live":true,"session_title":"Chess",
                    "viewer_count":4,"thumbnail":null}}"#,
            )
            .unwrap();
            let slug = "streamer".to_owned();
            chat.kick_event(kick::client::Event::Found { slug, info }, gpui_window, cx);
        });
    });
    let asked =
        std::iter::from_fn(|| chat.asked.try_recv().ok()).find_map(|command| match command {
            Command::Thumbnail(url) => Some(url),
            _ => None,
        });
    let url = asked.expect("the picture is asked for");
    assert_eq!(
        url,
        "https://web.kick.com/api/v1/channels/1/thumbnail.jpeg?height=720"
    );
    chat.window.update(chat.cx, |chat, _| {
        assert!(chat.kick_tip("streamer").picture.is_none());
        chat.kick.thumbnail_arrived(&url, Some(b"\x89PNG made up"));
        let tip = chat.kick_tip("streamer");
        assert!(tip.stream.is_live && tip.picture.is_some());
        assert_eq!(
            (tip.stream.title.as_str(), tip.stream.viewers),
            ("Chess", 4)
        );
    });
}

/// Changes a setting of the General page as saved.
fn set_more(chat: &mut ChatWindow, path: &str, on: bool) {
    chat.appearance.more.set(path, &json!(on));
}

/// destiny.gg, Twitch and Kick beside each other, each with an overlay: every line stays with its
/// own chat, and what is typed goes to the chat of the split in use.
#[gpui::test]
fn three_providers_side_by_side_keep_apart(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let window = chat.window.clone();
    window.update(chat.cx, |chat, cx| chat.popup_overlay(cx));
    chat.cx.run_until_parked();
    let splits = [
        change_channel::twitch_split("forsen"),
        change_channel::dgg_split(),
    ];
    for split in splits {
        window.update(chat.cx, |chat, cx| chat.add_split(split, cx));
        chat.cx.run_until_parked();
        window.update(chat.cx, |chat, cx| chat.popup_overlay(cx));
        chat.cx.run_until_parked();
    }
    let place = |chat: &mut Chat<'_>, of: fn(&panes::Pane) -> bool| {
        chat.window.read_with(chat.cx, |chat, _| {
            (0..3).find(|&at| chat.pane(at).is_some_and(of)).unwrap()
        })
    };
    let kick = place(&mut chat, |pane| pane.source.kick_slug().is_some());
    let twitch = place(&mut chat, |pane| pane.twitch.is_some());
    let dgg = place(&mut chat, |pane| pane.is_dgg());
    let select = |chat: &mut Chat<'_>, split: usize| {
        let window = chat.window.clone();
        window.update(chat.cx, |chat, cx| chat.select_split(split, cx));
        chat.cx.run_until_parked();
    };
    let lines = |chat: &mut Chat<'_>, split: usize| {
        let said = ["from kick", "from twitch", "from dgg", "notice"];
        let mut shown = split_lines(chat, split);
        shown.retain(|line| said.contains(&line.as_str()));
        let mut above = chat.window.read_with(chat.cx, |chat, cx| {
            let of = chat.pane(split).unwrap().view.entity_id();
            let overlay = chat.overlays.iter().find(|overlay| overlay.of == of);
            let view = overlay.expect("an overlay").view.read(cx);
            let texts = view.messages().map(|line| line.message_text.clone());
            texts.collect::<Vec<_>>()
        });
        above.retain(|line| said.contains(&line.as_str()));
        assert_eq!(shown, above, "the overlay of split {split}");
        shown
    };

    kick_says(&mut chat, "a", "Someone", "from kick");
    select(&mut chat, twitch);
    let channel = window.read_with(chat.cx, |chat, _| chat.active_twitch());
    channel.unwrap().channel().add_system_message("from twitch");
    chat.update(Update::Add(Arc::new(Messages.system_message("from dgg"))));
    assert_eq!(lines(&mut chat, kick), ["from kick"]);
    assert_eq!(lines(&mut chat, twitch), ["from twitch"]);
    assert_eq!(lines(&mut chat, dgg), ["from dgg"]);

    // what the application says is for the split in use
    for split in [kick, twitch, dgg] {
        select(&mut chat, split);
        window.update(chat.cx, |chat, cx| chat.notice("notice", cx));
        chat.cx.run_until_parked();
        assert_eq!(lines(&mut chat, split).len(), 2);
    }

    // only destiny.gg's own box reaches its chat
    chat.sent();
    for (split, sent) in [(kick, vec![]), (twitch, vec![]), (dgg, vec!["hello"])] {
        select(&mut chat, split);
        window.update(chat.cx, |chat, cx| chat.say("hello".to_owned(), None, cx));
        chat.cx.run_until_parked();
        assert_eq!(chat.sent(), sent);
    }
}

/// The title and the messages of the card that is open.
fn card_lines(chat: &ChatWindow, cx: &gpui::App) -> (String, Vec<String>) {
    let card = chat.user_card.as_ref().expect("a card");
    let view = chat.card_view.read(cx);
    let texts = view.messages().map(|line| line.message_text.clone());
    (card.title(), texts.collect())
}

/// A user of Kick called `Some_One`, whose messages say `someone`.
fn kick_user() -> kick::user::User {
    kick::user::User {
        user_id: 7,
        username: "Someone".to_owned(),
        slug: "some-one".to_owned(),
        picture: "https://a.test/own.webp".to_owned(),
        created_at_ms: Some(1_580_731_200_000),
        followers: 1234,
    }
}

#[gpui::test]
fn a_card_shows_a_user_of_kick(cx: &mut TestAppContext) {
    use crate::twitch::CardFact;
    use kick::client::Event;
    use kick::user::Fact;

    let mut chat = open_kick(cx);
    kick_says(&mut chat, "a", "Someone", "hello");
    kick_says(&mut chat, "b", "Other", "not theirs");
    let windows = chat.cx.windows().len();
    // the name in the message is a link to the card
    chat.window.update(chat.cx, |chat, cx| {
        let view = chat.view.clone();
        let event = crate::channel_view::ViewEvent::UserCard {
            name: "someone".to_owned(),
            of: crate::channel_view::UserOf::Kick("streamer".to_owned()),
        };
        view.update(cx, |_, cx| cx.emit(event));
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.cx.windows().len(), windows + 1);
    let handle = *chat.cx.windows().last().unwrap();
    let window = chat.window.clone();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    let (title, messages) = window.read_with(&popup, card_lines);
    assert_eq!(title, "someone's Usercard - #streamer");
    assert_eq!(messages, ["hello"]);
    // Kick has no whispers, and nobody has logs of it
    assert!(popup.debug_bounds("usercard-whisper").is_none());
    assert!(popup.debug_bounds("usercard-logs").is_none());

    let tell = |popup: &mut VisualTestContext, card, fact| {
        let window = window.clone();
        popup.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                chat.kick_event(Event::User { card, fact }, gpui_window, cx);
            });
        });
        popup.run_until_parked();
    };
    // one for a card before this one
    let mut other = kick_user();
    other.username = "Somebody_else".to_owned();
    tell(&mut popup, 99, Fact::User(Some(Box::new(other))));
    tell(&mut popup, 0, Fact::User(Some(Box::new(kick_user()))));
    tell(&mut popup, 0, Fact::Following(1_580_731_200_000));
    tell(&mut popup, 0, Fact::Subscribed(4));
    let (title, _) = window.read_with(&popup, card_lines);
    assert_eq!(title, "Someone's Usercard - #streamer");
    let labels = |popup: &VisualTestContext| {
        window.read_with(popup, |chat, _| {
            let card = chat.user_card.as_ref().unwrap();
            let entries = super::twitch_card::avatar_menu(card);
            let labels = entries.into_iter().map(|(label, _)| label);
            (
                card.picture().map(|(url, _)| url.clone()),
                labels.collect::<Vec<_>>(),
            )
        })
    };
    let (picture, entries) = labels(&popup);
    assert_eq!(picture.as_deref(), Some("https://a.test/own.webp"));
    assert!(
        !entries.contains(&"Open 7TV user in browser"),
        "{entries:?}"
    );

    // 7TV has another picture of them, which is shown first
    window.update(&mut popup, |chat, cx| {
        let fact = CardFact::Seventv {
            id: "01ABC".to_owned(),
            avatar: "https://a.test/7tv.webp".to_owned(),
        };
        chat.card_fact(0, fact, cx);
    });
    popup.run_until_parked();
    let (picture, entries) = labels(&popup);
    assert_eq!(picture.as_deref(), Some("https://a.test/7tv.webp"));
    assert!(entries.contains(&"Open 7TV user in browser"), "{entries:?}");
    let switch = popup
        .debug_bounds("usercard-switch-avatar")
        .unwrap()
        .center();
    popup.simulate_click(switch, Modifiers::default());
    assert_eq!(labels(&popup).0.as_deref(), Some("https://a.test/own.webp"));

    // what they say and what is done to them goes on
    kick_says(&mut chat, "c", "Someone", "again");
    let ban = json!({"user": {"id": 7, "username": "Someone"}, "banned_by": {"username": "Mod"},
                     "permanent": false, "duration": 10});
    kick_event(&mut chat, "UserBannedEvent", ban.clone());
    kick_event(&mut chat, "UserBannedEvent", ban);
    let (_, messages) = chat.window.read_with(chat.cx, card_lines);
    let twice = "Mod timed out Someone for 10m. (2 times)";
    assert_eq!(messages, ["hello", "again", twice]);
}

#[gpui::test]
fn a_card_of_kick_moderates_for_moderators_only(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let (commands, mut sent) = unbounded_channel();
    let windows = chat.cx.windows().len();
    chat.window.update(chat.cx, |chat, cx| {
        chat.kick_accounts.set_worker(commands);
        chat.run_line("/usercard @Someone nowhere", cx);
    });
    chat.cx.run_until_parked();
    assert_eq!(chat.cx.windows().len(), windows, "no such chat is open");
    chat.window
        .update(chat.cx, |chat, cx| chat.run_line("/usercard @Someone", cx));
    chat.cx.run_until_parked();
    let handle = *chat.cx.windows().last().unwrap();
    let mut popup = VisualTestContext::from_window(handle, chat.cx);
    popup.run_until_parked();
    let (title, _) = chat.window.read_with(&popup, card_lines);
    assert_eq!(title, "Someone's Usercard - #streamer");
    assert!(popup.debug_bounds("usercard-ban").is_none());

    // a VIP may write faster but not moderate
    let said = |kind: &str| {
        json!({
            "id": kind, "content": "hi", "type": "message",
            "created_at": jiff::Timestamp::now().to_string(),
            "sender": {"id": 5, "username": "Somebody", "identity": {
                "color": "#ffffff", "badges": [{"type": kind, "text": kind}]}},
        })
    };
    kick_event(&mut chat, "ChatMessageEvent", said("vip"));
    popup.run_until_parked();
    assert!(popup.debug_bounds("usercard-ban").is_none());
    kick_event(&mut chat, "ChatMessageEvent", said("moderator"));
    popup.run_until_parked();
    let ban = popup
        .debug_bounds("usercard-ban")
        .expect("a button")
        .center();
    popup.simulate_click(ban, Modifiers::default());
    popup.run_until_parked();
    let Ok(kick::worker::Command::Moderate { action, slug, .. }) = sent.try_recv() else {
        panic!("not moderated");
    };
    let expected = kick::moderation::Action::Ban {
        user: "Someone".to_owned(),
        minutes: None,
        reason: String::new(),
    };
    assert_eq!((action, slug.as_str()), (expected, "streamer"));
    // the fourth of the usual timeouts, by its hotkey
    chat.window
        .update(chat.cx, |chat, cx| chat.card_moderation_hotkey("4", cx));
    let Ok(kick::worker::Command::Moderate { action, .. }) = sent.try_recv() else {
        panic!("not moderated");
    };
    let expected = kick::moderation::Action::Ban {
        user: "Someone".to_owned(),
        minutes: Some(5),
        reason: String::new(),
    };
    assert_eq!(action, expected);
}

#[gpui::test]
fn a_moderator_deletes_a_kick_message_from_its_menu(cx: &mut TestAppContext) {
    let mut chat = open_kick(cx);
    let (commands, mut sent) = unbounded_channel();
    chat.window.update(chat.cx, |chat, _| {
        chat.kick_accounts.set_worker(commands);
    });
    let own = json!({
        "id": "own", "content": "hi", "type": "message",
        "created_at": jiff::Timestamp::now().to_string(),
        "sender": {"id": 5, "username": "Somebody", "identity": {
            "color": "#ffffff", "badges": [{"type": "moderator", "text": "Moderator"}]}},
    });
    // where the entry is after a right click below the last message
    let entry = |chat: &mut Chat, label: &str| {
        let view = chat.window.read_with(chat.cx, |chat, _| chat.view.clone());
        view.read_with(chat.cx, |view, _| view.menu_entry(label))
    };
    let open_menu = |chat: &mut Chat| {
        let view = chat.window.read_with(chat.cx, |chat, _| chat.view.clone());
        let area = view.read_with(chat.cx, |view, _| view.area());
        let at = gpui::point(area.center().x, area.bottom() - px(4.0));
        chat.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        chat.cx.run_until_parked();
    };
    kick_says(&mut chat, "theirs", "Someone", "hello");
    open_menu(&mut chat);
    assert!(entry(&mut chat, "Copy message").is_some());
    assert!(entry(&mut chat, "Moderate").is_none());
    // the first click only closes the menu
    let copy = entry(&mut chat, "Copy message").unwrap();
    chat.cx.simulate_click(copy, Modifiers::default());

    let offers_mod_view = |chat: &mut Chat| {
        let menu = super::menus::MenuKind::Split;
        let labels = |chat: &ChatWindow, _: &gpui::App| chat.labels(menu, None);
        let labels = chat.window.read_with(chat.cx, labels);
        labels.contains(&"Open mod view in browser".to_owned())
    };
    assert!(!offers_mod_view(&mut chat));
    kick_event(&mut chat, "ChatMessageEvent", own);
    assert!(offers_mod_view(&mut chat));
    kick_says(&mut chat, "bad", "Someone", "worse");
    open_menu(&mut chat);
    for label in ["Moderate", "Delete message"] {
        let at = entry(&mut chat, label).expect(label);
        chat.cx.simulate_click(at, Modifiers::default());
        chat.cx.run_until_parked();
    }
    let Ok(kick::worker::Command::Moderate { action, slug, .. }) = sent.try_recv() else {
        panic!("not moderated");
    };
    let message = "bad".to_owned();
    let expected = kick::moderation::Action::Delete { message };
    assert_eq!((action, slug.as_str()), (expected, "streamer"));
}

/// `ChannelView::showUserInfoPopup`, `Split::openChatterList` and Qt's place for a window with
/// a parent: a card opens at the pointer, a dialog in the middle of the chat window.
#[gpui::test]
fn windows_open_where_the_cpp_ones_do(cx: &mut TestAppContext) {
    let chat = open(cx, json!({}));
    let main = chat.cx.update(|window, _| window.bounds());
    let pointer = gpui::point(px(300.0), px(200.0));
    chat.cx
        .simulate_mouse_move(pointer, None, Modifiers::default());
    let mut opened = |kind: PopupKind| {
        chat.window
            .update(chat.cx, |chat, cx| chat.open_popup(kind, cx));
        chat.cx.run_until_parked();
        let popup = chat.cx.windows().pop().unwrap();
        let bounds = popup
            .update(chat.cx, |_, window, _| window.bounds())
            .unwrap();
        chat.window
            .update(chat.cx, |chat, cx| chat.close_popup(kind, cx));
        chat.cx.run_until_parked();
        bounds
    };
    // On Windows GPUI places a window 12 lower than asked, and its title bar stays on the
    // display.
    let (top, shift) = if cfg!(windows) {
        (px(19.0), px(12.0))
    } else {
        (px(0.0), px(0.0))
    };
    for kind in [
        PopupKind::Settings,
        PopupKind::Search,
        PopupKind::Embeds,
        PopupKind::Filters,
        PopupKind::Moving,
        PopupKind::List(PanelKind::Emotes),
    ] {
        let bounds = opened(kind);
        let at = Bounds::centered_at(main.center(), bounds.size).origin;
        // moved back if that is past an edge of the display
        let mut at = gpui::point(at.x.max(px(0.0)), at.y.max(px(0.0)));
        at.y -= shift;
        if cfg!(windows) && kind == PopupKind::Filters {
            at -= gpui::point(px(10.0), px(10.0));
        }
        at.y = at.y.max(top);
        assert_eq!(bounds.origin, at, "{kind:?}");
    }
}

/// Once the pointer has left the window, nothing counts as under it, however often the window is
/// drawn again: a jump straight out sends no move over anything else.
#[gpui::test]
fn leaving_the_window_ends_every_hover(cx: &mut TestAppContext) {
    let chat = &mut open(cx, json!([]));
    // a header button, which the stream preview of the header is up over too
    let button = chat.bounds("header-viewers").center();
    let hovered = |chat: &mut Chat| {
        chat.cx.run_until_parked();
        chat.window
            .read_with(chat.cx, |chat, _| chat.header_hovered.is_some())
    };
    chat.cx
        .simulate_mouse_move(button, None, Modifiers::default());
    assert!(hovered(chat));
    chat.cx.simulate_event(MouseExitEvent::default());
    assert!(!hovered(chat));
    // as when a new message arrives
    for _ in 0..2 {
        chat.window.update(chat.cx, |_, cx| cx.notify());
        assert!(!hovered(chat));
    }
    chat.cx
        .simulate_mouse_move(button, None, Modifiers::default());
    assert!(hovered(chat));
}

/// A task still reaches the chat just after a popup that drew it has closed. Its updates ended
/// for good there, and with them the emote menu, the viewer list and the connection's state.
#[gpui::test]
fn a_closed_window_does_not_end_the_tasks_of_a_view(cx: &mut TestAppContext) {
    struct View;
    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui::div()
        }
    }
    let chat = open(cx, json!([]));
    let mut task = chat.cx.update(|window, cx| window.to_async(cx));
    // a view whose window has gone, as the chat's is once a popup that drew it closes
    let other = chat.cx.cx.add_window(|_, _| View);
    let view = other
        .update(&mut chat.cx.cx, |_, _, cx| cx.new(|_| View))
        .unwrap();
    other
        .update(&mut chat.cx.cx, |_, window, _| window.remove_window())
        .unwrap();
    chat.cx.run_until_parked();
    let weak = view.downgrade();
    assert!(weak.update_in(&mut task, |_, _, _| ()).is_err());
    assert_eq!(update_from_task(&weak, &mut task, |_, _, _| ()), Some(()));
}

#[gpui::test]
fn only_the_top_right_split_has_the_plus(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let alone = chat.bounds("split-add");
    chat.window.update(chat.cx, |chat, cx| {
        chat.add_split(change_channel::dgg_split(), cx);
    });
    chat.cx.run_until_parked();
    let plus = chat.bounds("split-add");
    // drawn once, at the right of the split at the right
    assert!((plus.right() - alone.right()).abs() < px(2.0), "{plus:?}");
    let headers = chat
        .window
        .update(chat.cx, |chat, cx| chat.headers_with_plus(cx));
    assert_eq!(headers, 1);
    // the input box leaves the margin the C++ one has
    let input = chat.bounds("input-row");
    assert_eq!(alone.right() - input.right(), px(2.0), "{input:?}");
}

/// A tooltip that was counting down when the pointer left stays away.
#[gpui::test]
fn a_waiting_tooltip_does_not_appear_once_the_pointer_has_left(cx: &mut TestAppContext) {
    struct Button;
    impl Render for Button {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui::div().id("button").size(px(40.0)).tooltip(|_, cx| {
                cx.new(|_| Tip {
                    text: "Tip".into(),
                    background: gpui::rgb(0),
                    foreground: gpui::rgb(0x00ff_ffff),
                })
                .into()
            })
        }
    }
    let window = cx.add_window(|_, _| Button);
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let wait = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        cx.debug_bounds("button-tip").is_some()
    };
    let inside = point(px(10.0), px(10.0));
    cx.simulate_mouse_move(inside, None, Modifiers::default());
    assert!(wait(cx));
    cx.simulate_mouse_move(point(px(100.0), px(100.0)), None, Modifiers::default());
    assert!(!wait(cx));
    cx.simulate_mouse_move(inside, None, Modifiers::default());
    cx.simulate_event(MouseExitEvent::default());
    assert!(!wait(cx));
}

/// The channels of a combined split, the way the layout is saved.
fn multi_split(children: &[(&str, &str)]) -> SplitDescriptor {
    SplitDescriptor {
        kind: "multi".to_owned(),
        children: children
            .iter()
            .map(
                |(platform, channel)| app_core::window_layout::ChildChannel {
                    platform: (*platform).to_owned(),
                    channel: (*channel).to_owned(),
                },
            )
            .collect(),
        ..SplitDescriptor::default()
    }
}

#[gpui::test]
fn a_combined_split_shows_its_channels_and_types_into_one(cx: &mut TestAppContext) {
    let chat = &mut open(cx, json!([]));
    let split = multi_split(&[("Dgg", "destiny.gg"), ("Kick", "xqc")]);
    let entity = chat.window.clone();
    chat.cx.update(|window, cx| {
        entity.update(cx, |chat, cx| {
            chat.add_split(split, cx);
            chat.sync_panes(window, cx);
        });
    });
    chat.cx.run_until_parked();
    let state = |chat: &mut Chat| {
        chat.window.read_with(chat.cx, |chat, cx| {
            let pane = chat.split_pane().unwrap();
            let root = chat.selected_root().cloned();
            let (_, splits) = tabs::indexed(root);
            let saved = &splits[chat.selected_split()];
            let title = chat.split_display_name(saved);
            let hint = pane.input.read(cx).placeholder_text();
            (pane.source.kind.clone(), saved.active_index, title, hint)
        })
    };
    let (kind, saved, title, hint) = state(chat);
    assert_eq!((kind.as_str(), saved), ("dgg", 0));
    assert_eq!(title, "destiny.gg, xqc");
    // it keeps the chat connected, and its hint through a change of account
    let shown = chat
        .window
        .read_with(chat.cx, |chat, _| chat.any_window_shows_chat());
    assert!(shown);
    assert!(hint.ends_with("in destiny.gg..."), "{hint}");

    let next = |chat: &mut Chat| {
        let entity = chat.window.clone();
        chat.cx.update(|window, cx| {
            entity.update(cx, |chat, cx| chat.change_context(Some("next"), window, cx))
        })
    };
    assert!(next(chat));
    let (kind, saved, _, hint) = state(chat);
    assert_eq!((kind.as_str(), saved), ("kick", 1));
    assert_eq!(hint, "Send message in xqc...");

    // back round to the first
    assert!(next(chat));
    assert_eq!(state(chat).0, "dgg");
}

#[test]
fn a_channel_is_listed_once_in_a_combined_split() {
    let split = multi_split(&[("Dgg", ""), ("Twitch", "Forsen"), ("Dgg", ""), ("Odd", "x")]);
    let parts = multi::parts_of(&split);
    assert_eq!(parts.len(), 2);
    assert_eq!(multi::title(&parts), "destiny.gg, forsen");
    assert_eq!(multi::title(&[]), "empty");
}

#[gpui::test]
fn a_saved_combined_split_names_the_channel_typed_into(cx: &mut TestAppContext) {
    let chat = &mut open(cx, json!([]));
    let entity = chat.window.clone();
    chat.cx.update(|window, cx| {
        entity.update(cx, |chat, cx| {
            let split = multi_split(&[("Dgg", "destiny.gg"), ("Kick", "xqc")]);
            let tab = app_core::window_layout::TabDescriptor {
                selected: true,
                root: Some(LayoutNode {
                    flex_h: 1.0,
                    flex_v: 1.0,
                    node: Node::Split(split),
                }),
                ..tabs::empty_tab()
            };
            chat.tabs = tabs::book(vec![tab]);
            chat.panes.clear();
            chat.sync_panes(window, cx);
        });
    });
    chat.cx.run_until_parked();
    let hint = chat.window.read_with(chat.cx, |chat, cx| {
        let pane = chat.split_pane().unwrap();
        (
            pane.input.read(cx).placeholder_text(),
            chat.input.read(cx).placeholder_text(),
        )
    });
    assert!(hint.0.ends_with("in destiny.gg..."), "{hint:?}");
    assert_eq!(hint.0, hint.1);
}
