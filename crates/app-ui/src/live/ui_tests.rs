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
    Bounds, Entity, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point,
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
            .map(|name| ((*name).to_owned(), None))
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
            found |= chat
                .window
                .read_with(chat.cx, |chat, cx| chat.view.read(cx).has_tooltip());
            y += px(6.0);
        }
        // leaving it hides the tooltip
        chat.cx
            .simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::default());
        let left = chat
            .window
            .read_with(chat.cx, |chat, cx| chat.view.read(cx).has_tooltip());
        assert!(!left);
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
    assert!(chat.cx.debug_bounds("account Someone").is_some());
    let twitch = chat.bounds("accounts-Twitch");
    chat.cx
        .simulate_click(twitch.center(), Modifiers::default());
    assert!(chat.cx.debug_bounds("account Someone").is_none());
    assert!(chat.cx.debug_bounds("account  - anonymous - ").is_some());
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
        point(left + px(60.0), top + chat.bar_height() + px(160.0))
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
            chat.channel_target = Some((chat.current, chat.tabs.selected().unwrap(), 0));
            chat.channel_tab = change_channel::Tab::Kick;
            chat.channel_input = change_channel::new_input("streamer", cx);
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
            chat.add_split(gpui_window, cx);
            chat.channel_target = Some((chat.current, chat.tabs.selected().unwrap(), 1));
            chat.channel_tab = change_channel::Tab::Kick;
            chat.channel_input = change_channel::new_input(" Streamer ", cx);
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
        assert_eq!(chat.free_emotes(lists::EmoteTab::Global).len(), 2);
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
            chat.channel_target = Some((chat.current, chat.tabs.selected().unwrap(), 0));
            chat.channel_tab = change_channel::Tab::Kick;
            chat.channel_input = change_channel::new_input("streamer", cx);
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
        chat.appearance.hide_deletion_actions = true;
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
        chat.appearance.similarity.enabled = true;
    });
    kick_says(&mut chat, "d", "Someone", "the very same words");
    kick_says(&mut chat, "e", "Another", "the very same words");
    assert!(kick_flags(&mut chat, start + 3).contains(MessageFlags::SIMILAR));
    assert!(!kick_flags(&mut chat, start + 4).contains(MessageFlags::SIMILAR));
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
        window.update(chat.cx, |chat, cx| chat.say("hello".to_owned(), cx))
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
                chat.appearance.live_title = with_title;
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
        assert!(tip.live && tip.picture.is_some());
        assert_eq!((tip.title.as_str(), tip.viewers), ("Chess", 4));
    });
}
