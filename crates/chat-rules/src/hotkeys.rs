// SPDX-License-Identifier: MIT
//! Hotkey infrastructure. Ported from `src/controllers/hotkeys/*`.

#![allow(missing_docs)]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Categories where hotkeys can be active.
/// Ported from `HotkeyCategory` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotkeyCategory {
    PopupWindow,
    Split,
    SplitInput,
    Window,
}

impl HotkeyCategory {
    /// Returns the internal name for settings/storage.
    pub fn name(self) -> &'static str {
        match self {
            HotkeyCategory::PopupWindow => "popupWindow",
            HotkeyCategory::Split => "split",
            HotkeyCategory::SplitInput => "splitInput",
            HotkeyCategory::Window => "window",
        }
    }

    /// Returns the user-facing display name.
    pub fn display_name(self) -> &'static str {
        match self {
            HotkeyCategory::PopupWindow => "Popup Windows",
            HotkeyCategory::Split => "Split",
            HotkeyCategory::SplitInput => "Split input box",
            HotkeyCategory::Window => "Window",
        }
    }

    /// All categories in declaration order.
    pub fn all() -> &'static [HotkeyCategory] {
        &[
            HotkeyCategory::PopupWindow,
            HotkeyCategory::Split,
            HotkeyCategory::SplitInput,
            HotkeyCategory::Window,
        ]
    }
}

/// A hotkey definition: category, key sequence, action, arguments, and display name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hotkey {
    pub category: HotkeyCategory,
    /// Portable representation (e.g. "Ctrl+F5"), suitable for storage.
    pub key_sequence: String,
    /// Action name (e.g. "openTab", "scrollPage").
    pub action: String,
    /// Arguments for the action.
    pub arguments: Vec<String>,
    /// Display name (e.g. "default show search").
    pub name: String,
}

impl Hotkey {
    /// Checks if the action is valid for this hotkey's category.
    pub fn valid_action(&self) -> bool {
        action_definitions()
            .get(&self.category)
            .and_then(|m| m.get(self.action.as_str()))
            .is_some()
    }

    /// Returns the user-facing category name.
    pub fn category_display_name(&self) -> &'static str {
        self.category.display_name()
    }
}

/// Describes an action that can be bound to a hotkey.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActionDefinition {
    /// Display name shown to the user.
    pub display_name: String,
    /// Description of arguments format.
    pub argument_description: String,
    /// Minimum number of arguments.
    pub min_count_arguments: u8,
    /// Maximum number of arguments.
    pub max_count_arguments: u8,
    /// Possible argument values: (user-facing label, actual argument values).
    pub possible_arguments: Vec<(String, Vec<String>)>,
    /// Prompt shown before the argument list in UI.
    pub arguments_prompt: String,
    /// Hover text for the arguments prompt.
    pub arguments_prompt_hover: String,
}

/// Map of category -> action name -> definition.
type ActionDefinitionMap = HashMap<String, ActionDefinition>;
type ActionDefinitionsMap = HashMap<HotkeyCategory, ActionDefinitionMap>;

/// All built-in hotkey action definitions (lazily initialized).
/// Ported from `actionNames` in `ActionNames.hpp`.
fn action_definitions() -> &'static ActionDefinitionsMap {
    static DEFINITIONS: LazyLock<ActionDefinitionsMap> = LazyLock::new(build_action_definitions);
    &DEFINITIONS
}

/// The actions of a category by name, in the order of the names, as the C++ map keeps them.
pub fn actions(category: HotkeyCategory) -> Vec<(&'static str, &'static ActionDefinition)> {
    let mut actions: Vec<_> = action_definitions()
        .get(&category)
        .into_iter()
        .flatten()
        .map(|(name, definition)| (name.as_str(), definition))
        .collect();
    actions.sort_unstable_by_key(|(name, _)| *name);
    actions
}

