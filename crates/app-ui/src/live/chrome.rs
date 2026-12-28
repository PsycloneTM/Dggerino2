// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Windows draws nothing of its frame, so the bar has the minimize, maximize and close buttons.
//! macOS keeps its traffic lights. Linux keeps the frame of the desktop above this bar.

use app_core::settings::SettingsStore;
use dgg::{DggAccountData, DggLiveStream};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, MouseButton, Pixels, SharedString, Stateful, Window,
    WindowControlArea, div, px,
};

use platform::streamlink;
use tokio::sync::oneshot;
use url::Url;

use super::{
    ChatWindow,
    menus::{MenuKind, Submenu},
    popup::PopupKind,
    settings::Page,
    surfaces::MAIN,
};
use crate::saved::{save_accounts, save_value};

/// The bar's height at scale 1.
const BAR_HEIGHT: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Account,
    /// The menu of a tab, the strip or a split, placed below the title bar (see `menus`).
    List {
        kind: MenuKind,
        left: Pixels,
        top: Pixels,
        /// The submenu that is open beside it.
        open: Option<Submenu>,
        /// The window it was opened in, which runs what is chosen.
        owner: gpui::AnyWindowHandle,
    },
}

/// The icon of a button of the frame, as `TitleBarButton` paints it: lines one pixel thick in
/// a button 46 wide and 29 high.
fn caption_lines(
    area: WindowControlArea,
    maximized: bool,
    scale: f32,
    color: gpui::Rgba,
    background: gpui::Rgba,
) -> Vec<Div> {
    let at = |x: f32, y: f32, width: f32, height: f32| {
        div()
            .absolute()
            .left(px(x * scale))
            .top(px(y * scale))
            .w(px(width * scale))
            .h(px(height * scale))
    };
    let outline = |x, y, size| at(x, y, size, size).border_1().border_color(color);
    match area {
        WindowControlArea::Min => vec![at(18.0, 14.0, 10.0, 1.0).bg(color)],
        WindowControlArea::Max if maximized => vec![
            outline(20.0, 9.0, 9.0),
            outline(18.0, 11.0, 9.0).bg(background),
        ],
        WindowControlArea::Max => vec![outline(18.0, 9.0, 10.0)],
        _ => (0..9_u8)
            .flat_map(|step| {
                let step = f32::from(step);
                [18.0 + step, 26.0 - step].map(|x| at(x, 9.0 + step, 1.0, 1.0).bg(color))
            })
            .collect(),
    }
}

impl ChatWindow {
    /// The platforms the stream is live on, or none while offline.
    pub(super) fn live_streams(&self) -> &[DggLiveStream] {
        if self.stream.is_live {
            &self.stream.streams
        } else {
            &[]
        }
    }

    /// Starts Streamlink as `/external/streamlink` says, read now so that edits to the file
    /// count. A failure is told in the chat.
    pub(super) fn open_streamlink(&mut self, url: &Url, cx: &mut Context<Self>) {
        let store = self
            .settings_file
            .as_ref()
            .and_then(|file| SettingsStore::load(file).ok());
        let value = |path: &str| store.as_ref().and_then(|store| store.value(path));
        let text = |path: &str| {
            let value = value(path);
            value.and_then(|value| value.as_str().map(str::to_owned))
        };
        let custom = value("/external/streamlink/useCustomPath")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let settings = streamlink::Settings {
            custom_directory: custom
                .then(|| text("/external/streamlink/customPath").unwrap_or_default()),
            quality: text("/external/streamlink/quality").unwrap_or_default(),
            options: text("/external/streamlink/options").unwrap_or_default(),
        };
        self.notice(&format!("Opening {url} in Streamlink ..."), cx);
        let (failed, failure) = oneshot::channel();
        streamlink::open(&settings, url.as_str(), move |message| {
            // fails only once the window is gone
            let _ = failed.send(message);
        });
        cx.spawn(async move |this, cx| {
            // an error means Streamlink ended well
            if let Ok(message) = failure.await {
                let _ = this.update(cx, |this: &mut Self, cx| this.notice(&message, cx));
            }
        })
        .detach();
    }

