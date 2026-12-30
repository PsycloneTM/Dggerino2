// SPDX-License-Identifier: MIT
//! The table pages of the settings window: Nicknames, Commands, Highlights, Ignores, Filters,
//! Hotkeys and Moderation. Every table is a JSON list, kept as C++ keeps it, so that values this
//! port doesn't know survive an edit.

use std::path::Path;
use std::sync::{Mutex, PoisonError, RwLockReadGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use chat_rules::commands::UserCommands;
use chat_rules::filters::{Filter, FilterRecord, SavedFilter};
use chat_rules::hotkeys::HotkeyCategory;
use chat_rules::keymap::Keymap;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, HighlightStyle, InteractiveText, KeyDownEvent, PathPromptOptions,
    Pixels, Stateful, StyledText, UnderlineStyle, div, linear_color_stop, linear_gradient, point,
    px, rgb,
};
use serde_json::{Map, Value, json};

use super::ChatWindow;
use super::lists::{FAVOURITE_EMOJIS, FAVOURITE_EMOTES};
use super::moderation::ACTIONS;
use super::pages::{self, CACHE_PATH, CHANNELS};
use super::settings::{DESCRIPTION_LINE_HEIGHT, Page, UNIX_CONTROLS};
use crate::appearance::{FONT_FAMILY, LINE_COLOR, SEARCH_NAME, SEARCH_URL};
use chat_rules::highlights::SavedHighlight;

use crate::saved::{self, ALWAYS_PLAY_SOUND, EXCLUDE_OWN, FILTERS, LONG_ALERTS, save_value};

/// The text of what can't be used, `QPalette::Disabled`.
const GREYED: u32 = 0x7f_7f_7f;
const HEADER_HEIGHT: f32 = 22.0;
const ROW_HEIGHT: f32 = 30.0;

const NICKNAMES: &str = saved::NICKNAMES;
const COMMANDS: &str = "/commands";
pub(super) const HIGHLIGHTS: &str = "/highlighting/highlights2";
pub(super) const FILTERS_PATH: &str = FILTERS;
const BLACKLIST: &str = "/highlighting/blacklist";
const IGNORES: &str = "/ignore/phrases";
pub(super) const HOTKEYS: &str = "/hotkeys";
const LOG_CHANNELS: &str = "/logging/channels";
const LOG_ENABLED: &str = "/logging/enabled";
pub(super) const LOG_PATH: &str = "/logging/path";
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

const LOG_TWITCH_TIME: &str = "/logging/tryUseTwitchTimestamps";
const TIMEOUTS: &str = "/timeouts/timeoutButtons";
const BLOCKED_USERS: &str = "/ignore/enableTwitchBlockedUsers";
const SHOW_BLOCKED: &str = "/ignore/showBlockedUsers";
const SHOW_BLOCKED_CHOICES: [&str; 3] = ["Never", "If you are Moderator", "If you are Broadcaster"];

const DEFAULT_TIMESTAMP: &str = "hh:mm:ss";
const TIMESTAMP_FORMATS: [&str; 13] = [
    "Disable",
    "h:mm",
    "hh:mm",
    "h:mm a",
    "hh:mm a",
    "h:mm:ss",
    "hh:mm:ss",
    "h:mm:ss a",
    "hh:mm:ss a",
    "h:mm:ss.zzz",
    "h:mm:ss.zzz a",
    "hh:mm:ss.zzz",
    "hh:mm:ss.zzz a",
];

const REGEX_INFO: &str = "https://chatterino.com/help/regex";
const FILTER_INFO: &str = "https://wiki.chatterino.com/Filters";
const COMMAND_INFO: &str = "https://chatterino.com/help/commands";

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
    use Kind::{Check, Fixed, Text, Valid};
    match path {
        CHANNELS => vec![column("Twitch channels", "name", Text, 0.0)],
        NICKNAMES => vec![
            column("Username", "name", Text, 0.0),
            column("Nickname", "replace", Text, 0.0),
            column("Enable regex", "isRegex", Check, 90.0),
            column("Case-sensitive", "isCaseSensitive", Check, 100.0),
        ],
        COMMANDS => vec![
            column("Trigger", "name", Text, 99.0),
            column("Command", "func", Text, 0.0),
            column(
                "Show In\nMessage Menu",
                "showInMsgContextMenu",
                Check,
                101.0,
            ),
        ],
        BLACKLIST => vec![
            column("Username", "pattern", Text, 0.0),
            column("Enable regex", "regex", Check, 90.0),
        ],
        IGNORES => vec![
            column("Pattern", "pattern", Text, 0.0),
            column("Regex", "regex", Check, 45.0),
            column("Case-sensitive", "caseSensitive", Check, 97.0),
            column("Block", "isBlock", Check, 41.0),
            column("Replacement", "replaceWith", Text, 91.0),
        ],
        FILTERS => vec![
            column("Name", "name", Text, 149.0),
            column("Filter", "filter", Text, 0.0),
            column("Valid", "", Valid, 126.0),
        ],
        HOTKEYS => vec![
            column("Hotkey name", "name", Fixed, 197.0),
            column("Keybinding", "keySequence", Fixed, 0.0),
        ],
        ACTIONS => vec![
            column("Action", "pattern", Text, 0.0),
            column("Icon", "icon", Text, 0.0),
        ],
        _ => vec![column("Twitch channels", "channelName", Text, 0.0)],
    }
}

