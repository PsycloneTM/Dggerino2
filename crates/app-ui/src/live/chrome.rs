// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Windows draws nothing of its frame, so the bar has the minimize, maximize and close buttons.
//! macOS keeps its traffic lights. Linux keeps the frame of the desktop above this bar.

use app_core::notebook::TabId;
use dgg::DggAccountData;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, MouseButton, Pixels, Point, SharedString, Stateful, Window,
    WindowControlArea, div, px,
};

use super::{ChatWindow, popup::PopupKind, settings::Page};
use crate::saved::{save_accounts, save_value};

/// The bar's height at scale 1.
const BAR_HEIGHT: f32 = 30.0;
/// The size of a tab's menu at scale 1.
const TAB_MENU_WIDTH: f32 = 160.0;
const TAB_MENU_HEIGHT: f32 = 70.0;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Account,
    /// The right-click menu of a tab, placed below the title bar.
    Tab {
        id: TabId,
        left: Pixels,
        top: Pixels,
    },
}

impl ChatWindow {
    /// Opens the menu of the tab `id` at the pointer, kept inside the window.
    pub(super) fn open_tab_menu(
        &mut self,
        id: TabId,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let size = window.viewport_size();
        let bar = self.scaled(BAR_HEIGHT);
        let left =
            at.x.min(size.width - self.scaled(TAB_MENU_WIDTH))
                .max(px(0.0));
        let top = (at.y - bar)
            .min(size.height - bar - self.scaled(TAB_MENU_HEIGHT))
            .max(px(0.0));
        self.menu = Some(Menu::Tab { id, left, top });
        cx.notify();
    }

