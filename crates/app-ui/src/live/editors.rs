// SPDX-License-Identifier: MIT
//! What the table pages of the settings open or show besides their tables: the hotkey window
//! (`dialogs/EditHotkeyDialog.cpp`), the filter creator
//! (`dialogs/ChannelFilterEditorDialog.cpp`) and the timeout buttons
//! (`ModerationPage::addModerationButtonSettings`).

use chat_rules::{
    filters::VARIABLES,
    hotkeys::{ActionDefinition, Hotkey, HotkeyCategory, actions, parse_hotkey_arguments},
    keymap::sequence,
};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Entity, FocusHandle, KeyDownEvent, Stateful, div, rgb};
use serde_json::{Value, json};

use super::{
    ChatWindow, hotkeys,
    popup::PopupKind,
    settings_input_style,
    tables::{FILTERS_PATH, HOTKEYS, new_id, text_of},
};
use crate::input::{self, TextInput};

const VARIABLE_HELP: &str = "https://wiki.chatterino.com/Filters/#variables";
/// The colour of the links beside the tables.
pub(super) const INFO: u32 = 0x99_99_ff;
const TIMEOUTS: &str = "/timeouts/timeoutButtons";
const UNITS: [&str; 5] = ["s", "m", "h", "d", "w"];
const DEFAULT_TIMEOUTS: [(&str, u32); 8] = [
    ("s", 1),
    ("s", 30),
    ("m", 1),
    ("m", 5),
    ("m", 30),
    ("h", 1),
    ("d", 1),
    ("w", 1),
];
const TIMEOUT_NAMES: [&str; 8] = [
    "Button 1: ",
    "Button 2: ",
    "Button 3: ",
    "Button 4: ",
    "Button 5: ",
    "Button 6: ",
    "Button 7: ",
    "Button 8: ",
];
/// `friendlyBinaryOps` with `realBinaryOps`
const OPERATIONS: [(&str, &str); 17] = [
    ("and", "&&"),
    ("or", "||"),
    ("+", "+"),
    ("-", "-"),
    ("*", "*"),
    ("/", "/"),
    ("%", "%"),
    ("equals", "=="),
    ("not equals", "!="),
    ("<", "<"),
    (">", ">"),
    ("<=", "<="),
    (">=", ">="),
    ("contains", "contains"),
    ("starts with", "startswith"),
    ("ends with", "endswith"),
    ("(nothing)", ""),
];

fn text_box(
    hint: &'static str,
    label: &'static str,
    cx: &mut Context<ChatWindow>,
) -> Entity<TextInput> {
    let input = input::new("", hint, label, settings_input_style(), cx);
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

/// The window that adds or edits a hotkey, and the key searched for on the page.
pub(super) struct HotkeyEditor {
    /// The name of the hotkey being edited; `None` for a new one.
    original: Option<String>,
    category: HotkeyCategory,
    action: &'static str,
    keys: String,
    /// The place of the chosen argument, for an action that lists its arguments.
    choice: Option<usize>,
    warning: Option<&'static str>,
    /// The warning about a key without modifiers was shown.
    warned: bool,
    name: Entity<TextInput>,
    arguments: Entity<TextInput>,
    keys_focus: FocusHandle,
    pub(super) search: String,
    search_focus: FocusHandle,
}

impl HotkeyEditor {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let arguments = text_box("", "Arguments", cx);
        arguments.update(cx, |input, _| input.set_multiline());
        Self {
            original: None,
            category: HotkeyCategory::SplitInput,
            action: "",
            keys: String::new(),
            choice: None,
            warning: None,
            warned: false,
            name: text_box("A description of what the hotkey does.", "Name", cx),
            arguments,
            keys_focus: cx.focus_handle().tab_stop(true),
            search: String::new(),
            search_focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub(super) fn name_input(&self) -> Entity<TextInput> {
        self.name.clone()
    }

    fn definition(&self) -> Option<&'static ActionDefinition> {
        definition(self.category, self.action)
    }

    /// Chooses the first of the listed arguments, if there are any.
    fn action_changed(&mut self) {
        let listed = self
            .definition()
            .is_some_and(|definition| !definition.possible_arguments.is_empty());
        self.choice = listed.then_some(0);
    }
}

fn definition(category: HotkeyCategory, action: &str) -> Option<&'static ActionDefinition> {
    actions(category)
        .into_iter()
        .find(|(name, _)| *name == action)
        .map(|(_, definition)| definition)
}

