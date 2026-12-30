// SPDX-License-Identifier: MIT
//! Popup windows (`WindowType::Popup`). As in C++ each is a whole chat window: its own tabs,
//! splits, menus and hotkeys. Only the title bar's buttons are the main window's alone.
//!
//! The main window and the popups are one [`ChatWindow`], so that they share the connection
//! and the settings. What belongs to a single window is in the `ChatWindow`'s own fields for
//! the *current* window and in a [`Surface`] for each of the others; [`ChatWindow::enter`]
//! exchanges them. The window that has the keyboard or was last clicked is current, and each
//! window is drawn with its own state entered.

use app_core::{
    settings::SettingsStore,
    window_layout::{SplitDescriptor, TabDescriptor, WindowType},
};
use gpui::Bounds;

use super::*;
use crate::owned;

/// The main window's number. Popups have their `popupID`, counted from 1.
pub(super) const MAIN: u64 = 0;
/// `/windows/lastPopup/size` of the C++: the size new popups open with.
const LAST_SIZE: &str = "/appearance/lastPopup/size";
const DEFAULT_SIZE: (f32, f32) = (300.0, 500.0);

/// A popup whose window has not been drawn yet, so it has no views or boxes.
pub(super) struct Unopened {
    pub(super) id: u64,
    pub(super) tabs: Notebook<TabDescriptor>,
    pub(super) placement: Option<geometry::Placement>,
}

/// Names the fields of [`ChatWindow`] that each window has its own of.
macro_rules! surface {
    ($($field:ident: $kind:ty),+ $(,)?) => {
        /// The state of a window that is not current.
        pub(super) struct Surface {
            pub(super) id: u64,
            $(pub(super) $field: $kind,)+
        }

        impl ChatWindow {
            /// Makes window `id` current. Nothing happens if there is no such window.
            pub(super) fn enter(&mut self, id: u64) {
                if self.current == id {
                    return;
                }
                let Some(at) = self.parked.iter().position(|surface| surface.id == id) else {
                    return;
                };
                let surface = &mut self.parked[at];
                $(std::mem::swap(&mut self.$field, &mut surface.$field);)+
                surface.id = self.current;
                self.current = id;
            }
        }
    };
}

surface! {
    tabs: Notebook<TabDescriptor>,
    closed_splits: ClosedSplits,
    adding: bool,
    moving_split: bool,
    resizing: Option<resize::Drag>,
    cells: resize::Cells,
    marks: HashMap<TabId, tabs::TabMark>,
    tab_wheel_delta: f32,
    selections: HashMap<TabId, SplitSelection>,
    panes: HashMap<TabId, Vec<Option<panes::Pane>>>,
    focus: FocusHandle,
    input: Entity<input::TextInput>,
    view: Entity<BannerView>,
    history: InputHistory,
    history_search: Entity<input::TextInput>,
    searching: Option<HistorySearch>,
    names: Option<NameList>,
    names_for: (String, usize),
    cycle: Option<Cycle>,
    switcher: Option<Switcher>,
    tabs_hidden: bool,
    menu: Option<chrome::Menu>,
    window_active: bool,
    placement: Option<geometry::Placement>,
    placement_save: Option<Task<()>>,
}

/// The box that searches what was sent from window `id`.
pub(super) fn history_search_box(
    id: u64,
    appearance: &Appearance,
    window: &mut Window,
    cx: &mut Context<ChatWindow>,
) -> Entity<input::TextInput> {
    let hint = "Search input history...";
    let search = input::new("", hint, hint, input_style(appearance), cx);
    cx.observe_in(
        &search,
        window,
        move |this: &mut ChatWindow, _, window, cx| {
            this.parts_changed();
            this.in_window(id, |this| this.history_query_changed(window, cx));
        },
    )
    .detach();
    let focus = search.read(cx).focus_handle.clone();
    cx.on_blur(&focus, window, move |this: &mut ChatWindow, window, cx| {
        this.in_window(id, |this| this.end_history_search(window, cx));
    })
    .detach();
    search
}

impl ChatWindow {
    /// Runs `run` with window `id` current, and goes back. `None` if the window is gone.
    pub(super) fn in_window<R>(&mut self, id: u64, run: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let before = self.current;
        self.enter(id);
        if self.current != id {
            return None;
        }
        let result = run(self);
        self.enter(before);
        Some(result)
    }

    /// The numbers of all windows that have been drawn.
    pub(super) fn window_ids(&self) -> Vec<u64> {
        std::iter::once(self.current)
            .chain(self.parked.iter().map(|surface| surface.id))
            .collect()
    }

