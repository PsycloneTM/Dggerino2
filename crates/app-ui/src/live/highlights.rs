// SPDX-License-Identifier: MIT
//! The Highlights tab of the settings and the window that edits one highlight, ports of
//! `settingspages/HighlightingWidget.cpp` and `controllers/highlights/ConfigureDialog.cpp`.

use std::time::{SystemTime, UNIX_EPOCH};

use chat_rules::{
    highlights::{BADGES, SavedHighlight},
    sounds::{DEFAULT_SOUNDS, resolve_default_sound},
};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent,
    PathPromptOptions, Pixels, Point, SharedString, Stateful, deferred, div, rgb, rgba,
};
use serde_json::{Map, Value, json};
use url::Url;

use super::{
    ChatWindow,
    alerts::sound_of,
    dialogs::ColorTarget,
    popup::PopupKind,
    settings_input_style,
    tables::{HIGHLIGHTS, new_id},
};
use crate::{
    icons::sharp_svg,
    input::{self, TextInput},
};

/// One of these is shown over the list.
const TIPS: [&str; 3] = [
    "Filter highlights are handy for advanced highlights.",
    "User highlights highlight any message from the given user.",
    "You can edit a highlight by double-clicking it.",
];
const REGEX_HELP: &str = "https://wiki.chatterino.com/Regex/";
const FILTER_HELP: &str = "https://wiki.chatterino.com/Filters/";
const ROW_HEIGHT: f32 = 30.0;
/// `QPalette::Highlight`
const SELECTED: u32 = 0x2a_82_da;
/// `QPalette::PlaceholderText`
const DIMMED: u32 = 0x7f_7f_7f;

/// A value that its label's menu can put back to the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    Enabled,
    Override,
    Regex,
    CaseSensitive,
    Mentions,
    Alert,
    Color,
    Sound,
}

impl Setting {
    /// Its key in the settings.
    fn key(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Override => "overrideColoredAnnouncements",
            Self::Regex => "regex",
            Self::CaseSensitive => "caseSensitive",
            Self::Mentions => "showInMentions",
            Self::Alert => "alert",
            Self::Color => "backgroundColor",
            Self::Sound => "sound",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Enabled => "Enabled",
            Self::Override => "Override colored announcements",
            Self::Regex => "Regex",
            Self::CaseSensitive => "Case sensitive",
            Self::Mentions => "Show message in mentions",
            Self::Alert => "Flash taskbar",
            Self::Color => "Background color",
            Self::Sound => "Play sound",
        }
    }
}

/// An entry of the list of sounds.
#[derive(Debug, Clone, Copy)]
enum SoundChoice {
    None,
    BuiltIn(&'static str),
    /// Asks for a file.
    Custom,
    /// The file that is chosen now.
    Current,
}

/// The highlight being edited.
struct Draft {
    row: Map<String, Value>,
    /// It was just added, and goes again unless it is confirmed (`ConfigureCloseBehaviour`).
    added: bool,
    /// The open menu of a setting.
    menu: Option<(Setting, Point<Pixels>)>,
}

impl Draft {
    fn saved(&self) -> SavedHighlight {
        read(&Value::Object(self.row.clone()))
    }

    fn text(&self, key: &str) -> &str {
        self.row.get(key).and_then(Value::as_str).unwrap_or("")
    }
}

/// The state of the tab and of the window.
pub(super) struct HighlightEditor {
    tip: &'static str,
    /// Whether the menu of "Add" is open.
    adding: bool,
    draft: Option<Draft>,
    name: Entity<TextInput>,
    /// The phrase, user or filter.
    subject: Entity<TextInput>,
}

impl HighlightEditor {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let mut text_box = |label: &'static str| {
            let input = input::new("", "", label, settings_input_style(), cx);
            cx.observe(&input, ChatWindow::highlight_typed).detach();
            input
        };
        let (name, subject) = (text_box("Name"), text_box("Highlight"));
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.subsec_micros());
        Self {
            tip: TIPS[nanos as usize % TIPS.len()],
            adding: false,
            draft: None,
            name,
            subject,
        }
    }

    /// The title of the window (`ConfigureDialog::ConfigureDialog`).
    pub(super) fn title(&self) -> SharedString {
        let kind = self
            .draft
            .as_ref()
            .map_or("", |draft| draft.saved().type_name());
        format!("Dggerino - Editing {kind} highlight").into()
    }
}