/// Whether the key does nothing else when it is pressed without Ctrl, Alt or Meta.
fn is_safe_alone(keys: &str) -> bool {
    matches!(keys.trim_start_matches("Shift+"), "Esc" | "Return")
        || ["Ctrl+", "Alt+", "Meta+"]
            .iter()
            .any(|modifier| keys.contains(modifier))
}

/// Whether another hotkey of the category than `except` has these keys (`isDuplicate`).
fn is_duplicate(rows: &[Value], hotkey: &Hotkey, except: Option<&str>) -> bool {
    rows.iter().any(|row| {
        text_of(row, "category") == hotkey.category.name()
            && text_of(row, "keySequence").eq_ignore_ascii_case(&hotkey.key_sequence)
            && Some(text_of(row, "name")) != except
    })
}

/// One side of the expression of the filter creator (`ValueSpecifier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    Text,
    Number,
    Variable,
}

impl ValueKind {
    const ALL: [Self; 3] = [Self::Text, Self::Number, Self::Variable];

    fn title(self) -> &'static str {
        match self {
            Self::Text => "Constant Text",
            Self::Number => "Constant Number",
            Self::Variable => "Variable",
        }
    }
}

struct Side {
    kind: ValueKind,
    /// The place of the variable in [`VARIABLES`].
    variable: usize,
    value: Entity<TextInput>,
}

impl Side {
    fn expression(&self, cx: &gpui::App) -> String {
        let value = &self.value.read(cx).content;
        match self.kind {
            ValueKind::Text => format!("\"{}\"", value.replace('"', "\\\"")),
            ValueKind::Number => value.trim().to_owned(),
            ValueKind::Variable => VARIABLES[self.variable].0.to_owned(),
        }
    }
}

/// "Channel Filter Creator".
pub(super) struct FilterCreator {
    title: Entity<TextInput>,
    sides: [Side; 2],
    /// The place of the operation in [`OPERATIONS`].
    operation: usize,
}

impl FilterCreator {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let mut side = |label| Side {
            kind: ValueKind::Text,
            variable: 0,
            value: text_box("", label, cx),
        };
        let sides = [side("First value"), side("Second value")];
        let mut creator = Self {
            title: text_box("Filter name", "Filter name", cx),
            sides,
            operation: 0,
        };
        creator.reset();
        creator
    }

    pub(super) fn title_input(&self) -> Entity<TextInput> {
        self.title.clone()
    }

    fn reset(&mut self) {
        let place = |found: Option<usize>| found.unwrap_or(0);
        self.sides[0].kind = ValueKind::Variable;
        self.sides[0].variable = place(
            VARIABLES
                .iter()
                .position(|(name, _)| *name == "message.content"),
        );
        self.sides[1].kind = ValueKind::Text;
        self.operation = place(OPERATIONS.iter().position(|(name, _)| *name == "contains"));
    }

    fn expression(&self, cx: &gpui::App) -> String {
        let [left, right] = &self.sides;
        joined(
            &left.expression(cx),
            OPERATIONS[self.operation].1,
            &right.expression(cx),
        )
    }
}

/// `BinaryOperationSpecifier::expressionText`
fn joined(left: &str, operation: &str, right: &str) -> String {
    if operation.is_empty() {
        left.to_owned()
    } else {
        format!("({left} {operation} {right})")
    }
}