    /// Writes every window's tabs and place, unless this run must not save.
    pub(super) fn save_layout(&self) {
        let Some(file) = &self.settings_file else {
            return;
        };
        let current = (self.current, &self.tabs, self.placement);
        let parked = self
            .parked
            .iter()
            .map(|surface| (surface.id, &surface.tabs, surface.placement));
        let unopened = self
            .unopened
            .iter()
            .map(|popup| (popup.id, &popup.tabs, popup.placement));
        let mut windows: Vec<_> = std::iter::once(current)
            .chain(parked)
            .chain(unopened)
            .collect();
        windows.sort_by_key(|window| window.0);
        // the main window is always there, and sorts first
        if let Some(((_, main, placement), popups)) = windows.split_first() {
            tabs::save(file, main, *placement, popups, self.emote_place);
        }
    }

    /// The smallest number no popup has (`WindowManager::takePopupID`).
    fn free_popup_id(&self) -> u64 {
        let mut used = self.window_ids();
        used.extend(self.unopened.iter().map(|popup| popup.id));
        let mut id = 1;
        while used.contains(&id) {
            id += 1;
        }
        id
    }

    /// Copies the tab into a new popup window, leaving it where it is
    /// (`SplitContainer::popup`).
    pub(super) fn popup_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.tabs().iter().find(|item| item.id == tab) else {
            return;
        };
        let copy = tab.content.clone();
        let mut book = Notebook::default();
        let id = book.add(copy);
        book.select(id);
        self.new_popup(book, cx);
    }

    /// Copies the selected split into a new popup window (`Split::popup`).
    pub(super) fn popup_split(&mut self, cx: &mut Context<Self>) {
        let (_, splits) = tabs::indexed(self.selected_root().cloned());
        let Some(split) = splits.into_iter().nth(self.selected_split()) else {
            return;
        };
        let mut book = Notebook::default();
        let id = book.add(tabs::empty_tab());
        tabs::insert_split(&mut book, id, split);
        book.select(id);
        self.new_popup(book, cx);
    }

    /// A new popup window with this split (`NewPopupItem::action`).
    pub(super) fn popup_channel(&mut self, split: SplitDescriptor, cx: &mut Context<Self>) {
        let mut book = Notebook::default();
        let id = book.add(tabs::empty_tab());
        tabs::insert_split(&mut book, id, split);
        book.select(id);
        self.new_popup(book, cx);
    }

    fn new_popup(&mut self, tabs: Notebook<TabDescriptor>, cx: &mut Context<Self>) {
        let id = self.free_popup_id();
        self.unopened.push(Unopened {
            id,
            tabs,
            placement: None,
        });
        self.update_chat_shown(cx);
        self.save_layout();
        self.open_window_of(id, cx);
    }

    /// Opens the windows of the popups saved by the last run.
    pub(super) fn restore_popups(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u64> = self.unopened.iter().map(|popup| popup.id).collect();
        for id in ids {
            self.open_window_of(id, cx);
        }
    }

    fn last_popup_size(&self) -> (f32, f32) {
        let saved = self
            .settings_file
            .as_ref()
            .and_then(|file| SettingsStore::load(file).ok())
            .and_then(|store| store.value(LAST_SIZE));
        #[allow(clippy::cast_possible_truncation)]
        let side = |name: &str| {
            let value = saved.as_ref()?.get(name)?.as_f64()?;
            (value > 0.0).then_some(value as f32)
        };
        side("width").zip(side("height")).unwrap_or(DEFAULT_SIZE)
    }

    fn open_window_of(&mut self, id: u64, cx: &mut Context<Self>) {
        let saved = self
            .unopened
            .iter()
            .find(|popup| popup.id == id)
            .and_then(|popup| popup.placement);
        let is_new = saved.is_none();
        let (bounds, display_id, _) = geometry::opening(saved, self.appearance.scale, cx);
        let (width, height) = self.last_popup_size();
        let size = gpui::size(px(width), px(height));
        // A new one belongs to the main window, but not on Windows
        // (`WindowManager::createWindow`).
        let main = self.main_bounds.filter(|_| !cfg!(windows));
        let main_window = self.native_window;
        // On Windows, unlike the dialogs, it has no owner, so it minimizes by itself and has its own
        // place in the task bar.
        let mut options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(super::window_title().into()),
                ..Default::default()
            }),
            window_bounds: Some(bounds),
            display_id,
            app_id: Some("com.chatterino.chatterino".to_owned()),
            ..Default::default()
        };
        let chat = cx.entity();
        let on_top = self.appearance.always_on_top;
        // after this update, as the window draws what `ChatWindow` holds
        cx.spawn(async move |this, cx| {
            let opened = cx.update(|cx| {
                if is_new {
                    let bounds = main.map_or_else(
                        || geometry::centered_at_pointer(size, cx),
                        |main| Bounds::centered_at(main.center(), size),
                    );
                    options.window_bounds = Some(WindowBounds::Windowed(bounds));
                    options.display_id = geometry::display_of(bounds, cx);
                }
                let corner = options
                    .window_bounds
                    .map(|bounds| bounds.get_bounds().origin);
                cx.open_window(options, move |window, cx| {
                    if let Some(corner) = corner {
                        owned::place(window, corner, owned::Corner::Content);
                    }
                    // It stays above the main window, but not on Windows, where that has
                    // unwanted effects (`WindowManager::createWindow`).
                    let handles = owned::owner_handle(window).zip(main_window);
                    if let Some((window, main)) = handles.filter(|_| !cfg!(windows)) {
                        owned::give_to(window, main);
                    }
                    if on_top {
                        topmost::set_on_top(window, true, cx);
                    }
                    popup::window_popup(id, &chat, window, cx)
                })
            });
            let opened = opened.await;
            let _ = this.update(cx, |this: &mut Self, _| match opened {
                Ok(handle) => this.popups.push((PopupKind::Window(id), Some(handle))),
                // kept in the layout, so the next run tries again
                Err(error) => tracing::error!(%error, "could not open a popup window"),
            });
        })
        .detach();
    }

    /// The user closed popup `id`: it and its tabs are gone, and its size is remembered
    /// for the next one (`Window::closeEvent`).
    pub(super) fn popup_closed(
        &mut self,
        id: u64,
        size: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if id == MAIN {
            return;
        }
        if self.current == id {
            self.enter(MAIN);
        }
        self.parked.retain(|surface| surface.id != id);
        self.unopened.retain(|popup| popup.id != id);
        self.popups
            .retain(|(kind, _)| *kind != PopupKind::Window(id));
        self.update_chat_shown(cx);
        #[allow(clippy::cast_possible_truncation)]
        let whole = |side: gpui::Pixels| f32::from(side).round() as i64;
        self.save(
            LAST_SIZE,
            serde_json::json!({"width": whole(size.width), "height": whole(size.height)}),
        );
        self.save_layout();
    }

    /// What popup `id` shows. Its views and boxes are made the first time.
    pub(super) fn popup_window(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if let Some(at) = self.unopened.iter().position(|popup| popup.id == id) {
            let popup = self.unopened.remove(at);
            let surface = self.new_surface(popup, window, cx);
            self.parked.push(surface);
            if window.is_window_active() {
                self.enter(id);
            }
        }
        self.in_window(id, |this| this.window_content(false, window, cx))
    }

    fn new_surface(&self, popup: Unopened, window: &mut Window, cx: &mut Context<Self>) -> Surface {
        let input = input::new(
            "",
            "Send a message",
            "Chat message",
            chat_input_style(&self.appearance),
            cx,
        );
        input.update(cx, |input, _| input.set_chat_draft());
        // stands in until the first split has its own
        let (view, _) = chat_view(&self.appearance, window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Surface {
            id: popup.id,
            tabs: popup.tabs,
            closed_splits: ClosedSplits::default(),
            adding: false,
            moving_split: false,
            resizing: None,
            cells: resize::Cells::default(),
            marks: HashMap::new(),
            tab_wheel_delta: 0.0,
            selections: HashMap::new(),
            panes: HashMap::new(),
            focus,
            input,
            view,
            history: InputHistory::default(),
            history_search: history_search_box(popup.id, &self.appearance, window, cx),
            searching: None,
            names: None,
            names_for: (String::new(), 0),
            cycle: None,
            switcher: None,
            tabs_hidden: false,
            menu: None,
            window_active: false,
            placement: popup.placement,
            placement_save: None,
        }
    }
}

/// The saved popup windows, numbered as they were.
pub(super) fn saved_popups(saved: Option<&Saved>) -> Vec<Unopened> {
    let Some(layout) = tabs::layout(saved) else {
        return Vec::new();
    };
    let mut popups: Vec<Unopened> = Vec::new();
    for window in layout.windows {
        if window.kind != WindowType::Popup {
            continue;
        }
        let taken = |id: u64| popups.iter().any(|popup| popup.id == id);
        let id = window
            .popup_id
            .and_then(|id| u64::try_from(id).ok())
            .filter(|&id| id != MAIN && !taken(id))
            .unwrap_or_else(|| (1..).find(|&id| !taken(id)).unwrap_or(1));
        let placement = geometry::placement_of(window.state, window.geometry);
        popups.push(Unopened {
            id,
            tabs: tabs::book(window.tabs),
            placement,
        });
    }
    popups
}