    fn tab_menu(&self, id: TabId, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let line = self.color("splits.messageSeperator");
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.menu = None;
            cx.notify();
        };
        div()
            .absolute()
            .top(self.scaled(BAR_HEIGHT))
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| close(this, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| close(this, cx)),
            )
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(self.scaled(TAB_MENU_WIDTH))
                    .py(self.scaled(4.0))
                    .flex()
                    .flex_col()
                    .bg(self.color("splits.header.background"))
                    .border_1()
                    .border_color(line)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        self.account_row("tab-rename-item".into(), "Rename Tab…".to_owned(), false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.menu = None;
                                this.start_rename(id, window, cx);
                            })),
                    )
                    .child(
                        self.account_row("tab-close-item".into(), "Close Tab".to_owned(), false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.menu = None;
                                this.close_tab(id, cx);
                            })),
                    )
                    .child(
                        self.account_row(
                            "tab-duplicate-item".into(),
                            "Duplicate Tab".to_owned(),
                            false,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.menu = None;
                                this.duplicate_tab(id, cx);
                            },
                        )),
                    ),
            )
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        cx.notify();
    }

    /// The bar that stands in for the system's title bar.
    pub(super) fn title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let user = div()
            .id("user")
            .occlude()
            .flex_none()
            .cursor_pointer()
            .px(self.scaled(8.0))
            .child(self.user_name.clone())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_menu(Menu::Account, cx);
            }));
        let settings = self
            .icon_button(
                "settings",
                self.themed_icon(
                    "buttons/settings-darkMode.svg",
                    "buttons/settings-lightMode.svg",
                ),
                "Settings",
                self.icon_tint(),
            )
            .occlude()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.open_popup(PopupKind::Settings, cx);
                cx.notify();
            }));
        let maximize = if window.is_maximized() {
            "\u{e923}"
        } else {
            "\u{e922}"
        };
        div()
            .window_control_area(WindowControlArea::Drag)
            .flex()
            .flex_none()
            .items_center()
            .h(self.scaled(BAR_HEIGHT))
            .bg(self.color("splits.header.background"))
            .border_b_1()
            .border_color(self.color("splits.messageSeperator"))
            // Room for the traffic lights.
            .when(cfg!(target_os = "macos"), |bar| bar.pl(px(78.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px(self.scaled(8.0))
                    .child("Dggerino DGG"),
            )
            .child(user)
            .child(settings)
            .when(cfg!(target_os = "windows"), |bar| {
                bar.child(self.caption_button("min", "\u{e921}", WindowControlArea::Min))
                    .child(self.caption_button("max", maximize, WindowControlArea::Max))
                    .child(self.caption_button("close", "\u{e8bb}", WindowControlArea::Close))
            })
    }

    /// A button of the Windows frame. Windows itself does what a click on it means.
    fn caption_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        area: WindowControlArea,
    ) -> Stateful<Div> {
        let hover = if area == WindowControlArea::Close {
            gpui::rgb(0xc4_2b_1c)
        } else {
            self.color("splits.messageSeperator")
        };
        div()
            .id(id)
            .occlude()
            .window_control_area(area)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.scaled(40.0))
            .h_full()
            .font_family("Segoe MDL2 Assets")
            .text_size(self.scaled(10.0))
            .hover(move |style| style.bg(hover))
            .child(glyph)
    }

    /// A line of the account popup. The caller adds what a click does.
    fn account_row(&self, id: SharedString, label: String, selected: bool) -> Stateful<Div> {
        let accent = self.color("accent");
        let hover = self.color("splits.messageSeperator");
        div()
            .id(id)
            .px(self.scaled(8.0))
            .cursor_pointer()
            .when(selected, |row| row.bg(accent))
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .child(label)
    }

    /// The open menu: the account popup below the title bar, or a tab's. A click anywhere else
    /// in the window closes it.
    pub(super) fn menu_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        if let Menu::Tab { id, left, top } = self.menu? {
            return Some(self.tab_menu(id, left, top, cx));
        }
        let current = self.accounts.current().username().to_owned();
        let mut rows = vec![
            self.account_row(
                "guest".into(),
                "- anonymous -".to_owned(),
                current.is_empty(),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.switch_account("", window, cx);
            })),
        ];
        for account in self.accounts.accounts() {
            let name = account.username().to_owned();
            rows.push(
                self.account_row(
                    format!("account-{name}").into(),
                    account.display_name().to_owned(),
                    name == current,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.switch_account(&name, window, cx);
                })),
            );
        }
        let manage = self
            .button("manage", "Manage Accounts")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.settings_page = Page::Accounts;
                this.open_popup(PopupKind::Settings, cx);
                cx.notify();
            }));
        let line = self.color("splits.messageSeperator");
        Some(
            div()
                .absolute()
                .top(self.scaled(BAR_HEIGHT))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .right(self.scaled(4.0))
                        .w(self.scaled(200.0))
                        .p(self.scaled(8.0))
                        .flex()
                        .flex_col()
                        .gap(self.scaled(6.0))
                        .bg(self.color("splits.header.background"))
                        .border_1()
                        .border_color(line)
                        // A click inside keeps the popup open.
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div().flex().justify_center().child(
                                div()
                                    .px(self.scaled(10.0))
                                    .border_t_1()
                                    .border_color(self.color("accent"))
                                    .bg(line)
                                    .child("Dgg"),
                            ),
                        )
                        .child(
                            div()
                                .min_h(self.scaled(110.0))
                                .border_t_1()
                                .border_color(line)
                                .children(rows),
                        )
                        .child(manage),
                ),
        )
    }

    /// Reads a login key from the clipboard. The chat thread checks it with the site.
    pub(super) fn add_account(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let key = cx.read_from_clipboard().and_then(|item| item.text());
        match key.filter(|key| !key.trim().is_empty()) {
            // Fails only if the chat thread is gone.
            Some(key) => {
                let _ = self.typed.send(super::Command::Login(key));
            }
            None => self.notice("Copy your login key first, then choose this again.", cx),
        }
        cx.notify();
    }

    /// The site accepted a key.
    pub(super) fn logged_in(
        &mut self,
        data: &DggAccountData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.accounts.add_and_activate(data).is_some() {
            self.save_and_restart(window, cx);
        }
    }

    /// Makes `name` the account in use (empty: the guest) and connects again as it.
    pub(super) fn switch_account(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.accounts.set_current(name);
        self.save_and_restart(window, cx);
    }

    pub(super) fn save_and_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(file) = &self.settings_file {
            save_accounts(file, &self.accounts);
        }
        let data = self.accounts.current().to_data();
        self.restart(data, window, cx);
    }

    pub(super) fn save(&self, path: &str, value: serde_json::Value) {
        if let Some(file) = &self.settings_file {
            save_value(file, path, value);
        }
    }
}
