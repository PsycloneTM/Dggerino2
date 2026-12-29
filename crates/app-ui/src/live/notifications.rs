// SPDX-License-Identifier: MIT
//! Tells the user that channels went live. Connects `chat_rules::notifications` to the window:
//! ports what `NotificationController.cpp` and `Toasts.cpp` ask of the application. Owner: WP-411.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chat_model::flags::MessageFlags;
use chat_model::message_sink::MessageContext;
use chat_rules::notifications::{
    Effect, LivePayload, LiveStream, NotificationController, NotificationSettings,
};
use gpui::{Context, Task, Window};
use platform::toasts::{Toast, ToastReaction};
use serde_json::Value;
use twitch_chat::channel_messages::live_message;
use twitch_chat::host::LiveChange;
use twitch_helix::{MinimalUser, Stream};

use super::alerts::sound_of;
use super::pages::{CUSTOM_SOUND, DEFAULT_SOUND, REACTION};
use super::{ChatWindow, local_time};
use crate::more_settings::SUPPRESS_LIVE;
use crate::twitch::Chat;

/// How often the channels that aren't open are looked up.
const POLL: Duration = Duration::from_secs(60);
/// How many of the newest lines in `/live` are searched for a channel that went offline.
const OFFLINE_SEARCH_WINDOW: usize = 200;
const SOUND: &str = "qrc:/sounds/ping2.wav";
pub(super) const SHORTCUT: &str = "/notifications/createShortcutForToasts";

/// Neither portable nor from a package manager, so that the application adds itself to the start
/// menu unless the user says otherwise. Without that, Windows shows no notifications.
pub(super) static IS_INSTALLED: AtomicBool = AtomicBool::new(false);

/// What [`SHORTCUT`] is until the user chooses.
pub(super) fn creates_shortcut() -> bool {
    IS_INSTALLED.load(Ordering::Relaxed)
}

/// Looks up the notified channels now, and then every minute.
pub(super) fn start(cx: &mut Context<ChatWindow>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        // an error means that the application is going
        while this.update(cx, |this, _| this.poll_streams()).is_ok() {
            cx.background_executor().timer(POLL).await;
        }
    })
}

impl ChatWindow {
    /// A setting of the Live Notifications page. That page may not have been opened yet.
    fn notification_value(&self, path: &str) -> Option<Value> {
        let shown = self.tables.get(path).cloned();
        shown.or_else(|| self.saved_value(path))
    }

    fn notification_flag(&self, path: &str) -> bool {
        self.notification_value(path) == Some(Value::Bool(true))
    }

    fn notification_settings(&self) -> NotificationSettings {
        let on = |path| self.notification_flag(path);
        NotificationSettings {
            toast: on("/notifications/enableToast"),
            play_sound: on("/notifications/enablePlaySound"),
            flash_taskbar: on("/notifications/enableFlashTaskbar"),
            on_any_channel: on("/notifications/onAnyChannel"),
            suppress_initial_live: on("/notifications/suppressInitialLive"),
            streamer_mode_suppresses: self.appearance.more.is_on(SUPPRESS_LIVE)
                && self.rules.is_streaming(),
        }
    }