/// A row as the engine reads it. What it can't read counts as not set.
fn read(row: &Value) -> SavedHighlight {
    serde_json::from_value(row.clone()).unwrap_or_else(|_| SavedHighlight {
        id: row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        ..SavedHighlight::default()
    })
}

/// The box a kind of highlight has for what it looks for: its key and its label.
fn subject_of(saved: &SavedHighlight) -> Option<(&'static str, &'static str)> {
    if !saved.is_user_defined() {
        return None;
    }
    match saved.kind.as_str() {
        "message" => Some(("pattern", "Pattern")),
        "user" => Some(("username", "Username")),
        "filter" => Some(("filterText", "Filter")),
        // a badge is picked from a list
        _ => None,
    }
}

/// `ICON_RESOURCE`
fn icon_of(saved: &SavedHighlight) -> &'static str {
    match saved.kind.as_str() {
        _ if !saved.is_user_defined() => "buttons/settings-darkMode.svg",
        "user" => "settings/accounts.svg",
        "badge" => "buttons/shield.svg",
        "filter" => "settings/filters.svg",
        _ => "buttons/text.svg",
    }
}

/// The last part of a sound's URL (`QUrl::fileName`).
fn file_name(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|url| url.to_file_path().ok())
        .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| url.rsplit(['/', '\\']).next().unwrap_or(url).to_owned())
}

/// The entry shown in the list of sounds, and the line below it.
fn sound_texts(id: &str) -> (String, String) {
    if id.is_empty() {
        return ("None".to_owned(), "Not playing any sound".to_owned());
    }
    match resolve_default_sound(id) {
        Some(sound) => (
            sound.display_name.to_owned(),
            format!("Playing built-in {}", sound.display_name),
        ),
        None => (file_name(id), format!("Playing custom {id}")),
    }
}

