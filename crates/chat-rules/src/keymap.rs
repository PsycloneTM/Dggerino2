// SPDX-License-Identifier: MIT
//! Which hotkeys are bound, and which of them a key press is.
//!
//! Ported from `loadHotkeys`, `addDefaults` and `tryAddDefault` in
//! `src/controllers/hotkeys/HotkeyController.cpp`. Nothing is written back: there is no
//! hotkey editor yet, and what the file leaves out is added again at the next start.

use std::collections::HashSet;

use serde_json::Value;

use crate::hotkeys::{Hotkey, HotkeyCategory};

/// A key with its modifiers, as the keyboard reports it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Press<'a> {
    /// The toolkit's lower-case name of the key, such as `pageup`, `enter` or `a`.
    pub key: &'a str,
    /// The Control key.
    pub control: bool,
    /// Shift.
    pub shift: bool,
    /// Alt, or Option on macOS.
    pub alt: bool,
    /// Command on macOS, the Windows or Super key elsewhere.
    pub platform: bool,
}

/// Whether `press` is the key of the portable sequence `sequence`, such as `Ctrl+Shift+T`.
/// On macOS `Ctrl` is Command and `Meta` is Control, as in Qt, except with Tab, which macOS
/// keeps for itself with Command. A sequence of several chords matches nothing.
#[must_use]
pub fn matches(sequence: &str, press: Press<'_>, mac: bool) -> bool {
    // The key itself can be `+`, as in `Ctrl++`.
    let (modifiers, key) = if sequence == "+" {
        ("", "+")
    } else if let Some(modifiers) = sequence.strip_suffix("++") {
        (modifiers, "+")
    } else {
        sequence.rsplit_once('+').unwrap_or(("", sequence))
    };
    let (mut ctrl, mut shift, mut alt, mut meta) = (false, false, false, false);
    for modifier in modifiers.split('+').filter(|part| !part.is_empty()) {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            "meta" => meta = true,
            _ => return false,
        }
    }
    let lower = key.to_lowercase();
    let wanted = match lower.as_str() {
        "return" => "enter",
        "esc" => "escape",
        "pgup" => "pageup",
        "pgdown" => "pagedown",
        "del" => "delete",
        "ins" => "insert",
        "backtab" => {
            shift = true;
            "tab"
        }
        other => other,
    };
    let (control, platform) = if mac && wanted != "tab" {
        (meta, ctrl)
    } else {
        (ctrl, meta)
    };
    if press.control != control || press.platform != platform || press.alt != alt {
        return false;
    }
    // Where `+` and `-` sit differs between layouts, and `+` often needs Shift.
    if wanted == "+" {
        return press.key == "+" || (press.key == "=" && press.shift);
    }
    press.key == wanted && press.shift == shift
}

/// The portable sequence of a key press, which [`matches`] reads back; `None` while only
/// modifiers are down. The two Enter keys are one (`normalizeKeySequence`).
#[must_use]
pub fn sequence(press: Press<'_>, mac: bool) -> Option<String> {
    let named = match press.key {
        "" | "control" | "shift" | "alt" | "platform" | "function" | "capslock" => return None,
        "enter" => "Return",
        "escape" => "Esc",
        "pageup" => "PgUp",
        "pagedown" => "PgDown",
        "delete" => "Del",
        "insert" => "Ins",
        key => key,
    };
    let mut key = String::with_capacity(named.len());
    let mut letters = named.chars();
    key.extend(letters.next().into_iter().flat_map(char::to_uppercase));
    key.push_str(letters.as_str());
    let (ctrl, meta) = if mac && press.key != "tab" {
        (press.platform, press.control)
    } else {
        (press.control, press.platform)
    };
    let mut text = String::new();
    for (on, name) in [
        (ctrl, "Ctrl+"),
        (press.alt, "Alt+"),
        (press.shift, "Shift+"),
        (meta, "Meta+"),
    ] {
        if on {
            text.push_str(name);
        }
    }
    text.push_str(&key);
    Some(text)
}

/// The bound hotkeys.
#[derive(Debug, Clone)]
pub struct Keymap {
    hotkeys: Vec<Hotkey>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::load(None, cfg!(target_os = "macos"))
    }
}

