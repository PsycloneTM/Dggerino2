// SPDX-License-Identifier: MIT
//! The table pages of the settings window: Nicknames, Commands, Highlights, Ignores, Filters,
//! Hotkeys and Moderation. Every table is a JSON list, kept as C++ keeps it, so that values this
//! port doesn't know survive an edit.

use std::sync::{PoisonError, RwLockReadGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use chat_rules::commands::UserCommands;
use chat_rules::filters::{FilterRecord, SavedFilter};
use chat_rules::hotkeys::HotkeyCategory;
use chat_rules::keymap::Keymap;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, KeyDownEvent, PathPromptOptions, Stateful, div, rgb, rgba};
use serde_json::{Map, Value, json};

use super::ChatWindow;
use super::dialogs::ColorTarget;
use super::pages::{self, CACHE_PATH, CHANNELS};
use super::settings::Page;
use crate::appearance::{FONT_FAMILY, LINE_COLOR, SEARCH_NAME, SEARCH_URL};
use chat_rules::highlights::SavedHighlight;

use crate::saved::{self, ALWAYS_PLAY_SOUND, EXCLUDE_OWN, FILTERS, LONG_ALERTS, save_value};

const NICKNAMES: &str = saved::NICKNAMES;
const COMMANDS: &str = "/commands";
pub(super) const HIGHLIGHTS: &str = "/highlighting/highlights2";
const BLACKLIST: &str = "/highlighting/blacklist";
const IGNORES: &str = "/ignore/phrases";
const HOTKEYS: &str = "/hotkeys";
const ACTIONS: &str = "/moderation/actions";
const LOG_CHANNELS: &str = "/logging/channels";
const LOG_ENABLED: &str = "/logging/enabled";
const LOG_PATH: &str = "/logging/path";
const LOG_FORMAT: &str = "/logging/logTimestampFormat";
const LOG_ONLY_LISTED: &str = "/logging/onlyLogListedChannels";
const LOG_SEPARATE: &str = "/logging/separatelyStoreStreamLogs";

const LISTS: [&str; 9] = [
    NICKNAMES,
    COMMANDS,
    HIGHLIGHTS,
    BLACKLIST,
    IGNORES,
    FILTERS,
    HOTKEYS,
    ACTIONS,
    LOG_CHANNELS,
];

/// The built-in highlights, in the engine's order.
const BUILT_IN: [&str; 10] = [
    "whispers",
    "yourusername",
    "yourmessages",
    "dggsubscription",
    "dgggift",
    "dggdonation",
    "dggspotlight",
    "dggbroadcast",
    "dggxpost",
    "dggvestaboard",
];

const TIMESTAMP_FORMATS: [&str; 4] = ["hh:mm:ss", "hh:mm", "h:mm:ss a", "h:mm a"];

/// A text cell being edited.
pub(super) struct Cell {
    path: &'static str,
    row: usize,
    key: &'static str,
    /// What the box held when last looked at.
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Editable text.
    Text,
    /// Text that can't be changed.
    Fixed,
    Check,
    /// The sound of a highlight: on is the default ping.
    Sound,
    /// What a highlight looks for.
    HighlightName,
    /// Whether a filter parses.
    Valid,
}

#[derive(Debug, Clone, Copy)]
struct Column {
    title: &'static str,
    key: &'static str,
    kind: Kind,
    /// Zero shares what is left.
    width: f32,
}

const fn column(title: &'static str, key: &'static str, kind: Kind, width: f32) -> Column {
    Column {
        title,
        key,
        kind,
        width,
    }
}

