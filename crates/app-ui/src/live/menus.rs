// SPDX-License-Identifier: MIT
//! The menus of the tabs, the tab strip and the splits, drawn as the `QMenu`s of the C++ are:
//! `NotebookTab::NotebookTab`, `SplitNotebook::addNotebookActionsToMenu` and
//! `SplitHeader::createMainMenu`. They don't follow the zoom or the theme.

use std::rc::Rc;
use std::time::Duration;

use app_core::notebook::TabId;
use chat_rules::hotkeys::HotkeyCategory;
use dgg::{
    DggLiveStream,
    links::{platform_name, platform_url, streamlink_url},
    site::{bigscreen_url, site_url},
};
use gpui::prelude::*;
use gpui::{
    Action, AnyWindowHandle, App, Bounds, Context, DispatchPhase, Div, FocusHandle, HighlightStyle,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Size, StyledText, WeakEntity, Window,
    WindowBounds, WindowKind, WindowOptions, canvas, div, fill, point, px, rgb, rgba, size,
};
use tokio::sync::oneshot;
use url::Url;

use super::{
    ChatWindow,
    chrome::Menu,
    panes::Pane,
    popup::PopupKind,
    tabs::{CloseTabs, Visibility},
};
use crate::{input, topmost};

/// A row of a Fusion menu.
const ROW_HEIGHT: f32 = if super::settings::UNIX_CONTROLS {
    22.0
} else {
    24.0
};
const LINE_HEIGHT: f32 = 2.0;
const INPUT_WIDTH: f32 = 177.0;
const POLL_WIDTH: f32 = 120.0;
/// The room for a check box at the left of the labels.
const LABEL_LEFT: f32 = 28.0;
const TAB_WIDTH: f32 = 325.0;
const STRIP_WIDTH: f32 = 190.0;
const SPLIT_WIDTH: f32 = 253.0;
const MODES_WIDTH: f32 = 170.0;
/// Whether a menu is a window of its own, as a `QMenu` is, so that it can reach beyond the
/// window it was opened in. Elsewhere it is drawn in that window.
const OWN_WINDOWS: bool = cfg!(windows);

/// What a menu is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    /// The accounts (see `account_menu`).
    Account,
    /// The right-click menu of a tab.
    Tab(TabId),
    /// The menu of the empty part of the tab strip.
    Strip,
    /// The menu of the selected split.
    Split,
    /// The modes of the selected split's chat.
    RoomModes,
    /// The menu of the message that is pinned in the selected split.
    Pin,
    /// The right-click menu of the box one types in, as it was when opened.
    Input(input::Editable),
    /// What there is to say about an update (see `update`).
    Update,
    /// The right-click menu of an option of the poll.
    PollOption,
}

/// A menu that opens beside its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Submenu {
    CloseTabs,
    Visibility,
    HowTo,
    More,
    Stream(StreamLink),
    UnpinAfter,
    /// The channels of a combined split, to type into one.
    Context,
}

impl Submenu {
    fn width(self) -> f32 {
        match self {
            Self::CloseTabs => 200.0,
            Self::Visibility => 170.0,
            Self::HowTo => 120.0,
            Self::More => 250.0,
            Self::UnpinAfter => 140.0,
            Self::Stream(_) => 130.0,
            Self::Context => 180.0,
        }
    }
}

/// The ways to open the stream (`addDggStreamActions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StreamLink {
    Bigscreen,
    Browser,
    Streamlink,
}

impl StreamLink {
    const ALL: [Self; 3] = [Self::Bigscreen, Self::Browser, Self::Streamlink];

    fn title(self) -> &'static str {
        match self {
            Self::Bigscreen => "Open bigscreen in browser",
            Self::Browser => "Open stream in browser",
            Self::Streamlink => "Open in Streamlink",
        }
    }

    fn url(self, stream: &DggLiveStream) -> Option<Url> {
        match self {
            Self::Bigscreen => Some(bigscreen_url(&stream.platform, &stream.id)),
            Self::Browser => platform_url(&stream.platform, &stream.id),
            Self::Streamlink => streamlink_url(&stream.platform, &stream.id),
        }
    }

    /// The platforms it works for, each with what it opens.
    fn targets(self, streams: &[DggLiveStream]) -> Vec<(String, Url)> {
        streams
            .iter()
            .filter_map(|stream| Some((platform_name(&stream.platform), self.url(stream)?)))
            .collect()
    }
}

/// What a window of a menu shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Part {
    /// The menu, as opened at this place.
    Main(MenuKind, Pixels, Pixels),
    /// The submenu that is open beside it.
    Sub(Submenu),
}

/// A window of the open menu.
pub(super) struct MenuWindow {
    surface: u64,
    part: Part,
    /// The window the menu was opened in.
    owner: AnyWindowHandle,
    /// `None` while it is being opened.
    handle: Option<AnyWindowHandle>,
}

/// The menu that windows were last asked for: where it is, and which submenu is open.
pub(super) type Asked = (u64, MenuKind, Pixels, Pixels, Option<Submenu>);

type Run = Rc<dyn Fn(&mut ChatWindow, &mut Window, &mut Context<ChatWindow>)>;

enum Does {
    Nothing,
    Run(Run),
    Opens(Submenu),
}

pub(super) struct Item {
    label: String,
    keys: Option<String>,
    check: Option<bool>,
    /// The mark is the dot of a choice among several rather than a tick.
    radio: bool,
    /// What stands before the label, a character of [`ICON_FONT`].
    icon: Option<&'static str>,
    /// Where the label has its underlined letter.
    letter: Option<usize>,
    does: Does,
}

pub(super) enum Entry {
    Line,
    Item(Item),
}

