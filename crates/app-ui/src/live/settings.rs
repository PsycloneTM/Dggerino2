// SPDX-License-Identifier: MIT
//! The settings window: pages at the left, a search box above, Ok and Cancel below. It has the
//! settings that work here; changes show at once, and Cancel takes them back.

use chat_rules::nicknames::Nickname;
use dgg::site::{profile_url, site_url};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, SharedString, Stateful, Window, div, px};

use super::ChatWindow;
use crate::{
    appearance::{HeaderParts, TabPosition, TabSettings},
    poll_banner::PollSize,
    theme::Theme,
};

/// The themes built into the application.
const THEMES: [&str; 4] = ["White", "Light", "Dark", "Black"];
/// The zoom levels offered, in percent.
const ZOOMS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Accounts,
    Nicknames,
    Commands,
    About,
}

/// What Cancel goes back to.
#[derive(Clone)]
pub(super) struct Snapshot {
    theme: String,
    scale: f32,
    on_top: bool,
    header: HeaderParts,
    tabs: TabSettings,
    poll_size: PollSize,
    nicknames: Vec<Nickname>,
}

/// The checkboxes of the stream header: label and settings key.
const HEADER_FLAGS: [(&str, &str); 4] = [
    ("Show uptime", "showUptime"),
    ("Show viewer count", "showViewerCount"),
    ("Show category", "showGame"),
    ("Show title", "showTitle"),
];

fn header_flag<'a>(header: &'a mut HeaderParts, key: &str) -> &'a mut bool {
    match key {
        "showUptime" => &mut header.uptime,
        "showViewerCount" => &mut header.viewers,
        "showGame" => &mut header.game,
        _ => &mut header.title,
    }
}

