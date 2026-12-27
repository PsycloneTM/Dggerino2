// SPDX-License-Identifier: MIT
//! The emote list, the viewer list, the user card and the settings, each in a window of its own.
//!
//! What they show belongs to the [`ChatWindow`]; a [`Popup`] only draws it, so theme, zoom and
//! new rows reach it without being copied. Escape closes a popup.

use app_core::notebook::TabId;
use chat_rules::hotkeys::HotkeyCategory;
use dgg::{DggLiveEmbed, links::platform_name, site::bigscreen_url};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, FocusHandle, KeyDownEvent, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowDecorations, WindowHandle, WindowOptions, div, px, size,
};
use tokio::sync::oneshot;

use super::{ChatWindow, PanelKind, hotkeys, tabs};
use crate::{owned, topmost};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PopupKind {
    List(PanelKind),
    Settings,
    Search,
    UserCard,
    Embeds,
    /// A tab detached from the main notebook into its own native window.
    Tab(TabId),
}

impl PopupKind {
    fn title(self) -> &'static str {
        match self {
            Self::List(PanelKind::Emotes) => "Emotes in #destiny.gg",
            Self::List(PanelKind::Viewers) => "Chatter List - destiny.gg",
            Self::Settings => "Dggerino Settings",
            Self::Search => "Search destiny.gg",
            Self::UserCard => "destiny.gg Usercard",
            Self::Embeds => "DGG Embeds",
            Self::Tab(_) => "Dggerino Tab",
        }
    }

    fn size(self) -> (f32, f32) {
        match self {
            Self::List(PanelKind::Emotes) => (360.0, 500.0),
            Self::List(PanelKind::Viewers) => (300.0, 700.0),
            Self::Settings => (915.0, 600.0),
            Self::Search => (500.0, 600.0),
            Self::UserCard => (420.0, 530.0),
            Self::Embeds => (560.0, 640.0),
            Self::Tab(_) => (760.0, 560.0),
        }
    }
}

pub(super) struct Popup {
    chat: WeakEntity<ChatWindow>,
    kind: PopupKind,
    focus: FocusHandle,
    focused_tab: bool,
}

/// A compact, readable description of one item in the DGG embeds window.
fn embed_row_label(embed: &DggLiveEmbed) -> String {
    let name = if embed.display_name.trim().is_empty() {
        embed.id.as_str()
    } else {
        embed.display_name.as_str()
    };
    let title = if embed.title.trim().is_empty() {
        String::new()
    } else {
        format!(" — {}", embed.title.trim())
    };
    let live = if embed.live { " · LIVE" } else { "" };
    let viewers = embed
        .viewers
        .map_or_else(String::new, |count| format!(" · {count} platform viewers"));
    format!(
        "{name}{title} · {} · {} watching on DGG{live}{viewers}",
        platform_name(&embed.platform),
        embed.count,
    )
}

impl Popup {
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.upgrade() else {
            return;
        };
        // Escape closes the open menu before the card.
        if self.kind == PopupKind::UserCard
            && event.keystroke.key == "escape"
            && chat.update(cx, |chat, cx| chat.close_card_menu(cx))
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
                (Some(chat.user_view.clone()), Some(chat.user_search.clone()))
            }
            PopupKind::Settings => (None, Some(chat.settings_search.clone())),
            PopupKind::Search => (
                Some(chat.search_view.clone()),
                Some(chat.search_input.clone()),
            ),
            PopupKind::UserCard => (Some(chat.card_view.clone()), None),
            PopupKind::Embeds => (None, None),
            PopupKind::Tab(tab) => {
                let index = chat.selected_split_for_tab(tab);
                chat.pane_in_tab(tab, index).map_or((None, None), |pane| {
                    (Some(pane.view.clone()), Some(pane.input.clone()))
                })
            }
        };
        for hotkey in hotkeys {
            let first = hotkey.arguments.first().map(String::as_str);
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
        let initialize_tab = matches!(kind, PopupKind::Tab(_)) && !self.focused_tab;
        let mut tab_focus = None;
        let body = self.chat.upgrade().map(|chat| {
            chat.update(cx, |chat, cx| {
                if let PopupKind::Tab(tab) = kind {
                    let active = chat.sync_tab_panes(tab, window, cx);
                    if initialize_tab
                        && let Some((_, input)) = active
                    {
                        // Keep the main window's active pane independent. The popup's input
                        // activates its own pane when it receives input or a button click.
                        tab_focus = Some(input.read(cx).focus_handle.clone());
                    }
                }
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
                chat.popup_body(kind, window, cx)
            })
        });
        if let Some(focus) = tab_focus {
            window.focus(&focus, cx);
        }
        if initialize_tab {
            self.focused_tab = true;
        }
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .children(body)
    }
}