impl Entry {
    fn height(&self) -> f32 {
        match self {
            Self::Line => LINE_HEIGHT,
            Self::Item(_) => ROW_HEIGHT,
        }
    }
}

pub(super) fn item(
    label: impl Into<String>,
    run: impl Fn(&mut ChatWindow, &mut Window, &mut Context<ChatWindow>) + 'static,
) -> Item {
    Item {
        label: label.into(),
        keys: None,
        check: None,
        radio: false,
        icon: None,
        letter: None,
        does: Does::Run(Rc::new(run)),
    }
}

/// An entry that can't be chosen.
fn disabled(label: impl Into<String>) -> Item {
    Item {
        label: label.into(),
        keys: None,
        check: None,
        radio: false,
        icon: None,
        letter: None,
        does: Does::Nothing,
    }
}

pub(super) fn opens(label: impl Into<String>, submenu: Submenu) -> Item {
    Item {
        does: Does::Opens(submenu),
        ..disabled(label)
    }
}

impl Item {
    pub(super) fn keys(mut self, keys: Option<String>) -> Self {
        self.keys = keys;
        self
    }

    pub(super) fn check(mut self, on: bool) -> Self {
        self.check = Some(on);
        self
    }

    /// One of several of which one is chosen.
    pub(super) fn radio(mut self, on: bool) -> Self {
        self.radio = true;
        self.check(on)
    }

    pub(super) fn enabled(mut self, enabled: bool) -> Self {
        if !enabled {
            self.does = Does::Nothing;
        }
        self
    }
}

impl From<Item> for Entry {
    fn from(item: Item) -> Self {
        Self::Item(item)
    }
}

/// Leaves out the lines that have nothing between them, as `QMenu` does.
fn without_double_lines(entries: Vec<Entry>) -> Vec<Entry> {
    let mut kept: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        if !matches!(
            (kept.last(), &entry),
            (None | Some(Entry::Line), Entry::Line)
        ) {
            kept.push(entry);
        }
    }
    kept
}

fn height(entries: &[Entry]) -> f32 {
    entries.iter().map(Entry::height).sum()
}

/// How far down the entry that opens `submenu` is.
fn offset_of(entries: &[Entry], submenu: Submenu) -> Option<f32> {
    let mut top = 0.0;
    for entry in entries {
        if let Entry::Item(Item {
            does: Does::Opens(opened),
            ..
        }) = entry
            && *opened == submenu
        {
            return Some(top);
        }
        top += entry.height();
    }
    None
}

/// Where a menu goes that belongs to `button`: below it, or above when it would pass `lowest`.
fn under(button: Bounds<Pixels>, menu: Size<Pixels>, lowest: Pixels) -> Point<Pixels> {
    let top = if button.bottom() + menu.height > lowest {
        button.top() - menu.height
    } else {
        button.bottom()
    };
    point(button.right() - menu.width, top)
}

/// Where a submenu goes along one axis: beside its parent, or on the other side of it if there
/// is no room. `None` when it fits on neither side, as in a narrow window: the menus are drawn
/// inside the window, where Qt's popups may leave it.
fn beside(parent: f32, parent_width: f32, width: f32, room: f32) -> Option<f32> {
    let after = parent + parent_width;
    if after + width <= room {
        Some(after)
    } else if parent >= width {
        Some(parent - width)
    } else {
        None
    }
}

impl ChatWindow {
    /// Opens a menu at the pointer, kept inside the window.
    pub(super) fn open_menu(
        &mut self,
        kind: MenuKind,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let room = window.viewport_size();
        let bar = self.bar_height();
        let menu = self.menu_size(kind);
        // A window of its own is kept on the screen instead.
        let (left, top) = if self.own_windows() {
            (at.x, at.y - bar)
        } else {
            (
                at.x.min(room.width - menu.width).max(px(0.0)),
                (at.y - bar)
                    .min(room.height - bar - menu.height)
                    .max(px(0.0)),
            )
        };
        self.menu = Some(Menu::List {
            kind,
            left,
            top,
            open: None,
            owner: window.window_handle(),
        });
        cx.notify();
    }

    /// Opens a menu under `button`, with their right edges in line (`Button::showMenu`).
    pub(super) fn open_menu_under(
        &mut self,
        kind: MenuKind,
        button: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.own_windows();
        // the lowest point the menu may reach, in the window's terms
        let lowest = if own {
            let bounds = window.bounds();
            let inside = window.viewport_size();
            let side = ((bounds.size.width - inside.width) / 2.0).max(px(0.0));
            let screen = window
                .display(cx)
                .map_or(bounds, |display| display.visible_bounds());
            screen.bottom() - (bounds.bottom() - side - inside.height)
        } else {
            window.viewport_size().height
        };
        let menu = self.menu_size(kind);
        self.open_menu(kind, under(button, menu, lowest), window, cx);
    }

    fn menu_size(&self, kind: MenuKind) -> Size<Pixels> {
        if kind == MenuKind::Account {
            let side = self.scaled(super::account_menu::SIZE);
            return size(side, side);
        }
        if kind == MenuKind::Update {
            let (width, height) = super::update::SIZE;
            return size(self.scaled(width), self.scaled(height));
        }
        size(px(menu_width(kind)), px(height(&self.menu_entries(kind))))
    }

    fn main_panel(
        &self,
        kind: MenuKind,
        at: (Pixels, Pixels),
        open: Option<Submenu>,
        cx: &mut Context<Self>,
    ) -> Div {
        if kind == MenuKind::Account {
            return self.account_panel(at, cx);
        }
        if kind == MenuKind::Update {
            return self.update_panel(at, cx);
        }
        let entries = self.menu_entries(kind);
        self.panel("menu", entries, at, menu_width(kind), Some(open), cx)
    }