pub(super) fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

/// What a box shows where nothing is saved, as the engine reads it.
fn default_flag(path: &str, key: &str) -> bool {
    matches!((path, key), (IGNORES, "caseSensitive"))
}

fn flag_of(path: &str, row: &Value, key: &str) -> bool {
    row.get(key)
        .and_then(Value::as_bool)
        .unwrap_or_else(|| default_flag(path, key))
}

pub(super) fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    format!("{nanos:x}")
}

/// Every built-in highlight gets a row, listed or not.
fn with_built_ins(mut rows: Vec<Value>) -> Vec<Value> {
    for id in SavedHighlight::built_in_ids() {
        if !rows.iter().any(|row| text_of(row, "id") == id) {
            rows.push(json!({ "id": id }));
        }
    }
    rows
}

/// By name, as C++ lists them: it reads them back from an object of the settings.
fn hotkey_rows(keymap: &Keymap) -> Vec<Value> {
    let mut rows: Vec<Value> = keymap
        .hotkeys()
        .iter()
        .filter_map(|hotkey| serde_json::to_value(hotkey).ok())
        .collect();
    rows.sort_by(|a, b| text_of(a, "name").cmp(text_of(b, "name")));
    rows
}

/// A key sequence as `QKeySequence` writes it for the table.
fn shown_keys(keys: &str) -> String {
    keys.replace("Escape", "Esc")
        .replace("Delete", "Del")
        .replace("Insert", "Ins")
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

/// The line saying how much room the logs in `directory` take, as `fetchLogDirectorySize`.
/// Counted once for each directory: nothing here writes logs yet.
fn log_space(directory: &str) -> String {
    static COUNTED: Mutex<Option<(String, String)>> = Mutex::new(None);
    let mut counted = COUNTED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((of, line)) = counted.as_ref()
        && of == directory
    {
        return line.clone();
    }
    let size = format_size(directory_size(Path::new(directory)));
    let line = format!("Your logs currently take up {size} of space");
    *counted = Some((directory.to_owned(), line.clone()));
    line
}

/// The bytes of the files under `directory`; links aren't followed.
fn directory_size(directory: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(data) if data.is_dir() => directory_size(&entry.path()),
            Ok(data) if data.is_file() => data.len(),
            _ => 0,
        })
        .sum()
}

/// As `formatSize`: two decimals in the largest unit under 1024 of them.
#[expect(clippy::cast_precision_loss, reason = "shown with two decimals")]
fn format_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    let mut units = ["Bytes", "KB", "MB", "GB", "TB", "PB"].into_iter();
    let mut unit = units.next().unwrap_or_default();
    while size >= 1024.0 {
        let Some(next) = units.next() else { break };
        unit = next;
        size /= 1024.0;
    }
    format!("{size:.2} {unit}")
}

/// The strip of a table's headings: a shade that falls, as Fusion draws a header.
pub(super) fn header_strip(height: Pixels) -> Div {
    div()
        .flex()
        .flex_none()
        .h(height)
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0x56_56_56), 0.0),
            linear_color_stop(rgb(0x4f_4f_4f), 1.0),
        ))
        .relative()
        .border_b_1()
}

/// The light line at the top of the strip, drawn over the headings.
pub(super) fn header_shine() -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(1.0))
        .bg(rgb(0x6a_6a_6a))
}