fn columns(path: &str) -> Vec<Column> {
    use Kind::{Check, Fixed, HighlightName, Sound, Text, Valid};
    match path {
        CHANNELS => vec![column("Twitch channels", "name", Text, 0.0)],
        NICKNAMES => vec![
            column("Username", "name", Text, 0.0),
            column("Nickname", "replace", Text, 0.0),
            column("Enable regex", "isRegex", Check, 90.0),
            column("Case-sensitive", "isCaseSensitive", Check, 100.0),
        ],
        COMMANDS => vec![
            column("Trigger", "name", Text, 100.0),
            column("Command", "func", Text, 0.0),
            column("In message menu", "showInMsgContextMenu", Check, 120.0),
        ],
        HIGHLIGHTS => vec![
            column("Enabled", "enabled", Check, 58.0),
            column("Highlight", "", HighlightName, 0.0),
            column("Regex", "regex", Check, 48.0),
            column("Case", "caseSensitive", Check, 42.0),
            column("Mentions", "showInMentions", Check, 68.0),
            column("Flash", "alert", Check, 44.0),
            column("Sound", "sound", Sound, 50.0),
            column("Color (#AARRGGBB)", "backgroundColor", Text, 138.0),
        ],
        BLACKLIST => vec![
            column("Username", "pattern", Text, 0.0),
            column("Enable regex", "regex", Check, 90.0),
        ],
        IGNORES => vec![
            column("Pattern", "pattern", Text, 0.0),
            column("Regex", "regex", Check, 52.0),
            column("Case-sensitive", "caseSensitive", Check, 100.0),
            column("Block", "isBlock", Check, 48.0),
            column("Replacement", "replaceWith", Text, 110.0),
        ],
        FILTERS => vec![
            column("Name", "name", Text, 150.0),
            column("Filter", "filter", Text, 0.0),
            column("Valid", "", Valid, 100.0),
        ],
        HOTKEYS => vec![
            column("Hotkey name", "name", Fixed, 0.0),
            column("Keybinding", "keySequence", Text, 0.0),
        ],
        ACTIONS => vec![
            column("Action", "pattern", Text, 0.0),
            column("Icon URL", "icon", Text, 0.0),
        ],
        _ => vec![column("Channels", "channelName", Text, 0.0)],
    }
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The key the name cell of a highlight edits; `None` for a built-in one.
fn highlight_key(row: &Value) -> Option<&'static str> {
    if BUILT_IN.contains(&text_of(row, "id")) {
        return None;
    }
    Some(match text_of(row, "type") {
        "user" => "username",
        "filter" => "filterText",
        _ => "pattern",
    })
}

/// What a box shows where nothing is saved, as the engine reads it.
fn default_flag(path: &str, row: &Value, key: &str) -> bool {
    let id = text_of(row, "id");
    match (path, key) {
        (HIGHLIGHTS, "enabled") => id != "yourmessages",
        (HIGHLIGHTS, "showInMentions" | "alert") => {
            id == "yourusername" || highlight_key(row).is_some()
        }
        (HIGHLIGHTS, "sound") => id == "yourusername",
        (IGNORES, "caseSensitive") => true,
        _ => false,
    }
}

fn flag_of(path: &str, row: &Value, key: &str) -> bool {
    if key == "sound" {
        return row
            .get(key)
            .and_then(Value::as_str)
            .map_or_else(|| default_flag(path, row, key), |sound| !sound.is_empty());
    }
    row.get(key)
        .and_then(Value::as_bool)
        .unwrap_or_else(|| default_flag(path, row, key))
}

/// `#AARRGGBB` or `#RRGGBB` as GPUI's `0xRRGGBBAA`.
fn swatch(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    let number = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some((number << 8) | 0xff),
        8 => Some(number.rotate_left(8)),
        _ => None,
    }
}

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    format!("{nanos:x}")
}

/// Every built-in highlight gets a row, listed or not.
fn with_built_ins(mut rows: Vec<Value>) -> Vec<Value> {
    for id in BUILT_IN {
        if !rows.iter().any(|row| text_of(row, "id") == id) {
            rows.push(json!({ "id": id }));
        }
    }
    rows
}

