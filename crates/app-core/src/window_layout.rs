// SPDX-License-Identifier: MIT
//! `window-layout.json`: the windows, their tabs and their splits.
//!
//! Ported from `src/common/WindowDescriptors.*` and the saving half of
//! `singletons/WindowManager`. As there, a missing or mistyped value takes its default and
//! unknown keys are not kept.

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::settings::replace_with_backups;

/// A rectangle in screen pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub x: i64,
    /// Top edge.
    pub y: i64,
    /// Width.
    pub width: i64,
    /// Height.
    pub height: i64,
}

/// What a window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowType {
    /// The one window that quits the application.
    Main,
    /// Any other window.
    Popup,
}

/// How a window is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowState {
    /// At its saved geometry.
    #[default]
    Normal,
    /// In the task bar.
    Minimized,
    /// Filling the screen.
    Maximized,
}

/// One channel of a multi-channel split.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChildChannel {
    /// The service.
    pub platform: String,
    /// The channel's name there.
    pub channel: String,
}

/// What one split shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SplitDescriptor {
    /// The channel type: `dgg`, `twitch`, `kick`, `multi`, `mentions`, ...
    pub kind: String,
    /// The channel's name, if the type needs one.
    pub channel: String,
    /// Whether moderation mode is on.
    pub moderation_mode: bool,
    /// Overrides the spell check setting.
    pub spell_check: Option<bool>,
    /// Ids of the filters applied to the split.
    pub filters: Vec<String>,
    /// Kick only: room, user and channel ids.
    pub kick_ids: (u64, u64, u64),
    /// Multi only: the channels.
    pub children: Vec<ChildChannel>,
    /// Multi only: how messages say where they are from.
    pub indicator_mode: String,
    /// Multi only: the channel that is typed into.
    pub active_index: u64,
}

/// A split, or a row or column of further nodes.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// One split.
    Split(SplitDescriptor),
    /// Several nodes beside or above each other.
    Container {
        /// Top to bottom rather than left to right.
        vertical: bool,
        /// The nodes, in order.
        items: Vec<LayoutNode>,
    },
}

/// A node and the share of its parent's room that it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutNode {
    /// Horizontal weight.
    pub flex_h: f64,
    /// Vertical weight.
    pub flex_v: f64,
    /// The node.
    pub node: Node,
}

/// One tab.
#[derive(Debug, Clone, PartialEq)]
pub struct TabDescriptor {
    /// A title the user gave the tab.
    pub custom_title: Option<String>,
    /// Whether this is the window's open tab.
    pub selected: bool,
    /// Whether new messages highlight the tab.
    pub highlights_enabled: bool,
    /// Whether the tab stays when others are hidden.
    pub always_show: bool,
    /// The splits; `None` for an empty tab.
    pub root: Option<LayoutNode>,
}

/// One window.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowDescriptor {
    /// Main window or popup.
    pub kind: WindowType,
    /// Minimized, maximized or neither.
    pub state: WindowState,
    /// Position and size; -1 where unknown.
    pub geometry: Rect,
    /// Numbers a popup.
    pub popup_id: Option<i64>,
    /// The tabs, in order.
    pub tabs: Vec<TabDescriptor>,
}

/// Everything in `window-layout.json`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowLayout {
    /// The emote popup's place, shared by all windows.
    pub emote_popup: Rect,
    /// The windows.
    pub windows: Vec<WindowDescriptor>,
}