    fn own_windows(&self) -> bool {
        OWN_WINDOWS && self.menu_native_ok
    }

    /// Closes the menus once it is clear that the keyboard went to no window of the menu: a
    /// click in one of its windows takes it from the window that opened it for a moment.
    pub(super) fn close_menus_later(&mut self, cx: &mut Context<Self>) {
        if !self.own_windows() {
            self.close_menus(cx);
            return;
        }
        let surface = self.current;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            // fails only while shutting down
            let _ = this.update(cx, |this: &mut Self, cx| {
                let mut active = |window: AnyWindowHandle| {
                    window
                        .update(cx, |_, window, _| window.is_window_active())
                        .unwrap_or(false)
                };
                let kept = this
                    .menu_windows
                    .iter()
                    .any(|each| each.handle.is_some_and(&mut active) || active(each.owner));
                if !kept {
                    this.in_window(surface, |this| this.close_menus(cx));
                }
            });
        })
        .detach();
    }

    /// Opens the windows that the open menu needs, once.
    fn sync_menu_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Menu::List {
            kind,
            left,
            top,
            open,
            owner,
        }) = self.menu
        else {
            return;
        };
        let surface = self.current;
        self.menu_windows.retain(|each| {
            each.handle
                .is_none_or(|handle| handle.update(cx, |_, _, _| ()).is_ok())
        });
        // where the window's own area is on the screen
        let bounds = window.bounds();
        let inside = window.viewport_size();
        let side = ((bounds.size.width - inside.width) / 2.0).max(px(0.0));
        let above = (bounds.size.height - inside.height - side).max(px(0.0));
        let origin = bounds.origin + point(side, above + self.bar_height());
        let screen = window
            .display(cx)
            .map_or(bounds, |display| display.visible_bounds());
        let entries = self.menu_entries(kind);
        let Size {
            width,
            height: high,
        } = self.menu_size(kind);
        let x = (origin.x + left)
            .min(screen.right() - width)
            .max(screen.left());
        let y = (origin.y + top)
            .min(screen.bottom() - high)
            .max(screen.top());
        let wanted = Part::Main(kind, left, top);
        let main = Bounds::new(point(x, y), size(width, high));
        let slip = crate::owned::popup_slip(window);
        let present = |windows: &[MenuWindow], part| {
            windows
                .iter()
                .any(|each| each.surface == surface && each.part == part)
        };
        if !present(&self.menu_windows, wanted) {
            let at = main + point(px(0.0), slip);
            self.open_menu_window(wanted, owner, at, cx);
        }
        let Some(submenu) = open else {
            return;
        };
        let Some(offset) = offset_of(&entries, submenu) else {
            return;
        };
        let inner = self.submenu_entries(kind, submenu);
        let (wide, tall) = (px(submenu.width()), px(height(&inner)));
        let at = beside(
            f32::from(x - screen.left()),
            f32::from(width),
            f32::from(wide),
            f32::from(screen.size.width),
        );
        // With no room at either side it covers the menu, but starts under the entry that
        // opened it, so that the entry stays in sight.
        let below = if at.is_some() { 0.0 } else { ROW_HEIGHT };
        let at = at.map_or_else(|| screen.right() - wide, |at| screen.left() + px(at));
        let down = (y + px(offset + below))
            .min(screen.bottom() - tall)
            .max(screen.top());
        let part = Part::Sub(submenu);
        if !present(&self.menu_windows, part) {
            self.open_menu_window(
                part,
                owner,
                Bounds::new(point(at, down + slip), size(wide, tall)),
                cx,
            );
        }
    }

    fn open_menu_window(
        &mut self,
        part: Part,
        owner: AnyWindowHandle,
        at: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let surface = self.current;
        self.menu_windows.push(MenuWindow {
            surface,
            part,
            owner,
            handle: None,
        });
        let chat = cx.entity();
        let (found, native) = oneshot::channel();
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(at)),
            display_id: super::geometry::display_of(at, cx),
            kind: WindowKind::PopUp,
            focus: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("com.chatterino.chatterino".to_owned()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window: &mut Window, cx: &mut App| {
            // the receiver waits below
            let _ = found.send(crate::owned::native_handle(window));
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|cx| {
                cx.observe(&chat, |_, _, cx| cx.notify()).detach();
                cx.observe_window_activation(window, |menu: &mut MenuPopup, window, cx| {
                    if !window.is_window_active() {
                        // fails only once the application is going
                        let _ = menu.chat.update(cx, |chat, cx| chat.close_menus_later(cx));
                    }
                })
                .detach();
                MenuPopup {
                    chat: chat.downgrade(),
                    surface,
                    part,
                    focus,
                }
            })
        });
        cx.spawn(async move |this, cx| {
            let handle = match opened.await {
                Ok(handle) => Some(handle),
                Err(error) => {
                    tracing::error!(%error, "could not open a window for a menu");
                    None
                }
            };
            if handle.is_some()
                && let Ok(Some(window)) = native.await
            {
                crate::owned::as_menu(window);
                // windows of the C++ app's own rather than menus, which have no shadow
                if matches!(part, Part::Main(MenuKind::Account | MenuKind::Update, ..)) {
                    crate::owned::without_frame(window);
                }
            }
            // fails only while shutting down
            let _ = this.update(cx, |this: &mut Self, cx| {
                let found = this
                    .menu_windows
                    .iter_mut()
                    .find(|each| each.surface == surface && each.part == part);
                match (found, handle) {
                    (Some(each), Some(handle)) => each.handle = Some(handle.into()),
                    _ => {
                        // the menu goes back into the window
                        this.menu_windows
                            .retain(|each| !(each.surface == surface && each.part == part));
                        this.menu_native_ok = false;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// What the window of `part` shows, or `None` once it isn't wanted any more.
    fn menu_window_body(&self, part: Part, cx: &mut Context<Self>) -> Option<Div> {
        let Some(Menu::List {
            kind,
            left,
            top,
            open,
            ..
        }) = self.menu
        else {
            return None;
        };
        let origin = (px(0.0), px(0.0));
        match part {
            Part::Main(wanted, at_left, at_top) => {
                (wanted == kind && at_left == left && at_top == top)
                    .then(|| self.main_panel(kind, origin, open, cx))
            }
            Part::Sub(submenu) => (open == Some(submenu)).then(|| {
                let inner = self.submenu_entries(kind, submenu);
                self.panel("submenu", inner, origin, submenu.width(), None, cx)
            }),
        }
    }

    /// Closes what a click elsewhere closes, also one in another window.
    pub(super) fn close_menus(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        for view in self.chat_views() {
            view.update(cx, |view, cx| view.close_menu(cx));
        }
        cx.notify();
    }

    /// The key bound to `action`, with these arguments if any are given
    /// (`HotkeyController::getDisplaySequence`).
    pub(super) fn keys_of(
        &self,
        category: HotkeyCategory,
        action: &str,
        arguments: Option<&[&str]>,
    ) -> Option<String> {
        let hotkeys = self.rules.hotkeys();
        let found = hotkeys.hotkeys().iter().find(|hotkey| {
            hotkey.category == category
                && hotkey.action == action
                && arguments.is_none_or(|arguments| hotkey.arguments == arguments)
        })?;
        Some(found.key_sequence.clone())
    }

    pub(super) fn split_keys(&self, action: &str) -> Option<String> {
        self.keys_of(HotkeyCategory::Split, action, None)
    }

    /// How the entries of a menu read, the ticked ones with a `*`, and lines as `-`.
    #[cfg(test)]
    pub(super) fn labels(&self, kind: MenuKind, submenu: Option<Submenu>) -> Vec<String> {
        let entries = match submenu {
            Some(submenu) => self.submenu_entries(kind, submenu),
            None => self.menu_entries(kind),
        };
        let labels = entries.into_iter().map(|entry| match entry {
            Entry::Line => "-".to_owned(),
            Entry::Item(item) if item.check == Some(true) => format!("*{}", item.label),
            Entry::Item(item) => item.label,
        });
        labels.collect()
    }

    fn menu_entries(&self, kind: MenuKind) -> Vec<Entry> {
        match kind {
            MenuKind::Tab(id) => {
                let mut entries = self.tab_entries(id);
                entries.push(Entry::Line);
                entries.extend(self.strip_entries());
                entries
            }
            // drawn by `account_panel` and `update_panel`
            MenuKind::Account | MenuKind::Update => Vec::new(),
            MenuKind::Strip => self.strip_entries(),
            MenuKind::Split => self.split_entries(),
            MenuKind::RoomModes => self.mode_entries(),
            MenuKind::Pin => self.pin_entries(),
            MenuKind::Input(can) => self.input_entries(can),
            MenuKind::PollOption => {
                let text = self.poll_option.clone();
                vec![
                    item("Copy option", move |_, _, cx| {
                        crate::clipboard::write(cx, gpui::ClipboardItem::new_string(text.clone()));
                    })
                    .into(),
                ]
            }
        }
    }

    /// `QTextEdit::createStandardContextMenu`, and what `SplitInput.cpp` adds to it.
    fn input_entries(&self, can: input::Editable) -> Vec<Entry> {
        let entry = |icon, label: &str, keys: &str, enabled, action: fn() -> Box<dyn Action>| {
            let letter = label.find('&');
            let mut item = item(label.replace('&', ""), move |this, window, cx| {
                let focus = gpui::Focusable::focus_handle(this.input.read(cx), cx);
                window.focus(&focus, cx);
                window.dispatch_action(action(), cx);
            });
            item.icon = Some(icon);
            item.letter = letter;
            item.keys(Some(keys.to_owned())).enabled(enabled).into()
        };
        let mut entries: Vec<Entry> = Vec::new();
        if let Some((draft, range, choices)) = &self.spelling.suggestions {
            for choice in choices {
                let draft = draft.clone();
                let range = range.clone();
                let replacement = choice.clone();
                entries.push(
                    item(choice.clone(), move |this, window, cx| {
                        this.input.update(cx, |input, cx| {
                            if input.content == draft {
                                window.focus(&input.focus_handle, cx);
                                input.replace(range.clone(), &replacement, window, cx);
                            }
                        });
                    })
                    .into(),
                );
            }
            if !choices.is_empty() {
                entries.push(Entry::Line);
            }
        }
        entries.extend([
            entry("\u{e7a7}", "&Undo", "Ctrl+Z", can.undo, || {
                Box::new(input::Undo)
            }),
            entry("\u{e7a6}", "&Redo", "Ctrl+Y", can.redo, || {
                Box::new(input::Redo)
            }),
            Entry::Line,
            entry("\u{e8c6}", "Cu&t", "Ctrl+X", can.selection, || {
                Box::new(input::Cut)
            }),
            entry("\u{e8c8}", "&Copy", "Ctrl+C", can.selection, || {
                Box::new(input::Copy)
            }),
            entry("\u{e77f}", "&Paste", "Ctrl+V", can.paste, || {
                Box::new(input::Paste)
            }),
            entry("\u{e74d}", "Delete", "", can.selection, || {
                Box::new(input::Delete)
            }),
            Entry::Line,
            entry("\u{e8b3}", "Select All", "Ctrl+A", can.text, || {
                Box::new(input::SelectAll)
            }),
            Entry::Line,
            item("Check spelling", |this, _, cx| this.toggle_spelling(cx))
                .check(self.spelling_enabled())
                .into(),
        ]);
        if !self.context_entries().is_empty() {
            // above the spelling, as the C++ adds it
            let at = entries.len() - 1;
            entries.insert(at, opens("Set Context", Submenu::Context).into());
            entries.insert(at + 1, Entry::Line);
        }
        entries
    }

    fn tab_entries(&self, id: TabId) -> Vec<Entry> {
        let tab = self.tabs.tabs().iter().find(|tab| tab.id == id);
        let window_keys =
            |action, arguments| self.keys_of(HotkeyCategory::Window, action, arguments);
        let several = self.shown_tabs().len() > 1;
        vec![
            item("Rename Tab…", move |this, _, cx| {
                this.start_rename(id, cx);
            })
            .into(),
            item("Close Tab", move |this, _, cx| this.close_tab(id, cx))
                .keys(window_keys("removeTab", None))
                .into(),
            opens("Close Multiple Tabs", Submenu::CloseTabs)
                .enabled(several)
                .into(),
            item("Popup Tab", move |this, _, cx| this.popup_tab(id, cx))
                .keys(window_keys("popup", Some(&["window"])))
                .into(),
            item("Duplicate Tab", move |this, _, cx| {
                this.duplicate_tab(id, cx);
            })
            .into(),
            item("Mark Tab as Unread on New Messages", move |this, _, cx| {
                this.toggle_highlights(id, cx);
            })
            .check(tab.is_some_and(|tab| tab.content.highlights_enabled))
            .into(),
            item("Show tab while offline", move |this, _, cx| {
                this.toggle_always_show(id, cx);
            })
            .check(tab.is_some_and(|tab| tab.content.always_show))
            .into(),
        ]
    }

    /// The entries about all tabs.
    fn strip_entries(&self) -> Vec<Entry> {
        vec![
            item("Lock Tab Layout", |this, _, cx| this.toggle_tab_lock(cx))
                .check(self.appearance.tabs.locked)
                .into(),
            item("Top most window", |this, window, cx| {
                let on = !this.appearance.always_on_top;
                this.set_on_top(on, cx);
                topmost::set_on_top(window, on, cx);
            })
            .check(self.appearance.always_on_top)
            .into(),
            item("Sort Tabs Alphabetically", |this, _, cx| this.sort_tabs(cx))
                .enabled(!self.appearance.tabs.locked)
                .into(),
            opens("Tab visibility", Submenu::Visibility).into(),
        ]
    }

    fn split_entries(&self) -> Vec<Entry> {
        let mut entries = vec![
            item("Change channel", |this, _, cx| this.change_channel(cx))
                .keys(self.split_keys("changeChannel"))
                .into(),
            item("Close", |this, _, cx| this.close_split(cx))
                .keys(self.split_keys("delete"))
                .into(),
            Entry::Line,
            item("Popup", |this, _, cx| this.popup_split(cx))
                .keys(self.keys_of(HotkeyCategory::Window, "popup", Some(&["split"])))
                .into(),
            item("Popup overlay", |this, _, cx| this.popup_overlay(cx))
                .keys(self.split_keys("popupOverlay"))
                .into(),
            item("Search…", |this, _, cx| {
                this.open_search(false, cx);
            })
            .keys(self.split_keys("showSearch"))
            .into(),
            item("Set filters…", |this, _, cx| this.open_filters(cx))
                .keys(self.split_keys("pickFilters"))
                .into(),
            Entry::Line,
        ];
        if self.split_pane().is_some_and(Pane::is_dgg) {
            let streams = self.live_streams();
            let links = StreamLink::ALL.into_iter();
            entries.extend(links.map(|link| stream_item(link, streams).into()));
            let embeds = item("DGG embeds", |this, _, cx| {
                this.open_popup(PopupKind::Embeds, cx);
            });
            entries.push(embeds.into());
        } else {
            entries.extend(self.open_entries());
            let keys = self.keys_of(HotkeyCategory::Window, "openFollowedChannels", None);
            let followed = item("Followed channels", |this, _, cx| this.open_followed(cx));
            entries.push(followed.keys(keys).into());
        }
        entries.push(Entry::Line);
        entries.extend(self.channel_entries());
        entries.extend([
            Entry::Line,
            opens("How to...", Submenu::HowTo).into(),
            Entry::Line,
            opens("More", Submenu::More).into(),
        ]);
        without_double_lines(entries)
    }

    fn submenu_entries(&self, kind: MenuKind, submenu: Submenu) -> Vec<Entry> {
        match submenu {
            Submenu::CloseTabs => {
                let MenuKind::Tab(id) = kind else {
                    return Vec::new();
                };
                let shown = self.shown_tabs();
                let position = self.appearance.tabs.position;
                CloseTabs::ALL
                    .into_iter()
                    .map(|which| {
                        item(which.title(position), move |this, window, cx| {
                            this.confirm_close_tabs(id, which, window, cx);
                        })
                        .enabled(!which.targets(&shown, id).is_empty())
                        .into()
                    })
                    .collect()
            }
            Submenu::Visibility => {
                let current = self.tab_visibility();
                Visibility::ALL
                    .into_iter()
                    .map(|visibility| {
                        item(visibility.title(), move |this, window, cx| {
                            this.set_tab_visibility(visibility, window, cx);
                        })
                        .check(visibility == current)
                        .into()
                    })
                    .collect()
            }
            Submenu::HowTo => vec![
                item("move split", |this, _, cx| {
                    this.open_popup(PopupKind::Moving, cx);
                })
                .into(),
                item("add/split", |this, _, cx| {
                    this.open_popup(PopupKind::Splitting, cx);
                })
                .into(),
            ],
            Submenu::More => self.more_entries(),
            Submenu::UnpinAfter => self.unpin_entries(),
            Submenu::Context => self.context_entries(),
            Submenu::Stream(link) => link
                .targets(self.live_streams())
                .into_iter()
                .map(|(platform, url)| stream_target(platform, link, url).into())
                .collect(),
        }
    }

    /// What the split's menu and its "More" offer.
    #[cfg(test)]
    pub(super) fn split_menu_labels(&self) -> Vec<String> {
        let more = self.submenu_entries(MenuKind::Split, Submenu::More);
        let entries = self.split_entries().into_iter().chain(more);
        entries
            .filter_map(|entry| match entry {
                Entry::Item(item) => Some(item.label),
                Entry::Line => None,
            })
            .collect()
    }

    /// The open menu and its submenu. A click anywhere else in the window closes them.
    pub(super) fn list_layer(
        &self,
        kind: MenuKind,
        (left, top): (Pixels, Pixels),
        open: Option<Submenu>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let entries = self.menu_entries(kind);
        let width = menu_width(kind);
        let room = window.viewport_size();
        let own = self.own_windows();
        if own {
            let asked = (self.current, kind, left, top, open);
            if self.menu_asked.get() != Some(asked) {
                self.menu_asked.set(Some(asked));
                cx.defer_in(window, |this, window, cx| {
                    this.sync_menu_windows(window, cx)
                });
            }
        }
        let submenu = open.filter(|_| !own).and_then(|submenu| {
            let offset = offset_of(&entries, submenu)?;
            let inner = self.submenu_entries(kind, submenu);
            let at = beside(
                f32::from(left),
                width,
                submenu.width(),
                f32::from(room.width),
            );
            let lowest = f32::from(room.height - self.bar_height()) - height(&inner);
            // With no room at either side it covers the menu, but starts under the entry that
            // opened it, so that the entry stays in sight.
            let below = if at.is_some() { 0.0 } else { ROW_HEIGHT };
            let down = (f32::from(top) + offset + below).min(lowest).max(0.0);
            let at = at.unwrap_or_else(|| (f32::from(room.width) - submenu.width()).max(0.0));
            Some(self.panel(
                "submenu",
                inner,
                (px(at), px(down)),
                submenu.width(),
                None,
                cx,
            ))
        });
        let panel = (!own).then(|| self.main_panel(kind, (left, top), open, cx));
        let bar = self.bar_height();
        let chat = cx.entity();
        // The layer doesn't cover the title bar, where a click closes the menu too.
        let above = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.position.y < bar {
                        chat.update(cx, |this, cx| {
                            this.menu = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .size_0();
        let close =
            |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.menu = None;
                cx.notify();
            };
        div()
            .absolute()
            .top(bar)
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close))
            .child(above)
            .children(panel)
            .children(submenu)
    }

    /// One menu. `open` is the submenu that is open, for a menu that can have one.
    fn panel(
        &self,
        id: &'static str,
        entries: Vec<Entry>,
        (left, top): (Pixels, Pixels),
        width: f32,
        open: Option<Option<Submenu>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let surface = self.current;
        // Qt starts the shortcuts of a menu in one column, as wide as the longest.
        let column: Vec<_> = entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Item(item) => item.keys.clone(),
                _ => None,
            })
            .collect();
        let rows = entries.into_iter().enumerate().map(|(index, entry)| {
            let Entry::Item(item) = entry else {
                return div()
                    .h(px(LINE_HEIGHT))
                    .child(div().mx(px(5.0)).h(px(1.0)).bg(rgb(0x2a_2a_2a)))
                    .into_any_element();
            };
            let enabled = !matches!(item.does, Does::Nothing);
            let submenu = match item.does {
                Does::Opens(submenu) => Some(submenu),
                _ => None,
            };
            let shown = submenu.is_some() && open == Some(submenu);
            let arrow = submenu.is_some() || item.label == "Close Multiple Tabs";
            let mut row = div()
                .id((id, index))
                .relative()
                .flex()
                .items_center()
                .h(px(ROW_HEIGHT))
                .pl(px(LABEL_LEFT))
                .pr(px(14.0))
                .whitespace_nowrap()
                .when(!enabled, |row| row.text_color(rgb(0x7f_7f_7f)))
                .when(enabled, |row| row.hover(|style| style.bg(rgb(0x2a_82_da))))
                .when(shown, |row| row.bg(rgb(0x2a_82_da)))
                .children(item.check.map(|on| match item.radio {
                    true => radio_dot(on),
                    false => check_box(on),
                }))
                .children(item.icon.filter(|_| cfg!(windows)).map(menu_icon))
                .child(div().flex_1().child(menu_label(item.label, item.letter)))
                .children(item.keys.map(|keys| {
                    // the others take no height, but count for the width
                    let others = column
                        .iter()
                        .map(|other| div().h_0().invisible().child(other.clone()));
                    div().flex().flex_col().child(keys).children(others)
                }))
                .when(arrow, |row| row.child(submenu_arrow(enabled)));
            // Resting on an entry opens its submenu and closes another's.
            if open.is_some() {
                row = row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !*hovered {
                        return;
                    }
                    this.in_window(surface, |this| {
                        if let Some(Menu::List { open, .. }) = &mut this.menu {
                            *open = submenu;
                        }
                    });
                    cx.notify();
                }));
            }
            if let Does::Run(run) = item.does {
                row = row.on_click(cx.listener(move |this, _, _, cx| {
                    // The click may come in a window of the menu, and what it does belongs to
                    // the window that opened it.
                    let Some(owner) = this
                        .in_window(surface, |this| {
                            let Some(Menu::List { owner, .. }) = this.menu.take() else {
                                return None;
                            };
                            Some(owner)
                        })
                        .flatten()
                    else {
                        return;
                    };
                    let run = run.clone();
                    let chat = cx.entity();
                    cx.notify();
                    cx.defer(move |cx| {
                        // fails if that window is gone
                        let _ = owner.update(cx, |_, window, cx| {
                            window.activate_window();
                            chat.update(cx, |this, cx| {
                                this.in_window(surface, |this| run(this, window, cx));
                                cx.notify();
                            });
                        });
                    });
                }));
            }
            row.into_any_element()
        });
        div()
            .absolute()
            .left(left)
            .top(top)
            .w(px(width))
            .flex()
            .flex_col()
            .bg(rgb(0x37_37_37))
            .text_color(rgb(0xff_ff_ff))
            .font_family(crate::fonts::DEFAULT_FAMILY)
            .text_size(px(12.0))
            .line_height(px(16.0))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .children(rows)
            // over the rows, which it takes no room from
            .child(
                div()
                    .absolute()
                    .size_full()
                    .border_1()
                    .border_color(rgb(0x0e_0e_0e)),
            )
    }
}