impl Keymap {
    /// From the value of `/hotkeys` in the settings. A default is added unless
    /// `addedDefaults` names it, so one that was removed or changed stays so.
    #[must_use]
    pub fn load(saved: Option<&Value>, mac: bool) -> Self {
        let entries = saved.and_then(Value::as_object);
        let added: Vec<&str> = entries
            .and_then(|entries| entries.get("addedDefaults"))
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut hotkeys = defaults(mac);
        // As `tryAddDefault`: a name is added once, so the second "send message" (Shift+Return)
        // and the second "send message and keep text" never are.
        let mut names = HashSet::new();
        hotkeys.retain(|hotkey| {
            !added.contains(&hotkey.name.as_str()) && names.insert(hotkey.name.clone())
        });
        for (name, entry) in entries.into_iter().flatten() {
            if name != "addedDefaults" {
                hotkeys.extend(saved_hotkey(name, entry));
            }
        }
        Self { hotkeys }
    }

    /// Every bound hotkey.
    #[must_use]
    pub fn hotkeys(&self) -> &[Hotkey] {
        &self.hotkeys
    }

    /// The names of the defaults, as `addedDefaults` holds them.
    #[must_use]
    pub fn default_names(mac: bool) -> Vec<String> {
        let mut names: Vec<String> = defaults(mac)
            .into_iter()
            .map(|hotkey| hotkey.name)
            .collect();
        let mut seen = HashSet::new();
        names.retain(|name| seen.insert(name.clone()));
        names
    }

    /// The hotkeys of `category` on this key. There can be several, as Escape in a popup is
    /// both "close" and "cancel": the caller takes the first whose action it has.
    pub fn pressed<'a>(
        &'a self,
        category: HotkeyCategory,
        press: Press<'a>,
        mac: bool,
    ) -> impl Iterator<Item = &'a Hotkey> {
        self.hotkeys.iter().filter(move |hotkey| {
            hotkey.category == category && matches(&hotkey.key_sequence, press, mac)
        })
    }
}

fn saved_hotkey(name: &str, entry: &Value) -> Option<Hotkey> {
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let category = text("category")?;
    let category = *HotkeyCategory::all()
        .iter()
        .find(|known| known.name() == category)?;
    let arguments = entry
        .get("arguments")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(Hotkey {
        category,
        key_sequence: text("keySequence")?.to_owned(),
        action: text("action")?.to_owned(),
        arguments,
        name: name.to_owned(),
    })
}

