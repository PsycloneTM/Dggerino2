// SPDX-License-Identifier: MIT
//! The window's own title bar, in the theme's colours, with the account menu and the settings button.
//!
//! Windows draws nothing of its frame, so the bar has the minimize, maximize and close buttons.
//! macOS keeps its traffic lights. Linux keeps the frame of the desktop above this bar.

use app_core::{notebook::TabId, settings::SettingsStore};
use dgg::{
    DggAccountData, DggLiveStream,
    links::{platform_name, platform_url, streamlink_url},
    site::{bigscreen_url, site_url},
};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, MouseButton, Pixels, Point, SharedString, Stateful, Window,
    WindowControlArea, div, px,
};

use platform::streamlink;
use tokio::sync::oneshot;
use url::Url;

use crate::topmost;

use super::{
    ChatWindow, PanelKind,
    popup::PopupKind,
    settings::Page,
    surfaces::MAIN,
    tabs::{CloseTabs, Visibility},
};
use crate::saved::{save_accounts, save_value};

/// The bar's height at scale 1.
const BAR_HEIGHT: f32 = 30.0;
/// The size of a tab's menu at scale 1.
const TAB_MENU_WIDTH: f32 = 210.0;
const TAB_MENU_HEIGHT: f32 = 240.0;
const STRIP_MENU_HEIGHT: f32 = 90.0;
/// The size of a split's menu at scale 1.
const SPLIT_MENU_WIDTH: f32 = 260.0;
/// The height of one menu row and of the space around the rows, at scale 1.
const MENU_ROW_HEIGHT: f32 = 20.0;
const MENU_PADDING: f32 = 2.0;
/// The rows of a split's menu besides the stream links.
const SPLIT_MENU_ROWS: usize = 11;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Account,
    /// The right-click menu of a tab, placed below the title bar.
    Tab {
        id: TabId,
        left: Pixels,
        top: Pixels,
    },
    /// The \"Close Multiple Tabs\" entries of a tab's menu, in the menu's place.
    CloseTabs {
        id: TabId,
        left: Pixels,
        top: Pixels,
    },
    /// The \"Tab visibility\" entries of a tab's menu, in the menu's place.
    Visibility {
        left: Pixels,
        top: Pixels,
    },
    /// The "How to..." entries of a split's menu, in the menu's place.
    HowTo {
        left: Pixels,
        top: Pixels,
    },
    /// The menu of the empty part of the tab strip.
    Strip {
        left: Pixels,
        top: Pixels,
    },
    /// The menu of the selected split, placed below the title bar.
    Split {
        left: Pixels,
        top: Pixels,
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

    /// Opens the menu of the tab strip itself (`Notebook::mousePressEvent`).
    pub(super) fn open_strip_menu(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (left, top) = self.menu_place(at, TAB_MENU_WIDTH, STRIP_MENU_HEIGHT, window);
        self.menu = Some(Menu::Strip { left, top });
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
        let rows = SPLIT_MENU_ROWS + stream_links(self.live_streams()).len();
        #[allow(clippy::cast_precision_loss)] // a handful of rows
        let height = rows as f32 * MENU_ROW_HEIGHT + MENU_PADDING;
        let (left, top) = self.menu_place(at, SPLIT_MENU_WIDTH, height, window);
        self.menu = Some(Menu::Split { left, top });
        cx.notify();
    }

    /// The platforms the stream is live on, or none while offline.
    fn live_streams(&self) -> &[DggLiveStream] {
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
    fn bar_height(&self) -> Pixels {
        if self.current == MAIN {
            self.scaled(BAR_HEIGHT)
        } else {
            px(0.0)
        }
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
        let bar = self.bar_height();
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
        let always = self
            .tabs
            .tabs()
            .iter()
            .any(|tab| tab.id == id && tab.content.always_show);
        let mut rows = vec![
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
                "tab-close-many-item".into(),
                "Close Multiple Tabs ▸".to_owned(),
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = Some(Menu::CloseTabs { id, left, top });
                cx.notify();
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
            self.account_row("tab-popup-item".into(), "Popup Tab".to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.popup_tab(id, cx);
                    cx.notify();
                })),
            self.account_row("tab-highlights-item".into(), marks.to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.toggle_highlights(id, cx);
                })),
            self.account_row(
                "tab-always-show-item".into(),
                checked("Show tab while offline", always),
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.toggle_always_show(id, cx);
            })),
        ];
        rows.extend(self.notebook_rows(left, top, cx));
        self.context_menu(left, top, TAB_MENU_WIDTH, rows, cx)
    }

    /// The entries about all tabs (`addNotebookActionsToMenu`).
    fn notebook_rows(
        &self,
        left: Pixels,
        top: Pixels,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        vec![
            self.account_row(
                "tab-lock-item".into(),
                checked("Lock Tab Layout", self.appearance.tabs.locked),
                false,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.toggle_tab_lock(cx);
            })),
            self.account_row(
                "tab-top-most-item".into(),
                checked("Top most window", self.appearance.always_on_top),
                false,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.menu = None;
                let on = !this.appearance.always_on_top;
                this.set_on_top(on, cx);
                topmost::set_on_top(window, on, cx);
            })),
            self.account_row(
                "tab-sort-item".into(),
                "Sort Tabs Alphabetically".to_owned(),
                false,
            )
            .when(self.appearance.tabs.locked, |row| {
                row.opacity(0.5).cursor_default()
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.menu = None;
                this.sort_tabs(cx);
            })),
            self.account_row(
                "tab-visibility-item".into(),
                "Tab visibility ▸".to_owned(),
                false,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = Some(Menu::Visibility { left, top });
                cx.notify();
            })),
        ]
    }

    fn close_tabs_menu(&self, id: TabId, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let position = self.appearance.tabs.position;
        let rows = CloseTabs::ALL
            .into_iter()
            .map(|which| {
                let label = which.title(position);
                self.account_row(label.clone().into(), label, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.menu = None;
                        this.confirm_close_tabs(id, which, window, cx);
                        cx.notify();
                    }))
            })
            .collect();
        self.context_menu(left, top, TAB_MENU_WIDTH, rows, cx)
    }

    fn visibility_menu(&self, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let current = self.tab_visibility();
        let rows = Visibility::ALL
            .into_iter()
            .map(|visibility| {
                let label = checked(visibility.title(), visibility == current);
                self.account_row(visibility.title().into(), label, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.menu = None;
                        this.set_tab_visibility(visibility, window, cx);
                    }))
            })
            .collect();
        self.context_menu(left, top, TAB_MENU_WIDTH, rows, cx)
    }

    fn how_to_menu(&self, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let rows = [
            ("how-to-move", "move split", PopupKind::Moving),
            ("how-to-split", "add/split", PopupKind::Splitting),
        ]
        .into_iter()
        .map(|(id, label, kind)| {
            self.account_row(id.into(), label.to_owned(), false)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_popup(kind, cx);
                    cx.notify();
                }))
        })
        .collect();
        self.context_menu(left, top, SPLIT_MENU_WIDTH, rows, cx)
    }

    fn split_menu(&self, left: Pixels, top: Pixels, cx: &mut Context<Self>) -> Div {
        let row =
            |id: &'static str, label: &str| self.account_row(id.into(), label.to_owned(), false);
        let mut rows = vec![
            row("split-add-item", "Add Split").on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    this.menu = None;
                    this.add_split(window, cx);
                },
            )),
            row("split-popup-item", "Popup").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.popup_split(cx);
                    cx.notify();
                },
            )),
            row("split-search-item", "Search").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_popup(PopupKind::Search, cx);
                    cx.notify();
                },
            )),
            row("split-filters-item", "Set filters").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_filters(cx);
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
            row("split-embeds-item", "DGG Embeds").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    this.open_popup(PopupKind::Embeds, cx);
                    cx.notify();
                },
            )),
            row("split-browser-item", "Open in Browser").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.menu = None;
                    crate::links::open(site_url("/embed/chat").as_str(), cx);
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
            row("split-how-to-item", "How to... ▸").on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.menu = Some(Menu::HowTo { left, top });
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
        // after "Open in Browser", which is the chat itself
        let after = rows.len() - 4;
        let links = stream_links(self.live_streams())
            .into_iter()
            .enumerate()
            .map(|(index, (label, target))| {
                let item = self.account_row(format!("split-stream-{index}").into(), label, false);
                match target {
                    Some(target) => {
                        item.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.menu = None;
                            match &target {
                                Target::Browser(url) => crate::links::open(url.as_str(), cx),
                                Target::Streamlink(url) => this.open_streamlink(url, cx),
                            }
                            cx.notify();
                        }))
                    }
                    None => item.opacity(0.5).cursor_default(),
                }
            })
            .collect::<Vec<_>>();
        rows.splice(after..after, links);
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
            .top(self.bar_height())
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
    pub(super) fn menu_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        match self.menu? {
            Menu::Tab { id, left, top } => return Some(self.tab_menu(id, left, top, cx)),
            Menu::CloseTabs { id, left, top } => {
                return Some(self.close_tabs_menu(id, left, top, cx));
            }
            Menu::Visibility { left, top } => {
                return Some(self.visibility_menu(left, top, cx));
            }
            Menu::Strip { left, top } => {
                let rows = self.notebook_rows(left, top, cx);
                return Some(self.context_menu(left, top, TAB_MENU_WIDTH, rows, cx));
            }
            Menu::Split { left, top } => return Some(self.split_menu(left, top, cx)),
            Menu::HowTo { left, top } => return Some(self.how_to_menu(left, top, cx)),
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

/// A menu entry that is on or off.
fn checked(label: &str, on: bool) -> String {
    if on {
        format!("✓ {label}")
    } else {
        label.to_owned()
    }
}

/// Where a link to the stream goes.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Browser(Url),
    Streamlink(Url),
}