impl ChatWindow {
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            theme: self.theme_name.clone(),
            scale: self.appearance.scale,
            on_top: self.appearance.always_on_top,
            header: self.appearance.header,
            tabs: self.appearance.tabs,
            poll_size: self.appearance.poll_size,
            nicknames: self.nicknames(),
        }
    }

    fn revert(&mut self, cx: &mut Context<Self>) {
        let Some(mut before) = self.before.take() else {
            return;
        };
        if before.theme != self.theme_name {
            self.choose_theme(&before.theme, cx);
        }
        self.set_zoom(before.scale, cx);
        self.set_on_top(before.on_top, cx);
        for (_, key) in HEADER_FLAGS {
            let on = *header_flag(&mut before.header, key);
            self.set_header_flag(key, on, cx);
        }
        self.set_tab_position(before.tabs.position, cx);
        self.set_tab_close_button(before.tabs.close_button, cx);
        self.set_tab_rename(before.tabs.rename_on_click, cx);
        self.set_poll_size(before.poll_size, cx);
        self.cell = None;
        self.set_nicknames(before.nicknames, cx);
    }

    fn choose_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        name.clone_into(&mut self.theme_name);
        self.appearance.set_theme(Theme::built_in(name));
        self.apply_theme(cx);
        self.save("/appearance/theme/name", name.into());
    }

    pub(super) fn set_zoom(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.appearance.scale = scale;
        self.apply_scale(cx);
        self.save("/appearance/uiScale2", f64::from(scale).into());
    }

    pub(super) fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.always_on_top = on;
        self.save("/appearance/windowAlwaysOnTop", on.into());
        cx.notify();
    }

    fn set_tab_position(&mut self, position: TabPosition, cx: &mut Context<Self>) {
        self.appearance.tabs.position = position;
        let number: u8 = match position {
            TabPosition::Top => 0,
            TabPosition::Left => 1,
            TabPosition::Right => 2,
            TabPosition::Bottom => 3,
        };
        self.save("/appearance/tabDirection", number.into());
        cx.notify();
    }

    fn set_tab_close_button(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.tabs.close_button = on;
        self.save("/appearance/showTabCloseButton", on.into());
        cx.notify();
    }

    fn set_tab_rename(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.tabs.rename_on_click = on;
        self.save("/behaviour/disableTabRenamingOnClick", (!on).into());
        cx.notify();
    }

    fn set_poll_size(&mut self, size: PollSize, cx: &mut Context<Self>) {
        self.appearance.poll_size = size;
        // The question's text follows the size of the poll.
        self.apply_scale(cx);
        self.save("/x-dggerino/poll-size", format!("{size:?}").into());
    }

    fn set_header_flag(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        *header_flag(&mut self.appearance.header, key) = on;
        self.save(&format!("/appearance/splitheader/{key}"), on.into());
        cx.notify();
    }

    /// Runs `action` with the chat's window. An account change makes a new connection, which
    /// must not belong to the settings window.
    fn in_main(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let main = self.main;
        let chat = cx.entity();
        cx.defer(move |cx| {
            // Fails only while shutting down.
            let _ = main.update(cx, |_, window, cx| {
                chat.update(cx, |chat, cx| action(chat, window, cx));
            });
        });
    }

    pub(super) fn button(&self, id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id(id)
            .flex()
            .justify_center()
            .px(self.scaled(14.0))
            .py(self.scaled(3.0))
            .border_1()
            .border_color(hover)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(label.into())
    }

    pub(super) fn heading(&self, text: &'static str) -> Div {
        div()
            .py(self.scaled(6.0))
            .text_size(self.scaled(20.0))
            .text_color(self.color("accent"))
            .child(text)
    }

    fn checkbox(&self, id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .py(self.scaled(3.0))
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .justify_center()
                    .w(self.scaled(14.0))
                    .h(self.scaled(14.0))
                    .line_height(self.scaled(12.0))
                    .bg(self.color("splits.messageSeperator"))
                    .child(if on { "✓" } else { "" }),
            )
            .child(label)
    }

    /// A label with the current value at the right, which opens the choices below.
    fn dropdown<T: Copy + 'static>(
        &self,
        name: &'static str,
        value: String,
        choices: Vec<(String, T)>,
        choose: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.dropdown == Some(name);
        let line = self.color("splits.messageSeperator");
        let button = div()
            .id(name)
            .flex()
            .justify_between()
            .w(self.scaled(150.0))
            .px(self.scaled(6.0))
            .py(self.scaled(2.0))
            .bg(line)
            .cursor_pointer()
            .child(value)
            .child("▾")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.dropdown = (this.dropdown != Some(name)).then_some(name);
                cx.notify();
            }));
        let list =
            open.then(|| {
                div().flex().justify_end().child(
                    div()
                        .w(self.scaled(150.0))
                        .border_1()
                        .border_color(line)
                        .children(choices.into_iter().enumerate().map(
                            |(index, (label, choice))| {
                                div()
                                    .id((name, index))
                                    .px(self.scaled(6.0))
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(line))
                                    .child(label)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.dropdown = None;
                                        choose(this, choice, cx);
                                    }))
                            },
                        )),
                )
            });
        div()
            .py(self.scaled(3.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(format!("{name}:"))
                    .child(button),
            )
            .children(list)
    }

    fn general_page(&self, cx: &mut Context<Self>) -> Div {
        let query = self.settings_query.to_lowercase();
        let shown = |label: &str| label.to_lowercase().contains(&query);
        let mut page = div().child(self.heading("Interface:"));
        if shown("Theme") {
            let choices = THEMES.map(|name| (name.to_owned(), name)).to_vec();
            page = page.child(self.dropdown(
                "Theme",
                self.theme_name.clone(),
                choices,
                |this, name, cx| this.choose_theme(name, cx),
                cx,
            ));
        }
        if shown("Zoom") {
            let choices = ZOOMS
                .map(|percent| (format!("{percent}%"), f32::from(percent) / 100.0))
                .to_vec();
            let value = format!("{:.0}%", self.appearance.scale * 100.0);
            page = page.child(self.dropdown("Zoom", value, choices, Self::set_zoom, cx));
        }
        if shown("Always on top") {
            let on = self.appearance.always_on_top;
            page = page.child(
                self.checkbox("on-top", "Always on top (after restart)", on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_on_top(!on, cx);
                    })),
            );
        }
        if shown("Tab layout") {
            let choices = [
                ("Top", TabPosition::Top),
                ("Left", TabPosition::Left),
                ("Right", TabPosition::Right),
                ("Bottom", TabPosition::Bottom),
            ]
            .map(|(label, position)| (label.to_owned(), position))
            .to_vec();
            let value = format!("{:?}", self.appearance.tabs.position);
            page =
                page.child(self.dropdown("Tab layout", value, choices, Self::set_tab_position, cx));
        }
        if shown("Show tab close button") {
            let on = self.appearance.tabs.close_button;
            page = page.child(
                self.checkbox("tab-close", "Show tab close button", on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_tab_close_button(!on, cx);
                    })),
            );
        }
        if shown("Disable renaming of tabs on double-click") {
            let on = self.appearance.tabs.rename_on_click;
            page = page.child(
                self.checkbox(
                    "tab-rename",
                    "Disable renaming of tabs on double-click",
                    !on,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_tab_rename(!on, cx);
                })),
            );
        }
        if shown("Destiny.gg poll size") {
            let choices = [PollSize::Small, PollSize::Medium, PollSize::Large]
                .map(|size| (format!("{size:?}"), size))
                .to_vec();
            let value = format!("{:?}", self.appearance.poll_size);
            page = page.child(self.dropdown(
                "Destiny.gg poll size",
                value,
                choices,
                Self::set_poll_size,
                cx,
            ));
        }
        page = page.child(self.heading("Stream header:"));
        let mut header = self.appearance.header;
        for (label, key) in HEADER_FLAGS {
            if !shown(label) {
                continue;
            }
            let on = *header_flag(&mut header, key);
            page = page.child(self.checkbox(key, label, on).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.set_header_flag(key, !on, cx)),
            ));
        }
        page
    }

    fn accounts_page(&self, cx: &mut Context<Self>) -> Div {
        let current = self.accounts.current().username().to_owned();
        let accent = self.color("accent");
        let guest = std::iter::once((String::new(), "- anonymous -".to_owned()));
        let accounts = self.accounts.accounts().iter().map(|account| {
            (
                account.username().to_owned(),
                account.display_name().to_owned(),
            )
        });
        let rows: Vec<_> = guest
            .chain(accounts)
            .enumerate()
            .map(|(index, (name, label))| {
                div()
                    .id(("account", index))
                    .px(self.scaled(6.0))
                    .cursor_pointer()
                    .when(name == current, |row| row.bg(accent))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let name = name.clone();
                        this.in_main(cx, move |this, window, cx| {
                            this.switch_account(&name, window, cx);
                        });
                    }))
            })
            .collect();
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(6.0))
            .pt(self.scaled(8.0))
            .child(
                self.button("add", "Add account: paste login key")
                    .on_click(cx.listener(Self::add_account)),
            )
            .child(self.button("key", "Get a login key…").on_click(cx.listener(
                |_, _: &ClickEvent, _, cx| {
                    cx.open_url(site_url("/profile/developer").as_str());
                },
            )));
        if !current.is_empty() {
            let name = current.clone();
            buttons = buttons
                .child(self.button("profile", "My profile").on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        cx.open_url(profile_url(&name).as_str());
                    },
                )))
                .child(
                    self.button("remove", "Remove this account")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let name = current.clone();
                            this.in_main(cx, move |this, window, cx| {
                                this.accounts.remove(&name);
                                this.switch_account("", window, cx);
                            });
                        })),
                );
        }
        div()
            .child(self.heading("Accounts:"))
            .children(rows)
            .child(buttons)
    }

    pub(super) fn settings_body(&self, cx: &mut Context<Self>) -> Div {
        let line = self.color("splits.messageSeperator");
        // A search filters the tables, and elsewhere looks through the general settings.
        let shown = if self.settings_query.is_empty()
            || matches!(self.settings_page, Page::Nicknames | Page::Commands)
        {
            self.settings_page
        } else {
            Page::General
        };
        let pages = [
            ("page-general", "General", Page::General),
            ("page-accounts", "Accounts", Page::Accounts),
            ("page-nicknames", "Nicknames", Page::Nicknames),
            ("page-commands", "Commands", Page::Commands),
            ("page-about", "About", Page::About),
        ]
        .map(|(id, label, page)| {
            div()
                .id(id)
                .px(self.scaled(10.0))
                .py(self.scaled(5.0))
                .cursor_pointer()
                .when(shown == page, |item| {
                    item.bg(line).text_color(self.color("accent"))
                })
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.settings_page = page;
                    this.dropdown = None;
                    this.cell = None;
                    this.settings_search
                        .update(cx, |input, cx| input.reset(window, cx));
                    cx.notify();
                }))
        });
        let content = match shown {
            Page::General => self.general_page(cx),
            Page::Accounts => self.accounts_page(cx),
            Page::Nicknames => self.nicknames_page(cx),
            Page::Commands => self.commands_page(cx),
            Page::About => div()
                .child(self.heading("About:"))
                .child(format!("Dggerino DGG {}", env!("CARGO_PKG_VERSION"))),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.search_box(&self.settings_search))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_none().w(px(160.0)).px(px(8.0)).children(pages))
                    .child(
                        div()
                            .id("settings-content")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .px(self.scaled(12.0))
                            .child(content),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(self.scaled(8.0))
                    .p(self.scaled(8.0))
                    .child(self.button("ok", "Ok").on_click(cx.listener(
                        |this, _: &ClickEvent, window, _| {
                            this.before = None;
                            window.remove_window();
                        },
                    )))
                    .child(self.button("cancel", "Cancel").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.revert(cx);
                            window.remove_window();
                        },
                    ))),
            )
    }
}