/// The boxes of the "User Timeout Buttons" tab.
pub(super) struct TimeoutButtons {
    boxes: Vec<Entity<TextInput>>,
}

impl TimeoutButtons {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let boxes = TIMEOUT_NAMES
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let input = input::new("", "", name, settings_input_style(), cx);
                cx.observe(&input, move |this: &mut ChatWindow, _, cx| {
                    this.timeout_typed(index, cx);
                })
                .detach();
                input
            })
            .collect();
        Self { boxes }
    }
}

/// The saved buttons, each a unit and a count.
pub(super) fn timeouts(saved: Option<&Value>) -> [(String, u32); 8] {
    let mut buttons = DEFAULT_TIMEOUTS.map(|(unit, count)| (unit.to_owned(), count));
    let rows = saved.and_then(Value::as_array).into_iter().flatten();
    for (button, row) in buttons.iter_mut().zip(rows) {
        let unit = row.get(0).and_then(Value::as_str);
        let count = row.get(1).and_then(Value::as_u64);
        if let (Some(unit), Some(count)) = (unit, count.and_then(|count| count.try_into().ok())) {
            *button = (unit.to_owned(), count);
        }
    }
    buttons
}

/// The longest timeout is two weeks.
fn limited(unit: &str, count: u32) -> u32 {
    match unit {
        "d" => count.min(14),
        "w" => count.min(2),
        _ => count.min(99),
    }
}

