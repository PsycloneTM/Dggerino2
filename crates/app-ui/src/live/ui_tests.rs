// SPDX-License-Identifier: MIT
//! Scrolls, clicks and keys sent through GPUI to a whole chat window that is never online:
//! the interaction cases of `tests/src/NotebookTab.cpp` and `tests/src/SplitInput.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use app_core::{
    SettingsStore,
    window_layout::{LayoutNode, Node, SplitDescriptor},
};
use gpui::{
    Bounds, Entity, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point,
};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::channel_view::ReplyTo;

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
    window.update(chat.cx, |chat, _| {
        let popup = chat
            .window_ids()
            .into_iter()
            .find(|&id| id != surfaces::MAIN);
        chat.popup_closed(popup.unwrap(), gpui::size(px(300.0), px(500.0)));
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
    window.update(chat.cx, |chat, _| chat.update_chat_shown());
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

fn texts(view: &Entity<BannerView>, cx: &VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| {
        view.messages()
            .map(|message| message.message_text.clone())
            .collect()
    })
}

/// A split that "Change channel" turns to Twitch joins that channel, shows what it says and
/// nothing of destiny.gg, and sends what is typed to it. Turned back, the channel is left.
#[gpui::test]
fn a_split_changes_to_a_twitch_channel_and_back(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let window = chat.window.clone();
    let change = |chat: &mut Chat, twitch: bool, name: &str| {
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                chat.change_channel(cx);
                chat.channel.set_twitch(twitch);
                let input = chat.channel.input();
                input.update(cx, |input, cx| input.set_text(name, gpui_window, cx));
                chat.confirm_channel(cx);
            });
        });
        chat.cx.run_until_parked();
    };
    let shown = |chat: &mut Chat| {
        let asked = chat.requests();
        asked.into_iter().find_map(|command| match command {
            Command::TwitchShow(names) => Some(names),
            _ => None,
        })
    };

    chat.requests();
    change(&mut chat, true, "#Forsen");
    assert_eq!(shown(&mut chat), Some(vec!["forsen".to_owned()]));

    let message = |text: &str| Arc::new(Messages.system_message(text));
    let add = TwitchUpdate::Add(message("from twitch"));
    chat.update(Update::Twitch("forsen".to_owned(), add));
    chat.update(Update::Add(message("from destiny.gg")));
    let view = chat.window.read_with(chat.cx, |chat, _| chat.view.clone());
    assert_eq!(texts(&view, chat.cx), ["from twitch"]);

    chat.insert("hello");
    chat.press("enter");
    let said = chat
        .requests()
        .into_iter()
        .find_map(|command| match command {
            Command::TwitchSay { channel, line } => Some((channel, line)),
            _ => None,
        });
    assert_eq!(said, Some(("forsen".to_owned(), "hello".to_owned())));

    change(&mut chat, false, "");
    assert_eq!(shown(&mut chat), Some(Vec::new()));
    let view = chat.window.read_with(chat.cx, |chat, _| chat.view.clone());
    assert_eq!(texts(&view, chat.cx), ["from destiny.gg"]);
    // what was still on its way from the channel is dropped
    let late = TwitchUpdate::Add(message("late"));
    chat.update(Update::Twitch("forsen".to_owned(), late));
    assert_eq!(texts(&view, chat.cx), ["from destiny.gg"]);
}

/// A reply puts the `@` of the one answered in front, which is not sent, and ends once it is.
#[gpui::test]
fn a_twitch_message_is_answered(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let window = chat.window.clone();
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            chat.change_channel(cx);
            chat.channel.set_twitch(true);
            let input = chat.channel.input();
            input.update(cx, |input, cx| input.set_text("forsen", gpui_window, cx));
            chat.confirm_channel(cx);
        });
    });
    chat.cx.run_until_parked();
    let answer = |chat: &mut Chat| {
        let target = ReplyTo {
            id: "abc".to_owned(),
            name: "Someone".to_owned(),
            text: "question".to_owned(),
            key: 0,
        };
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                chat.set_reply(Some(target), gpui_window, cx);
            });
        });
        chat.cx.run_until_parked();
    };
    let content = |chat: &mut Chat| {
        let window = window.clone();
        window.read_with(chat.cx, |chat, cx| chat.input.read(cx).content.clone())
    };

    answer(&mut chat);
    assert_eq!(content(&mut chat), "@Someone ");
    chat.requests();
    chat.insert("yes");
    chat.press("enter");
    let said = chat
        .requests()
        .into_iter()
        .find_map(|command| match command {
            Command::TwitchReply { line, id, .. } => Some((line, id)),
            _ => None,
        });
    assert_eq!(said, Some(("yes".to_owned(), "abc".to_owned())));
    assert_eq!(content(&mut chat), "");

    // without the `@` in front, nobody is answered
    answer(&mut chat);
    chat.cx.update(|gpui_window, cx| {
        window.update(cx, |chat, cx| {
            let input = chat.input.clone();
            input.update(cx, |input, cx| input.set_text("other", gpui_window, cx));
        });
    });
    chat.cx.run_until_parked();
    window.read_with(chat.cx, |chat, _| {
        assert!(chat.reply_of_selected().is_none())
    });
}

/// The "Advanced" tab adds a Twitch account and has the chats use it, once all is filled in.
#[gpui::test]
fn a_twitch_account_is_added_from_its_fields(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let window = chat.window.clone();
    let add = |chat: &mut Chat, values: [&str; 4]| {
        chat.cx.update(|gpui_window, cx| {
            window.update(cx, |chat, cx| {
                let inputs = chat.login.twitch_inputs();
                for (input, value) in inputs.into_iter().zip(values) {
                    input.update(cx, |input, cx| input.set_text(value, gpui_window, cx));
                }
                chat.login.open_advanced();
                chat.verify_login(cx);
            });
        });
        chat.cx.run_until_parked();
    };
    let told = |chat: &mut Chat| {
        chat.requests()
            .into_iter()
            .find_map(|command| match command {
                Command::TwitchAccounts(accounts) => Some(accounts),
                _ => None,
            })
    };

    chat.requests();
    add(&mut chat, ["someone", "1", "", "token"]);
    assert_eq!(told(&mut chat), None);

    add(&mut chat, ["someone", "1", "client", "token"]);
    let accounts = told(&mut chat).unwrap();
    assert_eq!(accounts["current"], "someone");
    assert_eq!(accounts["uid1"]["clientID"], "client");
    window.read_with(chat.cx, |chat, _| {
        assert_eq!(chat.name_in(Some("any")), "someone");
    });
}