fn hotkey_rows(keymap: &Keymap) -> Vec<Value> {
    keymap
        .hotkeys()
        .iter()
        .filter_map(|hotkey| serde_json::to_value(hotkey).ok())
        .collect()
}

/// `/hotkeys` as C++ writes it: an object by name, and the defaults it has seen.
fn hotkey_object(rows: &[Value]) -> Value {
    let mut object = Map::new();
    object.insert(
        "addedDefaults".to_owned(),
        Keymap::default_names(cfg!(target_os = "macos")).into(),
    );
    for row in rows {
        object.insert(
            text_of(row, "name").to_owned(),
            json!({
                "category": text_of(row, "category"),
                "keySequence": text_of(row, "keySequence"),
                "action": text_of(row, "action"),
                "arguments": row.get("arguments").cloned().unwrap_or_else(|| json!([])),
            }),
        );
    }
    Value::Object(object)
}

/// What C++ starts `/appearance/messages/lastMessageColor` at.
const DEFAULT_LINE_COLOR: &str = "#7f2026";

impl ChatWindow {
    pub(super) fn commands(&self) -> RwLockReadGuard<'_, UserCommands> {
        let commands = self.rules.commands.read();
        commands.unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what the table pages edit, when the settings window opens.
    pub(super) fn load_tables(&mut self) {
        let store = self
            .settings_file
            .as_ref()
            .and_then(|file| app_core::SettingsStore::load(file).ok());
        let value = |path: &str| store.as_ref().and_then(|store| store.value(path));
        let list = |path: &str| match value(path) {
            Some(Value::Array(rows)) => rows,
            _ => Vec::new(),
        };
        let mut tables = std::collections::HashMap::new();
        for path in LISTS {
            let rows = match path {
                // as saved, so that an edit keeps what this port can't read
                COMMANDS => self
                    .settings_file
                    .as_ref()
                    .map_or_else(Vec::new, |file| saved::command_entries(file)),
                HOTKEYS => hotkey_rows(&self.rules.hotkeys()),
                HIGHLIGHTS => with_built_ins(list(path)),
                _ => list(path),
            };
            tables.insert(path, Value::Array(rows));
        }
        for path in [
            LOG_ENABLED,
            LOG_ONLY_LISTED,
            LOG_SEPARATE,
            EXCLUDE_OWN,
            ALWAYS_PLAY_SOUND,
            LONG_ALERTS,
        ] {
            let on = value(path) == Some(Value::Bool(true));
            tables.insert(path, on.into());
        }
        let log_path = value(LOG_PATH).unwrap_or_else(|| "".into());
        tables.insert(LOG_PATH, log_path);
        let format = value(LOG_FORMAT).unwrap_or_else(|| TIMESTAMP_FORMATS[0].into());
        tables.insert(LOG_FORMAT, format);
        for (path, default) in pages::defaults() {
            tables.insert(path, value(path).unwrap_or(default));
        }
        let color = value(LINE_COLOR).unwrap_or_else(|| DEFAULT_LINE_COLOR.into());
        tables.insert(LINE_COLOR, color);
        for path in [SEARCH_URL, SEARCH_NAME] {
            tables.insert(path, value(path).unwrap_or_else(|| "".into()));
        }
        // a list of names, edited as rows
        let channels = list(CHANNELS)
            .into_iter()
            .map(|name| json!({ "name": name }))
            .collect();
        tables.insert(CHANNELS, Value::Array(channels));
        let family = value(FONT_FAMILY).unwrap_or_else(|| crate::fonts::DEFAULT_FAMILY.into());
        tables.insert(FONT_FAMILY, family);
        self.tables = tables;
        self.table_row = None;
    }