/// The split menu's links to the stream, as C++ `addDggStreamActions`: the label, and what it
/// opens unless the row is disabled. `streams` is empty while offline. Where C++ opens a
/// submenu for several platforms, each platform has a row here.
fn stream_links(streams: &[DggLiveStream]) -> Vec<(String, Option<Target>)> {
    const BIGSCREEN: &str = "Open bigscreen in browser";
    const STREAM: &str = "Open stream in browser";
    const STREAMLINK: &str = "Open in Streamlink";
    let label = |title: &str, stream: &DggLiveStream| {
        format!("{title} ({})", platform_name(&stream.platform))
    };

    let mut links: Vec<_> = streams
        .iter()
        .map(|stream| {
            let url = bigscreen_url(&stream.platform, &stream.id);
            (label(BIGSCREEN, stream), Some(Target::Browser(url)))
        })
        .collect();
    if links.is_empty() {
        // offline: the page still has the embeds bar and the chat
        let url = site_url("/bigscreen");
        links.push((BIGSCREEN.to_owned(), Some(Target::Browser(url))));
    }

    let before = links.len();
    links.extend(streams.iter().filter_map(|stream| {
        let url = platform_url(&stream.platform, &stream.id)?;
        Some((label(STREAM, stream), Some(Target::Browser(url))))
    }));
    if links.len() == before {
        links.push((STREAM.to_owned(), None));
    }

    let before = links.len();
    links.extend(streams.iter().filter_map(|stream| {
        let url = streamlink_url(&stream.platform, &stream.id)?;
        Some((label(STREAMLINK, stream), Some(Target::Streamlink(url))))
    }));
    if links.len() == before {
        links.push((STREAMLINK.to_owned(), None));
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(platform: &str, id: &str) -> DggLiveStream {
        DggLiveStream {
            platform: platform.to_owned(),
            id: id.to_owned(),
        }
    }

    fn labels(links: &[(String, Option<Target>)]) -> Vec<(&str, bool)> {
        links
            .iter()
            .map(|(label, target)| (label.as_str(), target.is_some()))
            .collect()
    }

    #[test]
    fn offline_links_the_bigscreen_only() {
        assert_eq!(
            labels(&stream_links(&[])),
            [
                ("Open bigscreen in browser", true),
                ("Open stream in browser", false),
                ("Open in Streamlink", false),
            ]
        );
    }

    #[test]
    fn each_live_platform_has_its_own_rows() {
        let links = stream_links(&[stream("kick", "destiny"), stream("youtube", "abc")]);
        assert_eq!(
            labels(&links),
            [
                ("Open bigscreen in browser (Kick)", true),
                ("Open bigscreen in browser (YouTube)", true),
                ("Open stream in browser (Kick)", true),
                ("Open stream in browser (YouTube)", true),
                ("Open in Streamlink (Kick)", true),
                ("Open in Streamlink (YouTube)", true),
            ]
        );
        assert_eq!(
            links[4].1,
            Url::parse("https://kick.com/destiny")
                .ok()
                .map(Target::Streamlink)
        );
    }

    #[test]
    fn a_platform_without_a_page_of_its_own_still_has_the_bigscreen() {
        assert_eq!(
            labels(&stream_links(&[stream("facebook", "x")])),
            [
                ("Open bigscreen in browser (Facebook)", true),
                ("Open stream in browser", false),
                ("Open in Streamlink", false),
            ]
        );
    }
}
