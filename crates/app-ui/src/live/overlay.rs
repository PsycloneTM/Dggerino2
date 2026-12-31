// SPDX-License-Identifier: MIT
//! The overlay: a frameless, see-through window above all others with one split's chat,
//! which can let the mouse through to what is under it. Port of `widgets/OverlayWindow.cpp`
//! and `widgets/helper/OverlayInteraction.cpp`.
//!
//! The drop shadow is under the text only, and is not blurred: GPUI has no such effect.

use std::time::Duration;

use app_core::settings::SettingsStore;
use chat_rules::hotkeys::HotkeyCategory;
use gpui::{
    Bounds, EntityId, FocusHandle, KeyDownEvent, MouseMoveEvent, WeakEntity,
    WindowBackgroundAppearance, WindowDecorations, WindowHandle, point,
};

use super::{filters::SplitFilters, panes::Source, twitch::holds, *};
use crate::appearance::{OVERLAY_SCALE, OverlaySettings};
use crate::channel_view::ViewEvent;
use crate::twitch::{Chat, Listening, MessagesChange};

/// `/misc/overlayKnowledgeLevel`: bit 0 is set once an overlay has been opened.
const KNOWLEDGE: &str = "/misc/overlayKnowledgeLevel";
const DEFAULT_SIZE: (f32, f32) = (300.0, 500.0);
/// How long the outline and the close button stay after the pointer last moved.
const INTERACTION: Duration = Duration::from_millis(750);
/// How far in from an edge a drag resizes instead of moving.
const BORDER: f32 = 8.0;

/// An overlay, and what the chat window needs to keep it up to date.
pub(super) struct Overlay {
    pub(super) source: Source,
    /// The Twitch chat, and what tells of its messages.
    twitch: Vec<(Chat, Listening)>,
    pub(super) id: u64,
    /// The view of the split it was opened for.
    pub(super) of: EntityId,
    pub(super) view: Entity<BannerView>,
    pub(super) filter_ids: Vec<String>,
    pub(super) filters: SplitFilters,
    /// Whether the mouse goes through it.
    inert: bool,
    window: Option<WindowHandle<OverlayRoot>>,
    _events: Subscription,
}