fn invalid(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn flag(value: &Value, key: &str, default: bool) -> bool {
    value[key].as_bool().unwrap_or(default)
}

fn integer(value: &Value, key: &str, default: i64) -> i64 {
    value[key].as_i64().unwrap_or(default)
}

fn unsigned(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap_or_default()
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

impl SplitDescriptor {
    fn read(root: &Value) -> Self {
        let data = &root["data"];
        let kind = text(data, "type");
        let name = if data.get("channel").is_some() {
            "channel"
        } else {
            "name"
        };
        let mut split = Self {
            channel: text(data, name),
            moderation_mode: flag(root, "moderationMode", false),
            spell_check: root["checkSpelling"].as_bool(),
            filters: array(root, "filters")
                .iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect(),
            ..Self::default()
        };
        if kind == "kick" {
            split.kick_ids = (
                unsigned(data, "roomID"),
                unsigned(data, "userID"),
                unsigned(data, "channelID"),
            );
        } else if kind == "multi" {
            split.children = array(data, "children")
                .iter()
                .map(|child| ChildChannel {
                    platform: text(child, "platform"),
                    channel: text(child, "channel"),
                })
                .collect();
            split.indicator_mode = text(data, "indicatorMode");
            split.active_index = unsigned(data, "activeIndex");
        }
        split.kind = kind;
        split
    }

    fn write(&self) -> Map<String, Value> {
        let mut data = Map::new();
        data.insert("type".to_owned(), json!(self.kind));
        if !self.channel.is_empty() {
            data.insert("name".to_owned(), json!(self.channel));
        }
        if self.kind == "kick" {
            let (room, user, channel) = self.kick_ids;
            data.insert("roomID".to_owned(), json!(room));
            data.insert("userID".to_owned(), json!(user));
            data.insert("channelID".to_owned(), json!(channel));
        } else if self.kind == "multi" {
            let children: Vec<Value> = self
                .children
                .iter()
                .map(|child| json!({"platform": child.platform, "channel": child.channel}))
                .collect();
            data.insert("children".to_owned(), Value::Array(children));
            data.insert("indicatorMode".to_owned(), json!(self.indicator_mode));
            data.insert("activeIndex".to_owned(), json!(self.active_index));
        }
        let mut root = Map::new();
        root.insert("type".to_owned(), json!("split"));
        root.insert("moderationMode".to_owned(), json!(self.moderation_mode));
        root.insert("data".to_owned(), Value::Object(data));
        root.insert("filters".to_owned(), json!(self.filters));
        if let Some(check) = self.spell_check {
            root.insert("checkSpelling".to_owned(), json!(check));
        }
        root
    }
}

impl LayoutNode {
    fn read(value: &Value) -> Self {
        let kind = value["type"].as_str().unwrap_or_default();
        let node = if kind == "split" {
            Node::Split(SplitDescriptor::read(value))
        } else {
            Node::Container {
                vertical: kind == "vertical",
                items: array(value, "items").iter().map(Self::read).collect(),
            }
        };
        Self {
            flex_h: value["flexh"].as_f64().unwrap_or(1.0),
            flex_v: value["flexv"].as_f64().unwrap_or(1.0),
            node,
        }
    }

    fn write(&self) -> Value {
        let mut object = match &self.node {
            Node::Split(split) => split.write(),
            Node::Container { vertical, items } => {
                let mut object = Map::new();
                let kind = if *vertical { "vertical" } else { "horizontal" };
                object.insert("type".to_owned(), json!(kind));
                let items: Vec<Value> = items.iter().map(Self::write).collect();
                object.insert("items".to_owned(), Value::Array(items));
                object
            }
        };
        object.insert("flexh".to_owned(), json!(self.flex_h));
        object.insert("flexv".to_owned(), json!(self.flex_v));
        Value::Object(object)
    }
}

impl TabDescriptor {
    fn read(value: &Value) -> Self {
        let splits = &value["splits2"];
        let known = matches!(
            splits["type"].as_str(),
            Some("split" | "horizontal" | "vertical")
        );
        Self {
            custom_title: value["title"].as_str().map(str::to_owned),
            selected: flag(value, "selected", false),
            highlights_enabled: flag(value, "highlightsEnabled", true),
            always_show: flag(value, "alwaysShow", false),
            root: known.then(|| LayoutNode::read(splits)),
        }
    }

    fn write(&self) -> Value {
        let mut object = Map::new();
        if let Some(title) = &self.custom_title {
            object.insert("title".to_owned(), json!(title));
        }
        if self.selected {
            object.insert("selected".to_owned(), json!(true));
        }
        object.insert(
            "highlightsEnabled".to_owned(),
            json!(self.highlights_enabled),
        );
        object.insert("alwaysShow".to_owned(), json!(self.always_show));
        if let Some(root) = &self.root {
            object.insert("splits2".to_owned(), root.write());
        }
        Value::Object(object)
    }
}

impl TabDescriptor {
    /// An open tab with one split of a Twitch channel.
    #[must_use]
    pub fn twitch(channel: &str) -> Self {
        Self {
            custom_title: None,
            selected: true,
            highlights_enabled: true,
            always_show: false,
            root: Some(LayoutNode {
                flex_h: 1.0,
                flex_v: 1.0,
                node: Node::Split(SplitDescriptor {
                    kind: "twitch".to_owned(),
                    channel: channel.to_owned(),
                    ..SplitDescriptor::default()
                }),
            }),
        }
    }
}

/// How many splits a tab has, twice, and one more for each of `channel` that has filters. `None`
/// for a tab without the channel.
fn score(root: &LayoutNode, channel: &str) -> Option<usize> {
    fn visit(node: &Node, channel: &str, score: &mut usize, found: &mut bool) {
        match node {
            Node::Split(split) => {
                *score += 2;
                if split.channel == channel {
                    *found = true;
                    *score += usize::from(!split.filters.is_empty());
                }
            }
            Node::Container { items, .. } => {
                for item in items {
                    visit(&item.node, channel, score, found);
                }
            }
        }
    }
    let (mut score, mut found) = (0, false);
    visit(&root.node, channel, &mut score, &mut found);
    found.then_some(score)
}

impl WindowLayout {
    /// Only the main window, with a tab for each of these Twitch channels
    /// (`Args::makeCustomChannelLayout`). It stays where it was in `saved`.
    #[must_use]
    pub fn of_channels(channels: &[String], saved: Option<&Self>) -> Self {
        let windows = saved.map_or(&[][..], |saved| &saved.windows);
        let main = windows
            .iter()
            .find(|window| window.kind == WindowType::Main);
        let unknown = Rect {
            x: -1,
            y: -1,
            width: -1,
            height: -1,
        };
        let tabs = channels.iter().enumerate().map(|(index, channel)| {
            let selected = index == 0;
            TabDescriptor {
                selected,
                ..TabDescriptor::twitch(channel)
            }
        });
        Self {
            windows: vec![WindowDescriptor {
                kind: WindowType::Main,
                state: WindowState::Normal,
                geometry: main.map_or(unknown, |window| window.geometry),
                popup_id: None,
                tabs: tabs.collect(),
            }],
            ..Self::default()
        }
    }

    /// Opens the tab of the main window that shows this Twitch channel best, or a new one
    /// (`activateOrAddChannel`). The one with the fewest splits is best.
    pub fn activate_or_add(&mut self, channel: &str) {
        if channel.starts_with(['/', '$']) {
            tracing::warn!("only Twitch channels can be opened at the start");
            return;
        }
        let mut windows = self.windows.iter_mut();
        let Some(main) = windows.find(|window| window.kind == WindowType::Main) else {
            let main = Self::of_channels(&[channel.to_owned()], None);
            self.windows.extend(main.windows);
            return;
        };
        for tab in &mut main.tabs {
            tab.selected = false;
        }
        let tabs = main.tabs.iter_mut();
        let scored = tabs.filter_map(|tab| Some((score(tab.root.as_ref()?, channel)?, tab)));
        match scored.min_by_key(|(score, _)| *score) {
            Some((_, tab)) => tab.selected = true,
            None => main.tabs.push(TabDescriptor::twitch(channel)),
        }
    }

    /// Reads the file's text. A second main window becomes a popup, and only one tab of a
    /// window stays selected.
    ///
    /// # Errors
    /// If `text` is not a JSON object with a `windows` array.
    pub fn parse(text: &str) -> io::Result<Self> {
        let document: Value =
            serde_json::from_str(text).map_err(|error| invalid(error.to_string()))?;
        let windows = document["windows"]
            .as_array()
            .ok_or_else(|| invalid("there is no `windows` array"))?;
        let mut layout = Self::default();
        let mut has_main = false;
        for value in windows {
            let mut kind = WindowType::Popup;
            if value["type"] == "main" && !has_main {
                kind = WindowType::Main;
                has_main = true;
            }
            let state = match value["state"].as_str() {
                Some("minimized") => WindowState::Minimized,
                Some("maximized") => WindowState::Maximized,
                _ => WindowState::Normal,
            };
            let mut selected = false;
            let tabs = array(value, "tabs")
                .iter()
                .map(|tab| {
                    let mut tab = TabDescriptor::read(tab);
                    tab.selected &= !selected;
                    selected |= tab.selected;
                    tab
                })
                .collect();
            let popup = &value["emotePopup"];
            layout.emote_popup = Rect {
                x: integer(popup, "x", 0),
                y: integer(popup, "y", 0),
                width: integer(popup, "width", 0),
                height: integer(popup, "height", 0),
            };
            layout.windows.push(WindowDescriptor {
                kind,
                state,
                geometry: Rect {
                    x: integer(value, "x", -1),
                    y: integer(value, "y", -1),
                    width: integer(value, "width", -1),
                    height: integer(value, "height", -1),
                },
                popup_id: value["popupID"].as_i64(),
                tabs,
            });
        }
        Ok(layout)
    }

    /// The document as the C++ application writes it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let popup = self.emote_popup;
        let windows: Vec<Value> = self
            .windows
            .iter()
            .map(|window| {
                let tabs: Vec<Value> = window.tabs.iter().map(TabDescriptor::write).collect();
                let kind = match window.kind {
                    WindowType::Main => "main",
                    WindowType::Popup => "popup",
                };
                let mut object = json!({
                    "type": kind,
                    "x": window.geometry.x,
                    "y": window.geometry.y,
                    "width": window.geometry.width,
                    "height": window.geometry.height,
                    "emotePopup": {
                        "x": popup.x,
                        "y": popup.y,
                        "width": popup.width,
                        "height": popup.height,
                    },
                    "tabs": tabs,
                });
                match window.state {
                    WindowState::Normal => {}
                    WindowState::Minimized => object["state"] = json!("minimized"),
                    WindowState::Maximized => object["state"] = json!("maximized"),
                }
                if let Some(id) = window.popup_id {
                    object["popupID"] = json!(id);
                }
                object
            })
            .collect();
        json!({ "windows": windows })
    }

    /// Loads `file`.
    ///
    /// # Errors
    /// If the file can't be read or isn't a layout.
    pub fn load(file: &Path) -> io::Result<Self> {
        Self::parse(&fs::read_to_string(file)?)
    }

    /// Writes `file` atomically, keeping backups of what was there.
    ///
    /// # Errors
    /// If writing fails; the old file is then still in place.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let contents = serde_json::to_vec_pretty(&self.to_json())
            .map_err(|error| invalid(error.to_string()))?;
        replace_with_backups(file, &contents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"windows":[
        {"type":"main","state":"maximized","x":1,"y":2,"width":300,"height":500,"tabs":[
            {"selected":true,"title":"chat","splits2":{"type":"horizontal","items":[
                {"type":"split","flexh":2,"data":{"type":"dgg","name":"dgg"}},
                {"type":"split","data":{"type":"kick","channel":"a","roomID":7}}
            ]}},
            {"selected":true}
        ]},
        {"type":"main"}
    ]}"#;

    #[test]
    fn opens_the_best_tab_of_a_channel_or_adds_one() {
        let two = LayoutNode {
            flex_h: 1.0,
            flex_v: 1.0,
            node: Node::Container {
                vertical: false,
                items: ["a", "b"]
                    .into_iter()
                    .filter_map(|name| TabDescriptor::twitch(name).root)
                    .collect(),
            },
        };
        let channels = ["b".to_owned(), "c".to_owned()];
        let mut layout = WindowLayout::of_channels(&channels, None);
        layout.windows[0].tabs[0].root = Some(two);
        layout.windows[0].tabs.push(TabDescriptor::twitch("a"));
        let selected = |layout: &WindowLayout| {
            let tabs = layout.windows[0].tabs.iter();
            let selected = tabs.map(|tab| tab.selected);
            selected.collect::<Vec<_>>()
        };
        layout.activate_or_add("b");
        assert_eq!(selected(&layout), [true, false, false]);
        layout.activate_or_add("a");
        assert_eq!(selected(&layout), [false, false, true]);
        layout.activate_or_add("d");
        assert_eq!(selected(&layout), [false, false, false, true]);
        layout.activate_or_add("/live");
        assert_eq!(selected(&layout), [false, false, false, true]);
    }

    #[test]
    fn a_layout_of_channels_keeps_the_place() {
        let saved = WindowLayout::parse(SAMPLE).unwrap();
        let channels = ["a".to_owned(), "b".to_owned()];
        let layout = WindowLayout::of_channels(&channels, Some(&saved));
        assert_eq!(layout.windows.len(), 1);
        assert_eq!(layout.windows[0].geometry, saved.windows[0].geometry);
        let tabs = &layout.windows[0].tabs;
        assert!(tabs[0].selected && !tabs[1].selected);
    }

    #[test]
    fn reads_windows_tabs_and_splits() {
        let layout = WindowLayout::parse(SAMPLE).unwrap();
        assert_eq!(layout.windows.len(), 2);
        assert_eq!(layout.windows[1].kind, WindowType::Popup);
        assert_eq!(layout.windows[1].geometry.x, -1);
        let tabs = &layout.windows[0].tabs;
        assert!(tabs[0].selected && !tabs[1].selected);
        assert!(tabs[0].highlights_enabled);
        let Some(LayoutNode {
            node: Node::Container { vertical, items },
            ..
        }) = &tabs[0].root
        else {
            unreachable!("the first tab has two splits");
        };
        assert!(!vertical);
        assert!((items[0].flex_h - 2.0).abs() < f64::EPSILON);
        assert!(matches!(&items[1].node, Node::Split(s) if s.channel == "a" && s.kick_ids.0 == 7));
    }

    #[test]
    fn writing_and_reading_again_changes_nothing() {
        let layout = WindowLayout::parse(SAMPLE).unwrap();
        let again = WindowLayout::parse(&layout.to_json().to_string()).unwrap();
        assert_eq!(layout, again);
    }

    #[test]
    fn a_file_without_windows_is_an_error() {
        assert!(WindowLayout::parse("{}").is_err());
        assert!(WindowLayout::parse("[").is_err());
    }
}
