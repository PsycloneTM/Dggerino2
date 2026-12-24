// SPDX-License-Identifier: MIT
//! The Commands page: `widgets/settingspages/CommandPage.cpp` and its table. These are kept in
//! `commands.json`, so Cancel does not take changes back.

use std::sync::{PoisonError, RwLockReadGuard};

use chat_rules::commands::{Command, UserCommands};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, div};

use super::ChatWindow;
use crate::saved::save_value;

impl ChatWindow {
    pub(super) fn commands(&self) -> RwLockReadGuard<'_, UserCommands> {
        let commands = self.rules.commands.read();
        commands.unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the list, puts it in use and saves it.
    fn change_commands(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<Command>)) {
        let mut list = self.commands().list().to_vec();
        change(&mut list);
        // trims, so that what is saved is what runs
        let changed = UserCommands::new(list);
        match (&self.settings_file, serde_json::to_value(changed.list())) {
            (Some(file), Ok(value)) => {
                save_value(&file.with_file_name("commands.json"), "/commands", value);
            }
            (_, Err(error)) => tracing::warn!(%error, "could not save the commands"),
            (None, Ok(_)) => {}
        }
        let commands = self.rules.commands.write();
        *commands.unwrap_or_else(PoisonError::into_inner) = changed;
        cx.notify();
    }

    pub(super) fn set_command_text(
        &mut self,
        row: usize,
        func: bool,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.change_commands(cx, |list| {
            if let Some(command) = list.get_mut(row) {
                if func {
                    command.func = text;
                } else {
                    command.name = text;
                }
            }
        });
    }

    pub(super) fn commands_page(&self, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let list = self.commands().list().to_vec();
        let duplicate = list
            .iter()
            .enumerate()
            .any(|(at, command)| list[..at].iter().any(|other| other.name == command.name));
        let header = div()
            .flex()
            .gap(self.scaled(4.0))
            .text_color(self.color("accent"))
            .child(div().flex_1().min_w_0().child("Trigger"))
            .child(div().flex_1().min_w_0().child("Command"))
            .child(div().flex_none().w(self.scaled(60.0)).child("In menu"))
            .child(div().flex_none().w(self.scaled(80.0)));
        let rows: Vec<_> = list
            .iter()
            .enumerate()
            .filter(|(_, command)| {
                command.name.to_lowercase().contains(&query)
                    || command.func.to_lowercase().contains(&query)
            })
            .map(|(row, command)| {
                let shown = command.show_in_msg_context_menu;
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(4.0))
                    .py(self.scaled(2.0))
                    .child(self.text_cell(row, false, &command.name, cx))
                    .child(self.text_cell(row, true, &command.func, cx))
                    .child(
                        self.small("in-menu", row, if shown { "☑" } else { "☐" })
                            .w(self.scaled(60.0))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.change_commands(cx, |list| {
                                    if let Some(command) = list.get_mut(row) {
                                        command.show_in_msg_context_menu = !shown;
                                    }
                                });
                            })),
                    )
                    .child(self.small("command-up", row, "↑").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_commands(cx, |list| {
                                if row > 0 && row < list.len() {
                                    list.swap(row - 1, row);
                                }
                            });
                        },
                    )))
                    .child(self.small("command-down", row, "↓").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_commands(cx, |list| {
                                if row + 1 < list.len() {
                                    list.swap(row, row + 1);
                                }
                            });
                        },
                    )))
                    .child(self.small("command-remove", row, "✕").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.cell = None;
                            this.change_commands(cx, |list| {
                                if row < list.len() {
                                    list.remove(row);
                                }
                            });
                        },
                    )))
            })
            .collect();
        div()
            .child(self.heading("Commands:"))
            .children(duplicate.then_some(
                "Multiple commands with the same trigger found. Only one of the commands will work.",
            ))
            .child(header)
            .children(rows)
            .child(
                div().flex().pt(self.scaled(8.0)).child(
                    self.button("add-command", "Add")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.change_commands(cx, |list| {
                                list.push(Command {
                                    name: "/command".to_owned(),
                                    func: "I made a new command HeyGuys".to_owned(),
                                    show_in_msg_context_menu: false,
                                });
                            });
                        })),
                ),
            )
    }
}
