// SPDX-License-Identifier: MIT
//! The emote list, the viewer list, the user card and the settings, each in a window of its own.
//!
//! What they show belongs to the [`ChatWindow`]; a [`Popup`] only draws it, so theme, zoom and
//! new rows reach it without being copied. Escape closes a popup.

use chat_rules::hotkeys::HotkeyCategory;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, FocusHandle, KeyDownEvent, Pixels, Point, SharedString,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowDecorations, WindowHandle,
    WindowOptions, div, img, point, px, size,
};
use tokio::sync::oneshot;

use super::{ChatWindow, PanelKind, geometry::moved_into_display, hotkeys, surfaces::MAIN};
use crate::{
    owned::{self, Corner},
    topmost,
};

/// The height that a window keeps free above it for its title bar.
const TITLE_HEIGHT: f32 = 31.0;
/// GPUI takes the frame to be as high above a window as below it, so Windows puts what it is
/// given this much lower.
const FRAME_SHIFT: f32 = if cfg!(windows) { 12.0 } else { 0.0 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PopupKind {
    List(PanelKind),
    Settings,
    Search,
    UserCard,
    Embeds,
    /// The Twitch channels that the user follows.
    Followed,
    /// Asks for the quality of a stream for Streamlink.
    StreamQuality,
    /// What Streamlink said when it failed.
    StreamlinkError,
    /// Picks the filters of a split (see `filters`).
    Filters,
    /// "Pick Font" (see `dialogs`).
    FontPicker,
    /// The colour picker (see `dialogs`).
    ColorPicker,
    /// "Add new account" (see `login`).
    Login,
    /// Edits a highlight (see `highlights`).
    Highlight,
    /// Adds or edits a hotkey (see `editors`).
    Hotkey,
    /// "Channel Filter Creator" (see `editors`).
    FilterCreator,
    /// "Rename Tab" (see `tabs`).
    RenameTab,
    /// "Change channel" (see `change_channel`).
    ChangeChannel,
    /// Asks how slow the chat is to be, or for how long one has to follow.
    ModeQuestion,
    /// "How to... move split" (`Split::explainMoving`).
    Moving,
    /// "How to... add/split" (`Split::explainSplitting`).
    Splitting,
    /// A reply thread, by its number (see `replies`).
    Thread(u64),
    /// A popup chat window with its own tabs (see `surfaces`).
    Window(u64),
}

impl PopupKind {
    /// The windows this one can belong to besides the main one, the nearest first.
    fn parents(self) -> &'static [Self] {
        match self {
            // the highlight window has a colour of its own to pick
            Self::ColorPicker => &[Self::Highlight, Self::Settings],
            Self::FontPicker
            | Self::Login
            | Self::Highlight
            | Self::Hotkey
            | Self::FilterCreator => &[Self::Settings],
            _ => &[],
        }
    }

    /// Whether this belongs to the main window, whichever one it was asked for in.
    fn over_main(self) -> bool {
        matches!(
            self,
            Self::Settings
                | Self::StreamQuality
                | Self::StreamlinkError
                // opens as the settings do
                | Self::List(PanelKind::Emotes)
        )
    }

    fn title(self) -> &'static str {
        match self {
            // followed by the chat (see `list_title`)
            Self::List(PanelKind::Emotes) => "Emotes",
            Self::List(PanelKind::Viewers) => "Chatter List",
            Self::Settings => "Dggerino Settings",
            // followed by what is searched (see `list_title`)
            Self::Search => "Search",
            // followed by its user
            Self::UserCard => "Usercard",
            Self::Embeds => "DGG Embeds",
            Self::Followed => "Followed Channels",
            Self::StreamQuality => "Dggerino - select stream quality",
            Self::StreamlinkError => "Dggerino - streamlink error",
            Self::Filters => "Select filters",
            Self::FontPicker => "Pick Font",
            Self::ColorPicker => "Dggerino - Color picker",
            Self::Login => "Add new account",
            // followed by its kind
            Self::Highlight => "Dggerino - Editing highlight",
            Self::Hotkey => "Edit Hotkey",
            Self::FilterCreator => "Channel Filter Creator",
            Self::RenameTab => "Rename Tab",
            Self::ChangeChannel => "Change channel",
            Self::ModeQuestion => "",
            Self::Moving => "Moving",
            Self::Splitting => "Splitting",
            // followed by its author and channel
            Self::Thread(_) => "Reply Thread",
            Self::Window(_) => "Dggerino",
        }
    }

    pub(super) fn size(self) -> (f32, f32) {
        match self {
            // Only Windows draws the title bar inside the 500 pixels.
            Self::List(PanelKind::Emotes) if cfg!(windows) => {
                (300.0, 500.0 - super::lists::TITLE_BAR)
            }
            Self::List(PanelKind::Emotes) => (300.0, 500.0),
            // half of the split (see `user_list_bounds`)
            Self::List(PanelKind::Viewers) => (400.0, 480.0),
            Self::Settings => (915.0, 600.0),
            Self::Search => (400.0, 600.0),
            Self::UserCard => (418.0, 530.0),
            Self::Embeds => (700.0, 400.0),
            Self::Followed => (750.0, 450.0),
            Self::StreamQuality => (300.0, 90.0),
            Self::StreamlinkError => (500.0, 270.0),
            // grows with its rows
            Self::Filters => (200.0, 120.0),
            Self::FontPicker => (450.0, 450.0),
            Self::ColorPicker => (533.0, 550.0),
            Self::Login => (390.0, 370.0),
            Self::Highlight => (515.0, 500.0),
            Self::Hotkey if super::settings::UNIX_CONTROLS => (400.0, 400.0),
            // the C++ one is as wide as its form asks on Windows
            Self::Hotkey => (415.0, 400.0),
            Self::FilterCreator if super::settings::UNIX_CONTROLS => (481.0, 200.0),
            Self::FilterCreator => (431.0, 211.0),
            Self::RenameTab if super::settings::UNIX_CONTROLS => (238.0, 104.0),
            Self::RenameTab | Self::ModeQuestion => (240.0, 108.0),
            Self::ChangeChannel => (
                300.0,
                if cfg!(any(target_os = "linux", target_os = "freebsd")) {
                    290.0
                } else {
                    320.0
                },
            ),
            Self::Moving | Self::Splitting => (470.0, 420.0),
            Self::Thread(_) => (402.0, 165.0),
            Self::Window(_) => (300.0, 500.0),
        }
    }
}