/// The edge between a heading and the next one.
pub(super) fn header_edge<E: Styled + ParentElement>(cell: E) -> E {
    cell.relative()
        .border_r_1()
        .border_color(rgb(0x48_48_48))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(1.0))
                .bg(rgb(0x69_69_69)),
        )
}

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
        for path in [FAVOURITE_EMOTES, FAVOURITE_EMOJIS] {
            tables.insert(path, Value::Array(list(path)));
        }
        for path in [
            LOG_ENABLED,
            LOG_ONLY_LISTED,
            LOG_SEPARATE,
            LOG_TWITCH_TIME,
            EXCLUDE_OWN,
            ALWAYS_PLAY_SOUND,
            LONG_ALERTS,
        ] {
            let on = value(path) == Some(Value::Bool(true));
            tables.insert(path, on.into());
        }
        tables.insert(BLOCKED_USERS, value(BLOCKED_USERS).unwrap_or(true.into()));
        tables.insert(SHOW_BLOCKED, value(SHOW_BLOCKED).unwrap_or(0.into()));
        tables.insert(TIMEOUTS, value(TIMEOUTS).unwrap_or(Value::Null));
        let log_path = value(LOG_PATH).unwrap_or_else(|| "".into());
        tables.insert(LOG_PATH, log_path);
        let format = value(LOG_FORMAT).unwrap_or_else(|| DEFAULT_TIMESTAMP.into());
        tables.insert(LOG_FORMAT, format);
        for (path, default) in pages::defaults() {
            tables.insert(path, value(path).unwrap_or(default));
        }
        let color = value(LINE_COLOR).unwrap_or_else(|| DEFAULT_LINE_COLOR.into());
        tables.insert(LINE_COLOR, color);
        for path in [SEARCH_URL, SEARCH_NAME] {
            tables.insert(path, value(path).unwrap_or_else(|| "".into()));
        }
        tables.insert(CHANNELS, self.notified_rows());
        let family = value(FONT_FAMILY).unwrap_or_else(|| crate::fonts::DEFAULT_FAMILY.into());
        tables.insert(FONT_FAMILY, family);
        // Session-only uploads also work with --dont-save-settings.
        if self.settings_file.is_none() {
            for key in super::upload::KEYS {
                if let Some(v) = self.tables.get(key) {
                    tables.insert(key, v.clone());
                }
            }
        }
        self.tables = tables;
        self.table_row = None;
    }

    /// The channels that the user is told about, a list of names, as rows to edit.
    fn notified_rows(&self) -> Value {
        let names = self.notifications.channels().iter();
        names.map(|name| json!({ "name": name })).collect()
    }

    /// Saves the channels that the user is told about, and shows them if the settings are open.
    pub(super) fn save_notified(&mut self, cx: &mut Context<Self>) {
        self.save(CHANNELS, self.notifications.channels().into());
        if self.tables.contains_key(CHANNELS) {
            self.tables.insert(CHANNELS, self.notified_rows());
        }
        cx.notify();
    }

    pub(super) fn rows(&self, path: &str) -> &[Value] {
        self.tables
            .get(path)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Saves a value and puts it in use.
    pub(super) fn put(&mut self, path: &'static str, value: Value, cx: &mut Context<Self>) {
        self.spelling.changed(path, &value, cx);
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
                let names = rows.iter().map(|row| text_of(row, "name").into());
                self.notifications.set_channels(names.collect());
                self.save(path, self.notifications.channels().into());
            }
            ACTIONS => {
                crate::images::set_moderation_buttons(super::moderation::buttons(rows));
                self.save(path, value);
                for view in self.chat_views() {
                    view.update(cx, |view, cx| view.relayout(cx));
                }
            }
            crate::more_settings::CUSTOM_PLAYER => {
                self.appearance.set_option(path, &value);
                self.save(path, value);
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
            super::update::BETAS => {
                self.check_for_updates(value.as_bool(), cx);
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

    pub(super) fn edit_rows(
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
        let empty = text.is_empty();
        let shown = if empty { hint.to_owned() } else { text.clone() };
        // a `QLineEdit`: the same box as the others, greyed only in its text
        let field = self
            .sunken(super::settings::RING)
            .id(path)
            .flex_1()
            .min_w_0()
            .px(self.scaled(3.0))
            .overflow_hidden();
        let greyed = empty || !enabled;
        let shown = div()
            .when(greyed, |text| text.text_color(rgb(0x7f_7f_7f)))
            .child(shown);
        if !enabled {
            return field.child(shown);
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
            .border_1()
            .border_color(rgb(0x26_26_26))
            .bg(rgb(0x33_33_33))
            .relative()
            .when(on, |check| check.child(super::menus::check_mark()))
    }

    /// A grey button of the settings window; greyed and inert when not `enabled`.
    pub(super) fn settings_button(
        &self,
        id: &'static str,
        label: impl IntoElement,
        enabled: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .justify_center()
            .min_w(self.scaled(78.0))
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
                    .tab_index(0)
                    .focus_visible(|style| {
                        style
                            .border_color(rgb(super::dialogs::DEFAULT_EDGE))
                            .shadow(super::settings::ring(
                                self.scaled(1.0),
                                super::dialogs::DEFAULT_EDGE,
                            ))
                    })
                    .on_key_down(|event: &KeyDownEvent, _, cx| {
                        if !event.keystroke.modifiers.modified()
                            && matches!(event.keystroke.key.as_str(), "enter" | "space")
                        {
                            cx.stop_propagation();
                        }
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0x5f_5f_5f)))
                    .active(|style| style.bg(rgb(0x4b_4b_4b)))
            })
            // Fusion greys only the words of a button that can't be pressed
            .when(!enabled, |button| button.text_color(rgb(0x7f_7f_7f)))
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
        let cell = self
            .column_box(column)
            .id((column.title, index))
            .flex()
            .items_center()
            .h_full()
            .px(self.scaled(3.0))
            .border_r_1()
            .border_color(rgb(0x12_12_12))
            .overflow_hidden();
        let key = column.key;
        let editable = match column.kind {
            Kind::Check => {
                let on = flag_of(path, row, key);
                return cell
                    .cursor_pointer()
                    .child(self.settings_check(on))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.table_row = Some(index);
                        this.set_cell(path, index, key, Value::from(!on), cx);
                    }));
            }
            Kind::Valid => {
                let filter = text_of(row, "filter").to_owned();
                let record = FilterRecord::from(SavedFilter {
                    name: String::new(),
                    filter: filter.clone(),
                    id: String::new(),
                });
                let valid = if record.is_valid() {
                    "Valid"
                } else {
                    "Invalid"
                };
                return cell.cursor_pointer().child(valid).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        this.table_row = Some(index);
                        let (title, text) = validity(&filter);
                        this.tell(title, &text, window, cx);
                        cx.notify();
                    },
                ));
            }
            Kind::Text => true,
            Kind::Fixed => false,
        };
        let mut text = text_of(row, key).to_owned();
        if key == "keySequence" {
            text = shown_keys(&text);
        }
        if !editable {
            return cell.child(text).on_click(cx.listener(
                move |this, event: &ClickEvent, _, cx| {
                    this.table_row = Some(index);
                    this.cell = None;
                    if path == HOTKEYS && event.click_count() == 2 {
                        this.edit_hotkey(Some(index), cx);
                    }
                    cx.notify();
                },
            ));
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

    /// A box as wide as `column`.
    fn column_box(&self, column: Column) -> Div {
        if column.width > 0.0 {
            div().flex_none().w(self.scaled(column.width))
        } else {
            div().flex_1().min_w_0()
        }
    }

    /// Keep the header and data columns aligned while fitting the resolved UI font.
    fn table_columns(&self, path: &str, cx: &Context<Self>) -> Vec<Column> {
        let mut columns = columns(path);
        let font = gpui::font(crate::fonts::control_family());
        let text_system = gpui::WindowTextSystem::new(cx.text_system().clone());
        let unit = f32::from(self.scaled(1.0));
        let width = |line: &str, family, size| {
            let run = gpui::TextRun {
                len: line.len(),
                font: gpui::font(family),
                color: Default::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line =
                text_system.shape_line(line.to_owned().into(), self.scaled(size), &[run], None);
            (f32::from(line.width()) / unit).ceil() + 8.0
        };
        for column in &mut columns {
            if column.width <= 0.0 {
                continue;
            }
            for line in column.title.lines() {
                let run = gpui::TextRun {
                    len: line.len(),
                    font: font.clone(),
                    color: Default::default(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let text =
                    text_system.shape_line(line.to_owned().into(), self.scaled(14.0), &[run], None);
                column.width = column
                    .width
                    .max((f32::from(text.width()) / unit).ceil() + 8.0);
            }
        }
        if path == HOTKEYS {
            // KeyboardSettingsPage uses ResizeToContents for the first column.
            // HotkeyModel explicitly selects these fonts even outside Windows.
            let row_font = crate::fonts::drawing_family("Segoe UI");
            let group_font = crate::fonts::drawing_family("Segoe UI Light");
            columns[0].width = width(columns[0].title, crate::fonts::control_family(), 14.0);
            for row in self.rows(path) {
                columns[0].width =
                    columns[0]
                        .width
                        .max(width(text_of(row, "name"), row_font.clone(), 13.0));
            }
            for category in HotkeyCategory::all() {
                columns[0].width =
                    columns[0]
                        .width
                        .max(width(category.display_name(), group_font.clone(), 21.0));
            }
        }
        columns
    }

    fn add_row(&mut self, path: &'static str, cx: &mut Context<Self>) {
        let row = match path {
            HOTKEYS => return self.edit_hotkey(None, cx),
            FILTERS => return self.create_filter(cx),
            CHANNELS => json!({"name": "channel"}),
            NICKNAMES => json!({"name": "Username", "replace": "Nickname",
                "isRegex": false, "isCaseSensitive": false}),
            COMMANDS => json!({"name": "/command", "func": "I made a new command HeyGuys",
                "showInMsgContextMenu": false}),
            BLACKLIST => json!({"pattern": "blacklisted user", "regex": false}),
            IGNORES => json!({"pattern": "my pattern", "regex": false, "isBlock": false,
                "replaceWith": "***", "caseSensitive": true}),
            ACTIONS => json!({"pattern": "/timeout {user} 10m", "icon": ""}),
            _ => json!({"channelName": "destiny"}),
        };
        self.cell = None;
        self.table_row = Some(self.rows(path).len());
        self.edit_rows(path, cx, |rows| rows.push(row));
        self.table_scroll.scroll_to_bottom();
    }

    /// Moves the selected row. Hotkeys move within their category, as they are listed by it.
    fn move_row(&mut self, path: &'static str, up: bool, cx: &mut Context<Self>) {
        let rows = self.rows(path);
        let Some(row) = self.table_row.filter(|&row| row < rows.len()) else {
            return;
        };
        let near = |other: &usize| {
            path != HOTKEYS || text_of(&rows[*other], "category") == text_of(&rows[row], "category")
        };
        let other = if up {
            (0..row).rev().find(near)
        } else {
            (row + 1..rows.len()).find(near)
        };
        if let Some(other) = other {
            self.cell = None;
            self.table_row = Some(other);
            self.edit_rows(path, cx, |rows| rows.swap(row, other));
        }
    }

    /// The buttons over a table, which act on the selected row (`EditableModelView`).
    fn table_buttons(&self, path: &'static str, cx: &mut Context<Self>) -> Div {
        let unix = cfg!(any(target_os = "linux", target_os = "freebsd"));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(self.scaled(if unix { 6.0 } else { 8.0 }))
            .px(self.scaled(if unix { 0.0 } else { 1.0 }))
            .pt(self.scaled(if unix { 0.0 } else { 3.0 }))
            .pb(self.scaled(7.0))
            .child(
                self.settings_button("add-row", "Add", true)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.add_row(path, cx);
                    })),
            )
            .child(
                self.settings_button("remove-row", "Remove", true)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let count = this.rows(path).len();
                        if let Some(row) = this.table_row.take().filter(|&row| row < count) {
                            this.cell = None;
                            this.edit_rows(path, cx, |rows| {
                                rows.remove(row);
                            });
                        }
                    })),
            )
            .children(
                [("Move up", true), ("Move down", false)].map(|(label, up)| {
                    self.settings_button(label, label, true)
                        .px(self.scaled(4.0))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.move_row(path, up, cx);
                        }))
                }),
            )
            .child(div().flex_1());
        match path {
            HOTKEYS => bar.children(self.hotkey_search(cx)).child(
                self.settings_button("reset-hotkeys", "Reset to defaults", true)
                    .px(self.scaled(5.0))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.ask_reset_hotkeys(window, cx);
                    })),
            ),
            FILTERS => bar
                .child(
                    self.settings_button("quick-add", "Quick Add", true)
                        .px(self.scaled(5.0))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.add_filter("My filter", "message.content contains \"hello\"", cx);
                        })),
                )
                .child(self.info_link("filter info", FILTER_INFO)),
            IGNORES | BLACKLIST => bar.child(self.info_link("regex info", REGEX_INFO)),
            _ => bar,
        }
    }

    fn ask_reset_hotkeys(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        let answer = self.ask(
            "Reset hotkeys",
            "Are you sure you want to reset hotkeys to defaults?",
            ["Yes", "Cancel"],
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                // Fails only while shutting down.
                let _ = this.update(cx, |this, cx| {
                    this.cell = None;
                    this.table_row = None;
                    let rows = hotkey_rows(&Keymap::default());
                    this.put(HOTKEYS, Value::Array(rows), cx);
                });
            }
        })
        .detach();
    }

    fn table_line(
        &self,
        path: &'static str,
        columns: &[Column],
        index: usize,
        row: &Value,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .h(self.scaled(ROW_HEIGHT))
            .border_b_1()
            .border_color(rgb(0x12_12_12))
            // "Segoe UI", 10 points (`HotkeyModel`)
            .when(path == HOTKEYS, |line| {
                line.text_size(self.scaled(13.0))
                    .font_family(crate::fonts::drawing_family("Segoe UI"))
            })
            .when(self.table_row == Some(index), |line| {
                line.bg(rgb(0x2a_82_da))
            })
            .children(
                columns
                    .iter()
                    .copied()
                    .map(|column| self.table_cell(path, index, row, column, cx)),
            )
    }

    /// Whether the search box of the settings, or of the hotkeys, leaves the row in.
    fn row_shown(&self, path: &str, row: &Value, query: &str) -> bool {
        if path == HOTKEYS {
            let keys = &self.hotkey_editor.search;
            return text_of(row, "name").to_lowercase().contains(query)
                && (keys.is_empty() || text_of(row, "keySequence").eq_ignore_ascii_case(keys));
        }
        query.is_empty()
            || row.as_object().is_some_and(|row| {
                row.values()
                    .filter_map(Value::as_str)
                    .any(|text| text.to_lowercase().contains(query))
            })
    }

    /// A table with its buttons. It takes the height that is left, and scrolls in it.
    pub(super) fn table(&self, path: &'static str, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let columns = self.table_columns(path, cx);
        let lines = columns
            .iter()
            .map(|column| column.title.lines().count())
            .max();
        let tall = if lines == Some(2) {
            if UNIX_CONTROLS { 38.0 } else { 41.0 }
        } else if UNIX_CONTROLS {
            HEADER_HEIGHT - 2.0
        } else {
            HEADER_HEIGHT
        };
        let last = columns.len() - 1;
        let header = header_strip(self.scaled(tall + 1.0))
            .border_color(rgb(0x10_10_10))
            .children(columns.iter().copied().enumerate().map(|(index, column)| {
                self.column_box(column)
                    .debug_selector(move || format!("table-heading-{}", column.key))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .when(index != last, header_edge)
                    .children(column.title.lines().enumerate().map(|(index, line)| {
                        div()
                            .debug_selector(move || {
                                format!("table-heading-label-{}-{index}", column.key)
                            })
                            .whitespace_nowrap()
                            .child(line)
                    }))
            }))
            .child(header_shine());
        let shown: Vec<(usize, Value)> = self
            .rows(path)
            .iter()
            .enumerate()
            .filter(|(_, row)| self.row_shown(path, row, &query))
            .map(|(index, row)| (index, row.clone()))
            .collect();
        let mut body = div()
            .id("table-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.table_scroll);
        if path == HOTKEYS {
            for category in HotkeyCategory::all() {
                let title = div()
                    .flex()
                    .h(self.scaled(ROW_HEIGHT))
                    .border_b_1()
                    .border_color(rgb(0x12_12_12))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .w(self.scaled(columns[0].width))
                            .h_full()
                            .px(self.scaled(3.0))
                            .border_r_1()
                            .border_color(rgb(0x12_12_12))
                            .whitespace_nowrap()
                            .text_size(self.scaled(21.0))
                            .line_height(self.scaled(28.0))
                            .font_family(crate::fonts::drawing_family("Segoe UI Light"))
                            .child(category.display_name()),
                    );
                body = body.child(title);
                for (index, row) in &shown {
                    if text_of(row, "category") == category.name() {
                        body = body.child(self.table_line(path, &columns, *index, row, cx));
                    }
                }
            }
        } else {
            for (index, row) in &shown {
                body = body.child(self.table_line(path, &columns, *index, row, cx));
            }
        }
        // known from the last frame, so watched for a change
        let scrolls = self.table_scroll.max_offset().y > px(0.0);
        let bar = scrolls.then(|| self.scrollbar(&self.table_scroll, &self.table_drag, ROW_HEIGHT));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.table_buttons(path, cx))
            .child(self.bar_watch(&self.table_scroll, scrolls, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(0x33_33_33))
                    .border_1()
                    .border_color(rgb(0x11_11_11))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(header)
                            .child(body),
                    )
                    .children(bar),
            )
    }

    /// One tab of a `QTabWidget` as Fusion draws it: a dark line with a light one inside it.
    pub(super) fn fusion_tab(&self, name: &'static str, first: bool, open: bool) -> Stateful<Div> {
        let unix = cfg!(any(target_os = "linux", target_os = "freebsd"));
        div()
            .id(name)
            .flex()
            .h(self.scaled(match (unix, open) {
                (true, true) => 28.0,
                (true, false) => 24.0,
                (false, true) => 31.0,
                (false, false) => 27.0,
            }))
            // neighbours share the dark line between them
            .when(!first, |tab| tab.ml(-self.scaled(1.0)))
            // the open one reaches over the pane's edge, and belongs to it
            .when(open, |tab| tab.mb(-self.scaled(2.0)))
            .rounded_t(self.scaled(3.0))
            .border_1()
            .border_b_0()
            .border_color(rgb(0x10_10_10))
            .child(
                div()
                    .flex()
                    .items_center()
                    .pl(self.scaled(10.0))
                    .pr(self.scaled(if open { 11.0 } else { 10.0 }))
                    .rounded_t(self.scaled(2.0))
                    .border_1()
                    .border_b_0()
                    .border_color(rgb(if open { 0x6d_6d_6d } else { 0x65_65_65 }))
                    .bg(rgb(if open { 0x59_59_59 } else { 0x50_50_50 }))
                    .child(name),
            )
    }

    /// Tabs over a pane with the content of the open one (`QTabWidget`).
    pub(super) fn tab_pages(
        &self,
        names: &'static [&'static str],
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let tabs = names.iter().enumerate().map(|(index, &name)| {
            let open = self.settings_tab == index;
            self.fusion_tab(name, index == 0, open)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.settings_tab = index;
                    this.table_scroll.set_offset(point(px(0.0), px(0.0)));
                    this.table_row = None;
                    this.cell = None;
                    this.dropdown = None;
                    cx.notify();
                }))
        });
        let content = content.p(self.scaled(9.0)).bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0x59_59_59), 0.0),
            linear_color_stop(rgb(0x56_56_56), 1.0),
        ));
        self.tab_frame(tabs, content)
    }

    /// The tabs and the frame of a `QTabWidget`; `content` fills the frame.
    pub(super) fn tab_frame(
        &self,
        tabs: impl IntoIterator<Item = Stateful<Div>>,
        content: Div,
    ) -> Div {
        let dark = rgb(0x10_10_10);
        div()
            .flex()
            // the tabs are above, and drawn after the pane
            .flex_col_reverse()
            .flex_1()
            .min_h_0()
            .mx(-self.scaled(1.0))
            .mt(-self.scaled(1.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(dark)
                    .child(
                        content
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .border_1()
                            .border_color(rgb(0x6a_6a_6a)),
                    ),
            )
            .child(div().flex().flex_none().items_end().children(tabs))
    }

    pub(super) fn log_check(
        &self,
        path: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.check_line(path, label, true, cx)
    }

    /// A check box of the value at `path`; greyed and inert when not `enabled`.
    fn check_line(
        &self,
        path: &'static str,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.tables.get(path) == Some(&Value::Bool(true));
        let line = div()
            .id(label)
            .flex()
            .flex_none()
            .items_center()
            .gap(self.scaled(6.0))
            .pt(self.scaled(3.0))
            .pb(self.scaled(if UNIX_CONTROLS { 3.0 } else { 4.0 }))
            .child(self.settings_check(on))
            .child(label);
        if !enabled {
            return line.text_color(rgb(GREYED));
        }
        line.tab_index(0)
            .focus_visible(|style| {
                style.shadow(super::settings::ring(
                    self.scaled(1.0),
                    super::dialogs::DEFAULT_EDGE,
                ))
            })
            .cursor_pointer()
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
        let custom = !self.text_value(LOG_PATH).is_empty();
        let directory = if custom {
            self.text_value(LOG_PATH)
        } else {
            // `messageLogDirectory`, beside the settings
            self.settings_file
                .as_ref()
                .and_then(|file| Some(file.parent()?.parent()?.join("Logs")))
                .map_or_else(String::new, |logs| {
                    logs.display().to_string().replace('\\', "/")
                })
        };
        let shortened: String = if directory.chars().count() > 50 {
            directory.chars().take(47).chain("...".chars()).collect()
        } else {
            directory.clone()
        };
        let format = self
            .tables
            .get(LOG_FORMAT)
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_TIMESTAMP)
            .to_owned();
        let choices = TIMESTAMP_FORMATS
            .map(|format| (format.to_owned(), format))
            .to_vec();
        let logging = self.tables.get(LOG_ENABLED) == Some(&Value::Bool(true));
        let link = "Logs are saved at\u{a0}".len();
        let text = format!(
            "Logs are saved at\u{a0}{shortened}. They are saved as plain text files per channel, \
             containing the messages with timestamps."
        );
        let path = link..link + shortened.len();
        let underlined = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let grey = HighlightStyle {
            color: Some(rgb(0xbb_bb_bb).into()),
            ..Default::default()
        };
        let explanation = path.end..text.len();
        let styled = StyledText::new(text)
            .with_highlights([(path.clone(), underlined), (explanation, grey)]);
        let taken = log_space(&directory);
        div()
            .child(
                self.log_check(LOG_ENABLED, "Enable logging", cx)
                    .mt(-self.scaled(3.0))
                    .mb(self.scaled(3.0)),
            )
            .child(
                div()
                    .line_height(self.scaled(DESCRIPTION_LINE_HEIGHT))
                    .child(InteractiveText::new("open-logs", styled).on_click(
                        vec![path],
                        move |_, _, cx| {
                            cx.reveal_path(directory.as_ref());
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(self.scaled(8.0))
                    .px(self.scaled(1.0))
                    .pt(self.scaled(if UNIX_CONTROLS { 7.0 } else { 8.0 }))
                    .pb(self.scaled(6.0))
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
            .child(
                div()
                    .mt(self.scaled(1.0))
                    .line_height(self.scaled(DESCRIPTION_LINE_HEIGHT))
                    .child(taken),
            )
            .child(
                self.row()
                    .mt(self.scaled(if UNIX_CONTROLS { 3.0 } else { 4.0 }))
                    .pb(self.scaled(if UNIX_CONTROLS { 4.0 } else { 3.0 }))
                    .mr(self.scaled(1.0))
                    .child("Log file timestamp format:")
                    .child(
                        self.dropdown_box("log-format", format, choices, Self::set_log_format, cx)
                            .w(self.scaled(348.0)),
                    ),
            )
            .child(self.check_line(LOG_TWITCH_TIME, "Use Twitch's timestamps", logging, cx))
            .child(self.check_line(
                LOG_ONLY_LISTED,
                "Only log channels listed below",
                logging,
                cx,
            ))
            .child(self.check_line(
                LOG_SEPARATE,
                "Store live stream logs as separate files",
                logging,
                cx,
            ))
            .child(
                self.table(LOG_CHANNELS, cx)
                    .mt(self.scaled(if UNIX_CONTROLS { 4.0 } else { 2.0 })),
            )
    }

    /// The "Users" tab of the ignores. Twitch's list of blocked users is empty for a guest.
    fn ignored_users_tab(&self, cx: &mut Context<Self>) -> Div {
        let shown = self
            .tables
            .get(SHOW_BLOCKED)
            .and_then(Value::as_u64)
            .and_then(|place| SHOW_BLOCKED_CHOICES.get(usize::try_from(place).ok()?))
            .copied()
            .unwrap_or("Never");
        let choices = SHOW_BLOCKED_CHOICES
            .iter()
            .zip(0_u8..)
            .map(|(name, place)| ((*name).to_owned(), place))
            .collect();
        let list = self.dropdown_box(
            "show-blocked",
            shown.to_owned(),
            choices,
            |this, place: u8, cx| this.put(SHOW_BLOCKED, place.into(), cx),
            cx,
        );
        let twitch = self.twitch.as_ref();
        let blocked = twitch.map_or_else(Vec::new, |twitch| twitch.server.blocks().logins());
        div()
            .gap(self.scaled(6.0))
            .child(
                div()
                    .child("/block <user> in chat blocks a user.")
                    .child("/unblock <user> in chat unblocks a user.")
                    .child("You can also click on a user to open the usercard."),
            )
            .child(self.log_check(BLOCKED_USERS, "Enable Twitch blocked users", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .child("Show messages from blocked users:")
                    .child(list),
            )
            .child("List of blocked users:")
            .child(
                div()
                    .id("blocked-users")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(rgb(0x33_33_33))
                    .border_1()
                    .border_color(rgb(0x11_11_11))
                    .children(blocked),
            )
    }

    /// The room of a page with a table, which ends above the buttons of the window.
    pub(super) fn table_frame(&self) -> Div {
        div()
            .flex()
            .flex_col()
            .size_full()
            .pt(self.scaled(11.0))
            .pb(self.scaled(9.0))
    }

    /// The content of a table page.
    pub(super) fn table_page(&self, page: Page, cx: &mut Context<Self>) -> Div {
        let root = self.table_frame();
        let note = |text: &'static str| div().flex_none().pb(self.scaled(6.0)).child(text);
        match page {
            Page::Nicknames => root
                .child(note(
                    "Nicknames do not work with features such as user highlights and filters.\n\
                     With those features you will still need to use the user's original name.",
                ))
                .child(self.table(NICKNAMES, cx)),
            Page::Commands => {
                let mut triggers: Vec<_> = self
                    .rows(COMMANDS)
                    .iter()
                    .map(|row| text_of(row, "name"))
                    .collect();
                triggers.sort_unstable();
                let repeated = triggers.windows(2).any(|pair| pair[0] == pair[1]);
                root.when(
                    !cfg!(any(target_os = "linux", target_os = "freebsd")),
                    |root| root.mt(-self.scaled(2.0)),
                )
                .child(self.table(COMMANDS, cx))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .pt(self.scaled(6.0))
                        .gap(self.scaled(if UNIX_CONTROLS { 22.0 } else { 16.0 }))
                        .text_color(rgb(0xbb_bb_bb))
                        .child("{1} => first word")
                        .child("{1+} => first word and after")
                        .child("{{ => {")
                        .child(
                            self.info_link("more info", COMMAND_INFO)
                                .text_color(rgb(0x2a_82_da)),
                        ),
                )
                .when(repeated, |root| {
                    root.child(div().flex_none().text_color(rgb(0xff_ff_00)).child(
                        "Multiple commands with the same trigger found. Only one of the \
                             commands will work.",
                    ))
                })
            }
            Page::Highlights => {
                let content = if self.settings_tab == 0 {
                    self.highlight_list(cx)
                } else {
                    div()
                        .child(note(
                            "Disable notification sounds and highlights from certain users \
                             (e.g. bots).",
                        ))
                        .child(self.table(BLACKLIST, cx))
                };
                // `HighlightingPage.cpp` puts the check boxes below both tabs
                root.child(self.tab_pages(&["Highlights", "Blacklisted Users"], content, cx))
                    .pb(self.scaled(6.0))
                    .child(div().h(self.scaled(4.0)).flex_none())
                    .child(self.log_check(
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
            Page::Ignores => {
                let content = if self.settings_tab == 0 {
                    div()
                        .child(note("Ignore messages based certain patterns."))
                        .child(self.table(IGNORES, cx))
                } else {
                    self.ignored_users_tab(cx)
                };
                root.child(self.tab_pages(&["Messages", "Users"], content, cx))
            }
            Page::Filters => root
                .when(UNIX_CONTROLS, |root| root.pb(self.scaled(7.0)))
                .child(note(
                    "Selectively display messages in Splits using channel filters. Set filters \
                     under a Split menu.",
                ))
                .child(self.table(FILTERS, cx))
                .child(div().h(self.scaled(6.0)).flex_none())
                .child(self.log_check(EXCLUDE_OWN, "Do not filter my own messages", cx)),
            // one more margin than the others have
            Page::Hotkeys => root
                .p(self.scaled(9.0))
                .pt(self.scaled(if UNIX_CONTROLS { 20.0 } else { 17.0 }))
                .pb(self.scaled(18.0))
                .child(self.table(HOTKEYS, cx)),
            Page::Moderation => {
                let content = match self.settings_tab {
                    0 => self.logs_tab(cx),
                    1 => div()
                        .child(note(
                            "Moderation buttons can be bound to chat commands such as \"/ban \
                             {user.name}\", \"/timeout {user.name} 1000\", \"/w someusername \
                             !report {user.name} was bad in channel {channel.name}\" or any other \
                             custom text commands.",
                        ))
                        .child(note("For deleting messages use /delete {msg.id}."))
                        .child(self.table(ACTIONS, cx)),
                    _ => self.timeouts_tab(cx),
                };
                let tabs = &["Logs", "Moderation buttons", "User Timeout Buttons"];
                root.child(self.tab_pages(tabs, content, cx))
            }
            _ => root,
        }
    }
}

/// What the message box about a filter says (`FiltersPage::tableCellClicked`).
fn validity(text: &str) -> (&'static str, String) {
    match Filter::parse(text) {
        Err(error) => (
            "Invalid filter",
            format!("Parsing errors occurred:\n{error}"),
        ),
        Ok(filter) => {
            let record = FilterRecord::from(SavedFilter {
                name: String::new(),
                filter: text.to_owned(),
                id: String::new(),
            });
            if record.is_valid() {
                (
                    "Valid filter",
                    format!("Filter is valid\nParsed as:\n{}", filter.text()),
                )
            } else {
                (
                    "Invalid filter",
                    "Unexpected filter return type\nIt has to be true or false.".to_owned(),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_must_parse_and_be_true_or_false() {
        assert_eq!(validity("author.subbed").0, "Valid filter");
        assert_eq!(validity("message.length").0, "Invalid filter");
        assert_eq!(validity("message.length >").0, "Invalid filter");
    }
}
