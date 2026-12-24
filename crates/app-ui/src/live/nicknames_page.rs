// SPDX-License-Identifier: MIT
//! The Nicknames page: `widgets/settingspages/NicknamesPage.cpp` and its table.

use std::sync::PoisonError;

use chat_rules::nicknames::Nickname;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, KeyDownEvent, Stateful, div};

use super::ChatWindow;
use super::settings::Page;
use crate::saved::NICKNAMES;

/// A text cell being edited.
pub(super) struct Cell {
    row: usize,
    /// The second text column, not the first.
    replacement: bool,
    /// What the box held when last looked at.
    text: String,
}

/// `nickname` with a new value in one of its text columns. The model trims usernames.
fn with_text(nickname: &Nickname, replacement: bool, text: &str) -> Nickname {
    let (name, replace) = if replacement {
        (nickname.name(), text)
    } else {
        (text.trim(), nickname.replacement())
    };
    Nickname::new(
        name.to_owned(),
        replace.to_owned(),
        nickname.is_regex(),
        nickname.is_case_sensitive(),
    )
}

impl ChatWindow {
    pub(super) fn nicknames(&self) -> Vec<Nickname> {
        let nicknames = self.rules.nicknames.read();
        nicknames.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Puts `list` in use and saves it.
    pub(super) fn set_nicknames(&mut self, list: Vec<Nickname>, cx: &mut Context<Self>) {
        match serde_json::to_value(&list) {
            Ok(value) => self.save(NICKNAMES, value),
            Err(error) => tracing::warn!(%error, "could not save the nicknames"),
        }
        let nicknames = self.rules.nicknames.write();
        *nicknames.unwrap_or_else(PoisonError::into_inner) = list;
        cx.notify();
    }

    fn change_nicknames(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Nickname>),
    ) {
        let mut list = self.nicknames();
        change(&mut list);
        self.set_nicknames(list, cx);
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
        let (row, replacement) = (cell.row, cell.replacement);
        if self.settings_page == Page::Commands {
            self.set_command_text(row, replacement, text, cx);
            return;
        }
        self.change_nicknames(cx, |list| {
            if let Some(nickname) = list.get_mut(row) {
                *nickname = with_text(nickname, replacement, &text);
            }
        });
    }

    pub(super) fn text_cell(
        &self,
        row: usize,
        replacement: bool,
        value: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = if replacement {
            "replacement"
        } else {
            "username"
        };
        let cell = div().id((id, row)).flex_1().min_w_0().px(self.scaled(4.0));
        if self
            .cell
            .as_ref()
            .is_some_and(|cell| cell.row == row && cell.replacement == replacement)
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
        let text = value.to_owned();
        cell.cursor_text()
            .overflow_hidden()
            .child(text.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.cell = Some(Cell {
                    row,
                    replacement,
                    text: text.clone(),
                });
                this.cell_input
                    .update(cx, |input, cx| input.set_text(&text, window, cx));
                let focus = this.cell_input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                cx.notify();
            }))
    }

    /// A button in a row, or a checkbox.
    pub(super) fn small(&self, id: &'static str, row: usize, label: &'static str) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id((id, row))
            .flex()
            .flex_none()
            .justify_center()
            .w(self.scaled(24.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(label)
    }

    fn flag_cell(
        &self,
        id: &'static str,
        row: usize,
        on: bool,
        flip: fn(&Nickname) -> Nickname,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.small(id, row, if on { "☑" } else { "☐" })
            .w(self.scaled(60.0))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.change_nicknames(cx, |list| {
                    if let Some(nickname) = list.get_mut(row) {
                        *nickname = flip(nickname);
                    }
                });
            }))
    }

    pub(super) fn nicknames_page(&self, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let header = div()
            .flex()
            .gap(self.scaled(4.0))
            .text_color(self.color("accent"))
            .child(div().flex_1().min_w_0().child("Username"))
            .child(div().flex_1().min_w_0().child("Nickname"))
            .child(div().flex_none().w(self.scaled(60.0)).child("Regex"))
            .child(div().flex_none().w(self.scaled(60.0)).child("Case"))
            .child(div().flex_none().w(self.scaled(80.0)));
        let rows: Vec<_> = self
            .nicknames()
            .iter()
            .enumerate()
            .filter(|(_, nickname)| {
                nickname.name().to_lowercase().contains(&query)
                    || nickname.replacement().to_lowercase().contains(&query)
            })
            .map(|(row, nickname)| {
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(4.0))
                    .py(self.scaled(2.0))
                    .child(self.text_cell(row, false, nickname.name(), cx))
                    .child(self.text_cell(row, true, nickname.replacement(), cx))
                    .child(self.flag_cell(
                        "regex",
                        row,
                        nickname.is_regex(),
                        |n| {
                            Nickname::new(
                                n.name().to_owned(),
                                n.replacement().to_owned(),
                                !n.is_regex(),
                                n.is_case_sensitive(),
                            )
                        },
                        cx,
                    ))
                    .child(self.flag_cell(
                        "case",
                        row,
                        nickname.is_case_sensitive(),
                        |n| {
                            Nickname::new(
                                n.name().to_owned(),
                                n.replacement().to_owned(),
                                n.is_regex(),
                                !n.is_case_sensitive(),
                            )
                        },
                        cx,
                    ))
                    .child(self.small("up", row, "↑").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_nicknames(cx, |list| {
                                if row > 0 && row < list.len() {
                                    list.swap(row - 1, row);
                                }
                            });
                        },
                    )))
                    .child(self.small("down", row, "↓").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_nicknames(cx, |list| {
                                if row + 1 < list.len() {
                                    list.swap(row, row + 1);
                                }
                            });
                        },
                    )))
                    .child(self.small("remove", row, "✕").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_nicknames(cx, |list| {
                                if row < list.len() {
                                    list.remove(row);
                                }
                            });
                        },
                    )))
            })
            .collect();
        div()
            .child(self.heading("Nicknames:"))
            .child(
                "Nicknames do not work with features such as user highlights and filters. \
                 With those features you will still need to use the user's original name.",
            )
            .child(header)
            .children(rows)
            .child(div().flex().pt(self.scaled(8.0)).child(
                self.button("add-nickname", "Add").on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.change_nicknames(cx, |list| {
                            list.push(Nickname::new(
                                "Username".to_owned(),
                                "Nickname".to_owned(),
                                false,
                                false,
                            ));
                        });
                    },
                )),
            ))
    }
}