pub(super) struct Popup {
    chat: WeakEntity<ChatWindow>,
    kind: PopupKind,
    focus: FocusHandle,
    /// The window's title, if that changes.
    title: Option<String>,
}

impl Popup {
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.upgrade() else {
            return;
        };
        // Escape closes an open menu before the window.
        if event.keystroke.key == "escape"
            && chat.update(cx, |chat, cx| match self.kind {
                PopupKind::UserCard => chat.close_card_menu(cx),
                PopupKind::Embeds => chat.close_embed_menu(cx),
                PopupKind::Followed => chat.close_followed_menu(cx),
                PopupKind::Highlight => chat.close_highlight_menu(cx),
                _ => false,
            })
        {
            cx.stop_propagation();
            return;
        }
        let own = self.focus.clone();
        if event.keystroke.key == "tab"
            && event.keystroke.modifiers.number_of_modifiers()
                == u8::from(event.keystroke.modifiers.shift)
            && self.kind != PopupKind::ChangeChannel
        {
            chat.update(cx, |chat, cx| {
                chat.dropdown = None;
                chat.dropdown_hover = None;
                cx.notify();
            });
            if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.kind == PopupKind::ChangeChannel
            && chat.update(cx, |chat, cx| {
                chat.channel_dialog_key(event, &own, window, cx)
            })
        {
            cx.stop_propagation();
            return;
        }
        let plain = !event.keystroke.modifiers.modified();
        let asks = matches!(
            self.kind,
            PopupKind::RenameTab
                | PopupKind::ChangeChannel
                | PopupKind::ModeQuestion
                | PopupKind::StreamQuality
                | PopupKind::StreamlinkError
        );
        if asks && plain {
            // as a `QDialog`, whatever the hotkeys are
            match event.keystroke.key.as_str() {
                "enter" => {
                    chat.update(cx, |chat, cx| match self.kind {
                        PopupKind::RenameTab => chat.confirm_rename(cx),
                        PopupKind::ModeQuestion => chat.confirm_mode(cx),
                        PopupKind::StreamQuality => chat.confirm_quality(cx),
                        PopupKind::StreamlinkError => {}
                        _ => chat.confirm_channel(cx),
                    });
                    window.remove_window();
                }
                "escape" => window.remove_window(),
                _ => {}
            }
            if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                cx.stop_propagation();
                return;
            }
        }
        if self.kind == PopupKind::Login && plain && event.keystroke.key == "enter" {
            chat.update(cx, ChatWindow::confirm_login);
            cx.stop_propagation();
            return;
        }
        if plain
            && chat.update(cx, |chat, cx| match self.kind {
                PopupKind::Embeds => chat.embeds_key(&event.keystroke.key, cx),
                PopupKind::Followed => chat.followed_key(&event.keystroke.key, cx),
                _ => false,
            })
        {
            cx.stop_propagation();
            return;
        }
        let chat = chat.read(cx);
        let hotkeys: Vec<_> = chat
            .rules
            .hotkeys()
            .pressed(
                HotkeyCategory::PopupWindow,
                hotkeys::press(&event.keystroke),
                cfg!(target_os = "macos"),
            )
            .cloned()
            .collect();
        let (view, search) = match self.kind {
            PopupKind::List(PanelKind::Emotes) => (
                Some(chat.emote_view.clone()),
                Some(chat.emote_search.clone()),
            ),
            PopupKind::List(PanelKind::Viewers) => {
                // `DggViewerListWidget` leaves "scrollPage" out
                (None, Some(chat.user_search.clone()))
            }
            PopupKind::Settings => (None, Some(chat.settings_search.clone())),
            PopupKind::Search => (
                Some(chat.search_view.clone()),
                Some(chat.search_input.clone()),
            ),
            PopupKind::UserCard => (Some(chat.card_view.clone()), None),
            PopupKind::Thread(id) => (chat.thread_pane(id).map(|pane| pane.view.clone()), None),
            PopupKind::Embeds => (None, Some(chat.embeds_search.clone())),
            PopupKind::Followed => (None, Some(chat.followed.search())),
            PopupKind::FontPicker => (None, Some(chat.dialogs.search_input())),
            PopupKind::Login => (None, Some(chat.login.key_input())),
            PopupKind::ColorPicker
            | PopupKind::Highlight
            | PopupKind::Hotkey
            | PopupKind::FilterCreator
            | PopupKind::Filters
            | PopupKind::Moving
            | PopupKind::Splitting
            | PopupKind::RenameTab
            | PopupKind::ModeQuestion
            | PopupKind::StreamQuality
            | PopupKind::StreamlinkError
            | PopupKind::ChangeChannel => (None, None),
            // handled by the chat window's own keys
            PopupKind::Window(_) => return,
        };
        let emotes = (self.kind == PopupKind::List(PanelKind::Emotes)).then(|| self.chat.clone());
        for hotkey in hotkeys {
            let first = hotkey.arguments.first().map(String::as_str);
            if let (Some(chat), "openTab", Some(tab)) = (&emotes, hotkey.action.as_str(), first) {
                // fails only once the application is going
                let _ = chat.update(cx, |chat, cx| chat.emote_tab_hotkey(tab, cx));
                cx.stop_propagation();
                return;
            }
            if let (PopupKind::Thread(id), "pin") = (self.kind, hotkey.action.as_str()) {
                // fails only once the application is going
                let _ = self.chat.update(cx, |chat, cx| chat.pin_thread(id, cx));
                cx.stop_propagation();
                return;
            }
            if self.kind == PopupKind::UserCard {
                let action = hotkey.action.as_str();
                let argument = first.unwrap_or_default();
                let known = matches!(action, "pin" | "execModeratorAction");
                // fails only once the application is going
                let _ = self.chat.update(cx, |chat, cx| match action {
                    "pin" => chat.pin_card(cx),
                    "execModeratorAction" => chat.card_moderation_hotkey(argument, cx),
                    _ => {}
                });
                if known {
                    cx.stop_propagation();
                    return;
                }
            }
            match (hotkey.action.as_str(), &view) {
                ("delete", _) => window.remove_window(),
                ("scrollPage", Some(view)) if matches!(first, Some("up" | "down")) => {
                    view.update(cx, |view, cx| view.scroll_page(first == Some("up"), cx));
                }
                ("search", _) => {
                    let Some(search) = &search else {
                        continue;
                    };
                    let typing = search.read(cx).focus_handle.clone();
                    window.focus(&typing, cx);
                }
                _ => continue,
            }
            cx.stop_propagation();
            return;
        }
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self.kind;
        if let PopupKind::Window(id) = kind {
            let content = self
                .chat
                .upgrade()
                .and_then(|chat| chat.update(cx, |chat, cx| chat.popup_window(id, window, cx)));
            return div().id("popup-root").size_full().children(content);
        }
        let body = self.chat.upgrade().map(|chat| {
            chat.update(cx, |chat, cx| {
                chat.show_dialog_values(kind, false, window, cx);
                if kind == PopupKind::Settings {
                    let typing = &chat.zoom_input.read(cx).focus_handle;
                    chat.zoom_focused = typing.is_focused(window);
                }
                if kind == PopupKind::UserCard {
                    // frees the pictures of cards that were left
                    chat.card_images.borrow_mut().sweep(window);
                    if chat.card_avatar_animated() {
                        window.request_animation_frame();
                    }
                }
                let title = match kind {
                    PopupKind::UserCard => chat.user_card.as_ref().map(|card| card.title()),
                    _ => chat.list_title(kind),
                };
                let changes = matches!(kind, PopupKind::UserCard | PopupKind::List(_));
                if changes && title != self.title {
                    window.set_window_title(title.as_deref().unwrap_or_default());
                    self.title = title;
                }
                chat.popup_body(kind, window, cx)
            })
        });
        div()
            .id("popup-root")
            .size_full()
            .tab_group()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .children(body)
    }
}

