// SPDX-License-Identifier: MIT
//! The banner with the pinned message of a Twitch channel. Port of
//! `src/widgets/splits/PinnedMessageWidget.cpp`. Owner: WP-410.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chat_layout::time_format::format_time;
use chat_util::format_time::format_countdown;
use gpui::prelude::*;
use gpui::{Bounds, ClickEvent, Context, Div, EntityId, FontWeight, Task, div, rgb};
use twitch_helix::PinnedChatMessage;

use super::{ChatWindow, local_time, menus::MenuKind, panes::Pane};
use crate::channel_view::now_ms;
use crate::more_settings::ALWAYS_SHOW_PIN;
use crate::twitch::Chat;

/// How long a banner stays that the user did not open.
const SHOWN_FOR: Duration = Duration::from_secs(30);

/// Whether the banner of a split shows.
#[derive(Default)]
pub(super) struct PinBanner {
    shown: bool,
    /// What the user chose with the header's button.
    toggled: Option<bool>,
    /// Hides it after a while.
    hides: Option<Task<()>>,
    /// Counts down to when the message is no longer pinned.
    ticks: Option<Task<()>>,
}

fn timestamp_ms(time: &str) -> Option<i64> {
    let time: jiff::Timestamp = time.parse().ok()?;
    Some(time.as_millisecond())
}

fn end_ms(pin: &PinnedChatMessage) -> Option<i64> {
    timestamp_ms(pin.ends_at.as_deref()?)
}

impl Pane {
    /// The message that is pinned in its channel.
    pub(super) fn pinned(&self) -> Option<Arc<PinnedChatMessage>> {
        match &self.twitch.as_ref()?.chat {
            Chat::Twitch(channel) => channel.pinned_message(),
            Chat::Special(_) => None,
        }
    }

    pub(super) fn shows_pin(&self) -> bool {
        self.pin.shown
    }

    fn clear_pin(&self) {
        if let Some(Chat::Twitch(channel)) = self.twitch.as_ref().map(|twitch| &twitch.chat) {
            channel.clear_pinned_message();
        }
    }

    /// Shows the message that is pinned now, or nothing (`PinnedMessageWidget::refresh`).
    pub(super) fn refresh_pin(&mut self, always: bool, cx: &mut Context<ChatWindow>) {
        self.pin.hides = None;
        self.pin.ticks = None;
        let Some(pin) = self.pinned() else {
            self.pin.toggled = None;
            self.pin.shown = false;
            return;
        };
        let id = self.view.entity_id();
        if let Some(end) = end_ms(&pin) {
            self.pin.ticks = Some(cx.spawn(async move |this, cx| {
                loop {
                    let ended = now_ms() >= end;
                    let told = this.update(cx, |this: &mut ChatWindow, cx| {
                        if ended && let Some(pane) = this.pane_of(id) {
                            pane.clear_pin();
                        }
                        cx.notify();
                    });
                    if ended || told.is_err() {
                        return;
                    }
                    let second = Duration::from_secs(1);
                    cx.background_executor().timer(second).await;
                }
            }));
        }
        if self.pin.toggled.unwrap_or(true) {
            self.pin.shown = true;
        }
        if !always && self.pin.toggled != Some(true) {
            self.pin.hides = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SHOWN_FOR).await;
                // fails only once the window is gone
                let _ = this.update(cx, |this: &mut ChatWindow, cx| {
                    if let Some(pane) = this.pane_of_mut(id)
                        && pane.pin.toggled != Some(true)
                    {
                        pane.pin.shown = false;
                        cx.notify();
                    }
                });
            }));
        }
    }
}

impl ChatWindow {
    pub(super) fn always_shows_pin(&self) -> bool {
        self.appearance.more.is_on(ALWAYS_SHOW_PIN)
    }

    /// Another message is pinned in the channel of this view, or the user's rights changed.
    pub(super) fn pin_changed(&mut self, view: EntityId, cx: &mut Context<Self>) {
        let always = self.always_shows_pin();
        if let Some(pane) = self.pane_of_mut(view) {
            pane.refresh_pin(always, cx);
            cx.notify();
        }
    }