impl ChatWindow {
    /// `Split::showOverlayWindow`: opens the selected split's overlay, or brings it forward.
    pub(super) fn popup_overlay(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.split_pane() else {
            return;
        };
        let of = pane.view.entity_id();
        if let Some(open) = self.overlays.iter().find(|overlay| overlay.of == of) {
            if let Some(handle) = open.window {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
            return;
        }
        let filter_ids = pane.filter_ids.clone();
        let source = pane.shown().clone();
        // a combined chat is listened to channel by channel
        let chats: Vec<Chat> = if source.is_multi() {
            source
                .parts
                .iter()
                .filter_map(|part| self.chat_of(part))
                .collect()
        } else {
            pane.twitch_chat().cloned().into_iter().collect()
        };
        let filters = SplitFilters::new(&self.rules, &self.user_of(&source), &filter_ids);

        let style = self.appearance.overlay;
        let view = cx.new(|cx| {
            let mut view = styled_view(&self.appearance, cx);
            view.set_overlay(style);
            view.set_fonts(self.appearance.fonts.clone(), self.appearance.scale);
            view.set_menu_commands(menu_commands(self.rules.clone()));
            view.set_hide(self.hide_settings(), cx);
            let (online, paints) = self.online();
            view.set_online(online, paints);
            view.set_channel_names(source.is_mixed(), cx);
            view
        });
        // listens before the messages are read, so that none is missed
        let listen = |chat: Chat| {
            let twitch = self.twitch.as_ref()?;
            let listening = twitch.listen(view.entity_id(), &chat);
            Some((chat, listening))
        };
        let twitch: Vec<_> = chats.into_iter().filter_map(listen).collect();
        let chat = twitch.first().map(|(chat, _)| chat);
        let kept = self.history_of(&source, chat, &filters);
        view.update(cx, |view, cx| {
            for message in kept {
                view.push(message, cx);
            }
        });
        let events = cx.subscribe(&view, |this, _, event, cx| {
            if let ViewEvent::Zoom(steps) = event {
                this.zoom_overlays(Some(*steps), cx);
            }
        });

        self.last_overlay += 1;
        let id = self.last_overlay;
        self.overlays.push(Overlay {
            id,
            source,
            twitch,
            of,
            view: view.clone(),
            filter_ids,
            filters,
            inert: false,
            window: None,
            _events: events,
        });
        self.update_chat_shown(cx);
        let welcome = self.overlay_welcome();
        let chat = cx.entity();
        // after this update, as the window draws what `ChatWindow` holds
        cx.spawn(async move |this, cx| {
            let opened = cx.update(|cx| {
                // `QCursor::pos`, from the window the overlay was asked for in
                let cursor = cx.active_window().and_then(|active| {
                    active
                        .update(cx, |_, window, _| {
                            window.bounds().origin + window.mouse_position()
                        })
                        .ok()
                });
                let size = gpui::size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1));
                let bounds = match cursor {
                    Some(cursor) => {
                        Bounds::new(cursor - point(size.width / 2.0, size.height / 2.0), size)
                    }
                    None => Bounds::centered(None, size, cx),
                };
                let options = WindowOptions {
                    titlebar: None,
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Transparent,
                    window_decorations: Some(WindowDecorations::Client),
                    app_id: Some("com.chatterino.chatterino".to_owned()),
                    ..Default::default()
                };
                cx.open_window(options, move |window, cx| {
                    window.set_window_title("Chatterino - Overlay");
                    crate::owned::place(window, bounds.origin, crate::owned::Corner::Frame);
                    topmost::set_on_top(window, true, cx);
                    topmost::frame_overlay(window, cx);
                    cx.new(|cx| OverlayRoot::new(&chat, id, view, welcome, window, cx))
                })
            });
            let opened = opened.await;
            let _ = this.update(cx, |this: &mut Self, cx| match opened {
                Ok(handle) => {
                    if let Some(overlay) = this.overlays.iter_mut().find(|o| o.id == id) {
                        overlay.window = Some(handle);
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "could not open the overlay");
                    this.overlay_closed(id, cx);
                }
            });
        })
        .detach();
    }

    /// Something happened in the Twitch chat of the overlay with the view `id`. False if there
    /// is none.
    pub(super) fn overlay_messages(
        &self,
        id: EntityId,
        change: &MessagesChange,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut overlays = self.overlays.iter();
        let Some(overlay) = overlays.find(|overlay| overlay.view.entity_id() == id) else {
            return false;
        };
        let view = &overlay.view;
        match change {
            MessagesChange::Added(message, _) => {
                if overlay.filters.shows(message) && !holds(view, message, cx) {
                    view.update(cx, |view, cx| view.push(message.clone(), cx));
                }
            }
            MessagesChange::Replaced {
                previous,
                replacement,
            } => {
                if overlay.filters.shows(replacement) {
                    view.update(cx, |view, cx| {
                        view.replace(previous, replacement.clone(), cx);
                    });
                }
            }
            MessagesChange::Reloaded => {
                let chat = overlay.twitch.first().map(|(chat, _)| chat);
                let messages = self.history_of(&overlay.source, chat, &overlay.filters);
                view.update(cx, |view, cx| {
                    view.clear_messages(cx);
                    for message in messages {
                        view.push(message, cx);
                    }
                });
            }
            MessagesChange::Cleared if overlay.source.is_multi() => {}
            MessagesChange::Cleared => view.update(cx, |view, cx| view.clear_messages(cx)),
        }
        true
    }

    /// The text for the first overlay ever opened, else `None`
    /// (`OverlayWindow::triggerFirstActivation`).
    fn overlay_welcome(&mut self) -> Option<String> {
        let file = self.settings_file.as_ref()?;
        let level = SettingsStore::load(file)
            .ok()
            .and_then(|store| store.value(KNOWLEDGE))
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        if level & 1 != 0 {
            return None;
        }
        self.save(KNOWLEDGE, (level | 1).into());
        let resize = "To resize the window, drag on any edge.";
        let toggle = match self.split_keys("toggleOverlayInertia") {
            Some(keys) => format!(
                "To toggle the click-through mode, press {keys} (customizable in the \
                 settings) while any Chatterino window is focused."
            ),
            None => "To toggle the click-through mode, add a hotkey for \"Toggle overlay \
                     click-through\" in the split category to press while any Chatterino \
                     window is focused."
                .to_owned(),
        };
        Some(format!(
            "Hey! It looks like this is the first time you're using the overlay. You can \
             move the overlay by dragging it with your mouse. {resize}\n\nBy default, the \
             overlay is interactive. {toggle}"
        ))
    }

    /// The window of overlay `id` is closing.
    pub(super) fn overlay_closed(&mut self, id: u64, cx: &mut Context<Self>) {
        self.overlays.retain(|overlay| overlay.id != id);
        self.update_chat_shown(cx);
    }

    /// `toggleOverlayInertia` with `this`, `thisOrAll` or `all`, for the selected split.
    pub(super) fn toggle_overlay_inertia(&mut self, which: &str, cx: &mut Context<Self>) -> bool {
        let of = self.split_pane().map(|pane| pane.view.entity_id());
        let this = self
            .overlays
            .iter()
            .find(|overlay| Some(overlay.of) == of)
            .map(|overlay| (overlay.id, !overlay.inert));
        match (which, this) {
            ("this" | "thisOrAll", Some((id, inert))) => self.set_inert(id, inert, cx),
            ("this", None) => {}
            ("thisOrAll" | "all", _) => self.toggle_all_inertia(cx),
            _ => return false,
        }
        true
    }

    /// `WindowManager::toggleAllOverlayInertia`: all let the mouse through, unless they all
    /// already do.
    fn toggle_all_inertia(&mut self, cx: &mut Context<Self>) {
        let inert = self.overlays.iter().any(|overlay| !overlay.inert);
        let ids: Vec<u64> = self.overlays.iter().map(|overlay| overlay.id).collect();
        for id in ids {
            self.set_inert(id, inert, cx);
        }
    }

    fn set_inert(&mut self, id: u64, inert: bool, cx: &mut Context<Self>) {
        let Some(overlay) = self.overlays.iter_mut().find(|overlay| overlay.id == id) else {
            return;
        };
        if overlay.inert == inert {
            return;
        }
        overlay.inert = inert;
        if inert {
            // no one can scroll it back down
            overlay
                .view
                .update(cx, |view, cx| view.scroll_to_end(false, cx));
        }
        if let Some(handle) = overlay.window {
            // later, as this may be running in that window's own update
            cx.defer(move |cx| {
                let _ = handle.update(cx, |root, window, cx| {
                    root.end_interaction(cx);
                    topmost::set_click_through(window, inert, cx);
                });
            });
        }
        cx.notify();
    }

    /// Zooms every overlay by `steps` tenths, or back to the normal size with `None`.
    fn zoom_overlays(&mut self, steps: Option<i8>, cx: &mut Context<Self>) {
        let scale = steps.map_or(1.0, |steps| {
            self.appearance.overlay.scale + 0.1 * f32::from(steps)
        });
        let scale = OverlaySettings::clamp_scale(scale);
        // rounded, so that the saved number stays short
        let scale = (f64::from(scale) * 100.0).round() / 100.0;
        self.set_display_option(OVERLAY_SCALE, scale.into(), cx);
    }

    /// Takes the overlay settings again.
    pub(super) fn style_overlays(&mut self, cx: &mut Context<Self>) {
        let style = self.appearance.overlay;
        let fonts = self.appearance.fonts.clone();
        let scale = self.appearance.scale;
        for overlay in &self.overlays {
            let fonts = fonts.clone();
            overlay.view.update(cx, |view, cx| {
                view.set_overlay(style);
                view.set_fonts(fonts, scale);
                view.relayout(cx);
            });
        }
    }

    /// The overlay's own hotkeys: zoom and click-through.
    fn overlay_key(&mut self, id: u64, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) {
        for hotkey in self.bound(HotkeyCategory::Window, keystroke) {
            if hotkey.action == "zoom" {
                match hotkey.arguments.first().map(String::as_str) {
                    Some("in") => self.zoom_overlays(Some(1), cx),
                    Some("out") => self.zoom_overlays(Some(-1), cx),
                    Some("reset") => self.zoom_overlays(None, cx),
                    _ => {}
                }
                return;
            }
        }
        for hotkey in self.bound(HotkeyCategory::Split, keystroke) {
            if hotkey.action != "toggleOverlayInertia" {
                continue;
            }
            if hotkey.arguments.first().is_some_and(|which| which == "all") {
                self.toggle_all_inertia(cx);
            } else if let Some(overlay) = self.overlays.iter().find(|o| o.id == id) {
                let inert = !overlay.inert;
                self.set_inert(id, inert, cx);
            }
            return;
        }
    }
}