    /// The height of the window's own title bar, which popups don't have.
    pub(super) fn bar_height(&self) -> Pixels {
        if self.current == MAIN {
            self.scaled(BAR_HEIGHT)
        } else {
            px(0.0)
        }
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
            .pl(self.scaled(10.0))
            .pr(self.scaled(6.0))
            .child(self.user_name.clone())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_menu(Menu::Account, cx);
            }));
        let settings = self
            .sized_icon_button(
                "settings",
                self.themed_icon(
                    "buttons/settings-darkMode.svg",
                    "buttons/settings-lightMode.svg",
                ),
                "Settings",
                if self.appearance.theme.is_light() {
                    self.icon_tint()
                } else {
                    gpui::rgb(0xaa_aa_aa)
                },
                22.0,
            )
            .p(self.scaled(4.0))
            .occlude()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.open_popup(PopupKind::Settings, cx);
                cx.notify();
            }));
        let maximized = window.is_maximized();
        // `Notebook.cpp` adds these buttons to the tabs, where they can be hidden, only when it
        // cannot draw its own window frame: not on Windows.
        let fixed = cfg!(windows);
        let user_shown = fixed || !self.appearance.hide_user_button;
        // never lock anyone out of the settings
        let settings_shown = fixed
            || super::SAFE_MODE.load(std::sync::atomic::Ordering::Relaxed)
            || !self.appearance.hide_preferences_button;
        // `BaseWindow` greys the title a little
        let title_color = if self.appearance.theme.is_light() {
            gpui::rgb(0x33_33_33)
        } else {
            gpui::rgb(0xcc_cc_cc)
        };
        div()
            .window_control_area(WindowControlArea::Drag)
            .flex()
            .flex_none()
            .items_center()
            .h(self.scaled(BAR_HEIGHT))
            .pt(self.scaled(1.0))
            .bg(self.color("window.background"))
            .text_color(self.color("window.text"))
            // Room for the traffic lights.
            .when(cfg!(target_os = "macos"), |bar| bar.pl(px(78.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px(self.scaled(8.0))
                    .text_color(title_color)
                    .child("Dggerino DGG"),
            )
            .when(user_shown, |bar| bar.child(user))
            .when(settings_shown, |bar| bar.child(settings))
            .when(cfg!(target_os = "windows"), |bar| {
                bar.child(self.caption_button("min", WindowControlArea::Min, maximized))
                    .child(self.caption_button("max", WindowControlArea::Max, maximized))
                    .child(self.caption_button("close", WindowControlArea::Close, maximized))
            })
    }

    /// A button of the Windows frame. Windows itself does what a click on it means.
    fn caption_button(
        &self,
        id: &'static str,
        area: WindowControlArea,
        maximized: bool,
    ) -> Stateful<Div> {
        let hover = if area == WindowControlArea::Close {
            gpui::rgb(0xc4_2b_1c)
        } else {
            self.color("splits.messageSeperator")
        };
        let mut color = self.color("window.text");
        color.a *= 0.7;
        let background = self.color("window.background");
        div()
            .id(id)
            .occlude()
            .window_control_area(area)
            .relative()
            .flex_none()
            .w(self.scaled(46.0))
            .h_full()
            .hover(move |style| style.bg(hover))
            .children(caption_lines(
                area,
                maximized,
                self.appearance.scale,
                color,
                background,
            ))
    }

    /// A line of the account popup. The caller adds what a click does.
    pub(super) fn account_row(
        &self,
        id: SharedString,
        label: String,
        selected: bool,
    ) -> Stateful<Div> {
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
    pub(super) fn menu_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.menu.is_none() {
            self.menu_asked.set(None);
        }
        match self.menu? {
            Menu::List {
                kind,
                left,
                top,
                open,
                ..
            } => return Some(self.list_layer(kind, (left, top), open, window, cx)),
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

    /// Forgets the account `name`. The chat reconnects only if it was the one in use.
    pub(super) fn remove_account(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.accounts.current().username() == name;
        self.accounts.remove(name);
        if current {
            self.switch_account("", window, cx);
        } else {
            if let Some(file) = &self.settings_file {
                save_accounts(file, &self.accounts);
            }
            cx.notify();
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