impl ChatWindow {
    /// A box that takes a key press (`QKeySequenceEdit`).
    fn key_box(
        &self,
        id: &'static str,
        keys: &str,
        focus: &FocusHandle,
        set: fn(&mut Self, String),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let clicked = focus.clone();
        let clear = (!keys.is_empty()).then(|| {
            div()
                .id((id, 1_usize))
                .flex_none()
                .px(self.scaled(5.0))
                .cursor_pointer()
                .child("✕")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    set(this, String::new());
                    cx.notify();
                }))
        });
        self.sunken(super::settings::RING)
            .id(id)
            .debug_selector(move || id.to_owned())
            .track_focus(focus)
            .cursor_text()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px(self.scaled(3.0))
                    .when(keys.is_empty(), |text| text.text_color(rgb(0x7f_7f_7f)))
                    .child(if keys.is_empty() {
                        "Press shortcut".to_owned()
                    } else {
                        keys.to_owned()
                    }),
            )
            .children(clear)
            .on_click(move |_, window, cx| window.focus(&clicked, cx))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let pressed = &event.keystroke;
                // Qt moves the focus on with Tab before the box sees it
                if pressed.key == "tab"
                    && pressed.modifiers.number_of_modifiers() == u8::from(pressed.modifiers.shift)
                {
                    return;
                }
                cx.stop_propagation();
                let press = hotkeys::press(&event.keystroke);
                if let Some(keys) = sequence(press, cfg!(target_os = "macos")) {
                    set(this, keys);
                    cx.notify();
                }
            }))
    }

    /// "Search keybind:" with its box and the button after it, at the right of the buttons.
    pub(super) fn hotkey_search(&self, cx: &mut Context<Self>) -> [Div; 2] {
        let editor = &self.hotkey_editor;
        let search = self.key_box(
            "hotkey-search",
            &editor.search,
            &editor.search_focus,
            |this, keys| this.hotkey_editor.search = keys,
            cx,
        );
        [
            div().flex_none().child("Search keybind:"),
            div().flex_none().w(self.scaled(106.0)).child(search),
        ]
    }

    /// Opens the window for a hotkey, or for a new one.
    pub(super) fn edit_hotkey(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        if self.popup_open(PopupKind::Hotkey, cx) {
            self.open_popup(PopupKind::Hotkey, cx);
            return;
        }
        let row = row.and_then(|row| self.rows(HOTKEYS).get(row)).cloned();
        let hotkey = row.and_then(|row| serde_json::from_value::<Hotkey>(row).ok());
        let editor = &mut self.hotkey_editor;
        editor.warning = None;
        editor.warned = false;
        editor.original = hotkey.as_ref().map(|hotkey| hotkey.name.clone());
        editor.category = hotkey
            .as_ref()
            .map_or(HotkeyCategory::SplitInput, |hotkey| hotkey.category);
        editor.keys = hotkey
            .as_ref()
            .map_or_else(String::new, |hotkey| hotkey.key_sequence.clone());
        let known = actions(editor.category);
        let saved = hotkey.as_ref().map(|hotkey| hotkey.action.as_str());
        let named = known.iter().find(|(name, _)| Some(*name) == saved);
        editor.action = named.or(known.first()).map_or("", |(name, _)| *name);
        editor.action_changed();
        if let Some(hotkey) = &hotkey {
            if named.is_none() {
                editor.warning =
                    Some("Invalid action, make sure you select the correct action before saving.");
            } else if editor.choice.is_some() {
                let listed = editor.definition().and_then(|definition| {
                    let mut listed = definition.possible_arguments.iter();
                    listed.position(|(_, arguments)| *arguments == hotkey.arguments)
                });
                editor.choice = listed;
                if listed.is_none() {
                    editor.warning = Some(
                        "Arguments do not match what's expected. The argument picker is not \
                         available.",
                    );
                }
            }
        }
        self.dropdown = None;
        self.open_popup(PopupKind::Hotkey, cx);
    }

    /// The boxes of the hotkey window, and what goes into them as it opens.
    pub(super) fn hotkey_texts(&self) -> Vec<(Entity<TextInput>, String)> {
        let editor = &self.hotkey_editor;
        let row = editor.original.as_deref().and_then(|name| {
            self.rows(HOTKEYS)
                .iter()
                .find(|row| text_of(row, "name") == name)
        });
        let arguments = row
            .and_then(|row| row.get("arguments")?.as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        vec![
            (
                editor.name.clone(),
                editor.original.clone().unwrap_or_default(),
            ),
            (
                editor.arguments.clone(),
                arguments.collect::<Vec<_>>().join("\n"),
            ),
        ]
    }

    pub(super) fn hotkey_title(&self) -> &'static str {
        if self.hotkey_editor.original.is_some() {
            "Edit Hotkey"
        } else {
            "Add hotkey"
        }
    }

    /// The hotkey as it stands in the window, or what is wrong with it
    /// (`EditHotkeyDialog::afterEdit`).
    fn edited_hotkey(&self, cx: &gpui::App) -> Result<Hotkey, &'static str> {
        let editor = &self.hotkey_editor;
        let original = editor.original.as_deref();
        let rows = self.rows(HOTKEYS);
        let name = editor.name.read(cx).content.to_string();
        if original != Some(name.as_str()) && rows.iter().any(|row| text_of(row, "name") == name) {
            return Err("Hotkey with this name already exists.");
        }
        if name.is_empty() {
            return Err("Hotkey name is missing");
        }
        if editor.keys.is_empty() {
            return Err("Key Sequence is missing");
        }
        let Some(definition) = editor.definition() else {
            return Err("Action name cannot be empty");
        };
        if !is_safe_alone(&editor.keys) && !editor.warned {
            return Err(
                "Warning: using keybindings without modifiers can lead to not being\nable to use \
                 the key for the normal purpose.\nPress the submit button again to do it anyway.",
            );
        }
        let arguments = match editor.choice {
            Some(choice) => definition
                .possible_arguments
                .get(choice)
                .map(|(_, arguments)| arguments.clone())
                .unwrap_or_default(),
            None => parse_hotkey_arguments(&editor.arguments.read(cx).content),
        };
        let hotkey = Hotkey {
            category: editor.category,
            key_sequence: editor.keys.clone(),
            action: editor.action.to_owned(),
            arguments,
            name,
        };
        if is_duplicate(rows, &hotkey, original) {
            return Err("Keybinding needs to be unique in the category.");
        }
        Ok(hotkey)
    }

    fn confirm_hotkey(&mut self, cx: &mut Context<Self>) {
        match self.edited_hotkey(cx) {
            Ok(hotkey) => {
                let Ok(row) = serde_json::to_value(hotkey) else {
                    return;
                };
                let original = self.hotkey_editor.original.take();
                self.edit_rows(HOTKEYS, cx, |rows| {
                    let old = rows
                        .iter_mut()
                        .find(|row| Some(text_of(row, "name")) == original.as_deref());
                    match old {
                        Some(old) => *old = row,
                        None => rows.push(row),
                    }
                });
                self.close_popup(PopupKind::Hotkey, cx);
            }
            Err(warning) => {
                self.hotkey_editor.warned |= warning.starts_with("Warning:");
                self.hotkey_editor.warning = Some(warning);
                cx.notify();
            }
        }
    }

    /// A line of a dialog: its label and its control.
    /// A label and its control. `widest` is the longest label of the form, which its column
    /// is made for, as a `QFormLayout` has it.
    fn form_row(&self, label: impl IntoElement, control: impl IntoElement, widest: &str) -> Div {
        let least = self.scaled(if cfg!(windows) { 74.0 } else { 84.0 });
        // Qt makes a dialog wider rather than wrapping a long label
        let widen = gpui::canvas(
            move |bounds, window, cx| {
                let more = bounds.size.width - least;
                let width = gpui::px(super::popup::PopupKind::Hotkey.size().0) + more.ceil();
                let now = window.viewport_size();
                if more > gpui::px(0.0) && now.width < width {
                    window.defer(cx, move |window, _| {
                        window.resize(gpui::size(width, now.height));
                    });
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full();
        div()
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .min_w(least)
                    .whitespace_nowrap()
                    .child(label)
                    // takes no height, but counts for the width
                    .child(div().h_0().invisible().child(widest.to_owned()))
                    .child(widen),
            )
            .child(div().flex_1().min_w_0().child(control))
    }

    pub(super) fn hotkey_body(&self, cx: &mut Context<Self>) -> Div {
        let editor = &self.hotkey_editor;
        let categories = HotkeyCategory::all()
            .iter()
            .map(|&category| (category.display_name().to_owned(), category))
            .collect();
        let category = self.dropdown_box(
            "hotkey-category",
            editor.category.display_name().to_owned(),
            categories,
            |this, category, cx| {
                let editor = &mut this.hotkey_editor;
                if editor.category != category {
                    editor.category = category;
                    editor.action = actions(category).first().map_or("", |(name, _)| *name);
                    editor.action_changed();
                }
                cx.notify();
            },
            cx,
        );
        let definition = editor.definition();
        let named = actions(editor.category)
            .into_iter()
            .map(|(name, definition)| (definition.display_name.clone(), name))
            .collect();
        let action = self.dropdown_box(
            "hotkey-action",
            definition.map_or_else(String::new, |definition| definition.display_name.clone()),
            named,
            |this, action, cx| {
                this.hotkey_editor.action = action;
                this.hotkey_editor.action_changed();
                cx.notify();
            },
            cx,
        );
        let keys = self.key_box(
            "hotkey-keys",
            &editor.keys,
            &editor.keys_focus,
            |this, keys| this.hotkey_editor.keys = keys,
            cx,
        );
        let arguments = definition
            .filter(|definition| definition.max_count_arguments > 0)
            .map(|definition| self.argument_rows(definition, cx));
        let warning = editor
            .warning
            .map(|text| div().text_color(rgb(0xff_00_00)).child(text));
        // only a list of arguments has a label of its own
        let widest = definition
            .filter(|definition| definition.max_count_arguments > 0 && editor.choice.is_some())
            .map_or("", |definition| definition.arguments_prompt.as_str());
        self.dialog_frame()
            .children(warning)
            .child(self.form_row("Name:", self.input_box(&editor.name, cx), widest))
            .child(self.form_row("Category:", category, widest))
            .child(self.form_row("Action:", action, widest))
            .child(self.form_row("Keybinding:", keys, widest))
            .children(arguments)
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(self.scaled(8.0))
                    .child(
                        self.dialog_button("hotkey-ok", "OK", "buttons/dialog-ok.svg")
                            .border_color(rgb(super::dialogs::DEFAULT_EDGE))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.confirm_hotkey(cx);
                            })),
                    )
                    .child(
                        self.dialog_button("hotkey-cancel", "Cancel", "buttons/dialog-cancel.svg")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    /// The arguments of the action: a list of them, or a box to type them into.
    fn argument_rows(&self, definition: &ActionDefinition, cx: &mut Context<Self>) -> Div {
        let editor = &self.hotkey_editor;
        if let Some(choice) = editor.choice {
            let choices: Vec<_> = definition
                .possible_arguments
                .iter()
                .enumerate()
                .map(|(index, (label, _))| (label.clone(), index))
                .collect();
            let chosen = choices
                .get(choice)
                .map_or_else(String::new, |(label, _)| label.clone());
            let list = self.dropdown_box(
                "hotkey-argument",
                chosen,
                choices,
                |this, choice, cx| {
                    this.hotkey_editor.choice = Some(choice);
                    cx.notify();
                },
                cx,
            );
            let prompt = &definition.arguments_prompt;
            return self.form_row(prompt.clone(), list, prompt);
        }
        let typed = editor.arguments.clone();
        let area = div()
            .min_h(self.scaled(90.0))
            .p(self.scaled(4.0))
            .bg(rgb(0x33_33_33))
            .child(editor.arguments.clone())
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    typed.update(cx, |input, cx| input.newline(window, cx));
                    cx.stop_propagation();
                }
            }));
        let optional = definition.max_count_arguments != definition.min_count_arguments;
        div()
            .flex()
            .flex_col()
            .gap(self.scaled(6.0))
            .child(self.form_row("Arguments:", definition.argument_description.clone(), ""))
            .child(area)
            .child(
                div()
                    .text_color(rgb(0x88_88_88))
                    .child("Arguments wrapped in <> are required.")
                    .when(optional, |hint| {
                        hint.child("Arguments wrapped in [] are optional.")
                    })
                    .child("Arguments are separated by a newline."),
            )
    }

    /// The ground of a dialog over the settings.
    fn dialog_frame(&self) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(self.scaled(8.0))
            .p(self.scaled(11.0))
            .bg(rgb(0x0016_1616))
            .text_color(rgb(0xff_ff_ff))
    }

    /// Opens "Channel Filter Creator".
    pub(super) fn create_filter(&mut self, cx: &mut Context<Self>) {
        if !self.popup_open(PopupKind::FilterCreator, cx) {
            self.filter_creator.reset();
            self.dropdown = None;
        }
        self.open_popup(PopupKind::FilterCreator, cx);
    }

    pub(super) fn filter_texts(&self) -> Vec<(Entity<TextInput>, String)> {
        let creator = &self.filter_creator;
        let [left, right] = &creator.sides;
        vec![
            (creator.title.clone(), "My filter".to_owned()),
            (left.value.clone(), String::new()),
            (right.value.clone(), "hello".to_owned()),
        ]
    }

    /// Adds a filter to the table.
    pub(super) fn add_filter(&mut self, name: &str, filter: &str, cx: &mut Context<Self>) {
        let row = json!({ "name": name, "filter": filter, "id": new_id() });
        self.cell = None;
        self.table_row = Some(self.rows(FILTERS_PATH).len());
        self.edit_rows(FILTERS_PATH, cx, |rows| rows.push(row));
        self.table_scroll.scroll_to_bottom();
    }

    /// One side of the expression. The names tell its two lists apart.
    fn side_row(
        &self,
        index: usize,
        (kind_name, variable_name): (&'static str, &'static str),
        cx: &mut Context<Self>,
    ) -> Div {
        let side = &self.filter_creator.sides[index];
        let kinds = ValueKind::ALL
            .map(|kind| (kind.title().to_owned(), (index, kind)))
            .to_vec();
        let kind = self.dropdown_box(
            kind_name,
            side.kind.title().to_owned(),
            kinds,
            |this, (index, kind), cx| {
                this.filter_creator.sides[index].kind = kind;
                cx.notify();
            },
            cx,
        );
        let value = if side.kind == ValueKind::Variable {
            let variables = VARIABLES
                .iter()
                .enumerate()
                .map(|(place, (_, title))| ((*title).to_owned(), (index, place)))
                .collect();
            self.dropdown_box(
                variable_name,
                VARIABLES[side.variable].1.to_owned(),
                variables,
                |this, (index, place), cx| {
                    this.filter_creator.sides[index].variable = place;
                    cx.notify();
                },
                cx,
            )
        } else {
            self.input_box(&side.value, cx)
        };
        div()
            .flex()
            .gap(self.scaled(6.0))
            .p(self.scaled(5.0))
            .child(div().flex_none().child(kind))
            .child(div().flex_1().min_w_0().child(value))
    }

    pub(super) fn filter_creator_body(&self, cx: &mut Context<Self>) -> Div {
        let creator = &self.filter_creator;
        let operations = OPERATIONS
            .iter()
            .enumerate()
            .map(|(place, (title, _))| ((*title).to_owned(), place))
            .collect();
        let operation = self.dropdown_box(
            "filter-operation",
            OPERATIONS[creator.operation].0.to_owned(),
            operations,
            |this, place, cx| {
                this.filter_creator.operation = place;
                cx.notify();
            },
            cx,
        );
        let alone = OPERATIONS[creator.operation].1.is_empty();
        self.dialog_frame()
            .child(self.input_box(&creator.title, cx))
            // the margins of the nested layouts of the C++ expression
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(self.scaled(6.0))
                    .p(self.scaled(5.0))
                    .child(self.side_row(0, ("filter-kind-1", "filter-variable-1"), cx))
                    .child(operation)
                    .child(
                        self.side_row(1, ("filter-kind-2", "filter-variable-2"), cx)
                            .when(alone, |side| side.opacity(0.4)),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(8.0))
                    .child(self.info_link("variable help", VARIABLE_HELP))
                    .child(div().flex_1())
                    .child(
                        self.dialog_button("filter-ok", "Ok", "buttons/dialog-ok.svg")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                let name = this.filter_creator.title.read(cx).content.to_string();
                                let filter = this.filter_creator.expression(cx);
                                this.add_filter(&name, &filter, cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.dialog_button("filter-cancel", "Cancel", "buttons/dialog-cancel.svg")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    /// A link in the colour of those beside the tables.
    pub(super) fn info_link(&self, label: &'static str, url: &'static str) -> Stateful<Div> {
        div()
            .id(label)
            .flex_none()
            .text_color(rgb(INFO))
            .underline()
            .cursor_pointer()
            .child(label)
            .on_click(move |_, _, cx| cx.open_url(url))
    }

    /// The boxes of the timeout buttons, and what goes into them as the settings open.
    pub(super) fn timeout_texts(&self) -> Vec<(Entity<TextInput>, String)> {
        let saved = timeouts(self.tables.get(TIMEOUTS));
        self.timeouts
            .boxes
            .iter()
            .cloned()
            .zip(saved.map(|(_, count)| count.to_string()))
            .collect()
    }

    fn set_timeout(&mut self, index: usize, button: (String, u32), cx: &mut Context<Self>) {
        let mut buttons = timeouts(self.tables.get(TIMEOUTS));
        if buttons[index] != button {
            buttons[index] = button;
            let rows: Vec<Value> = buttons
                .iter()
                .map(|(unit, count)| json!([unit, count]))
                .collect();
            self.put(TIMEOUTS, rows.into(), cx);
        }
    }

    /// A box changed, or only blinked. What isn't a count is not saved.
    fn timeout_typed(&mut self, index: usize, cx: &mut Context<Self>) {
        let text = self.timeouts.boxes[index].read(cx).content.clone();
        let Ok(count @ 1..) = text.trim().parse::<u32>() else {
            return;
        };
        let (unit, _) = timeouts(self.tables.get(TIMEOUTS))[index].clone();
        let count = limited(&unit, count);
        self.set_timeout(index, (unit, count), cx);
    }

    pub(super) fn timeouts_tab(&self, cx: &mut Context<Self>) -> Div {
        let rows = timeouts(self.tables.get(TIMEOUTS))
            .into_iter()
            .zip(TIMEOUT_NAMES)
            .enumerate()
            .map(|(index, ((unit, _), name))| {
                let units = UNITS.map(|unit| (unit.to_owned(), (index, unit))).to_vec();
                let unit = self.dropdown_box(
                    name,
                    unit,
                    units,
                    |this, (index, unit), cx| {
                        let (_, count) = timeouts(this.tables.get(TIMEOUTS))[index].clone();
                        this.set_timeout(index, (unit.to_owned(), limited(unit, count)), cx);
                    },
                    cx,
                );
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .pl(self.scaled(40.0))
                    .pb(self.scaled(6.0))
                    .child(name)
                    .child(
                        self.input_box(&self.timeouts.boxes[index], cx)
                            .w(self.scaled(34.0)),
                    )
                    .child(unit)
            });
        div()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pb(self.scaled(15.0))
                    .child(
                        "Customize the timeout buttons in the user popup (accessible through \
                         clicking a username).",
                    )
                    .child("Use seconds (s), minutes (m), hours (h), days (d) or weeks (w).")
                    .child("(maximum timeout duration = 2 w)"),
            )
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_created_filter_is_one_the_engine_reads() {
        let filter = joined("message.content", "contains", "\"hello\"");
        assert_eq!(filter, "(message.content contains \"hello\")");
        assert!(chat_rules::filters::Filter::parse(&filter).is_ok());
        assert_eq!(joined("author.subbed", "", "\"\""), "author.subbed");
    }

    #[test]
    fn a_key_without_modifiers_needs_a_second_press() {
        for (keys, safe) in [
            ("A", false),
            ("Shift+A", false),
            ("Esc", true),
            ("Ctrl+A", true),
        ] {
            assert_eq!(is_safe_alone(keys), safe, "{keys}");
        }
    }

    #[test]
    fn a_key_is_taken_once_in_a_category() {
        let rows = [json!({"name": "a", "category": "split", "keySequence": "Ctrl+F"})];
        let mut hotkey = Hotkey {
            category: HotkeyCategory::Split,
            key_sequence: "ctrl+f".to_owned(),
            action: "showSearch".to_owned(),
            arguments: Vec::new(),
            name: "b".to_owned(),
        };
        assert!(is_duplicate(&rows, &hotkey, None));
        assert!(!is_duplicate(&rows, &hotkey, Some("a")));
        hotkey.category = HotkeyCategory::Window;
        assert!(!is_duplicate(&rows, &hotkey, None));
    }

    #[test]
    fn timeouts_keep_to_two_weeks_and_fall_back_to_the_defaults() {
        let saved = json!([["m", 10], ["x"]]);
        let buttons = timeouts(Some(&saved));
        assert_eq!(buttons[0], ("m".to_owned(), 10));
        assert_eq!(buttons[1], ("s".to_owned(), 30));
        assert_eq!(
            (limited("w", 5), limited("d", 30), limited("s", 30)),
            (2, 14, 30)
        );
    }
}