    /// Opens or closes the banner (`toggleUserPinned`).
    pub(super) fn toggle_twitch_pin(&mut self, view: EntityId, cx: &mut Context<Self>) {
        if let Some(pane) = self.pane_of_mut(view) {
            pane.pin.hides = None;
            pane.pin.shown = !pane.pin.shown;
            pane.pin.toggled = Some(pane.pin.shown);
            cx.notify();
        }
    }

    /// Hides the banner of the selected split.
    pub(super) fn hide_pin(&mut self, cx: &mut Context<Self>) {
        let view = self.split_pane().map(|pane| pane.view.entity_id());
        if let Some(pane) = view.and_then(|view| self.pane_of_mut(view)) {
            pane.pin.shown = false;
            cx.notify();
        }
    }

    /// Unpins the message of the selected split.
    pub(super) fn unpin(&self) {
        if let (Some(twitch), Some(channel)) = (&self.twitch, self.split_channel()) {
            twitch.server.unpin_current_message(&channel);
        }
    }

    /// Keeps the message of the selected split pinned for `time`, or until the stream ends.
    pub(super) fn unpin_after(&self, time: Option<Duration>) {
        let (Some(twitch), Some(channel)) = (&self.twitch, self.split_channel()) else {
            return;
        };
        if let Some(pin) = channel.pinned_message()
            && twitch.server.is_logged_in()
        {
            let (id, text) = (&pin.message_id, &pin.text);
            twitch.server.pin_message(&channel, id, time, text, true);
        }
    }

    /// The banner of a split, if a message is pinned and the banner is open.
    pub(super) fn twitch_pin_banner(&self, pane: &Pane, cx: &mut Context<Self>) -> Option<Div> {
        let pin = pane.pinned().filter(|_| pane.shows_pin())?;
        let Some(Chat::Twitch(channel)) = pane.twitch.as_ref().map(|twitch| &twitch.chat) else {
            return None;
        };
        let mode = self.twitch.as_ref().map(|twitch| {
            let settings = twitch.server.settings();
            settings.lines.message.username_display_mode
        });
        let mode = mode.unwrap_or_default();
        let title = div().flex().gap(self.scaled(3.0)).child("Pinned by").child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(pin.pinned_by.formatted(mode)),
        );
        let button = channel.has_mod_rights().then(|| {
            let place = Rc::new(Cell::new(Bounds::default()));
            let drawn = place.clone();
            let dots = (0..3).map(|_| {
                div()
                    .size(self.scaled(2.0))
                    .bg(self.color("messages.textColors.regular"))
            });
            self.explained_button("pin-menu", "Mod options")
                .debug_selector(|| "pin-menu".to_owned())
                .relative()
                .flex_col()
                .gap(self.scaled(2.0))
                .children(dots)
                .child(
                    gpui::canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| ())
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_menu_under(MenuKind::Pin, place.get(), window, cx);
                }))
        });
        let text = div()
            .id("pin-text")
            .max_h(self.scaled(110.0))
            .overflow_y_scroll()
            .text_size(self.scaled(14.7))
            .child(pin.text.clone());
        let mut footer = format!("Sent by {}", pin.sender.formatted(mode));
        if self.appearance.timestamps
            && let Some(since) = timestamp_ms(&pin.starts_at)
        {
            let format = &self.appearance.elements.timestamp_format;
            footer.push_str(&format!(
                " \u{b7} {}",
                format_time(local_time(since), format)
            ));
        }
        let left = end_ms(&pin).map(|end| end - now_ms());
        let left = left.filter(|&left| left > 0);
        let footer = div()
            .flex()
            .justify_between()
            .gap(self.scaled(4.0))
            .pt(self.scaled(1.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(self.scaled(12.0))
                    .text_color(rgb(0xad_ad_b8))
                    .child(footer),
            )
            .children(left.map(|left| {
                div()
                    .flex_none()
                    .text_size(self.scaled(13.0))
                    .text_color(rgb(0xad_ad_b8))
                    .child(format!("\u{23f1} {}", format_countdown(left)))
            }));
        let button = button.map(IntoElement::into_any_element);
        Some(self.banner_frame(title, button, text, Some(footer)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_of_twitch_are_read() {
        assert_eq!(timestamp_ms("1970-01-01T00:00:02Z"), Some(2000));
        assert_eq!(timestamp_ms("1970-01-01T00:00:00.5Z"), Some(500));
        assert_eq!(timestamp_ms("later"), None);
    }
}
