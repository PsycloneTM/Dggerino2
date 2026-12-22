// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Windows draws nothing of its frame, so the bar has the minimize, maximize and close buttons.
//! macOS keeps its traffic lights. Linux keeps the frame of the desktop above this bar.

use dgg::{
    DggAccountData,
    site::{profile_url, site_url},
};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, MouseButton, SharedString, Stateful, Window, WindowControlArea, div,
    px,
};

use super::{ChatWindow, popup::PopupKind};
use crate::{
    saved::{save_accounts, save_value},
    theme::Theme,
};

/// The bar's height at scale 1.
const BAR_HEIGHT: f32 = 30.0;
/// The themes built into the application.
const THEMES: [&str; 4] = ["White", "Light", "Dark", "Black"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Account,
}

impl ChatWindow {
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

    /// One line of a menu. The caller adds what a click does.
    fn menu_item(
        &self,
        id: impl Into<SharedString>,
        label: String,
        checked: bool,
    ) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        let id: SharedString = id.into();
        div()
            .id(id)
            .flex()
            .gap(self.scaled(6.0))
            .px(self.scaled(8.0))
            .py(self.scaled(3.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(
                div()
                    .w(self.scaled(12.0))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(label)
    }

    /// The open menu below the title bar. A click anywhere else in the window closes it.
    pub(super) fn menu_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let items = match self.menu? {
            Menu::Account => self.account_items(cx),
        };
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
                        .w(self.scaled(230.0))
                        .py(self.scaled(4.0))
                        .bg(self.color("splits.header.background"))
                        .border_1()
                        .border_color(self.color("splits.messageSeperator"))
                        // A click inside keeps the menu open.
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(items),
                ),
        )
    }

    fn account_items(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let current = self.accounts.current().username().to_owned();
        let mut items: Vec<_> = self
            .accounts
            .accounts()
            .iter()
            .map(|account| {
                let name = account.username().to_owned();
                self.menu_item(
                    format!("account-{name}"),
                    account.display_name().to_owned(),
                    name == current,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.switch_account(&name, window, cx);
                }))
            })
            .collect();
        items.push(
            self.menu_item("guest", "Guest (read only)".to_owned(), current.is_empty())
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.switch_account("", window, cx);
                })),
        );
        items.push(
            self.menu_item("add", "Add account: paste login key".to_owned(), false)
                .on_click(cx.listener(Self::add_account)),
        );
        items.push(
            self.menu_item("key", "Get a login key…".to_owned(), false)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.open_url(site_url("/profile/developer").as_str());
                    this.menu = None;
                    cx.notify();
                })),
        );
        if !current.is_empty() {
            let name = current.clone();
            items.push(
                self.menu_item("profile", "My profile".to_owned(), false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.open_url(profile_url(&name).as_str());
                        this.menu = None;
                        cx.notify();
                    })),
            );
            items.push(
                self.menu_item("remove", "Remove this account".to_owned(), false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.accounts.remove(&current);
                        this.switch_account("", window, cx);
                    })),
            );
        }
        items
    }

    /// Reads a login key from the clipboard. The chat thread checks it with the site.
    fn add_account(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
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
    fn switch_account(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.accounts.set_current(name);
        self.save_and_restart(window, cx);
    }

    fn save_and_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(file) = &self.settings_file {
            save_accounts(file, &self.accounts);
        }
        let data = self.accounts.current().to_data();
        self.restart(data, window, cx);
    }

    pub(super) fn settings_items(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let mut items: Vec<_> = THEMES
            .into_iter()
            .map(|name| {
                self.menu_item(name, format!("{name} theme"), self.theme_name == name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.choose_theme(name, cx);
                    }))
            })
            .collect();
        for (id, label, step) in [("zoom-in", "Zoom in", 0.1), ("zoom-out", "Zoom out", -0.1)] {
            let percent = self.appearance.scale * 100.0;
            items.push(
                self.menu_item(id, format!("{label} ({percent:.0}%)"), false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.zoom(step, cx);
                    })),
            );
        }
        items.push(
            self.menu_item(
                "on-top",
                "Always on top (after restart)".to_owned(),
                self.appearance.always_on_top,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.appearance.always_on_top = !this.appearance.always_on_top;
                let value = this.appearance.always_on_top;
                this.save("/appearance/windowAlwaysOnTop", value.into());
                cx.notify();
            })),
        );
        items
    }

    fn save(&self, path: &str, value: serde_json::Value) {
        if let Some(file) = &self.settings_file {
            save_value(file, path, value);
        }
    }

    fn choose_theme(&mut self, name: &'static str, cx: &mut Context<Self>) {
        name.clone_into(&mut self.theme_name);
        self.appearance.set_theme(Theme::built_in(name));
        self.apply_theme(cx);
        self.save("/appearance/theme/name", name.into());
    }

    fn zoom(&mut self, step: f32, cx: &mut Context<Self>) {
        // Rounded, so that steps don't drift away from whole tenths.
        let scale = ((self.appearance.scale + step) * 10.0).round() / 10.0;
        self.appearance.scale = scale.clamp(0.5, 3.0);
        self.apply_scale(cx);
        self.save(
            "/appearance/uiScale2",
            f64::from(self.appearance.scale).into(),
        );
    }
}