/// `addDefaults`, in its order. The names are what `addedDefaults` holds.
fn defaults(mac: bool) -> Vec<Hotkey> {
    use HotkeyCategory::{PopupWindow, Split, SplitInput, Window};

    let mut list = Vec::new();
    let mut add = |category, keys: &str, action: &str, arguments: &[&str], name: &str| {
        list.push(Hotkey {
            category,
            key_sequence: keys.to_owned(),
            action: action.to_owned(),
            arguments: arguments.iter().map(|&text| text.to_owned()).collect(),
            name: name.to_owned(),
        });
    };

    add(PopupWindow, "Escape", "delete", &[], "close popup window");
    for i in 0..8 {
        let (keys, name) = (
            format!("Ctrl+{}", i + 1),
            format!("popup select tab #{}", i + 1),
        );
        add(PopupWindow, &keys, "openTab", &[&i.to_string()], &name);
    }
    add(
        PopupWindow,
        "Ctrl+9",
        "openTab",
        &["last"],
        "popup select last tab",
    );
    add(
        PopupWindow,
        "Ctrl+Tab",
        "openTab",
        &["next"],
        "popup select next tab",
    );
    add(
        PopupWindow,
        "Ctrl+Shift+Tab",
        "openTab",
        &["previous"],
        "popup select previous tab",
    );
    add(
        PopupWindow,
        "PgUp",
        "scrollPage",
        &["up"],
        "popup scroll up",
    );
    add(
        PopupWindow,
        "PgDown",
        "scrollPage",
        &["down"],
        "popup scroll down",
    );
    add(PopupWindow, "Return", "accept", &[], "popup accept");
    add(PopupWindow, "Escape", "reject", &[], "popup reject");
    add(
        PopupWindow,
        "Ctrl+F",
        "search",
        &[],
        "popup focus search box",
    );

    add(Split, "Ctrl+W", "delete", &[], "delete");
    add(Split, "Ctrl+R", "changeChannel", &[], "change channel");
    add(Split, "Ctrl+F", "showSearch", &[], "show search");
    add(
        Split,
        "Ctrl+Shift+F",
        "showGlobalSearch",
        &[],
        "show global search",
    );
    add(Split, "Ctrl+F5", "reconnect", &[], "reconnect");
    add(Split, "F5", "reloadEmotes", &[], "reload emotes");
    add(Split, "Alt+x", "createClip", &[], "create clip");
    if !mac {
        add(Split, "Alt+left", "focus", &["left"], "focus left");
        add(Split, "Alt+down", "focus", &["down"], "focus down");
        add(Split, "Alt+up", "focus", &["up"], "focus up");
        add(Split, "Alt+right", "focus", &["right"], "focus right");
    }
    add(Split, "PgUp", "scrollPage", &["up"], "scroll page up");
    add(Split, "PgDown", "scrollPage", &["down"], "scroll page down");
    add(Split, "Ctrl+End", "scrollToBottom", &[], "scroll to bottom");
    add(Split, "Ctrl+Home", "scrollToTop", &[], "scroll to top");
    add(Split, "F10", "debug", &[], "open debug popup");
    add(Split, "Ctrl+Alt+N", "popupOverlay", &[], "open overlay");
    add(
        Split,
        "Ctrl+Shift+U",
        "toggleOverlayInertia",
        &["all"],
        "toggle overlay click-through",
    );
    add(
        Split,
        "Ctrl+F6",
        "changeMultichannelContext",
        &["next"],
        "select next multi channel context",
    );

    add(SplitInput, "Escape", "cancelReply", &[], "cancel reply");
    add(SplitInput, "Ctrl+E", "openEmotesPopup", &[], "emote picker");
    add(SplitInput, "Return", "sendMessage", &[], "send message");
    add(
        SplitInput,
        "Ctrl+Return",
        "sendMessage",
        &["keepInput"],
        "send message and keep text",
    );
    add(
        SplitInput,
        "Shift+Return",
        "sendMessage",
        &[],
        "send message",
    );
    add(
        SplitInput,
        "Ctrl+Shift+Return",
        "sendMessage",
        &["keepInput"],
        "send message and keep text",
    );
    add(
        SplitInput,
        "Home",
        "cursorToStart",
        &["withoutSelection"],
        "go to start of input",
    );
    add(
        SplitInput,
        "End",
        "cursorToEnd",
        &["withoutSelection"],
        "go to end of input",
    );
    add(
        SplitInput,
        "Shift+Home",
        "cursorToStart",
        &["withSelection"],
        "go to start of input with selection",
    );
    add(
        SplitInput,
        "Shift+End",
        "cursorToEnd",
        &["withSelection"],
        "go to end of input with selection",
    );
    add(SplitInput, "Up", "previousMessage", &[], "previous message");
    add(SplitInput, "Down", "nextMessage", &[], "next message");
    if !mac {
        add(
            SplitInput,
            "Ctrl+Up",
            "selectReplyTarget",
            &["older"],
            "select older reply target",
        );
        add(
            SplitInput,
            "Ctrl+Down",
            "selectReplyTarget",
            &["newer"],
            "select newer reply target",
        );
    }

    add(Window, "Ctrl+P", "openSettings", &[], "open settings");
    add(Window, "Ctrl+T", "newSplit", &[], "new split");
    for i in 0..8 {
        let (keys, name) = (format!("Ctrl+{}", i + 1), format!("select tab #{}", i + 1));
        add(Window, &keys, "openTab", &[&i.to_string()], &name);
    }
    add(Window, "Ctrl+9", "openTab", &["last"], "select last tab");
    add(Window, "Ctrl+Tab", "openTab", &["next"], "select next tab");
    add(
        Window,
        "Ctrl+Shift+Tab",
        "openTab",
        &["previous"],
        "select previous tab",
    );
    add(Window, "Ctrl+N", "popup", &["split"], "new popup window");
    add(
        Window,
        "Ctrl+Shift+N",
        "popup",
        &["window"],
        "new popup window from tab",
    );
    // `QKeySequence::ZoomIn` and `ZoomOut`
    add(Window, "Ctrl++", "zoom", &["in"], "zoom in");
    add(Window, "Ctrl+-", "zoom", &["out"], "zoom out");
    add(Window, "Ctrl+0", "zoom", &["reset"], "zoom reset");
    add(Window, "Ctrl+Shift+T", "newTab", &[], "new tab");
    add(Window, "Ctrl+Shift+W", "removeTab", &[], "remove tab");
    add(Window, "Ctrl+G", "reopenSplit", &[], "reopen split");
    if !mac {
        add(Window, "Ctrl+H", "toggleLocalR9K", &[], "toggle local r9k");
    }
    add(
        Window,
        "Ctrl+K",
        "openQuickSwitcher",
        &[],
        "open quick switcher",
    );
    add(
        Window,
        "Ctrl+U",
        "setTabVisibility",
        &["toggle"],
        "toggle tab visibility",
    );
    list
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_pressed_key_is_named_so_that_it_matches_again() {
        for (key, shift, name) in [
            ("a", false, "Ctrl+A"),
            ("f5", false, "Ctrl+F5"),
            ("enter", true, "Ctrl+Shift+Return"),
            ("pageup", false, "Ctrl+PgUp"),
            ("tab", true, "Ctrl+Shift+Tab"),
            ("+", false, "Ctrl++"),
        ] {
            for mac in [false, true] {
                let command = mac && key != "tab";
                let press = Press {
                    key,
                    shift,
                    control: !command,
                    platform: command,
                    alt: false,
                };
                assert_eq!(sequence(press, mac).as_deref(), Some(name));
                assert!(matches(name, press, mac), "{name}");
            }
        }
        let modifier = Press {
            shift: true,
            ..press("shift")
        };
        assert_eq!(sequence(modifier, false), None);
    }

    fn press(key: &str) -> Press<'_> {
        Press {
            key,
            ..Press::default()
        }
    }

    fn actions(map: &Keymap, category: HotkeyCategory, pressed: Press<'_>) -> Vec<String> {
        map.pressed(category, pressed, false)
            .map(|hotkey| hotkey.action.clone())
            .collect()
    }

    #[test]
    fn sequences_match_presses() {
        let ctrl = Press {
            control: true,
            ..press("t")
        };
        let command = Press {
            platform: true,
            ..press("t")
        };
        assert!(matches("Ctrl+T", ctrl, false));
        assert!(!matches("Ctrl+Shift+T", ctrl, false));
        assert!(matches("Ctrl+T", command, true));
        assert!(!matches("Ctrl+T", ctrl, true));
        assert!(matches("Return", press("enter"), false));
        let tab = Press {
            control: true,
            shift: true,
            ..press("tab")
        };
        assert!(matches("Ctrl+Shift+Tab", tab, true));
        assert!(matches("Ctrl+Shift+Backtab", tab, false));
        let plus = Press {
            control: true,
            shift: true,
            ..press("=")
        };
        assert!(matches("Ctrl++", plus, false));
        assert!(!matches("Ctrl+K, Ctrl+C", ctrl, false));
    }

    #[test]
    fn added_defaults_are_not_added_again() {
        let saved = json!({
            "addedDefaults": ["send message"],
            "mine": {"category": "splitInput", "keySequence": "Ctrl+S", "action": "sendMessage"},
            "broken": {"category": "nowhere", "keySequence": "F1", "action": "debug"},
        });
        let map = Keymap::load(Some(&saved), false);
        assert!(actions(&map, HotkeyCategory::SplitInput, press("enter")).is_empty());
        let ctrl_s = Press {
            control: true,
            ..press("s")
        };
        assert_eq!(
            actions(&map, HotkeyCategory::SplitInput, ctrl_s),
            ["sendMessage"]
        );
        assert!(actions(&map, HotkeyCategory::Split, press("f1")).is_empty());
        assert_eq!(
            actions(&map, HotkeyCategory::Split, press("f5")),
            ["reloadEmotes"]
        );
    }

    /// Pins a suspected C++ bug: see `docs/rust-port/DEVIATIONS.md`.
    #[test]
    fn a_default_name_is_added_only_once() {
        let map = Keymap::load(None, false);
        let shift_enter = Press {
            shift: true,
            ..press("enter")
        };
        assert!(actions(&map, HotkeyCategory::SplitInput, shift_enter).is_empty());
    }

    #[test]
    fn one_key_can_hold_two_actions() {
        let map = Keymap::load(None, false);
        let found = actions(&map, HotkeyCategory::PopupWindow, press("escape"));
        assert_eq!(found, ["delete", "reject"]);
    }
}
