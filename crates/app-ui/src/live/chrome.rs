// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Only Windows has this bar, with the minimize, maximize and close buttons, as only there the C++
//! draws its own frame. On Linux and macOS the desktop's title bar stays, and the buttons are the
//! first in the tab row (`SplitNotebook::addCustomButtons`).

use app_core::settings::SettingsStore;
use dgg::{DggAccountData, DggLiveStream};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Pixels, SharedString, Stateful, Window, WindowControlArea, div, px,
};

use kick::api::page_url;
use platform::streamlink;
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
/// The width and height of a button before the tabs at scale 1 (`NOTEBOOK_TAB_HEIGHT`).
pub(super) const ROW_BUTTON: (f32, f32) = (28.0, 27.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    /// The menu of the account, a tab, the strip or a split, placed below the title bar (see `menus`).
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
    /// Opens the selected Twitch or Kick channel with the configured custom player URI.
    pub(super) fn open_custom_player(&mut self, cx: &mut Context<Self>) {
        let Some(scheme) = self
            .settings_file
            .as_ref()
            .and_then(|file| SettingsStore::load(file).ok())
            .and_then(|store| store.value("/external/urischeme"))
            .and_then(|value| value.as_str().map(str::to_owned))
            .filter(|scheme| !scheme.is_empty())
        else {
            return;
        };
        let indexed = super::tabs::indexed(self.selected_root().cloned());
        let Some(split) = indexed.1.get(self.selected_split()) else {
            return;
        };
        let kick = split.kind == "kick";
        if !kick && split.kind != "twitch" {
            return;
        }
        let Some(uri) = platform::custom_player::uri(&scheme, &split.channel, kick) else {
            return;
        };
        cx.open_url(&uri);
    }

    /// Opens the stream of the Kick channel `slug` in Streamlink.
    pub(super) fn open_kick_in_streamlink(&mut self, slug: &str, cx: &mut Context<Self>) {
        // a slug has nothing that an address can't hold
        if let Ok(url) = Url::parse(&page_url(slug)) {
            self.open_streamlink(&url, cx);
        }
    }

    /// The platforms the stream is live on, or none while offline.
    pub(super) fn live_streams(&self) -> &[DggLiveStream] {
        if self.stream.is_live {
            &self.stream.streams
        } else {
            &[]
        }
    }

    /// Starts Streamlink as `/external/streamlink` says, read now so that edits to the file
    /// count. The quality is asked for, and a failure told, in a window of its own.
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
        crate::streamlink_dialog::start(
            settings,
            url.to_string(),
            self.appearance.theme.clone(),
            cx,
        );
    }

    /// The height of the window's own title bar, which popups don't have.
    pub(super) fn bar_height(&self) -> Pixels {
        if self.own_bar && self.current == MAIN {
            self.scaled(BAR_HEIGHT)
        } else {
            px(0.0)
        }
    }

    /// The buttons that `SplitNotebook::addCustomButtons` puts before the tabs when the window has
    /// no title bar of its own: the settings, the account, an update and streamer mode.
    pub(super) fn tab_row_buttons(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        if self.own_bar {
            return Vec::new();
        }
        // never lock anyone out of the settings
        let settings_shown = super::SAFE_MODE.load(std::sync::atomic::Ordering::Relaxed)
            || !self.appearance.hide_preferences_button;
        let settings = settings_shown.then(|| {
            let icon = self.themed_icon(
                "buttons/settings-darkMode.svg",
                "buttons/settings-lightMode.svg",
            );
            self.row_button("settings", icon, 27.0)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_popup(PopupKind::Settings, cx);
                    cx.notify();
                }))
        });
        let user = (!self.appearance.hide_user_button).then(|| {
            let icon = self.themed_icon(
                "buttons/account-darkMode.svg",
                "buttons/account-lightMode.svg",
            );
            let place = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::<Pixels>::default()));
            let button = place.clone();
            self.row_button("user", icon, 27.0)
                .child(
                    gpui::canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_account_menu(button.get(), window, cx);
                }))
        });
        let mut buttons: Vec<_> = settings.into_iter().chain(user).collect();
        buttons.extend(self.update_button(ROW_BUTTON, cx));
        buttons.extend(self.streaming.then(|| self.streamer_button(ROW_BUTTON, cx)));
        buttons
    }

    /// A button of the tab row with an icon `side` wide and high.
    fn row_button(&self, id: &'static str, icon: &'static str, side: f32) -> Stateful<Div> {
        self.bar_button(id, icon, side, ROW_BUTTON)
    }

    fn bar_button(
        &self,
        id: &'static str,
        icon: &'static str,
        side: f32,
        (width, height): (f32, f32),
    ) -> Stateful<Div> {
        let hover = self.hover_fill();
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .relative()
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.scaled(width))
            .h(self.scaled(height))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(crate::icons::sharp_svg(icon, self.scaled(side)))
            .child(super::ripple::ripple(self.appearance.theme.is_light()))
    }

    /// The button that is there while streamer mode is on, and opens its settings.
    fn streamer_button(&self, size: (f32, f32), cx: &mut Context<Self>) -> Stateful<Div> {
        let icon = self.themed_icon(
            "buttons/streamerModeEnabledDark.svg",
            "buttons/streamerModeEnabledLight.svg",
        );
        // the padding of a `SvgButton` is 6 on each side
        self.bar_button("streamer-mode", icon, size.0 - 12.0, size)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.menu = None;
                this.settings_page = Page::General;
                this.settings_wanted = Some("Streamer Mode");
                let open = this.popup_open(PopupKind::Settings, cx);
                this.open_popup(PopupKind::Settings, cx);
                if open {
                    this.fill_wanted_settings(window, cx);
                }
                cx.notify();
            }))
    }

    /// Searches the settings for what they were opened for.
    pub(super) fn fill_wanted_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(query) = self.settings_wanted.take() {
            self.settings_search
                .update(cx, |input, cx| input.set_text(query, window, cx));
        }
    }

    /// The bar that stands in for the system's title bar.
    pub(super) fn title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::<Pixels>::default()));
        let label = place.clone();
        // the label of the C++ has less room at its left
        let more = self.scaled(4.0);
        let hover = self.hover_fill();
        let user = div()
            .id("user")
            .debug_selector(|| "user".to_owned())
            .relative()
            .occlude()
            .flex_none()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .pl(self.scaled(10.0))
            .pr(self.scaled(6.0))
            .child(self.user_name.clone())
            .child(super::ripple::ripple(self.appearance.theme.is_light()))
            .child(
                gpui::canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let mut label = label.get();
                label.origin.x += more;
                label.size.height = this.bar_height() - label.origin.y;
                this.open_account_menu(label, window, cx);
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
                // the C++ draws it into 30 less a padding of 3 on each side
                24.0,
            )
            .relative()
            .child(super::ripple::ripple(self.appearance.theme.is_light()))
            .occlude()
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.open_popup(PopupKind::Settings, cx);
                cx.notify();
            }));
        let maximized = window.is_maximized();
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px(self.scaled(8.0))
                    .text_color(title_color)
                    .child(super::window_title()),
            )
            .children(
                self.streaming
                    .then(|| self.streamer_button((30.0, 30.0), cx)),
            )
            .child(user)
            .children(self.update_button((30.0, 30.0), cx))
            .child(settings)
            .child(self.caption_button("min", WindowControlArea::Min, maximized))
            .child(self.caption_button("max", WindowControlArea::Max, maximized))
            .child(self.caption_button("close", WindowControlArea::Close, maximized))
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

    /// A line of the tab switcher. The caller adds what a click does.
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

    /// The open menu. A click anywhere else in the window closes it.
    pub(super) fn menu_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let Some(Menu::List {
            kind,
            left,
            top,
            open,
            ..
        }) = self.menu
        else {
            self.menu_asked.set(None);
            return None;
        };
        Some(self.list_layer(kind, (left, top), open, window, cx))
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
        if let Some(file) = &self.settings_file {
            save_accounts(file, &self.accounts);
        }
        let account = self.accounts.current();
        let text = if account.is_anonymous() {
            "Logged out. Reconnecting as Guest...".to_owned()
        } else {
            format!("Reconnecting as {}...", account.display_name())
        };
        let data = account.to_data();
        self.restart(data, window, cx);
        if self.chat_shown {
            self.notice(&text, cx);
        }
    }

    pub(super) fn save(&self, path: &str, value: serde_json::Value) {
        if let Some(file) = &self.settings_file {
            save_value(file, path, value);
        }
    }
}