/// What an overlay's window draws.
pub(super) struct OverlayRoot {
    chat: WeakEntity<ChatWindow>,
    id: u64,
    view: Entity<BannerView>,
    focus: FocusHandle,
    /// The message shown over the first overlay ever opened, until OK.
    welcome: Option<String>,
    /// Set while the outline and the close button show; dropping it stops the timer.
    interaction: Option<Task<()>>,
}

impl OverlayRoot {
    fn new(
        chat: &Entity<ChatWindow>,
        id: u64,
        view: Entity<BannerView>,
        welcome: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(chat, |_, _, cx| cx.notify()).detach();
        let closing = chat.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            // fails only once the application is going
            let _ = closing.update(cx, |chat, cx| chat.overlay_closed(id, cx));
            true
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            chat: chat.downgrade(),
            id,
            view,
            focus,
            welcome,
            interaction: None,
        }
    }

    fn start_interaction(&mut self, cx: &mut Context<Self>) {
        let shown = self.interaction.is_some();
        self.interaction = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(INTERACTION).await;
            let _ = this.update(cx, |this, cx| this.end_interaction(cx));
        }));
        if !shown {
            cx.notify();
        }
    }

    fn end_interaction(&mut self, cx: &mut Context<Self>) {
        self.interaction = None;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id;
        let _ = self.chat.update(cx, |chat, cx| chat.overlay_closed(id, cx));
        window.remove_window();
    }

    /// The first overlay's message. Drawn here: a system prompt cut it off at this width.
    fn welcome_box(text: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("overlay-welcome")
            .absolute()
            .inset_0()
            .occlude()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .bg(gpui::rgba(0x2020_20f2))
            .text_color(gpui::white())
            .text_size(px(13.0))
            .line_height(px(18.0))
            .child("Chatterino - Overlay")
            .children(text.split("\n\n").map(|part| div().child(part.to_owned())))
            .child(
                div()
                    .id("overlay-welcome-ok")
                    .flex()
                    .flex_none()
                    .justify_center()
                    .py(px(4.0))
                    .border_1()
                    .border_color(gpui::rgba(0xffff_ff60))
                    .cursor_pointer()
                    .hover(|ok| ok.bg(gpui::rgba(0xffff_ff20)))
                    .child("OK")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.welcome = None;
                        cx.notify();
                    })),
            )
    }

    /// The layer over the chat that moves and resizes the window.
    fn handle(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let layer = div()
            .id("overlay-move")
            .absolute()
            .block_mouse_except_scroll()
            .cursor_move()
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                this.start_interaction(cx);
            }));
        // Windows moves it by itself, and much more smoothly. The margin leaves the edges to
        // the frame, which resizes.
        #[cfg(windows)]
        let layer = layer
            .top_0()
            .left(px(BORDER))
            .right(px(BORDER))
            .bottom(px(BORDER))
            .window_control_area(gpui::WindowControlArea::Drag);
        #[cfg(not(windows))]
        let layer = layer.inset_0().on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, event: &gpui::MouseDownEvent, window, _| {
                let size = window.viewport_size();
                let at = event.position;
                match edge_at(
                    (f32::from(at.x), f32::from(at.y)),
                    (f32::from(size.width), f32::from(size.height)),
                ) {
                    Some(edge) => window.start_window_resize(edge),
                    None => window.start_window_move(),
                }
            }),
        );
        layer
    }
}