    pub(super) fn rows(&self, path: &str) -> &[Value] {
        self.tables
            .get(path)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Saves a value and puts it in use.
    pub(super) fn put(&mut self, path: &'static str, value: Value, cx: &mut Context<Self>) {
        self.tables.insert(path, value.clone());
        let rows = value.as_array().map_or(&[][..], Vec::as_slice);
        match path {
            COMMANDS => {
                let stored = self.rules.set_commands(rows);
                if let Some(file) = &self.settings_file {
                    save_value(&file.with_file_name("commands.json"), COMMANDS, stored);
                }
            }
            HOTKEYS => {
                let object = hotkey_object(rows);
                self.rules.set_hotkeys(&object);
                self.save(path, object);
            }
            CHANNELS => {
                let names: Vec<Value> =
                    rows.iter().map(|row| text_of(row, "name").into()).collect();
                self.save(path, names.into());
            }
            LINE_COLOR | SEARCH_URL | SEARCH_NAME => {
                self.appearance.set_option(path, &value);
                self.save(path, value);
                self.apply_display(cx);
            }
            FONT_FAMILY => {
                self.appearance.set_option(path, &value);
                self.save(path, value);
                self.apply_scale(cx);
            }
            ALWAYS_PLAY_SOUND | LONG_ALERTS => {
                self.rules
                    .set_alert_option(path, value == Value::Bool(true));
                self.save(path, value);
            }
            EXCLUDE_OWN => {
                self.rules.set_excludes_own(value == Value::Bool(true));
                self.save(path, value);
            }
            crate::links::OPEN_PRIVATE | crate::links::SEARCH_PRIVATE => {
                crate::links::configure(path, value == Value::Bool(true));
                self.save(path, value);
            }
            CACHE_PATH => {
                self.use_cache_path(value.as_str().unwrap_or_default());
                self.save(path, value);
            }
            _ => {
                self.rules.set_list(path, rows);
                self.save(path, value);
            }
        }
        if matches!(path, FILTERS | EXCLUDE_OWN) {
            self.refresh_filters(cx);
        }
        cx.notify();
    }

    /// Puts `value` under `key` in row `row` of a table.
    pub(super) fn set_cell(
        &mut self,
        path: &'static str,
        row: usize,
        key: &'static str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        self.edit_rows(path, cx, |rows| {
            if let Some(Value::Object(row)) = rows.get_mut(row) {
                row.insert(key.to_owned(), value);
            }
        });
    }

    fn edit_rows(
        &mut self,
        path: &'static str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Value>),
    ) {
        let mut rows = self.rows(path).to_vec();
        change(&mut rows);
        self.put(path, Value::Array(rows), cx);
    }

    /// The box of the edited cell changed, or only blinked.
    pub(super) fn cell_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.cell_input.read(cx).content.to_string();
        let Some(cell) = &mut self.cell else {
            return;
        };
        if cell.text == text {
            return;
        }
        cell.text.clone_from(&text);
        let (path, row, key) = (cell.path, cell.row, cell.key);
        // no key: a lone value, not a cell of a table
        if key.is_empty() {
            self.put(path, text.into(), cx);
            return;
        }
        self.edit_rows(path, cx, |rows| {
            if let Some(Value::Object(row)) = rows.get_mut(row) {
                row.insert(key.to_owned(), text.into());
            }
        });
    }

    /// A box for one text value.
    pub(super) fn text_field(
        &self,
        path: &'static str,
        hint: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let text = self.text_value(path);
        let shown = if text.is_empty() {
            hint.to_owned()
        } else {
            text.clone()
        };
        let field = div()
            .id(path)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .min_h(self.scaled(24.0))
            .px(self.scaled(6.0))
            .bg(rgb(0x33_33_33))
            .border_1()
            .border_color(rgb(0x55_55_55))
            .overflow_hidden();
        if !enabled {
            return field.opacity(0.4).child(shown);
        }
        if self.cell.as_ref().is_some_and(|cell| cell.path == path) {
            return field
                .child(self.cell_input.clone())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                        this.cell = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }));
        }
        field.cursor_text().child(shown).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                this.cell = Some(Cell {
                    path,
                    row: 0,
                    key: "",
                    text: text.clone(),
                });
                this.cell_input.update(cx, |input, cx| {
                    input.set_placeholder(hint.to_owned(), cx);
                    input.set_text(&text, window, cx);
                });
                let focus = this.cell_input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                cx.notify();
            },
        ))
    }

    pub(super) fn settings_check(&self, on: bool) -> Div {
        div()
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            .w(self.scaled(14.0))
            .h(self.scaled(14.0))
            .line_height(self.scaled(12.0))
            .bg(rgb(0x55_55_55))
            .child(if on { "✓" } else { "" })
    }

    /// A grey button of the settings window; greyed and inert when not `enabled`.
    pub(super) fn settings_button(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .justify_center()
            .min_w(self.scaled(76.0))
            .px(self.scaled(10.0))
            .py(self.scaled(2.0))
            .items_center()
            .bg(super::settings::face())
            .border_1()
            .rounded(self.scaled(3.0))
            .border_color(super::settings::bevel())
            .shadow(super::settings::ring(
                self.scaled(1.0),
                super::settings::RING,
            ))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0x66_66_66)))
            })
            .when(!enabled, |button| button.opacity(0.4))
            .child(label)
    }

    fn table_cell(
        &self,
        path: &'static str,
        index: usize,
        row: &Value,
        column: Column,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let cell = div()
            .id((column.title, index))
            .flex()
            .items_center()
            .min_h(self.scaled(26.0))
            .px(self.scaled(5.0))
            .border_r_1()
            .border_color(rgb(0x11_11_11))
            .overflow_hidden();
        let cell = if column.width > 0.0 {
            cell.flex_none().w(self.scaled(column.width))
        } else {
            cell.flex_1().min_w_0()
        };
        let (key, editable) = match column.kind {
            Kind::Check | Kind::Sound => {
                let on = flag_of(path, row, column.key);
                let key = column.key;
                let sound = column.kind == Kind::Sound;
                return cell
                    .justify_center()
                    .cursor_pointer()
                    .child(self.settings_check(on))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.table_row = Some(index);
                        this.edit_rows(path, cx, |rows| {
                            if let Some(Value::Object(row)) = rows.get_mut(index) {
                                let value = if sound {
                                    Value::from(if on { "" } else { "001-ping2" })
                                } else {
                                    Value::from(!on)
                                };
                                row.insert(key.to_owned(), value);
                            }
                        });
                    }));
            }
            Kind::Valid => {
                let record = FilterRecord::from(SavedFilter {
                    name: String::new(),
                    filter: text_of(row, "filter").to_owned(),
                    id: String::new(),
                });
                return cell.child(if record.is_valid() {
                    "Valid"
                } else {
                    "Invalid"
                });
            }
            Kind::HighlightName => match highlight_key(row) {
                Some(key) => (key, true),
                None => ("id", false),
            },
            Kind::Text => (column.key, true),
            Kind::Fixed => (column.key, false),
        };
        let text = text_of(row, key).to_owned();
        if !editable {
            // a built-in highlight goes by its name, not by the ID shown here
            let built_in = column.kind == Kind::HighlightName && BUILT_IN.contains(&text.as_str());
            let label = built_in
                .then(|| serde_json::from_value::<SavedHighlight>(row.clone()).ok())
                .flatten()
                .map_or_else(|| text.clone(), |saved| saved.display_name().to_owned());
            return cell
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.table_row = Some(index);
                    this.cell = None;
                    cx.notify();
                }));
        }
        if self
            .cell
            .as_ref()
            .is_some_and(|cell| cell.path == path && cell.row == index && cell.key == key)
        {
            return cell.child(self.cell_input.clone()).on_key_down(cx.listener(
                |this, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                        this.cell = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                },
            ));
        }
        // a colour is picked, as C++ does, rather than typed into the cell
        if column.key == "backgroundColor" {
            let color = swatch(&text);
            return cell
                .cursor_pointer()
                .when_some(color, |cell, color| cell.bg(rgba(color)))
                .child(text.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.table_row = Some(index);
                    this.cell = None;
                    let target = ColorTarget::Cell {
                        path,
                        row: index,
                        key,
                    };
                    this.open_color_dialog(target, &text, cx);
                }));
        }
        cell.cursor_text().child(text.clone()).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                this.table_row = Some(index);
                this.cell = Some(Cell {
                    path,
                    row: index,
                    key,
                    text: text.clone(),
                });
                this.cell_input
                    .update(cx, |input, cx| input.set_text(&text, window, cx));
                let focus = this.cell_input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                cx.notify();
            },
        ))
    }

    /// The buttons over a table, which act on the selected row.
    fn table_buttons(&self, path: &'static str, cx: &mut Context<Self>) -> Div {
        let rows = self.rows(path);
        let selected = self.table_row.filter(|&row| row < rows.len());
        let built_in =
            path == HIGHLIGHTS && selected.is_some_and(|row| highlight_key(&rows[row]).is_none());
        let mut bar = div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(6.0))
            .pb(self.scaled(6.0));
        let adds: &[(&'static str, &'static str)] = match path {
            HOTKEYS => &[],
            HIGHLIGHTS => &[
                ("Add phrase", "message"),
                ("Add user", "user"),
                ("Add filter", "filter"),
            ],
            _ => &[("Add", "")],
        };
        for &(label, kind) in adds {
            bar = bar.child(
                self.settings_button(label, label, true)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let row = match path {
                            CHANNELS => json!({"name": "channel"}),
                            NICKNAMES => json!({"name": "Username", "replace": "Nickname",
                            "isRegex": false, "isCaseSensitive": false}),
                            COMMANDS => json!({"name": "/command",
                            "func": "I made a new command HeyGuys",
                            "showInMsgContextMenu": false}),
                            HIGHLIGHTS => json!({"id": new_id(), "type": kind,
                            "pattern": "my phrase", "username": "username",
                            "filterText": "message.content contains \"text\""}),
                            BLACKLIST => json!({"pattern": "blacklisted user", "regex": false}),
                            IGNORES => json!({"pattern": "my pattern", "regex": false,
                            "isBlock": true, "replaceWith": "", "caseSensitive": false}),
                            FILTERS => json!({"name": "My filter",
                            "filter": "message.content contains \"hello\"", "id": new_id()}),
                            ACTIONS => json!({"pattern": "/timeout {user} 10m", "icon": ""}),
                            _ => json!({"channelName": "destiny"}),
                        };
                        this.cell = None;
                        this.table_row = Some(this.rows(path).len());
                        this.edit_rows(path, cx, |rows| rows.push(row));
                    })),
            );
        }
        let removable = selected.is_some() && !built_in;
        bar = bar.child(
            self.settings_button("remove-row", "Remove", removable)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let Some(row) = selected.filter(|_| removable) else {
                        return;
                    };
                    this.cell = None;
                    this.table_row = None;
                    this.edit_rows(path, cx, |rows| {
                        rows.remove(row);
                    });
                })),
        );
        if path == HOTKEYS {
            return bar.child(
                self.settings_button("reset-hotkeys", "Reset to defaults", true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.cell = None;
                        this.table_row = None;
                        let rows = hotkey_rows(&Keymap::default());
                        this.put(HOTKEYS, Value::Array(rows), cx);
                    })),
            );
        }
        for (id, label, up) in [
            ("move-up", "Move up", true),
            ("move-down", "Move down", false),
        ] {
            let other = selected.and_then(|row| {
                if up {
                    row.checked_sub(1)
                } else {
                    Some(row + 1).filter(|&next| next < rows.len())
                }
            });
            bar = bar.child(self.settings_button(id, label, other.is_some()).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let (Some(row), Some(other)) = (selected, other) else {
                        return;
                    };
                    this.cell = None;
                    this.table_row = Some(other);
                    this.edit_rows(path, cx, |rows| rows.swap(row, other));
                }),
            ));
        }
        bar
    }

    fn table_line(
        &self,
        path: &'static str,
        index: usize,
        row: &Value,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .border_b_1()
            .border_color(rgb(0x11_11_11))
            .when(self.table_row == Some(index), |line| {
                line.bg(rgb(0x2a_4d_6e))
            })
            .children(
                columns(path)
                    .into_iter()
                    .map(|column| self.table_cell(path, index, row, column, cx)),
            )
    }

    pub(super) fn table(&self, path: &'static str, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let header = div()
            .flex()
            .bg(rgb(0x50_50_50))
            .children(columns(path).into_iter().map(|column| {
                let cell = div()
                    .flex()
                    .justify_center()
                    .py(self.scaled(3.0))
                    .overflow_hidden()
                    .child(column.title);
                if column.width > 0.0 {
                    cell.flex_none().w(self.scaled(column.width))
                } else {
                    cell.flex_1().min_w_0()
                }
            }));
        let shown: Vec<(usize, Value)> = self
            .rows(path)
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                query.is_empty()
                    || row.as_object().is_some_and(|row| {
                        row.values()
                            .filter_map(Value::as_str)
                            .any(|text| text.to_lowercase().contains(&query))
                    })
            })
            .map(|(index, row)| (index, row.clone()))
            .collect();
        let mut body = div().min_h(self.scaled(330.0)).bg(rgb(0x33_33_33));
        if path == HOTKEYS {
            for category in HotkeyCategory::all() {
                body = body.child(
                    div()
                        .px(self.scaled(5.0))
                        .py(self.scaled(4.0))
                        .text_size(self.scaled(20.0))
                        .child(category.display_name()),
                );
                for (index, row) in &shown {
                    if text_of(row, "category") == category.name() {
                        body = body.child(self.table_line(path, *index, row, cx));
                    }
                }
            }
        } else {
            for (index, row) in &shown {
                body = body.child(self.table_line(path, *index, row, cx));
            }
        }
        div()
            .child(self.table_buttons(path, cx))
            .child(header)
            .child(body)
    }

    pub(super) fn tab_bar(&self, names: &'static [&'static str], cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap(self.scaled(2.0))
            .pb(self.scaled(8.0))
            .children(names.iter().enumerate().map(|(index, &name)| {
                div()
                    .id(name)
                    .px(self.scaled(10.0))
                    .py(self.scaled(4.0))
                    .cursor_pointer()
                    .bg(if self.settings_tab == index {
                        rgb(0x55_55_55)
                    } else {
                        rgb(0x33_33_33)
                    })
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.settings_tab = index;
                        this.table_row = None;
                        this.cell = None;
                        this.dropdown = None;
                        cx.notify();
                    }))
            }))
    }

    pub(super) fn log_check(
        &self,
        path: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.tables.get(path) == Some(&Value::Bool(true));
        div()
            .id(label)
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .py(self.scaled(3.0))
            .cursor_pointer()
            .child(self.settings_check(on))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.put(path, Value::Bool(!on), cx);
            }))
    }

    fn set_log_format(&mut self, format: &'static str, cx: &mut Context<Self>) {
        self.put(LOG_FORMAT, format.into(), cx);
    }

    fn choose_log_directory(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let path = path.to_string_lossy().into_owned();
            // Fails only while shutting down.
            let _ = this.update(cx, |this, cx| this.put(LOG_PATH, path.into(), cx));
        })
        .detach();
    }

    fn logs_tab(&self, cx: &mut Context<Self>) -> Div {
        let directory = self
            .tables
            .get(LOG_PATH)
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .unwrap_or("the default folder")
            .to_owned();
        let custom = directory != "the default folder";
        let format = self
            .tables
            .get(LOG_FORMAT)
            .and_then(Value::as_str)
            .unwrap_or(TIMESTAMP_FORMATS[0])
            .to_owned();
        let choices = TIMESTAMP_FORMATS
            .map(|format| (format.to_owned(), format))
            .to_vec();
        div()
            .child(self.log_check(LOG_ENABLED, "Enable logging", cx))
            .child(format!(
                "Logs are saved at {directory}. They are saved as plain text files per channel, \
                 containing the messages with timestamps."
            ))
            .child(
                div()
                    .flex()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(4.0))
                    .child(
                        self.settings_button("log-directory", "Select log directory", true)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.choose_log_directory(cx);
                            })),
                    )
                    .child(self.settings_button("log-reset", "Reset", custom).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.put(LOG_PATH, "".into(), cx);
                        }),
                    )),
            )
            .child(self.dropdown(
                "Log file timestamp format",
                false,
                format,
                choices,
                Self::set_log_format,
                cx,
            ))
            .child(self.log_check(LOG_ONLY_LISTED, "Only log channels listed below", cx))
            .child(self.log_check(LOG_SEPARATE, "Store live stream logs as separate files", cx))
            .child(self.table(LOG_CHANNELS, cx))
    }

    /// The content of a table page.
    pub(super) fn table_page(&self, page: Page, cx: &mut Context<Self>) -> Div {
        let root = div().pt(self.scaled(8.0));
        let note = |text: &'static str| div().pb(self.scaled(6.0)).child(text);
        match page {
            Page::Nicknames => root
                .child(note(
                    "Nicknames do not work with features such as user highlights and filters. \
                     With those features you will still need to use the user's original name.",
                ))
                .child(self.table(NICKNAMES, cx)),
            Page::Commands => root
                .child(self.table(COMMANDS, cx))
                .child("{1} => first word    {1+} => first word and after    {{ => {"),
            Page::Highlights => {
                let root = root.child(self.tab_bar(&["Highlights", "Blacklisted Users"], cx));
                let page = if self.settings_tab == 0 {
                    root.child(note(
                        "Highlights are evaluated from top to bottom. Filter highlights are \
                         handy for advanced highlights.",
                    ))
                    .child(self.table(HIGHLIGHTS, cx))
                } else {
                    root.child(note("Messages from these users are never highlighted."))
                        .child(self.table(BLACKLIST, cx))
                };
                // `HighlightingPage.cpp` puts these below both tabs
                page.child(self.log_check(
                    ALWAYS_PLAY_SOUND,
                    "Play highlight sound even when Chatterino is focused",
                    cx,
                ))
                .child(self.log_check(
                    LONG_ALERTS,
                    "Flash taskbar only stops highlighting when Chatterino is focused",
                    cx,
                ))
            }
            Page::Ignores => root
                .child(note(
                    "Ignore messages based on certain patterns. Replacements are saved, but \
                     only blocking is applied so far.",
                ))
                .child(self.table(IGNORES, cx)),
            Page::Filters => root
                .child(note(
                    "Pick the filters of a split with \"Set filters\" in its menu.",
                ))
                .child(self.table(FILTERS, cx))
                .child(self.log_check(EXCLUDE_OWN, "Do not filter my own messages", cx)),
            Page::Hotkeys => root.child(self.table(HOTKEYS, cx)),
            Page::Moderation => {
                let root = root.child(self.tab_bar(&["Logs", "Moderation buttons"], cx));
                if self.settings_tab == 0 {
                    root.child(note("Chat logs aren't written by this version yet."))
                        .child(self.logs_tab(cx))
                } else {
                    root.child(note("Moderation buttons aren't shown in chat yet."))
                        .child(self.table(ACTIONS, cx))
                }
            }
            _ => root,
        }
    }
}