fn menu_width(kind: MenuKind) -> f32 {
    match kind {
        MenuKind::Account => super::account_menu::SIZE,
        MenuKind::Update => super::update::SIZE.0,
        MenuKind::Tab(_) => TAB_WIDTH,
        MenuKind::Strip => STRIP_WIDTH,
        MenuKind::Split => SPLIT_WIDTH,
        MenuKind::RoomModes | MenuKind::Pin => MODES_WIDTH,
        MenuKind::Input(_) => INPUT_WIDTH,
        MenuKind::PollOption => POLL_WIDTH,
    }
}

/// The C++ check mark, pixel for pixel: the rows of its box, and the grey of each pixel.
const CHECK_MARK: [(u8, &[(u8, u8)]); 10] = [
    (2, &[(9, 0x50), (10, 0x3e)]),
    (3, &[(9, 0xba), (10, 0xc5), (11, 0x38)]),
    (4, &[(8, 0x6a), (9, 0xd4), (10, 0x8b)]),
    (5, &[(8, 0xba), (9, 0xcf), (10, 0x41)]),
    (
        6,
        &[
            (2, 0x41),
            (3, 0xa1),
            (4, 0x7c),
            (7, 0x6a),
            (8, 0xd4),
            (9, 0x8b),
        ],
    ),
    (
        7,
        &[
            (2, 0x3a),
            (3, 0xc4),
            (4, 0xcb),
            (5, 0x40),
            (7, 0xba),
            (8, 0xcf),
            (9, 0x41),
        ],
    ),
    (
        8,
        &[
            (3, 0x70),
            (4, 0xd4),
            (5, 0x92),
            (6, 0x6a),
            (7, 0xd4),
            (8, 0x8b),
        ],
    ),
    (9, &[(4, 0xb4), (5, 0xd4), (6, 0xd4), (7, 0xcf), (8, 0x41)]),
    (10, &[(4, 0x5a), (5, 0xd4), (6, 0xd4), (7, 0x8b)]),
    (11, &[(5, 0x92), (6, 0xbb), (7, 0x41)]),
];