impl ChatWindow {
    /// Whether a tab currently lives in its own native window.
    pub(super) fn is_popped_tab(&self, tab: TabId) -> bool {
        self.popups
            .iter()
            .any(|(kind, _)| *kind == PopupKind::Tab(tab))
    }

    /// Detaches a tab into its own window. The tab remains in the notebook so its split tree,
    /// panes, history and message state stay shared with the main chat window.
    pub(super) fn popup_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.contains(tab) {
            return;
        }
        self.open_popup(PopupKind::Tab(tab), cx);
        if !self.is_popped_tab(tab) {
            return;
        }
        if self.tabs.selected() == Some(tab) {
            let next = self
                .tabs
                .tabs()
                .iter()
                .map(|item| item.id)
                .find(|&id| id != tab && !self.is_popped_tab(id));
            if let Some(next) = next {
                self.tabs.select(next);
            } else {
                let empty = self.tabs.add(tabs::empty_tab());
                self.tabs.select(empty);
            }
            self.sync_panes(window, cx);
        }
        self.save_layout();
        cx.notify();
    }

    /// Returns a detached tab to the main tab strip when its popup window closes.
    pub(super) fn reattach_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.popups
            .retain(|(kind, _)| *kind != PopupKind::Tab(tab));
        if self.tabs.contains(tab) {
            self.tabs.select(tab);
        }
        self.save_layout();
        cx.notify();
    }

    /// The live embeds reported by destiny.gg. Selecting an item opens the site's bigscreen
    /// player, which is the website's canonical destination for an embed.
    fn embeds_body(&self, cx: &mut Context<Self>) -> Div {
        let rows = self
            .embeds
            .iter()
            .enumerate()
            .map(|(index, embed)| {
                let url = bigscreen_url(&embed.platform, &embed.id);
                self.account_row(
                    format!("dgg-embed-{index}").into(),
                    embed_row_label(embed),
                    false,
                )
                .on_click(cx.listener(move |_, _: &gpui::ClickEvent, _, cx| {
                    cx.open_url(url.as_str());
                }))
            })
            .collect::<Vec<_>>();
        let count = self.embeds.len();
        let content = if rows.is_empty() {
            div()
                .p(self.scaled(12.0))
                .text_color(self.color("messages.textColors.system"))
                .child("No active embeds.")
        } else {
            div().flex().flex_col().gap(self.scaled(3.0)).children(rows)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(self.scaled(10.0))
                    .py(self.scaled(8.0))
                    .border_b_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .child(format!("Active embeds ({count})")),
            )
            .child(
                div()
                    .id("dgg-embeds-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }

    /// What a popup shows, in the theme's colours and fonts.
    fn popup_body(&mut self, kind: PopupKind, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let body = div()
            .size_full()
            .overflow_hidden()
            .bg(self.color("splits.background"))
            .text_color(self.color("messages.textColors.regular"))
            .font_family(self.appearance.fonts.family.clone())
            .text_size(px(14.0 * self.appearance.scale))
            .line_height(px(18.0 * self.appearance.scale));
        match kind {
            PopupKind::List(PanelKind::Emotes) => body.child(self.emote_body(cx)),
            PopupKind::List(PanelKind::Viewers) => body.child(self.user_body()),
            PopupKind::Settings => {
                self.unscaled.set(true);
                let settings = self.settings_body(cx);
                self.unscaled.set(false);
                body.text_size(px(14.0))
                    .line_height(px(18.0))
                    .child(settings)
            }
            PopupKind::Search => body.child(self.search_body()),
            PopupKind::UserCard => body.child(self.user_card_body(cx)),
            PopupKind::Embeds => body.child(self.embeds_body(cx)),
            PopupKind::Tab(tab) => body.child(self.tab_popup_body(tab, window, cx)),
        }
    }

    /// The contents of one detached tab, without a second tab strip.
    fn tab_popup_body(&self, tab: TabId, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let title = self
            .tabs
            .tabs()
            .iter()
            .find(|item| item.id == tab)
            .map(|item| tabs::title(&item.content))
            .unwrap_or_else(|| "Closed tab".to_owned());
        let return_to_main = self
            .account_row("tab-popup-return".into(), "Return to main window".to_owned(), false)
            .on_click(cx.listener(|_, _: &gpui::ClickEvent, window, _| {
                window.remove_window();
            }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(self.scaled(10.0))
                    .py(self.scaled(7.0))
                    .border_b_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .child(title)
                    .child(return_to_main),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.popup_tab_area(tab, cx)),
            )
    }

    /// Opens the window of `kind`, or brings it to the front if it is open.
    pub(super) fn open_popup(&mut self, kind: PopupKind, cx: &mut Context<Self>) {
        if let Some(index) = self.popups.iter().position(|(open, _)| *open == kind) {
            let Some(handle) = self.popups[index].1 else {
                // Still opening.
                return;
            };
            let raised = handle.update(cx, |_, window, _| window.activate_window());
            if raised.is_ok() {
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
            PopupKind::Embeds => None,
            PopupKind::Tab(_) => None,
        };
        // filled once there is a window; noted first, so that filling it changes nothing
        let zoom = (kind == PopupKind::Settings).then(|| {
            self.zoom_text = super::settings::zoom_label(self.appearance.scale);
            (self.zoom_input.clone(), self.zoom_text.clone())
        });
        let (width, height) = kind.size();
        let title = match kind {
            PopupKind::Tab(id) => self
                .tabs
                .tabs()
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| format!("Dggerino — {}", tabs::title(&tab.content)))
                .unwrap_or_else(|| kind.title().to_owned()),
            _ => kind.title().to_owned(),
        };
        // As in C++, a card that closes by itself has no title bar.
        let frameless = kind == PopupKind::UserCard && self.card_auto_closes();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: frameless,
                ..Default::default()
            }),
            window_decorations: frameless.then_some(WindowDecorations::Client),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            app_id: Some("com.chatterino.chatterino".to_owned()),
            // On Windows the window is shown once the main window owns it, and like a dialog
            // of the C++ it can't be minimized by itself.
            show: !cfg!(windows),
            is_minimizable: !cfg!(windows),
            ..Default::default()
        };
        let owner = self.native_window;
        let chat = cx.entity();
        let on_top = self.appearance.always_on_top;
        let (handle_found, native) = oneshot::channel();
        let opened = cx.open_window(options, move |window: &mut Window, cx: &mut App| {
            // the receiver waits below
            let _ = handle_found.send(owned::native_handle(window));
            if let PopupKind::Tab(tab) = kind {
                let closing_chat = chat.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    closing_chat.update(cx, |chat, cx| chat.reattach_tab(tab, cx));
                    true
                });
            }
            // Otherwise it would open behind the chat.
            if on_top {
                topmost::set_on_top(window, true, cx);
            }
            let focus = cx.focus_handle();
            // A new window starts with an empty search.
            if let Some(search) = &search {
                search.update(cx, |input, cx| input.reset(window, cx));
            }
            if let Some((zoom, text)) = zoom {
                zoom.update(cx, |input, cx| input.set_text(&text, window, cx));
            }
            // Without a search box the window itself takes the keys, so that Escape works.
            let typing = search.as_ref().map_or_else(
                || focus.clone(),
                |search| search.read(cx).focus_handle.clone(),
            );
            window.focus(&typing, cx);
            cx.new(|cx| {
                cx.observe(&chat, |_, _, cx| cx.notify()).detach();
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
                Popup {
                    chat: chat.downgrade(),
                    kind,
                    focus,
                    focused_tab: false,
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
                    // the C++ settings dialog has a close button only
                    if kind == PopupKind::Settings {
                        owned::close_button_only(window);
                    }
                }
                if cfg!(windows) {
                    // shows it; fails if it is gone already
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                }
            }
            // Fails only while shutting down. A tab popup may have been closed while its
            // native window was still being created; do not resurrect a stale popup entry.
            let _ = this.update(cx, |this: &mut Self, cx| {
                let still_pending = this.popups.iter().any(|(open, _)| *open == kind);
                if matches!(kind, PopupKind::Tab(_)) && !still_pending {
                    if let Some(handle) = &handle {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    }
                    return;
                }
                this.popups.retain(|(open, _)| *open != kind);
                if let Some(handle) = handle {
                    this.popups.push((kind, Some(handle)));
                } else if let PopupKind::Tab(tab) = kind {
                    this.reattach_tab(tab, cx);
                }
            });
        })
        .detach();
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
    use super::embed_row_label;
    use dgg::DggLiveEmbed;

    #[test]
    fn embed_row_label_shows_name_title_platform_and_viewers() {
        let embed = DggLiveEmbed {
            platform: "kick".to_owned(),
            id: "channel-id".to_owned(),
            count: 42,
            display_name: "Streamer".to_owned(),
            title: "A live title".to_owned(),
            live: true,
            viewers: Some(1200),
            ..DggLiveEmbed::default()
        };
        let label = embed_row_label(&embed);
        assert!(label.contains("Streamer"));
        assert!(label.contains("A live title"));
        assert!(label.contains("Kick"));
        assert!(label.contains("42 watching on DGG"));
        assert!(label.contains("LIVE"));
        assert!(label.contains("1200 platform viewers"));
    }

    #[test]
    fn embed_row_label_falls_back_to_id_when_display_name_is_missing() {
        let embed = DggLiveEmbed {
            platform: "youtube".to_owned(),
            id: "video-id".to_owned(),
            ..DggLiveEmbed::default()
        };
        let label = embed_row_label(&embed);
        assert!(label.contains("video-id"));
        assert!(label.contains("YouTube"));
        assert!(!label.contains("platform viewers"));
    }
}