fn build_action_definitions() -> ActionDefinitionsMap {
    use HotkeyCategory::*;

    let mut m: ActionDefinitionsMap = HashMap::new();

    // PopupWindow
    {
        let mut map: ActionDefinitionMap = HashMap::new();
        map.insert(
            "reject".into(),
            ActionDefinition {
                display_name: "Confirmable popups: Cancel".into(),
                ..Default::default()
            },
        );
        map.insert(
            "accept".into(),
            ActionDefinition {
                display_name: "Confirmable popups: Confirm".into(),
                ..Default::default()
            },
        );
        map.insert(
            "delete".into(),
            ActionDefinition {
                display_name: "Close".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openTab".into(),
            ActionDefinition {
                display_name: "Select Tab".into(),
                argument_description: "<next, previous, or index of tab to select>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                ..Default::default()
            },
        );
        map.insert(
            "scrollPage".into(),
            ActionDefinition {
                display_name: "Scroll".into(),
                argument_description: "<direction: up or down>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Up".into(), vec!["up".into()]),
                    ("Down".into(), vec!["down".into()]),
                ],
                arguments_prompt: "Direction:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "search".into(),
            ActionDefinition {
                display_name: "Focus search box".into(),
                ..Default::default()
            },
        );
        map.insert(
            "execModeratorAction".into(),
            ActionDefinition {
                display_name: "Usercard: execute moderation action".into(),
                argument_description: "<ban, unban or number of the timeout button to use>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                ..Default::default()
            },
        );
        map.insert(
            "pin".into(),
            ActionDefinition {
                display_name: "Usercard, reply thread: pin window".into(),
                ..Default::default()
            },
        );
        m.insert(PopupWindow, map);
    }

    // Split
    {
        let mut map: ActionDefinitionMap = HashMap::new();
        map.insert(
            "changeChannel".into(),
            ActionDefinition {
                display_name: "Change channel".into(),
                ..Default::default()
            },
        );
        map.insert(
            "clearMessages".into(),
            ActionDefinition {
                display_name: "Clear messages".into(),
                ..Default::default()
            },
        );
        map.insert(
            "createClip".into(),
            ActionDefinition {
                display_name: "Create a clip".into(),
                ..Default::default()
            },
        );
        map.insert(
            "delete".into(),
            ActionDefinition {
                display_name: "Close".into(),
                ..Default::default()
            },
        );
        map.insert(
            "focus".into(),
            ActionDefinition {
                display_name: "Focus neighbouring split".into(),
                argument_description: "<direction: up, down, left or right>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Up".into(), vec!["up".into()]),
                    ("Down".into(), vec!["down".into()]),
                    ("Left".into(), vec!["left".into()]),
                    ("Right".into(), vec!["right".into()]),
                ],
                arguments_prompt: "Direction:".into(),
                arguments_prompt_hover: "Which direction to look for a split to focus?".into(),
            },
        );
        map.insert(
            "openInBrowser".into(),
            ActionDefinition {
                display_name: "Open channel in browser".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openPlayerInBrowser".into(),
            ActionDefinition {
                display_name: "Open stream in browser player".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openInCustomPlayer".into(),
            ActionDefinition {
                display_name: "Open stream in custom player".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openInStreamlink".into(),
            ActionDefinition {
                display_name: "Open stream in streamlink".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openModView".into(),
            ActionDefinition {
                display_name: "Open mod view in browser".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openViewerList".into(),
            ActionDefinition {
                display_name: "Open chatter list".into(),
                ..Default::default()
            },
        );
        map.insert(
            "pickFilters".into(),
            ActionDefinition {
                display_name: "Pick filters".into(),
                ..Default::default()
            },
        );
        map.insert(
            "reconnect".into(),
            ActionDefinition {
                display_name: "Reconnect to chat".into(),
                ..Default::default()
            },
        );
        map.insert(
            "reloadEmotes".into(),
            ActionDefinition {
                display_name: "Reload emotes".into(),
                argument_description: "[type: channel or subscriber; default: all emotes]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("All emotes".into(), vec![]),
                    ("Channel emotes only".into(), vec!["channel".into()]),
                    ("Subscriber emotes only".into(), vec!["subscriber".into()]),
                ],
                arguments_prompt: "Emote type:".into(),
                arguments_prompt_hover: "Which emotes should Chatterino reload".into(),
            },
        );
        map.insert(
            "runCommand".into(),
            ActionDefinition {
                display_name: "Run a command".into(),
                argument_description: "<name of command>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                ..Default::default()
            },
        );
        map.insert(
            "scrollPage".into(),
            ActionDefinition {
                display_name: "Scroll".into(),
                argument_description: "<up or down>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Up".into(), vec!["up".into()]),
                    ("Down".into(), vec!["down".into()]),
                ],
                arguments_prompt: "Direction:".into(),
                arguments_prompt_hover: "Which direction do you want to see more messages".into(),
            },
        );
        map.insert(
            "scrollToBottom".into(),
            ActionDefinition {
                display_name: "Scroll to the bottom".into(),
                ..Default::default()
            },
        );
        map.insert(
            "scrollToTop".into(),
            ActionDefinition {
                display_name: "Scroll to the top".into(),
                ..Default::default()
            },
        );
        map.insert(
            "setChannelNotification".into(),
            ActionDefinition {
                display_name: "Set channel live notification".into(),
                argument_description: "[on or off. default: toggle]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Toggle".into(), vec![]),
                    ("Set to on".into(), vec!["on".into()]),
                    ("Set to off".into(), vec!["off".into()]),
                ],
                arguments_prompt: "New value:".into(),
                arguments_prompt_hover:
                    "Should the channel live notification be enabled, disabled or toggled".into(),
            },
        );
        map.insert(
            "setModerationMode".into(),
            ActionDefinition {
                display_name: "Set moderation mode".into(),
                argument_description: "[on or off. default: toggle]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Toggle".into(), vec![]),
                    ("Set to on".into(), vec!["on".into()]),
                    ("Set to off".into(), vec!["off".into()]),
                ],
                arguments_prompt: "New value:".into(),
                arguments_prompt_hover:
                    "Should the moderation mode be enabled, disabled or toggled".into(),
            },
        );
        map.insert(
            "showSearch".into(),
            ActionDefinition {
                display_name: "Search current channel".into(),
                ..Default::default()
            },
        );
        map.insert(
            "showGlobalSearch".into(),
            ActionDefinition {
                display_name: "Search all channels".into(),
                ..Default::default()
            },
        );
        map.insert(
            "debug".into(),
            ActionDefinition {
                display_name: "Show debug popup".into(),
                ..Default::default()
            },
        );
        map.insert(
            "popupOverlay".into(),
            ActionDefinition {
                display_name: "New overlay popup".into(),
                ..Default::default()
            },
        );
        map.insert(
            "toggleOverlayInertia".into(),
            ActionDefinition {
                display_name: "Toggle overlay click-through".into(),
                argument_description: "<target popup: this or thisOrAll or all>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("This".into(), vec!["this".into()]),
                    ("All".into(), vec!["all".into()]),
                    ("This or all".into(), vec!["thisOrAll".into()]),
                ],
                arguments_prompt: "Target popup:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "setHighlightSounds".into(),
            ActionDefinition {
                display_name: "Set highlight sounds".into(),
                argument_description: "[on or off. default: toggle]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Toggle".into(), vec![]),
                    ("Set to on".into(), vec!["on".into()]),
                    ("Set to off".into(), vec!["off".into()]),
                ],
                arguments_prompt: "New value:".into(),
                arguments_prompt_hover: "Should highlight sounds be enabled, disabled or toggled"
                    .into(),
            },
        );
        map.insert(
            "openSubscriptionPage".into(),
            ActionDefinition {
                display_name: "Open subscription page".into(),
                ..Default::default()
            },
        );
        map.insert(
            "changeMultichannelContext".into(),
            ActionDefinition {
                display_name: "Change multi channel context".into(),
                argument_description: "[{index} or next or prev. default: next]".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Next".into(), vec!["next".into()]),
                    ("Previous".into(), vec!["prev".into()]),
                    ("1st channel".into(), vec!["0".into()]),
                    ("2nd channel".into(), vec!["1".into()]),
                    ("3rd channel".into(), vec!["2".into()]),
                    ("4th channel".into(), vec!["3".into()]),
                    ("5th channel".into(), vec!["4".into()]),
                    ("6th channel".into(), vec!["5".into()]),
                    ("7th channel".into(), vec!["6".into()]),
                    ("8th channel".into(), vec!["7".into()]),
                    ("9th channel".into(), vec!["8".into()]),
                    ("10th channel".into(), vec!["9".into()]),
                ],
                arguments_prompt: "Action:".into(),
                arguments_prompt_hover: "Direction or index to change context to".into(),
            },
        );
        m.insert(Split, map);
    }

    // SplitInput
    {
        let mut map: ActionDefinitionMap = HashMap::new();
        map.insert(
            "cancelReply".into(),
            ActionDefinition {
                display_name: "Cancel reply".into(),
                ..Default::default()
            },
        );
        map.insert(
            "clear".into(),
            ActionDefinition {
                display_name: "Clear message".into(),
                ..Default::default()
            },
        );
        map.insert(
            "copy".into(),
            ActionDefinition {
                display_name: "Copy".into(),
                argument_description: "<source of text: auto, split or splitInput>".into(),
                min_count_arguments: 1,
                possible_arguments: vec![
                    ("Automatic".into(), vec!["auto".into()]),
                    ("Split".into(), vec!["split".into()]),
                    ("Split Input".into(), vec!["splitInput".into()]),
                ],
                arguments_prompt: "Source of text:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "cursorToStart".into(),
            ActionDefinition {
                display_name: "To start of message".into(),
                argument_description: "<selection mode: withSelection or withoutSelection>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("With selection".into(), vec!["withSelection".into()]),
                    ("Without selection".into(), vec!["withoutSelection".into()]),
                ],
                arguments_prompt: "Select text from cursor to start:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "cursorToEnd".into(),
            ActionDefinition {
                display_name: "To end of message".into(),
                argument_description: "<selection mode: withSelection or withoutSelection>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("With selection".into(), vec!["withSelection".into()]),
                    ("Without selection".into(), vec!["withoutSelection".into()]),
                ],
                arguments_prompt: "Select text from cursor to end:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "nextMessage".into(),
            ActionDefinition {
                display_name: "Choose next sent message".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openEmotesPopup".into(),
            ActionDefinition {
                display_name: "Open emotes list".into(),
                ..Default::default()
            },
        );
        map.insert(
            "paste".into(),
            ActionDefinition {
                display_name: "Paste".into(),
                ..Default::default()
            },
        );
        map.insert(
            "previousMessage".into(),
            ActionDefinition {
                display_name: "Choose previously sent message".into(),
                ..Default::default()
            },
        );
        map.insert(
            "redo".into(),
            ActionDefinition {
                display_name: "Redo".into(),
                ..Default::default()
            },
        );
        map.insert(
            "selectReplyTarget".into(),
            ActionDefinition {
                display_name: "Select message to reply to".into(),
                argument_description: "<direction: older or newer>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Older".into(), vec!["older".into()]),
                    ("Newer".into(), vec!["newer".into()]),
                ],
                arguments_prompt: "Direction:".into(),
                arguments_prompt_hover: "Which direction to select a message from?".into(),
            },
        );
        map.insert(
            "selectAll".into(),
            ActionDefinition {
                display_name: "Select all".into(),
                ..Default::default()
            },
        );
        map.insert(
            "selectWord".into(),
            ActionDefinition {
                display_name: "Select word".into(),
                ..Default::default()
            },
        );
        map.insert(
            "sendMessage".into(),
            ActionDefinition {
                display_name: "Send message".into(),
                argument_description: "[keepInput to not clear the text after sending]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Default behavior".into(), vec![]),
                    (
                        "Keep message in input after sending it".into(),
                        vec!["keepInput".into()],
                    ),
                ],
                arguments_prompt: "Behavior:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "undo".into(),
            ActionDefinition {
                display_name: "Undo".into(),
                ..Default::default()
            },
        );
        map.insert(
            "incremental-search-history".into(),
            ActionDefinition {
                display_name: "Incrementally search through the input history".into(),
                argument_description: "<forward/backward> <loop/noloop>".into(),
                min_count_arguments: 2,
                max_count_arguments: 2,
                possible_arguments: vec![
                    (
                        "Backward (looping)".into(),
                        vec!["backward".into(), "loop".into()],
                    ),
                    (
                        "Backward (no looping)".into(),
                        vec!["backward".into(), "noloop".into()],
                    ),
                    (
                        "Forward (looping)".into(),
                        vec!["forward".into(), "loop".into()],
                    ),
                    (
                        "Forward (no looping)".into(),
                        vec!["forward".into(), "noloop".into()],
                    ),
                ],
                arguments_prompt: "Direction:".into(),
                ..Default::default()
            },
        );
        m.insert(SplitInput, map);
    }

    // Window
    {
        let mut map: ActionDefinitionMap = HashMap::new();
        #[cfg(debug_assertions)]
        {
            map.insert(
                "addCheerMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add cheer test message".into(),
                    ..Default::default()
                },
            );
            map.insert(
                "addEmoteMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add emote test message".into(),
                    ..Default::default()
                },
            );
            map.insert(
                "addLinkMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add test message with a link".into(),
                    ..Default::default()
                },
            );
            map.insert(
                "addMiscMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add misc test message".into(),
                    ..Default::default()
                },
            );
            map.insert(
                "addRewardMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add reward test message".into(),
                    ..Default::default()
                },
            );
            map.insert(
                "addSubMessage".into(),
                ActionDefinition {
                    display_name: "Debug: Add sub test message".into(),
                    ..Default::default()
                },
            );
        }
        map.insert(
            "moveTab".into(),
            ActionDefinition {
                display_name: "Move tab".into(),
                argument_description:
                    "<where to move the tab: next, previous, or new index of tab>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                ..Default::default()
            },
        );
        map.insert(
            "newSplit".into(),
            ActionDefinition {
                display_name: "Create a new split".into(),
                ..Default::default()
            },
        );
        map.insert(
            "newTab".into(),
            ActionDefinition {
                display_name: "Create a new tab".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openSettings".into(),
            ActionDefinition {
                display_name: "Open settings".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openAccountSelector".into(),
            ActionDefinition {
                display_name: "Open account selector".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openFollowedChannels".into(),
            ActionDefinition {
                display_name: "Open Following window".into(),
                ..Default::default()
            },
        );
        map.insert(
            "openTab".into(),
            ActionDefinition {
                display_name: "Select tab".into(),
                argument_description: "<which tab to select: last, next, previous, or index>"
                    .into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                ..Default::default()
            },
        );
        map.insert(
            "openQuickSwitcher".into(),
            ActionDefinition {
                display_name: "Open the quick switcher".into(),
                ..Default::default()
            },
        );
        map.insert(
            "popup".into(),
            ActionDefinition {
                display_name: "New popup".into(),
                argument_description: "<split or window>".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Focused Split".into(), vec!["split".into()]),
                    ("Entire Tab".into(), vec!["window".into()]),
                ],
                arguments_prompt: "Include:".into(),
                arguments_prompt_hover: "What should be included in the new popup".into(),
            },
        );
        map.insert(
            "quit".into(),
            ActionDefinition {
                display_name: "Quit Chatterino".into(),
                ..Default::default()
            },
        );
        map.insert(
            "removeTab".into(),
            ActionDefinition {
                display_name: "Remove current tab".into(),
                ..Default::default()
            },
        );
        map.insert(
            "reopenSplit".into(),
            ActionDefinition {
                display_name: "Reopen closed split".into(),
                ..Default::default()
            },
        );
        map.insert(
            "selectTabHistoryBack".into(),
            ActionDefinition {
                display_name: "Select previous tab from visit history".into(),
                ..Default::default()
            },
        );
        map.insert(
            "selectTabHistoryForward".into(),
            ActionDefinition {
                display_name: "Select next tab from visit history".into(),
                ..Default::default()
            },
        );
        map.insert(
            "setStreamerMode".into(),
            ActionDefinition {
                display_name: "Set streamer mode".into(),
                argument_description: "[on, off, toggle, or auto. default: toggle]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Toggle on/off".into(), vec![]),
                    ("Set to on".into(), vec!["on".into()]),
                    ("Set to off".into(), vec!["off".into()]),
                    ("Set to automatic".into(), vec!["auto".into()]),
                ],
                arguments_prompt: "New value:".into(),
                arguments_prompt_hover:
                    "Should streamer mode be enabled, disabled, toggled (on/off) or set to auto"
                        .into(),
            },
        );
        map.insert(
            "toggleLocalR9K".into(),
            ActionDefinition {
                display_name: "Toggle local unique chat (R9K)".into(),
                ..Default::default()
            },
        );
        map.insert(
            "zoom".into(),
            ActionDefinition {
                display_name: "Zoom in/out".into(),
                argument_description: "Argument:".into(),
                min_count_arguments: 1,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Zoom in".into(), vec!["in".into()]),
                    ("Zoom out".into(), vec!["out".into()]),
                    ("Reset zoom".into(), vec!["reset".into()]),
                ],
                arguments_prompt: "Option:".into(),
                ..Default::default()
            },
        );
        map.insert(
            "setTabVisibility".into(),
            ActionDefinition {
                display_name: "Set tab visibility".into(),
                argument_description: "[on, off, toggle, or liveOnly. default: toggle]".into(),
                min_count_arguments: 0,
                max_count_arguments: 1,
                possible_arguments: vec![
                    ("Toggle".into(), vec![]),
                    ("Show all tabs".into(), vec!["on".into()]),
                    ("Hide all tabs".into(), vec!["off".into()]),
                    ("Only show live tabs".into(), vec!["liveOnly".into()]),
                ],
                arguments_prompt: "New value:".into(),
                arguments_prompt_hover:
                    "Should the tabs be enabled, disabled, toggled, or live-only.".into(),
            },
        );
        m.insert(Window, map);
    }

    // In C++, maxCountArguments defaults to minCountArguments. Rust's plain
    // Default implementation cannot express that dependent default, so apply
    // it after building the tables. This matters for actions such as `copy`
    // whose C++ definition sets min=1 and omits max.
    for actions in m.values_mut() {
        for definition in actions.values_mut() {
            if definition.min_count_arguments > 0 && definition.max_count_arguments == 0 {
                definition.max_count_arguments = definition.min_count_arguments;
            }
        }
    }

    m
}