/// The font of Windows whose characters Qt shows as the icons of its standard menus.
const ICON_FONT: &str = "Segoe Fluent Icons";
/// Where Windows 10 has the same characters.
const OLD_ICON_FONT: &str = "Segoe MDL2 Assets";

fn menu_icon(icon: &'static str) -> Div {
    let mut font = gpui::font(ICON_FONT);
    font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
        OLD_ICON_FONT.to_owned(),
    ]));
    div()
        .absolute()
        .left(px(7.0))
        .top(px(4.0))
        .font(font)
        .text_size(px(16.0))
        .line_height(px(16.0))
        .child(icon)
}

fn menu_label(label: String, letter: Option<usize>) -> StyledText {
    let underlined = HighlightStyle {
        underline: Some(gpui::UnderlineStyle {
            thickness: px(1.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    StyledText::new(label).with_highlights(letter.map(|at| (at..at + 1, underlined)))
}

/// The dot before the chosen one of several.
fn radio_dot(on: bool) -> Div {
    div()
        .absolute()
        .left(px(13.0))
        .top(px((ROW_HEIGHT - 5.0) / 2.0))
        .size(px(5.0))
        .rounded_full()
        .when(on, |it| it.bg(rgb(0xff_ff_ff)))
}

fn check_box(on: bool) -> Div {
    div()
        .absolute()
        .left(px(8.0))
        .top(px(5.0))
        .size(px(14.0))
        .bg(rgb(0x33_33_33))
        .border_1()
        .border_color(rgb(0x26_26_26))
        .when(on, |it| it.child(check_mark()))
}

/// The mark in a ticked box of 14 pixels, or of as many as the box is scaled to.
pub(super) fn check_mark() -> Div {
    let mark = canvas(
        |_, _, _| (),
        |bounds, (), window, _| {
            let unit = bounds.size.width / 14.0;
            for (y, row) in CHECK_MARK {
                for &(x, grey) in row {
                    let at = bounds.origin + point(unit * f32::from(x), unit * f32::from(y));
                    let grey = u32::from(grey) * 0x0001_0101;
                    window.paint_quad(fill(Bounds::new(at, size(unit, unit)), rgb(grey)));
                }
            }
        },
    );
    // from the outer corner, not from inside the border
    div()
        .absolute()
        .left(px(-1.0))
        .top(px(-1.0))
        .right(px(-1.0))
        .bottom(px(-1.0))
        .child(mark.size_full())
}

/// The arrow of an entry with a submenu, as the C++ style draws it: four pixels wide, its
/// slanted edge half covered.
fn submenu_arrow(enabled: bool) -> Div {
    let grey: u32 = if enabled { 0x00b4_b4b4 } else { 0x0064_6464 };
    let mark = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut pixels = |x: f32, y: f32, width: f32, alpha: u32| {
                let at = bounds.origin + point(px(x), px(y));
                let area = Bounds::new(at, size(px(width), px(1.0)));
                window.paint_quad(fill(area, rgba((grey << 8) | alpha)));
            };
            for (y, solid) in [0.0, 1.0, 2.0, 3.0, 3.0, 2.0, 1.0, 0.0]
                .into_iter()
                .enumerate()
            {
                let y = y as f32;
                pixels(0.0, y, solid, 0xff);
                pixels(solid, y, 1.0, 0x80);
            }
        },
    );
    div()
        .absolute()
        .right(px(6.0))
        .top(px(7.0))
        .w(px(4.0))
        .h(px(8.0))
        .child(mark.size_full())
}

fn stream_target(label: String, link: StreamLink, url: Url) -> Item {
    item(label, move |this, _, cx| {
        if link == StreamLink::Streamlink {
            this.open_streamlink(url.as_str(), cx);
        } else {
            crate::links::open(url.as_str(), cx);
        }
    })
}

/// The entry for one way to open the stream (`addDggStreamAction`). `streams` is empty while
/// offline.
fn stream_item(link: StreamLink, streams: &[DggLiveStream]) -> Item {
    let title = link.title();
    let mut targets = link.targets(streams);
    if targets.len() > 1 {
        return opens(title, Submenu::Stream(link));
    }
    match targets.pop() {
        Some((platform, url)) => stream_target(format!("{title} ({platform})"), link, url),
        // the page still has the embeds bar and the chat
        None if link == StreamLink::Bigscreen => {
            stream_target(title.to_owned(), link, site_url("/bigscreen"))
        }
        None => disabled(title),
    }
}

/// The window of a menu or of its submenu. What it shows belongs to the [`ChatWindow`] that
/// opened the menu, and it closes by itself once that isn't shown any more.
pub(super) struct MenuPopup {
    chat: WeakEntity<ChatWindow>,
    surface: u64,
    part: Part,
    focus: FocusHandle,
}

impl Render for MenuPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (surface, part) = (self.surface, self.part);
        let body = self.chat.upgrade().and_then(|chat| {
            chat.update(cx, |chat, cx| {
                chat.in_window(surface, |chat| chat.menu_window_body(part, cx))
                    .flatten()
            })
        });
        if body.is_none() {
            super::popup::close_after_frame(window, cx);
        }
        let chat = self.chat.clone();
        div()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    // fails only once the application is going
                    let _ = chat.update(cx, |chat, cx| {
                        chat.in_window(surface, |chat| chat.close_menus(cx));
                    });
                }
            })
            .children(body)
    }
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

    /// The labels, and whether each does something at once, opens a menu or is disabled.
    fn entries(streams: &[DggLiveStream]) -> Vec<(String, char)> {
        StreamLink::ALL
            .into_iter()
            .map(|link| {
                let item = stream_item(link, streams);
                let does = match item.does {
                    Does::Nothing => '-',
                    Does::Run(_) => 'r',
                    Does::Opens(_) => '>',
                };
                (item.label, does)
            })
            .collect()
    }

    #[test]
    fn offline_links_the_bigscreen_only() {
        let expected = [
            ("Open bigscreen in browser", 'r'),
            ("Open stream in browser", '-'),
            ("Open in Streamlink", '-'),
        ];
        assert_eq!(
            entries(&[]),
            expected.map(|(label, does)| (label.to_owned(), does))
        );
    }

    #[test]
    fn one_platform_is_named_and_several_open_a_menu() {
        let one = entries(&[stream("youtube", "abc")]);
        assert!(
            one.iter()
                .all(|(label, does)| label.ends_with(')') && *does == 'r')
        );
        let two = [stream("youtube", "abc"), stream("kick", "destiny")];
        assert!(entries(&two).iter().all(|(_, does)| *does == '>'));
        assert_eq!(StreamLink::Browser.targets(&two).len(), 2);
    }

    #[test]
    fn a_buttons_menu_drops_below_it_or_opens_above() {
        let button = Bounds::new(point(px(576.0), px(60.0)), size(px(28.0), px(29.0)));
        let menu = size(px(253.0), px(322.0));
        let below = point(px(351.0), px(89.0));
        assert_eq!(under(button, menu, px(1000.0)), below);
        assert_eq!(under(button, menu, px(411.0)), below);
        assert_eq!(under(button, menu, px(410.0)), point(px(351.0), px(-262.0)));
    }

    #[test]
    fn a_submenu_starts_at_its_entry_and_stays_in_the_window() {
        let list = [
            Entry::from(disabled("a")),
            Entry::Line,
            opens("b", Submenu::More).into(),
        ];
        assert_eq!(
            offset_of(&list, Submenu::More),
            Some(ROW_HEIGHT + LINE_HEIGHT)
        );
        assert_eq!(offset_of(&list, Submenu::HowTo), None);
        assert_eq!(beside(10.0, 100.0, 50.0, 400.0), Some(110.0));
        assert_eq!(beside(300.0, 90.0, 50.0, 400.0), Some(250.0));
        // no room on either side
        assert_eq!(beside(20.0, 90.0, 50.0, 120.0), None);
    }
}
