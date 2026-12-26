// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Windows draws nothing of its frame, so the bar has the minimize, maximize and close buttons.
//! macOS keeps its traffic lights. Linux keeps the frame of the desktop above this bar.

use app_core::notebook::TabId;
use dgg::{DggAccountData, site::site_url};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, MouseButton, Pixels, Point, SharedString, Stateful, Window,
    WindowControlArea, div, px,
};

use super::{ChatWindow, PanelKind, popup::PopupKind, settings::Page};
use crate::saved::{save_accounts, save_value};

/// The bar's height at scale 1.
const BAR_HEIGHT: f32 = 30.0;
/// The size of a tab's menu at scale 1.
const TAB_MENU_WIDTH: f32 = 160.0;
const TAB_MENU_HEIGHT: f32 = 88.0;
/// The size of a split's menu at scale 1.
const SPLIT_MENU_WIDTH: f32 = 160.0;
const SPLIT_MENU_HEIGHT: f32 = 142.0;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Account,
    /// The right-click menu of a tab, placed below the title bar.
    Tab {
        id: TabId,
        left: Pixels,
        top: Pixels,
    },
    /// The menu of the selected split, placed below the title bar.
    Split {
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
        let (left, top) = self.menu_place(at, TAB_MENU_WIDTH, TAB_MENU_HEIGHT, window);
        self.menu = Some(Menu::Tab { id, left, top });
        cx.notify();
    }

    /// Opens the menu of the selected split at the pointer. Pressing on a split's header has
    /// selected it by the time a row is chosen.
    pub(super) fn open_split_menu(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (left, top) = self.menu_place(at, SPLIT_MENU_WIDTH, SPLIT_MENU_HEIGHT, window);
        self.menu = Some(Menu::Split { left, top });
        cx.notify();
    }

    /// Where a menu of this size goes, below the title bar and inside the window.
    fn menu_place(
        &self,
        at: Point<Pixels>,
        width: f32,
        height: f32,
        window: &Window,
    ) -> (Pixels, Pixels) {
        let size = window.viewport_size();
        let bar = self.scaled(BAR_HEIGHT);
        let left = at.x.min(size.width - self.scaled(width)).max(px(0.0));
        let top = (at.y - bar)
            .min(size.height - bar - self.scaled(height))
            .max(px(0.0));
        (left, top)
    }

    fn tab_menu(&self, id: TabId, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let marks = self
            .tabs
            .tabs()
            .iter()
            .any(|tab| tab.id == id && tab.content.highlights_enabled);
        let marks = if marks {
            "Disable Highlights"
        } else {
            "Enable Highlights"
        };
        let rows = vec![
            self.account_row("tab-rename-item".into(), "Rename Tab…".to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.menu = None;
                    this.start_rename(id, window, cx);
                })),
            self.account_row("tab-close-item".into(), "Close Tab".to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.close_tab(id, cx);
                })),
            self.account_row(
                "tab-duplicate-item".into(),
                "Duplicate Tab".to_owned(),
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.duplicate_tab(id, cx);
            })),
            self.account_row("tab-highlights-item".into(), marks.to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.toggle_highlights(id, cx);
                })),
        ];
        self.context_menu(left, top, TAB_MENU_WIDTH, rows, cx)
    }

    fn split_menu(&self, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let row =
            |id: &'static str, label: &str| self.account_row(id.into(), label.to_owned(), false);
        let rows = vec![
            row("split-add-item", "Add Split").on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    this.menu = None;
                    this.add_split(window, cx);
                },
            )),
            row("split-search-item", "Search").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_popup(PopupKind::Search, cx);
                    cx.notify();
                },
            )),
            row("split-viewers-item", "Viewer List").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_list(PanelKind::Viewers, cx);
                    cx.notify();
                },
            )),
            row("split-browser-item", "Open in Browser").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    cx.open_url(site_url("/embed/chat").as_str());
                    cx.notify();
                },
            )),
            row("split-reconnect-item", "Reconnect").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.request_reconnect(cx);
                    cx.notify();
                },
            )),
            row("split-clear-item", "Clear Messages").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.view.update(cx, |view, cx| view.clear_messages(cx));
                    cx.notify();
                },
            )),
            row("split-close-item", "Close Split").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.close_split(cx);
                },
            )),
        ];
        self.context_menu(left, top, SPLIT_MENU_WIDTH, rows, cx)
    }

    /// A menu at a place below the title bar. A click anywhere else closes it.
    fn context_menu(
        &self,
        left: Pixels,
        top: Pixels,
        width: f32,
        rows: Vec<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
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
                    .w(self.scaled(width))
                    .py(self.scaled(4.0))
                    .flex()
                    .flex_col()
                    .bg(self.color("splits.header.background"))
                    .border_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(rows),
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
        match self.menu? {
            Menu::Tab { id, left, top } => return Some(self.tab_menu(id, left, top, cx)),
            Menu::Split { left, top } => return Some(self.split_menu(left, top, cx)),
            Menu::Account => {}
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