/// Parses hotkey arguments from a string (newline-separated, trimmed).
/// Ported from `parseHotkeyArguments` in `HotkeyHelpers.cpp`.
pub fn parse_hotkey_arguments(input: &str) -> Vec<String> {
    let trimmed = input.trim_matches(|c: char| c.is_whitespace() || c == '\n');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .lines()
        .map(|line| line.trim().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_names_match_chatterino_storage_and_ui_labels() {
        assert_eq!(HotkeyCategory::PopupWindow.name(), "popupWindow");
        assert_eq!(HotkeyCategory::PopupWindow.display_name(), "Popup Windows");
        assert_eq!(HotkeyCategory::Split.name(), "split");
        assert_eq!(HotkeyCategory::SplitInput.name(), "splitInput");
        assert_eq!(HotkeyCategory::SplitInput.display_name(), "Split input box");
        assert_eq!(HotkeyCategory::Window.name(), "window");

        let value = serde_json::to_value(HotkeyCategory::SplitInput).unwrap();
        assert_eq!(value, "splitInput");
    }

    #[test]
    fn hotkey_serialization_uses_cpp_field_names() {
        let hotkey = Hotkey {
            category: HotkeyCategory::Split,
            key_sequence: "Ctrl+F5".into(),
            action: "showSearch".into(),
            arguments: Vec::new(),
            name: "default show search".into(),
        };
        let value = serde_json::to_value(hotkey).unwrap();
        assert_eq!(value["keySequence"], "Ctrl+F5");
        assert!(value.get("key_sequence").is_none());
    }

    #[test]
    fn actions_are_listed_by_name() {
        let popup = actions(HotkeyCategory::PopupWindow);
        assert_eq!(popup.first().map(|(name, _)| *name), Some("accept"));
        assert!(popup.is_sorted_by_key(|(name, _)| *name));
        assert!(popup.iter().any(|(name, _)| *name == "openTab"));
    }

    #[test]
    fn test_parse_hotkey_arguments() {
        assert_eq!(parse_hotkey_arguments(""), Vec::<String>::new());
        assert_eq!(parse_hotkey_arguments("\n"), Vec::<String>::new());
        assert_eq!(parse_hotkey_arguments("foo"), vec!["foo".to_string()]);
        assert_eq!(parse_hotkey_arguments("foo "), vec!["foo".to_string()]);
        assert_eq!(parse_hotkey_arguments("foo\n"), vec!["foo".to_string()]);
        assert_eq!(
            parse_hotkey_arguments(" foo \n bar \n baz "),
            vec!["foo".to_string(), "bar".to_string(), "baz".to_string()]
        );
        assert_eq!(parse_hotkey_arguments("foo\n\n"), vec!["foo".to_string()]);
        assert_eq!(parse_hotkey_arguments("\nfoo"), vec!["foo".to_string()]);
        assert_eq!(parse_hotkey_arguments("\n foo"), vec!["foo".to_string()]);
        assert_eq!(parse_hotkey_arguments("\n\nfoo"), vec!["foo"]);
        assert_eq!(parse_hotkey_arguments("foo\nbar"), vec!["foo", "bar"]);
        assert_eq!(parse_hotkey_arguments("foo\n\nbar"), vec!["foo", "", "bar"]);
    }

    #[test]
    fn test_hotkey_valid_action() {
        let hk = Hotkey {
            category: HotkeyCategory::Split,
            key_sequence: "Ctrl+F".into(),
            action: "showSearch".into(),
            arguments: vec![],
            name: "test".into(),
        };
        assert!(hk.valid_action());

        let hk2 = Hotkey {
            category: HotkeyCategory::Split,
            key_sequence: "Ctrl+F".into(),
            action: "nonexistent".into(),
            arguments: vec![],
            name: "test".into(),
        };
        assert!(!hk2.valid_action());
    }

    #[test]
    fn omitted_max_argument_count_defaults_to_minimum_like_cpp() {
        let definition = action_definitions()[&HotkeyCategory::SplitInput]["copy"].clone();
        assert_eq!(definition.min_count_arguments, 1);
        assert_eq!(definition.max_count_arguments, 1);
    }
}