impl ChatWindow {
    /// The list, with its buttons above it.
    pub(super) fn highlight_list(&self, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let rows: Vec<AnyElement> = self
            .rows(HIGHLIGHTS)
            .iter()
            .enumerate()
            .map(|(index, row)| (index, read(row)))
            .filter(|(_, saved)| saved.display_name().to_lowercase().contains(&query))
            .map(|(index, saved)| self.highlight_row(index, &saved, cx).into_any_element())
            .collect();
        let editor = &self.highlight_editor;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(format!(
                "Highlights are evaluated from top to bottom. {}",
                editor.tip
            ))
            .child(self.highlight_buttons(cx))
            .child(
                self.sunken(super::settings::RING)
                    .h_auto()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        div()
                            .id("highlights")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.table_scroll)
                            .children(rows),
                    )
                    .child(self.scrollbar(&self.table_scroll, &self.table_drag, ROW_HEIGHT)),
            )
    }

    fn highlight_row(
        &self,
        index: usize,
        saved: &SavedHighlight,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enabled = saved.is_enabled();
        let error = saved.error();
        let state = match (&error, enabled) {
            (Some(_), _) => "Error",
            (None, true) => "Enabled",
            (None, false) => "Disabled",
        };
        let sound = if saved.sound_id().is_empty() {
            "buttons/speaker-mute.svg"
        } else {
            "buttons/music-note-1.svg"
        };
        let color = saved
            .color()
            .map(|color| u32::from_be_bytes([color.r, color.g, color.b, color.a]));
        let check = self
            .settings_check(enabled)
            .id(("highlight-on", index))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.table_row = Some(index);
                this.set_cell(HIGHLIGHTS, index, "enabled", Value::from(!enabled), cx);
            }));
        let name = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(!saved.name.is_empty(), |name| name.italic())
            .when(error.is_some(), |name| name.line_through())
            .when(error.is_none() && !enabled, |name| {
                name.text_color(rgb(DIMMED))
            })
            .child(saved.display_name().to_owned());
        div()
            .id(("highlight", index))
            .flex()
            .items_center()
            .h(self.scaled(ROW_HEIGHT))
            .when(self.table_row == Some(index), |row| row.bg(rgb(SELECTED)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .w(self.scaled(92.0))
                    .pl(self.scaled(3.0))
                    .child(check)
                    .child(state),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(self.scaled(32.0))
                    .h_full()
                    .pl(self.scaled(3.0))
                    .when_some(color, |cell, color| cell.bg(rgba(color)))
                    .child(sharp_svg(sound, self.scaled(16.0))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .pl(self.scaled(3.0))
                    .child(sharp_svg(icon_of(saved), self.scaled(16.0)))
                    .child(name),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.table_row = Some(index);
                if event.click_count() == 2 {
                    this.edit_highlight(index, false, cx);
                }
                cx.notify();
            }))
    }

    fn highlight_buttons(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.rows(HIGHLIGHTS);
        let selected = self.table_row.filter(|&row| row < rows.len());
        let removable = selected.filter(|&row| read(&rows[row]).is_user_defined());
        let above = selected.and_then(|row| row.checked_sub(1));
        let below = selected.map(|row| row + 1).filter(|&row| row < rows.len());
        let shift = |id, label, other: Option<usize>, cx: &mut Context<Self>| {
            self.settings_button(id, label, other.is_some())
                .flex_1()
                .px_0()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let (Some(row), Some(other)) = (selected, other) else {
                        return;
                    };
                    this.table_row = Some(other);
                    this.edit_rows(HIGHLIGHTS, cx, |rows| rows.swap(row, other));
                }))
        };
        let add = self
            .settings_button("highlight-add", "Add", true)
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .right(self.scaled(6.0))
                    .child(self.arrow(false)),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.highlight_editor.adding = !this.highlight_editor.adding;
                cx.notify();
            }));
        let menu = self.highlight_editor.adding.then(|| self.add_menu(cx));
        div()
            .flex()
            .gap(self.scaled(8.0))
            .px(self.scaled(1.0))
            .pt(self.scaled(8.0))
            .pb(self.scaled(9.0))
            .child(
                // as wide as the others, whose borders count
                div()
                    .relative()
                    .flex_1()
                    .flex_basis(gpui::px(2.0))
                    .min_w_0()
                    .child(add)
                    .children(menu),
            )
            .child(
                self.settings_button("highlight-edit", "Edit...", selected.is_some())
                    .flex_1()
                    .px_0()
                    .flex_row_reverse()
                    .gap(self.scaled(4.0))
                    .child(sharp_svg("buttons/edit.svg", self.scaled(16.0)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(row) = selected {
                            this.edit_highlight(row, false, cx);
                        }
                    })),
            )
            .child(shift("highlight-up", "Move up", above, cx))
            .child(shift("highlight-down", "Move down", below, cx))
            .child(
                self.settings_button("highlight-remove", "Remove", removable.is_some())
                    .flex_1()
                    .px_0()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(row) = removable {
                            this.table_row = None;
                            this.edit_rows(HIGHLIGHTS, cx, |rows| {
                                rows.remove(row);
                            });
                        }
                    })),
            )
    }

    /// The menu of "Add".
    fn add_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let kinds = [
            ("buttons/text.svg", "Message highlight", "message"),
            ("settings/accounts.svg", "User highlight", "user"),
            ("buttons/shield.svg", "Badge highlight", "badge"),
            ("settings/filters.svg", "Filter highlight", "filter"),
        ];
        // Qt draws this menu natively on Windows, smaller than the window around it
        let (width, row, gap, side) = if cfg!(windows) {
            (157.0, 23.5, 6.0, 5.0)
        } else {
            (175.0, 26.0, 8.0, 8.0)
        };
        let entries = kinds.map(|(icon, label, kind)| {
            div()
                .id(label)
                .flex()
                .items_center()
                .gap(self.scaled(gap))
                .h(self.scaled(row))
                .px(self.scaled(side))
                .child(sharp_svg(icon, self.scaled(16.0)))
                .child(label)
                .hover(|style| style.bg(rgb(SELECTED)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.add_highlight(kind, cx);
                }))
        });
        deferred(
            self.popup_menu()
                .top(self.scaled(27.0))
                .left_0()
                .w(self.scaled(width))
                .when(cfg!(windows), |menu| menu.text_size(self.scaled(12.0)))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.highlight_editor.adding = false;
                    cx.notify();
                }))
                .children(entries),
        )
        .with_priority(1)
    }

    /// The face of a menu in the settings.
    fn popup_menu(&self) -> Div {
        div()
            .absolute()
            .whitespace_nowrap()
            .occlude()
            .bg(rgb(0x37_37_37))
            .border_1()
            .border_color(rgb(0x0e_0e_0e))
            .text_color(rgb(0xff_ff_ff))
    }

    fn add_highlight(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        self.highlight_editor.adding = false;
        if self.highlight_editor.draft.is_some() {
            cx.notify();
            return;
        }
        let mut row = json!({ "id": new_id(), "type": kind });
        let (key, text) = match kind {
            "user" => ("username", "highlighted user"),
            "badge" => ("badgeName", BADGES[0].1),
            "filter" => ("filterText", "message.content contains \"my phrase\""),
            _ => ("pattern", "my phrase"),
        };
        row[key] = text.into();
        let index = self.rows(HIGHLIGHTS).len();
        self.table_row = Some(index);
        self.edit_rows(HIGHLIGHTS, cx, |rows| rows.push(row));
        self.table_scroll.scroll_to_bottom();
        self.edit_highlight(index, true, cx);
    }

    /// Opens the window for a row, unless it is open already.
    fn edit_highlight(&mut self, index: usize, added: bool, cx: &mut Context<Self>) {
        if self.highlight_editor.draft.is_some() {
            return;
        }
        let Some(Value::Object(row)) = self.rows(HIGHLIGHTS).get(index) else {
            return;
        };
        self.highlight_editor.draft = Some(Draft {
            row: row.clone(),
            added,
            menu: None,
        });
        self.dropdown = None;
        self.open_popup(PopupKind::Highlight, cx);
    }

    /// The boxes of the window that is about to open, and what goes into them.
    pub(super) fn highlight_texts(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<(Entity<TextInput>, String)> {
        let editor = &self.highlight_editor;
        let Some(draft) = &editor.draft else {
            return Vec::new();
        };
        let saved = draft.saved();
        let default = saved.default_name().to_owned();
        editor
            .name
            .update(cx, |input, cx| input.set_placeholder(default, cx));
        let mut texts = vec![(editor.name.clone(), saved.name.clone())];
        if let Some((key, _)) = subject_of(&saved) {
            texts.push((editor.subject.clone(), draft.text(key).to_owned()));
        }
        texts
    }

    /// One of the two boxes changed, or only blinked.
    fn highlight_typed(&mut self, input: Entity<TextInput>, cx: &mut Context<Self>) {
        let editor = &mut self.highlight_editor;
        let Some(draft) = &mut editor.draft else {
            return;
        };
        let key = if input == editor.name {
            "name"
        } else if let Some((key, _)) = subject_of(&draft.saved()) {
            key
        } else {
            return;
        };
        let text = input.read(cx).content.to_string();
        if draft.text(key) == text {
            return;
        }
        draft.row.insert(key.to_owned(), text.into());
        cx.notify();
    }

    /// Changes a value of the draft; `None` puts it back to its default.
    fn set_draft(&mut self, setting: Setting, value: Option<Value>, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.highlight_editor.draft {
            draft.menu = None;
            match value {
                Some(value) => draft.row.insert(setting.key().to_owned(), value),
                None => draft.row.remove(setting.key()),
            };
            cx.notify();
        }
    }

    /// The colour picker was confirmed.
    pub(super) fn set_highlight_color(&mut self, name: Value, cx: &mut Context<Self>) {
        self.set_draft(Setting::Color, Some(name), cx);
    }

    /// Puts the draft into the list (`ConfigureDialog::confirmed`).
    fn confirm_highlight(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.highlight_editor.draft else {
            return;
        };
        draft.added = false;
        let row = Value::Object(draft.row.clone());
        self.edit_rows(HIGHLIGHTS, cx, |rows| {
            // it may have moved or gone since
            if let Some(old) = rows.iter_mut().find(|old| old["id"] == row["id"]) {
                *old = row;
            }
        });
    }

    /// The window went away, by whatever means. One that was added and not confirmed goes too.
    pub(super) fn highlight_released(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.highlight_editor.draft.take() else {
            return;
        };
        if draft.added {
            self.table_row = None;
            self.edit_rows(HIGHLIGHTS, cx, |rows| {
                rows.retain(|row| Some(&row["id"]) != draft.row.get("id"));
            });
        }
    }

    /// Closes the open menu, if there is one.
    pub(super) fn close_highlight_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let draft = self.highlight_editor.draft.as_mut();
        let open = draft.is_some_and(|draft| draft.menu.take().is_some());
        if open {
            cx.notify();
        }
        open
    }

    fn choose_highlight_sound(&mut self, choice: SoundChoice, cx: &mut Context<Self>) {
        match choice {
            SoundChoice::None => self.set_draft(Setting::Sound, Some("".into()), cx),
            SoundChoice::BuiltIn(id) => self.set_draft(Setting::Sound, Some(id.into()), cx),
            SoundChoice::Current => cx.notify(),
            SoundChoice::Custom => {
                let edited = self
                    .highlight_editor
                    .draft
                    .as_ref()
                    .map(|draft| draft.text("id").to_owned());
                let chosen = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open Sound".into()),
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(paths))) = chosen.await else {
                        return;
                    };
                    let Some(url) = paths
                        .first()
                        .and_then(|path| Url::from_file_path(path).ok())
                    else {
                        return;
                    };
                    // Fails only while shutting down.
                    let _ = this.update(cx, |this, cx| {
                        let draft = this.highlight_editor.draft.as_ref();
                        // another one may be open by now
                        if draft.map(|draft| draft.text("id")) == edited.as_deref() {
                            this.set_draft(Setting::Sound, Some(url.as_str().into()), cx);
                        }
                    });
                })
                .detach();
                cx.notify();
            }
        }
    }

    /// The content of the window.
    pub(super) fn highlight_body(&self, cx: &mut Context<Self>) -> Div {
        let Some(draft) = &self.highlight_editor.draft else {
            return div();
        };
        let saved = draft.saved();
        let mut form = div()
            .flex()
            .flex_col()
            .gap(self.scaled(6.0))
            .child(self.draft_check(Setting::Enabled, saved.is_enabled(), cx))
            .child(self.draft_box("Name", &self.highlight_editor.name, cx));
        if let Some((_, label)) = subject_of(&saved) {
            form = form.child(self.draft_box(label, &self.highlight_editor.subject, cx));
        }
        if saved.is_user_defined() && saved.kind == "badge" {
            form = form.child(self.badge_row(&saved, cx));
        }
        if saved.is_user_defined() && saved.kind == "filter" {
            form = form.child(
                div()
                    .min_h(self.scaled(19.0))
                    .child(saved.error().unwrap_or_default()),
            );
        }
        if saved.id == "announcements" {
            let on = draft.row.get(Setting::Override.key()) == Some(&Value::Bool(true));
            form = form.child(self.draft_check(Setting::Override, on, cx));
        }
        if saved.is_user_defined() && saved.kind == "message" {
            let (regex, case) = (saved.regex, saved.case_sensitive);
            form = form
                .child(self.draft_check(Setting::Regex, regex.unwrap_or(false), cx))
                .child(self.draft_check(Setting::CaseSensitive, case.unwrap_or(false), cx));
        }
        let menu = draft
            .menu
            .map(|(setting, at)| self.draft_menu(setting, at, cx));
        let filter_help = (saved.is_user_defined() && saved.kind == "filter").then(|| {
            div()
                .child("Filters allow you to create more complex highlights.")
                .child(
                    div()
                        .flex()
                        .child("See\u{a0}")
                        .child(
                            div()
                                .id("filter-help")
                                .text_color(rgb(SELECTED))
                                .underline()
                                .cursor_pointer()
                                .child("wiki.chatterino.com/Filters")
                                .on_click(|_, _, cx| cx.open_url(FILTER_HELP)),
                        )
                        .child("\u{a0}for more information."),
                )
        });
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(self.scaled(6.0))
            .p(self.scaled(9.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_highlight_menu(cx);
                }),
            )
            .child(
                div()
                    .p(self.scaled(10.0))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("{} highlight", saved.type_name())),
            )
            .children(saved.description())
            .children(filter_help)
            .child(form)
            // Qt keeps the box of outcomes at the bottom
            .child(div().flex_1())
            .child(self.outcome_box(&saved, cx))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(self.scaled(6.0))
                    .child(
                        self.dialog_button("highlight-ok", "OK", "buttons/dialog-ok.svg")
                            .border_color(rgb(super::dialogs::DEFAULT_EDGE))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_highlight(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.dialog_button(
                            "highlight-cancel",
                            "Cancel",
                            "buttons/dialog-cancel.svg",
                        )
                        .on_click(|_, window, _| window.remove_window()),
                    ),
            )
            .children(menu)
    }

    /// The list of badges.
    fn badge_row(&self, saved: &SavedHighlight, cx: &mut Context<Self>) -> Div {
        let choices = BADGES.iter().zip(0..);
        let choices = choices.map(|((shown, _), index)| ((*shown).to_owned(), index));
        let pick = |this: &mut Self, index: usize, cx: &mut Context<Self>| {
            let Some(draft) = &mut this.highlight_editor.draft else {
                return;
            };
            let (shown, name) = BADGES[index];
            draft.row.insert("badgeName".to_owned(), name.into());
            let input = &this.highlight_editor.name;
            input.update(cx, |input, cx| input.set_placeholder(shown.to_owned(), cx));
            cx.notify();
        };
        let shown = saved.default_name().to_owned();
        let list = self.dropdown_box("Badge", shown, choices.collect(), pick, cx);
        div()
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(self.draft_label("Badge"))
            .child(div().flex_1().child(list))
    }

    /// "When highlight matches:"
    fn outcome_box(&self, saved: &SavedHighlight, cx: &mut Context<Self>) -> Div {
        let color = saved.color();
        let shown = color.map(|color| u32::from_be_bytes([color.r, color.g, color.b, color.a]));
        let picked = color.map_or_else(String::new, |color| {
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                color.a, color.r, color.g, color.b
            )
        });
        // a `ColorButton`, as wide as the form lets it be
        let color_button = self
            .tab_stop(div().id("highlight-color"))
            .debug_selector(|| "highlight-color".to_owned())
            .flex_1()
            .h(self.scaled(30.0))
            .cursor_pointer()
            .child(super::dialogs::color_face(
                shown.unwrap_or_default().to_be_bytes(),
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_color_dialog(ColorTarget::Highlight, &picked, cx);
            }));
        let (sound, playing) = sound_texts(saved.sound_id());
        let mut choices = vec![("None".to_owned(), SoundChoice::None)];
        choices.extend(DEFAULT_SOUNDS.map(|sound| {
            (
                sound.display_name.to_owned(),
                SoundChoice::BuiltIn(sound.id),
            )
        }));
        choices.push(("Custom sound...".to_owned(), SoundChoice::Custom));
        if !choices.iter().any(|(label, _)| *label == sound) {
            choices.push((sound.clone(), SoundChoice::Current));
        }
        let url = saved.sound_url();
        let sounds = self.dropdown_box(
            Setting::Sound.label(),
            sound,
            choices,
            Self::choose_highlight_sound,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .pt(self.scaled(6.0))
            .when(cfg!(windows), |box_| box_.pb(self.scaled(4.0)))
            .child("When highlight matches:")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(self.scaled(if cfg!(windows) { 8.0 } else { 6.0 }))
                    .p(self.scaled(9.0))
                    .border_1()
                    .border_color(rgb(0x33_33_33))
                    .rounded(self.scaled(2.0))
                    .child(self.draft_check(Setting::Mentions, saved.shows_in_mentions(), cx))
                    .child(self.draft_check(Setting::Alert, saved.alerts(), cx))
                    .child(self.draft_row(Setting::Color, color_button, cx))
                    .child(self.draft_row(Setting::Sound, div().flex_1().child(sounds), cx))
                    .child(playing)
                    .child(
                        self.settings_button("highlight-test", "Test sound", url.is_some())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                                if let (Some(url), Some(sounds)) = (&url, &this.sounds) {
                                    sounds.play(sound_of(url));
                                }
                            })),
                    ),
            )
    }

    /// Opens the menu of `setting` on a right click on `row`.
    fn with_menu(&self, setting: Setting, row: Div, cx: &mut Context<Self>) -> Div {
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if let Some(draft) = &mut this.highlight_editor.draft {
                    draft.menu = Some((setting, event.position));
                    cx.notify();
                }
            }),
        )
    }

    /// `label`, as wide as the widest label of its form, as a `QFormLayout` has it.
    fn draft_label(&self, label: &'static str) -> Div {
        let outcomes = [
            Setting::Mentions,
            Setting::Alert,
            Setting::Color,
            Setting::Sound,
        ]
        .map(Setting::label);
        let column = if outcomes.contains(&label) {
            outcomes.to_vec()
        } else {
            self.top_labels()
        };
        // the others take no height, but count for the width
        let others = column
            .into_iter()
            .map(|other| div().h_0().invisible().child(other));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(label)
            .children(others)
    }

    /// The labels of the rows above the outcomes.
    fn top_labels(&self) -> Vec<&'static str> {
        let mut labels = vec![Setting::Enabled.label(), "Name"];
        let Some(draft) = &self.highlight_editor.draft else {
            return labels;
        };
        let saved = draft.saved();
        labels.extend(subject_of(&saved).map(|(_, label)| label));
        if saved.is_user_defined() && saved.kind == "badge" {
            labels.push("Badge");
        }
        if saved.id == "announcements" {
            labels.push(Setting::Override.label());
        }
        if saved.is_user_defined() && saved.kind == "message" {
            labels.extend([Setting::Regex, Setting::CaseSensitive].map(Setting::label));
        }
        labels
    }

    /// A label and its control.
    fn draft_row(
        &self,
        setting: Setting,
        control: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = div()
            .flex()
            .items_center()
            .min_h(self.scaled(19.0))
            .gap(self.scaled(6.0))
            .child(self.draft_label(setting.label()))
            .child(control);
        self.with_menu(setting, row, cx)
    }

    fn draft_check(&self, setting: Setting, on: bool, cx: &mut Context<Self>) -> Div {
        let check = self
            .tab_stop(self.settings_check(on).id(setting.key()))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_draft(setting, Some(Value::from(!on)), cx);
            }));
        self.draft_row(setting, check, cx)
    }

    fn draft_box(&self, label: &'static str, input: &Entity<TextInput>, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(self.draft_label(label))
            .child(self.input_box(input, cx).flex_1())
    }

    /// The menu of a setting (`addSettingMenu`).
    fn draft_menu(&self, setting: Setting, at: Point<Pixels>, cx: &mut Context<Self>) -> Div {
        let entry = |label: &'static str| {
            div()
                .id(label)
                .px(self.scaled(26.0))
                .py(self.scaled(4.0))
                .hover(|style| style.bg(rgb(SELECTED)))
                .child(label)
        };
        let reset = entry("Reset to default").on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.set_draft(setting, None, cx)),
        );
        let regex = (setting == Setting::Regex).then(|| {
            entry("Regex help").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.close_highlight_menu(cx);
                cx.open_url(REGEX_HELP);
            }))
        });
        let no_color = (setting == Setting::Color).then(|| {
            entry("Disable background color").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.set_draft(Setting::Color, Some("none".into()), cx);
                },
            ))
        });
        self.popup_menu()
            .left(at.x)
            .top(at.y)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(reset)
            .children(regex)
            .children(no_color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_named_as_the_dialog_names_them() {
        assert_eq!(sound_texts("").0, "None");
        assert_eq!(sound_texts("001-ping2").0, "Chatterino default");
        assert_eq!(sound_texts("file:///C:/a%20b/ping.wav").0, "ping.wav");
    }

    #[test]
    fn only_the_users_own_have_a_box_for_what_they_match() {
        let filter = read(&json!({ "id": "1", "type": "filter", "filterText": "a" }));
        assert_eq!(subject_of(&filter), Some(("filterText", "Filter")));
        assert_eq!(subject_of(&read(&json!({ "id": "whispers" }))), None);
        let badge = read(&json!({ "id": "2", "type": "badge" }));
        assert_eq!((subject_of(&badge), badge.type_name()), (None, "Badge"));
    }
}