/// Closes `window` from its own drawing. GPUI still needs it until the frame is done, and logs an
/// error if it is gone.
pub(super) fn close_after_frame(window: &Window, cx: &App) {
    let closing = window.spawn(cx, async move |cx| {
        // fails if it was closed in the meantime
        let _ = cx.update(|window, _| window.remove_window());
    });
    closing.detach();
}

/// The root of popup chat window `id`.
pub(super) fn window_popup(
    id: u64,
    chat: &gpui::Entity<ChatWindow>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<Popup> {
    let closing = chat.downgrade();
    window.on_window_should_close(cx, move |window, cx| {
        let size = window.window_bounds().get_bounds().size;
        // fails only once the application is going
        let _ = closing.update(cx, |chat, cx| chat.popup_closed(id, size, cx));
        true
    });
    let focus = cx.focus_handle();
    cx.new(|cx| {
        cx.observe(chat, |_, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, move |popup: &mut Popup, window, cx| {
            if window.is_window_active() {
                let _ = popup.chat.update(cx, |chat, _| {
                    chat.enter(id);
                    chat.leave_thread();
                });
            } else {
                let _ = popup.chat.update(cx, |chat, cx| {
                    chat.mark_last_read(id, cx);
                    chat.in_window(id, |chat| chat.close_menus_later(cx));
                });
            }
        })
        .detach();
        cx.observe_window_bounds(window, move |popup: &mut Popup, window, cx| {
            let _ = popup.chat.update(cx, |chat, cx| {
                chat.in_window(id, |chat| chat.placement_changed(window, cx));
            });
        })
        .detach();
        Popup {
            chat: chat.downgrade(),
            kind: PopupKind::Window(id),
            focus,
            title: None,
        }
    })
}

impl ChatWindow {
    /// What a popup shows, in the theme's colours and fonts.
    fn popup_body(&mut self, kind: PopupKind, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let body = div()
            .size_full()
            .overflow_hidden()
            .bg(self.color("splits.background"))
            .text_color(self.color("messages.textColors.regular"))
            .font_family(crate::fonts::drawing_family(&self.appearance.fonts.family))
            .text_size(px(14.0 * self.appearance.scale))
            .line_height(px(18.0 * self.appearance.scale));
        match kind {
            PopupKind::List(PanelKind::Emotes) => body.child(self.emote_body(cx)),
            PopupKind::List(PanelKind::Viewers) => body.child(self.user_body(cx)),
            PopupKind::Settings => {
                self.unscaled.set(true);
                let settings = self.settings_body(cx);
                self.unscaled.set(false);
                // QWidget controls keep the UI font when the chat font changes.
                body.font_family(crate::fonts::control_family())
                    .text_size(px(14.0))
                    .line_height(px(
                        if cfg!(any(target_os = "linux", target_os = "freebsd")) {
                            17.0
                        } else {
                            18.0
                        },
                    ))
                    .child(settings)
            }
            PopupKind::Search => body.child(self.search_body(cx)),
            PopupKind::UserCard => body.child(self.user_card_body(cx)),
            PopupKind::Thread(id) => body.child(self.thread_body(id, window, cx)),
            PopupKind::Embeds => body.child(self.embeds_body(window, cx)),
            PopupKind::Followed => body.child(self.followed_body(window, cx)),
            PopupKind::Filters => body.child(self.filters_body(cx)),
            PopupKind::FontPicker
            | PopupKind::ColorPicker
            | PopupKind::Login
            | PopupKind::Highlight
            | PopupKind::Hotkey
            | PopupKind::FilterCreator
            | PopupKind::RenameTab
            | PopupKind::ModeQuestion
            | PopupKind::StreamQuality
            | PopupKind::StreamlinkError
            | PopupKind::ChangeChannel => {
                self.unscaled.set(true);
                let dialog = match kind {
                    PopupKind::FontPicker => self.font_dialog_body(cx),
                    PopupKind::StreamQuality => self.quality_body(cx),
                    PopupKind::StreamlinkError => self.streamlink_error_body(),
                    PopupKind::Login => self.login_body(cx),
                    PopupKind::Highlight => self.highlight_body(cx),
                    PopupKind::Hotkey => self.hotkey_body(cx),
                    PopupKind::FilterCreator => self.filter_creator_body(cx),
                    PopupKind::RenameTab => self.rename_body(cx),
                    PopupKind::ModeQuestion => self.mode_question_body(cx),
                    PopupKind::ChangeChannel => self.change_channel_body(window, cx),
                    _ => self.color_dialog_body(cx),
                };
                self.unscaled.set(false);
                body.font_family(crate::fonts::control_family())
                    .text_size(px(14.0))
                    .line_height(px(18.0))
                    .child(dialog)
            }
            PopupKind::Moving => {
                body.child(self.how_to("Hold <Ctrl+Alt> to move splits.", "examples/moving.gif"))
            }
            PopupKind::Splitting => body.child(self.how_to(
                "Hold <Ctrl+Alt> to add new splits.",
                "examples/splitting.gif",
            )),
            // drawn by `popup_window`
            PopupKind::Window(_) => body,
        }
    }

    /// A hint with the animation of it being done (`showTutorialVideo`).
    fn how_to(&self, text: &'static str, video: &'static str) -> Div {
        div()
            .p(self.scaled(10.0))
            .flex()
            .flex_col()
            .gap(self.scaled(10.0))
            .child(text)
            .child("Example:")
            // the id keeps the frame between paints, so that it plays
            .child(img(video).id(video).w(px(445.0)).h(px(341.0)))
    }

    /// Opens the window of `kind`, or brings it to the front if it is open.
    pub(super) fn open_popup(&mut self, kind: PopupKind, cx: &mut Context<Self>) {
        if kind == PopupKind::Search {
            self.search_sources = if self.search_everywhere {
                self.split_views()
            } else {
                let pane = self.pane(self.selected_split());
                pane.map(|pane| pane.view.clone()).into_iter().collect()
            };
        }
        // the window in use can't be asked where it is while it handles the click
        let from = self.current;
        let this = cx.entity();
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                this.in_window(from, |this| this.open_now(kind, cx));
            });
        });
    }

    fn open_now(&mut self, kind: PopupKind, cx: &mut Context<Self>) {
        if let Some(index) = self.popups.iter().position(|(open, _)| *open == kind) {
            let Some(handle) = self.popups[index].1 else {
                // Still opening.
                return;
            };
            if kind == PopupKind::UserCard {
                // Each card opens at the pointer, and GPUI can't move a window. Fails if the
                // user closed it.
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                self.popups.remove(index);
                self.open_now(kind, cx);
                return;
            }
            let emotes = kind == PopupKind::List(PanelKind::Emotes);
            let title = emotes.then(|| self.list_title(kind)).flatten();
            let raised = handle.update(cx, |_, window, _| {
                if let Some(title) = title {
                    window.set_window_title(&title);
                }
                window.activate_window();
            });
            if raised.is_ok() {
                if kind == PopupKind::Search {
                    self.fill_search(cx);
                }
                return;
            }
            // The user closed it.
            self.popups.remove(index);
        }
        self.popups.push((kind, None));
        let search = match kind {
            PopupKind::List(PanelKind::Emotes) => Some(self.emote_search.clone()),
            PopupKind::List(PanelKind::Viewers) => Some(self.user_search.clone()),
            PopupKind::Settings => {
                self.load_tables();
                self.start_with_windows = crate::autostart::is_on();
                self.before = Some(self.snapshot());
                self.dropdown = None;
                self.cell = None;
                Some(self.settings_search.clone())
            }
            PopupKind::Search => {
                self.search_query.clear();
                self.fill_search(cx);
                Some(self.search_input.clone())
            }
            PopupKind::UserCard => {
                // a new window is not pinned
                self.card_pinned = false;
                None
            }
            PopupKind::Embeds => {
                self.embed_menu = None;
                self.embeds_query.clear();
                self.embeds_view.opened();
                self.load_thumbnails();
                Some(self.embeds_search.clone())
            }
            PopupKind::Followed => {
                self.followed_opened(cx);
                Some(self.followed.search())
            }
            PopupKind::StreamQuality => {
                self.dropdown = None;
                None
            }
            PopupKind::FontPicker => Some(self.dialogs.search_input()),
            PopupKind::Login => {
                self.login.open();
                Some(self.login.key_input())
            }
            // Qt opens this dialog without placing its focus ring on Name.
            PopupKind::Highlight => None,
            PopupKind::Hotkey => Some(self.hotkey_editor.name_input()),
            PopupKind::FilterCreator => Some(self.filter_creator.title_input()),
            PopupKind::RenameTab => Some(self.rename.input()),
            PopupKind::ModeQuestion => Some(self.mode_question.input()),
            PopupKind::ChangeChannel => self.channel_dialog.typed_in(),
            PopupKind::ColorPicker
            | PopupKind::StreamlinkError
            | PopupKind::Filters
            | PopupKind::Moving
            | PopupKind::Splitting
            | PopupKind::Thread(_)
            | PopupKind::Window(_) => None,
        };
        // filled once there is a window; noted first, so that filling them changes nothing
        let texts = match kind {
            PopupKind::Settings => {
                self.zoom_text = super::settings::zoom_label(self.appearance.scale);
                let mut texts = self.timeout_texts();
                texts.push((self.zoom_input.clone(), self.zoom_text.clone()));
                texts
            }
            PopupKind::Highlight => self.highlight_texts(cx),
            PopupKind::Hotkey => self.hotkey_texts(),
            PopupKind::FilterCreator => self.filter_texts(),
            PopupKind::RenameTab => self.rename_texts(),
            PopupKind::ModeQuestion => self.mode_question.texts(),
            PopupKind::ChangeChannel => self.channel_dialog.texts(),
            _ => Vec::new(),
        };
        let thread = match kind {
            PopupKind::Thread(id) => self.thread_window(id),
            _ => None,
        };
        let (mut width, mut height) = kind.size();
        let title: SharedString = match kind {
            PopupKind::Highlight => self.highlight_editor.title(),
            PopupKind::Hotkey => self.hotkey_title().into(),
            PopupKind::ChangeChannel => self.channel_dialog.title().into(),
            PopupKind::Window(_) => super::window_title().into(),
            _ => match (&thread, self.list_title(kind)) {
                (Some((title, ..)), _) => title.clone().into(),
                (None, Some(title)) => title.into(),
                (None, None) => kind.title().into(),
            },
        };
        // As in C++, a card that closes by itself has no title bar.
        let thread_closes = thread.as_ref().is_some_and(|(_, closes, _)| *closes);
        if thread_closes {
            // its margins are 14 px wider
            (width, height) = (width + 28.0, height + 28.0);
        }
        let frameless = thread_closes || kind == PopupKind::UserCard && self.card_auto_closes();
        // these grow with the zoom
        let zoom = match kind {
            PopupKind::List(PanelKind::Emotes) | PopupKind::Embeds | PopupKind::Followed => {
                self.appearance.scale
            }
            _ => 1.0,
        };
        if kind == PopupKind::Filters {
            // as high as its rows need, as a `QDialog` sizes itself
            let more = self.rules.filters().len().saturating_sub(1);
            height += 25.0 * f32::from(u8::try_from(more.min(10)).unwrap_or(10));
        }
        let size = size(px((width * zoom).trunc()), px((height * zoom).trunc()));
        let parent = self.dialog_parent(kind, cx);
        let emotes = kind == PopupKind::List(PanelKind::Emotes);
        // a dialog belongs to the window it was asked for in
        let from = if kind.over_main() { MAIN } else { self.current };
        let (around, owner) = parent.map_or_else(
            || self.window_of(from, cx),
            |(bounds, window)| (Some(bounds), window),
        );
        let pointer = super::geometry::pointer(cx);
        let bounds = match kind {
            PopupKind::List(PanelKind::Viewers) => {
                let corner = around.unwrap_or_default().origin;
                let bounds = self.user_list_bounds(corner, cx);
                moved_into_display(bounds, pointer, pointer, cx)
            }
            PopupKind::Thread(_) => {
                let corner = thread.map_or_else(Point::default, |(_, _, corner)| corner);
                moved_into_display(Bounds::new(corner, size), pointer, pointer, cx)
            }
            PopupKind::UserCard if pointer.is_some() => {
                let typed = self.user_card.as_ref().is_some_and(|card| card.typed);
                let offset = if typed {
                    Point::default()
                } else {
                    point(size.width / 3.0, size.height / 5.0)
                };
                let corner = pointer.unwrap_or_default() - offset;
                moved_into_display(Bounds::new(corner, size), pointer, pointer, cx)
            }
            // Qt centres a window on the one it belongs to.
            _ => match around {
                Some(around) => {
                    let bounds = Bounds::centered_at(around.center(), size);
                    // kept on the display of that window, wherever the pointer is
                    moved_into_display(bounds, Some(around.center()), None, cx)
                }
                None => super::geometry::centered_at_pointer(size, cx),
            },
        };
        let mut corner_of = match kind {
            PopupKind::List(PanelKind::Viewers) | PopupKind::Thread(_) | PopupKind::UserCard => {
                Corner::Frame
            }
            _ => Corner::Content,
        };
        let mut bounds = bounds;
        // the windows that are centred, rather than put at a place or the pointer
        let centred = !matches!(
            kind,
            PopupKind::List(PanelKind::Viewers) | PopupKind::Thread(_) | PopupKind::UserCard
        );
        if centred && !frameless {
            bounds.origin.y -= px(FRAME_SHIFT);
            // `QDialog::adjustPosition` leaves room for a frame it has not seen yet
            if cfg!(windows)
                && matches!(
                    kind,
                    PopupKind::Filters | PopupKind::RenameTab | PopupKind::FilterCreator
                )
            {
                bounds.origin -= point(px(10.0), px(10.0));
            }
        }
        // `Split::showViewerList` gives the corner of the frame, and GPUI on Windows takes the
        // corner of what is inside it.
        if cfg!(windows) && kind == PopupKind::List(PanelKind::Viewers) {
            bounds.origin.y += px(TITLE_HEIGHT - FRAME_SHIFT);
        }
        // Qt keeps the title bar of a new window on the display.
        if !frameless && !cfg!(target_os = "macos") {
            let top = super::geometry::top_of_display(bounds, cx);
            if bounds.origin.y - top < px(TITLE_HEIGHT - FRAME_SHIFT) {
                if cfg!(windows) {
                    // GPUI places what is inside the frame
                    bounds.origin.y = top + px(TITLE_HEIGHT - FRAME_SHIFT);
                } else {
                    bounds.origin.y = bounds.origin.y.max(top);
                    corner_of = Corner::Frame;
                }
            }
        }
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title),
                appears_transparent: frameless,
                ..Default::default()
            }),
            window_decorations: frameless.then_some(WindowDecorations::Client),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: super::geometry::display_of(bounds, cx),
            app_id: Some("com.chatterino.chatterino".to_owned()),
            // On Windows the window is shown once the main window owns it, and like a dialog
            // of the C++ it can't be minimized by itself.
            show: !cfg!(windows),
            // the C++ highlight editor and colour picker have all three buttons
            is_minimizable: !cfg!(windows)
                || matches!(kind, PopupKind::Highlight | PopupKind::ColorPicker),
            ..Default::default()
        };
        // stays above it, wherever the user clicks
        let owner = owner.or(self.native_window);
        let chat = cx.entity();
        let on_top = self.appearance.always_on_top;
        let (handle_found, native) = oneshot::channel();
        let opened = cx.open_window(options, move |window: &mut Window, cx: &mut App| {
            // the receiver waits below
            let _ = handle_found.send(owned::owner_handle(window));
            owned::place(window, bounds.origin, corner_of);
            // Otherwise it would open behind the chat.
            if on_top {
                topmost::set_on_top(window, true, cx);
            }
            let focus = cx.focus_handle();
            // A new window starts with an empty search.
            if let Some(search) = &search {
                search.update(cx, |input, cx| input.reset(window, cx));
                if kind == PopupKind::Settings {
                    chat.update(cx, |chat, cx| chat.fill_wanted_settings(window, cx));
                }
            }
            for (input, text) in &texts {
                input.update(cx, |input, cx| input.set_text(text, window, cx));
                if matches!(
                    kind,
                    PopupKind::RenameTab | PopupKind::ChangeChannel | PopupKind::ModeQuestion
                ) {
                    input.update(cx, |input, cx| input.select_everything(window, cx));
                }
            }
            // Without a search box the window itself takes the keys, so that Escape works. So
            // it does for the settings and "Pick Font", whose search waits for a click, as in C++.
            let waits = matches!(
                kind,
                PopupKind::Settings | PopupKind::Login | PopupKind::FontPicker
            );
            let typed_in = search.as_ref().filter(|_| !waits);
            let typing = typed_in.map_or_else(
                || focus.clone(),
                |search| search.read(cx).focus_handle.clone(),
            );
            window.focus(&typing, cx);
            cx.new(|cx| {
                cx.observe(&chat, |_, _, cx| cx.notify()).detach();
                cx.observe_window_activation(window, move |popup: &mut Popup, window, cx| {
                    if !window.is_window_active() {
                        // fails only once the application is going
                        let _ = popup
                            .chat
                            .update(cx, |chat, cx| chat.close_popup_menus(kind, cx));
                    }
                })
                .detach();
                if kind == PopupKind::UserCard {
                    let mut was_active = window.is_window_active();
                    cx.observe_window_activation(window, move |popup: &mut Popup, window, cx| {
                        if window.is_window_active() {
                            was_active = true;
                        } else if was_active
                            && popup
                                .chat
                                .upgrade()
                                .is_some_and(|chat| chat.read(cx).card_closes_on_blur())
                        {
                            window.remove_window();
                        }
                    })
                    .detach();
                }
                if let PopupKind::Thread(id) = kind {
                    let mut was_active = window.is_window_active();
                    cx.observe_window_activation(window, move |popup: &mut Popup, window, cx| {
                        if window.is_window_active() {
                            was_active = true;
                            return;
                        }
                        let chat = popup.chat.upgrade();
                        if was_active
                            && chat.is_some_and(|chat| chat.read(cx).thread_closes_on_blur(id))
                        {
                            window.remove_window();
                        }
                    })
                    .detach();
                    cx.on_release(move |popup: &mut Popup, cx| {
                        // fails only once the application is going
                        let _ = popup.chat.update(cx, |chat, _| chat.thread_closed(id));
                    })
                    .detach();
                }
                if emotes {
                    cx.observe_window_bounds(window, |popup: &mut Popup, window, cx| {
                        // fails only once the application is going
                        let _ = popup
                            .chat
                            .update(cx, |chat, cx| chat.emote_popup_moved(window, cx));
                    })
                    .detach();
                }
                if kind == PopupKind::Highlight {
                    cx.on_release(|popup: &mut Popup, cx| {
                        // fails only once the application is going
                        let _ = popup
                            .chat
                            .update(cx, |chat, cx| chat.highlight_released(cx));
                    })
                    .detach();
                }
                if kind == PopupKind::FontPicker {
                    cx.on_release(|popup: &mut Popup, cx| {
                        // fails only once the application is going
                        let _ = popup
                            .chat
                            .update(cx, |chat, cx| chat.font_dialog_released(cx));
                    })
                    .detach();
                }
                if kind == PopupKind::Login {
                    // neither the key nor a late answer outlives the window
                    cx.on_release(move |popup: &mut Popup, cx| {
                        let _ = popup.chat.update(cx, |chat, cx| {
                            for secret in chat.login.secrets() {
                                secret.update(cx, |secret, _| secret.wipe());
                            }
                            chat.login.forget();
                        });
                    })
                    .detach();
                }
                Popup {
                    chat: chat.downgrade(),
                    kind,
                    focus,
                    title: None,
                }
            })
        });
        cx.spawn(async move |this, cx| {
            let handle: Option<WindowHandle<Popup>> = match opened.await {
                Ok(handle) => Some(handle),
                Err(error) => {
                    tracing::error!(%error, "could not open a window");
                    None
                }
            };
            if let Some(handle) = &handle {
                if let (Ok(Some(window)), Some(owner)) = (native.await, owner) {
                    owned::give_to(window, owner);
                    // the C++ dialogs and its search window have a close button only
                    if matches!(
                        kind,
                        PopupKind::Settings
                            | PopupKind::FontPicker
                            | PopupKind::Login
                            | PopupKind::Search
                            | PopupKind::Filters
                            | PopupKind::Hotkey
                            | PopupKind::FilterCreator
                            | PopupKind::RenameTab
                            | PopupKind::ModeQuestion
                            | PopupKind::StreamQuality
                            | PopupKind::StreamlinkError
                    ) {
                        owned::close_button_only(window);
                    }
                }
                if cfg!(windows) {
                    // shows it; fails if it is gone already
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        // Windows drops the size a card was fitted to before it was shown
                        if kind == PopupKind::UserCard {
                            let width = px(PopupKind::UserCard.size().0);
                            let this = this.upgrade();
                            let height = this.and_then(|this| this.read(cx).card_height());
                            if let Some(height) = height {
                                window.resize(gpui::size(width, height));
                            }
                        }
                    });
                }
            }
            // Fails only while shutting down.
            let _ = this.update(cx, |this: &mut Self, _| {
                this.popups.retain(|(open, _)| *open != kind);
                if let Some(handle) = handle {
                    this.popups.push((kind, Some(handle)));
                }
            });
        })
        .detach();
    }

    /// Closes the menus in the window of `kind`, which lost the keyboard.
    fn close_popup_menus(&mut self, kind: PopupKind, cx: &mut Context<Self>) {
        let view = match kind {
            PopupKind::List(PanelKind::Emotes) => &self.emote_view,
            PopupKind::Search => &self.search_view,
            PopupKind::UserCard => &self.card_view,
            PopupKind::Embeds => {
                self.close_embed_menu(cx);
                return;
            }
            PopupKind::Followed => {
                self.close_followed_menu(cx);
                return;
            }
            PopupKind::Highlight => {
                self.close_highlight_menu(cx);
                return;
            }
            _ => return,
        };
        view.update(cx, |view, cx| view.close_menu(cx));
        if kind == PopupKind::UserCard {
            self.close_card_menu(cx);
        }
    }

    /// The open window a dialog belongs to, as the parent of a `QDialog`: it opens in the
    /// middle of it and stays above it. `None` for what belongs to the main window.
    fn dialog_parent(
        &self,
        kind: PopupKind,
        cx: &mut Context<Self>,
    ) -> Option<(Bounds<Pixels>, Option<isize>)> {
        kind.parents().iter().find_map(|parent| {
            let (_, handle) = self.popups.iter().find(|(open, _)| open == parent)?;
            // fails if it was closed
            (*handle)?
                .update(cx, |_, window, _| {
                    (window.bounds(), owned::owner_handle(window))
                })
                .ok()
        })
    }

    /// Whether the window of `kind` is there.
    pub(super) fn popup_open(&self, kind: PopupKind, cx: &mut Context<Self>) -> bool {
        self.popups.iter().any(|(open, handle)| {
            *open == kind && handle.is_none_or(|handle| handle.update(cx, |_, _, _| ()).is_ok())
        })
    }

    /// Closes the window of `kind`, if it is open.
    pub(super) fn close_popup(&mut self, kind: PopupKind, cx: &mut Context<Self>) {
        for (open, handle) in &self.popups {
            if let Some(handle) = handle.filter(|_| *open == kind) {
                // fails if the user closed it already
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }
    }

    /// Closes the lists, which belong to the connection that is being dropped.
    pub(super) fn close_lists(&mut self, cx: &mut Context<Self>) {
        self.popups.retain(|(kind, handle)| {
            let list = matches!(kind, PopupKind::List(_));
            if let Some(handle) = handle.filter(|_| list) {
                // Fails if the user closed it already.
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            // One still opening stays: it shows the next list asked for.
            !list || handle.is_none()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogs_belong_to_the_window_they_were_opened_from() {
        for kind in [
            PopupKind::FontPicker,
            PopupKind::ColorPicker,
            PopupKind::Login,
            PopupKind::Highlight,
            PopupKind::Hotkey,
            PopupKind::FilterCreator,
        ] {
            assert!(!kind.parents().is_empty(), "{kind:?}");
            assert_eq!(
                kind.parents().last(),
                Some(&PopupKind::Settings),
                "{kind:?}"
            );
        }
        assert_eq!(PopupKind::ColorPicker.parents()[0], PopupKind::Highlight);
        assert!(PopupKind::Settings.parents().is_empty());
        assert!(PopupKind::UserCard.parents().is_empty());
    }
}