    fn poll_streams(&mut self) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let open = |name: &str| twitch.server.channel(&name.to_lowercase()).is_some();
        let batches = self.notifications.channels_to_poll(open);
        if !batches.is_empty() {
            twitch.ask_streams(batches);
        }
    }

    /// What the minute's question was answered, for the channels that aren't open.
    pub(super) fn streams_arrived(
        &mut self,
        names: &[String],
        streams: &[Stream],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = self.notification_settings();
        for name in names {
            let mut streams = streams.iter();
            let stream = streams.find(|stream| stream.user_login.eq_ignore_ascii_case(name));
            let stream = stream.map(|stream| LiveStream {
                id: stream.id.clone(),
                user_id: stream.user_id.clone(),
                user_name: stream.user_name.clone(),
                title: stream.title.clone(),
            });
            let controller = &mut self.notifications;
            let effects = controller.update_polled(name, stream.as_ref(), settings);
            self.notify_live(effects, window, cx);
        }
    }

    /// A channel that is open went live or offline.
    pub(super) fn stream_changed(
        &mut self,
        change: LiveChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = change.channel;
        let effects = match change.stream_id {
            None => vec![Effect::MarkOffline {
                channel_id: channel.id,
            }],
            Some(stream_id) => {
                let settings = self.notification_settings();
                let payload = LivePayload {
                    channel_id: channel.id,
                    stream_id,
                    channel_name: channel.login,
                    display_name: channel.display_name,
                    title: change.title,
                    is_initial_update: change.is_initial,
                };
                self.notifications.notify_live(&payload, settings)
            }
        };
        self.notify_live(effects, window, cx);
    }

    fn notify_live(&self, effects: Vec<Effect>, window: &mut Window, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                Effect::MarkOffline { channel_id } => self.mark_offline(&channel_id, cx),
                Effect::Toast {
                    channel_name,
                    title,
                } => self.show_live_toast(channel_name, title),
                Effect::PlaySound => self.play_live_sound(),
                Effect::FlashTaskbar => {
                    crate::attention::request(window, self.rules.long_alerts(), cx);
                }
                Effect::LiveMessage {
                    channel_id,
                    login,
                    display_name,
                    title,
                } => {
                    let channel = MinimalUser {
                        id: channel_id,
                        login,
                        display_name,
                    };
                    self.add_live_message(&channel, &title);
                }
            }
        }
    }

    /// Adds the line for `/live`.
    pub(super) fn add_live_message(&self, channel: &MinimalUser, title: &str) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let settings = twitch.server.settings();
        let title = settings.show_title_in_live_message.then_some(title);
        let mode = settings.lines.message.username_display_mode;
        let time = local_time(jiff::Timestamp::now().as_millisecond());
        let line = live_message(channel, title, mode, false, time);
        let live = &twitch.server.special_channels().live;
        live.add_message(Arc::new(line), MessageContext::Original, None);
    }

    /// Greys the line of a channel in `/live`.
    fn mark_offline(&self, channel_id: &str, cx: &mut Context<Self>) {
        let Some(twitch) = self.twitch.as_ref().filter(|_| !channel_id.is_empty()) else {
            return;
        };
        let live = &twitch.server.special_channels().live;
        let messages = live.message_snapshot_last(OFFLINE_SEARCH_WINDOW);
        let line = messages.iter().rfind(|line| line.id == channel_id);
        if let Some(line) = line {
            line.flags.insert(MessageFlags::DISABLED);
        }
        for pane in self.all_panes().filter(|pane| pane.source.kind == "live") {
            pane.view.update(cx, |_, cx| cx.notify());
        }
    }

    fn play_live_sound(&self) {
        let Some(sounds) = &self.sounds else {
            return;
        };
        let sound = if self.notification_flag("/notifications/customPlaySound") {
            let path = self.notification_value(CUSTOM_SOUND);
            let path = path.and_then(|path| path.as_str().map(str::to_owned));
            path.unwrap_or_else(|| DEFAULT_SOUND.to_owned())
        } else {
            SOUND.to_owned()
        };
        sounds.play(sound_of(&sound));
    }

    fn toast_reaction(&self) -> ToastReaction {
        let saved = self.notification_value(REACTION);
        ToastReaction::from_setting(saved.and_then(|value| value.as_i64()).unwrap_or(0))
    }

    /// Shows a desktop notification for a channel.
    pub(super) fn show_live_toast(&self, channel_name: String, title: String) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let toast = Toast {
            channel_name,
            title,
            avatar: None,
            reaction: self.toast_reaction(),
            silent: self.notification_flag("/notifications/enablePlaySound"),
            has_custom_player: self.has_custom_player(),
            create_shortcut: self
                .notification_value(SHORTCUT)
                .map_or_else(creates_shortcut, |value| value == Value::Bool(true)),
        };
        twitch.show_toast(toast, self.avatar_folder());
    }

    /// `ProfileAvatars/twitch`, beside the folder of the settings.
    fn avatar_folder(&self) -> Option<PathBuf> {
        let root = self.settings_file.as_ref()?.parent()?.parent()?;
        Some(root.join("ProfileAvatars").join("twitch"))
    }

    /// The user clicked a desktop notification, or one of its buttons.
    pub(super) fn toast_clicked(
        &mut self,
        channel: &str,
        reaction: Option<ToastReaction>,
        cx: &mut Context<Self>,
    ) {
        match reaction.unwrap_or_else(|| self.toast_reaction()) {
            ToastReaction::OpenInBrowser => {
                cx.open_url(&format!("https://www.twitch.tv/{channel}"));
            }
            ToastReaction::OpenInPlayer => {
                cx.open_url(&format!(
                    "https://player.twitch.tv/?channel={channel}&parent=twitch.tv"
                ));
            }
            ToastReaction::OpenInStreamlink => self.open_streamlink(channel, cx),
            ToastReaction::OpenInCustomPlayer => self.open_custom_player_of(channel, cx),
            ToastReaction::DontOpen => {}
        }
    }

    /// `/debug-test desktop-notify`. Returns `false` outside a Twitch channel.
    pub(super) fn test_live_toast(&self) -> bool {
        let Some(Chat::Twitch(channel)) = self.active_twitch() else {
            return false;
        };
        let title = channel.stream_status().title;
        self.show_live_toast(channel.name().to_owned(), title);
        true
    }
}

/// The controller for the channels in the settings.
pub(super) fn controller(channels: Vec<Value>) -> NotificationController {
    let names = channels.into_iter();
    let names = names.filter_map(|name| serde_json::from_value(name).ok());
    NotificationController::new(names.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_copy_adds_itself_to_the_start_menu() {
        let shortcut = || {
            let mut values = super::super::pages::defaults().into_iter();
            values.find(|(path, _)| *path == SHORTCUT)
        };
        assert_eq!(shortcut(), Some((SHORTCUT, false.into())));
        IS_INSTALLED.store(true, Ordering::Relaxed);
        assert_eq!(shortcut(), Some((SHORTCUT, true.into())));
        IS_INSTALLED.store(false, Ordering::Relaxed);
    }
}