/// The edge or corner of a window of `size` that `at` is on.
#[cfg(any(not(windows), test))]
fn edge_at((x, y): (f32, f32), (width, height): (f32, f32)) -> Option<gpui::ResizeEdge> {
    use gpui::ResizeEdge;
    let (left, right) = (x < BORDER, x >= width - BORDER);
    let (top, bottom) = (y < BORDER, y >= height - BORDER);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Left,
        (_, true, ..) => ResizeEdge::Right,
        (_, _, true, _) => ResizeEdge::Top,
        (_, _, _, true) => ResizeEdge::Bottom,
        _ => return None,
    })
}

impl Render for OverlayRoot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(chat) = self.chat.upgrade() else {
            return div();
        };
        let chat = chat.read(cx);
        let inert = chat
            .overlays
            .iter()
            .any(|overlay| overlay.id == self.id && overlay.inert);
        let background = chat.appearance.theme.color("overlayMessages.background");
        let alpha = chat.appearance.overlay.background_opacity;
        let background = gpui::rgba(u32::from_be_bytes([
            background.r,
            background.g,
            background.b,
            alpha,
        ]));
        let interacting = !inert && self.interaction.is_some();

        div()
            .size_full()
            .relative()
            .bg(background)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let id = this.id;
                let _ = this
                    .chat
                    .update(cx, |chat, cx| chat.overlay_key(id, &event.keystroke, cx));
            }))
            .child(self.view.clone())
            .when(!inert, |root| root.child(self.handle(cx)))
            .when(interacting, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(gpui::white()),
                )
                .child(
                    div()
                        .id("overlay-close")
                        .absolute()
                        .top_0()
                        .right_0()
                        .w(px(46.0))
                        .h(px(30.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .occlude()
                        .cursor_pointer()
                        .bg(gpui::rgba(0xffff_ff40))
                        .hover(|close| close.bg(gpui::rgba(0xe811_23ff)))
                        .text_color(gpui::white())
                        .child("✕")
                        .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                            this.start_interaction(cx);
                        }))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close(window, cx);
                        })),
                )
            })
            .when_some(self.welcome.clone(), |root, text| {
                root.child(Self::welcome_box(&text, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::ResizeEdge;

    use super::edge_at;

    #[test]
    fn edges_and_corners_resize() {
        let size = (300.0, 500.0);
        assert!(edge_at((150.0, 250.0), size).is_none());
        assert!(matches!(
            edge_at((2.0, 250.0), size),
            Some(ResizeEdge::Left)
        ));
        assert!(matches!(
            edge_at((299.0, 499.0), size),
            Some(ResizeEdge::BottomRight)
        ));
        assert!(matches!(edge_at((150.0, 3.0), size), Some(ResizeEdge::Top)));
    }
}
