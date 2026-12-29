// SPDX-License-Identifier: MIT
//! Live notifications, port of `src/controllers/notifications/NotificationController.cpp`
//! (WP-306).
//!
//! The controller does nothing itself: it returns [`Effect`]s for the caller to carry out, in
//! order. Fetching streams, the minute timer and the live channel arrive with Twitch (WP-411).

use std::collections::{BTreeMap, HashMap};

/// How many logins one stream request takes (`splitListIntoBatches`).
pub const BATCH_SIZE: usize = 100;

/// The `/notifications/*` settings the controller reads, and streamer mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NotificationSettings {
    /// `enableToast`.
    pub toast: bool,
    /// `enablePlaySound`.
    pub play_sound: bool,
    /// `enableFlashTaskbar`.
    pub flash_taskbar: bool,
    /// `onAnyChannel`: sound for every channel that goes live.
    pub on_any_channel: bool,
    /// `suppressInitialLive`.
    pub suppress_initial_live: bool,
    /// Streamer mode is on and suppresses live notifications.
    pub streamer_mode_suppresses: bool,
}

/// A channel that went live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePayload {
    /// The channel's user id. Not empty.
    pub channel_id: String,
    /// The stream's id. Not empty.
    pub stream_id: String,
    /// The channel's login.
    pub channel_name: String,
    /// The channel's display name.
    pub display_name: String,
    /// The stream title.
    pub title: String,
    /// Whether this is the first status seen for the channel.
    pub is_initial_update: bool,
}

/// What the stream API said about a live channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveStream {
    /// Stream id.
    pub id: String,
    /// User id.
    pub user_id: String,
    /// Display name.
    pub user_name: String,
    /// Title.
    pub title: String,
}

/// Something the application has to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Disable the newest live message with this id.
    MarkOffline {
        /// The id of the live message.
        channel_id: String,
    },
    /// Show a desktop notification.
    Toast {
        /// The channel's login.
        channel_name: String,
        /// The stream title.
        title: String,
    },
    /// Play the notification sound.
    PlaySound,
    /// Ask for attention in the task bar.
    FlashTaskbar,
    /// Add a "… is live" message to the live channel.
    LiveMessage {
        /// The channel's user id; the message's id.
        channel_id: String,
        /// The channel's login.
        login: String,
        /// The channel's display name.
        display_name: String,
        /// The stream title.
        title: String,
    },
}

/// A notified channel that isn't open, whose status is polled.
#[derive(Debug, Default)]
struct FakeChannel {
    id: String,
    is_live: bool,
}

/// The Twitch channels to notify about, and what has been notified.
#[derive(Debug, Default)]
pub struct NotificationController {
    /// `/notifications/twitch`.
    channels: Vec<String>,
    last_stream_ids: HashMap<String, String>,
    /// Keyed by the lower-cased login.
    fake: BTreeMap<String, FakeChannel>,
}

impl NotificationController {
    /// From the channels saved in `/notifications/twitch`.
    #[must_use]
    pub fn new(channels: Vec<String>) -> Self {
        Self {
            channels,
            ..Self::default()
        }
    }

    /// The channels to save in `/notifications/twitch`.
    #[must_use]
    pub fn channels(&self) -> &[String] {
        &self.channels
    }

    /// Replaces the channels, as edited in the settings.
    pub fn set_channels(&mut self, channels: Vec<String>) {
        self.channels = channels;
    }

    /// Whether `channel` is notified about, ignoring case.
    #[must_use]
    pub fn is_notified(&self, channel: &str) -> bool {
        let channel = channel.to_lowercase();
        self.channels
            .iter()
            .any(|name| name.to_lowercase() == channel)
    }

    /// `updateChannelNotification`: adds the channel, or removes it if it is there.
    pub fn toggle(&mut self, channel: &str) {
        if self.is_notified(channel) {
            self.remove(channel);
        } else {
            self.add(channel);
        }
    }

    /// Adds `channel`.
    pub fn add(&mut self, channel: &str) {
        self.channels.push(channel.to_owned());
    }

    /// Removes every entry for `channel`.
    pub fn remove(&mut self, channel: &str) {
        let channel = channel.to_lowercase();
        self.channels.retain(|name| name.to_lowercase() != channel);
    }

    /// `notifyTwitchChannelLive`. A stream already notified does nothing.
    pub fn notify_live(
        &mut self,
        payload: &LivePayload,
        settings: NotificationSettings,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        let previous = self
            .last_stream_ids
            .insert(payload.channel_id.clone(), payload.stream_id.clone());
        match previous {
            Some(stream) if stream == payload.stream_id => return effects,
            Some(_) => effects.push(Effect::MarkOffline {
                channel_id: payload.channel_id.clone(),
            }),
            None => {}
        }
        let show = !(settings.suppress_initial_live && payload.is_initial_update)
            && !settings.streamer_mode_suppresses;
        let mut played = false;
        if show && self.is_notified(&payload.channel_name) {
            if settings.toast {
                effects.push(Effect::Toast {
                    channel_name: payload.channel_name.clone(),
                    title: payload.title.clone(),
                });
            }
            if settings.play_sound {
                effects.push(Effect::PlaySound);
                played = true;
            }
            if settings.flash_taskbar {
                effects.push(Effect::FlashTaskbar);
            }
        }
        effects.push(Effect::LiveMessage {
            channel_id: payload.channel_id.clone(),
            login: payload.channel_name.clone(),
            display_name: payload.display_name.clone(),
            title: payload.title.clone(),
        });
        if show && !played && settings.on_any_channel {
            effects.push(Effect::PlaySound);
        }
        effects
    }

    /// The logins to ask the stream API about, in batches. Channels that are open report their
    /// own status, so they are left out and forgotten here.
    pub fn channels_to_poll(&mut self, is_open: impl Fn(&str) -> bool) -> Vec<Vec<String>> {
        let mut poll = Vec::new();
        for name in &self.channels {
            if is_open(name) {
                self.fake.remove(&name.to_lowercase());
            } else {
                poll.push(name.clone());
            }
        }
        poll.chunks(BATCH_SIZE).map(<[String]>::to_vec).collect()
    }

    /// `updateFakeChannel`: the polled status of one channel.
    pub fn update_polled(
        &mut self,
        channel_name: &str,
        stream: Option<&LiveStream>,
        settings: NotificationSettings,
    ) -> Vec<Effect> {
        let live = stream.is_some();
        let key = channel_name.to_lowercase();
        let is_initial_update = !self.fake.contains_key(&key);
        let channel = self.fake.entry(key).or_insert_with(|| FakeChannel {
            id: String::new(),
            is_live: live,
        });
        if channel.is_live == live && !is_initial_update {
            return Vec::new();
        }
        channel.is_live = live;
        let Some(stream) = stream else {
            // The id is empty if the channel was never seen live, as in the C++.
            return vec![Effect::MarkOffline {
                channel_id: channel.id.clone(),
            }];
        };
        if channel.id.is_empty() {
            channel.id.clone_from(&stream.user_id);
        }
        self.notify_live(
            &LivePayload {
                channel_id: stream.user_id.clone(),
                stream_id: stream.id.clone(),
                channel_name: channel_name.to_owned(),
                display_name: stream.user_name.clone(),
                title: stream.title.clone(),
                is_initial_update,
            },
            settings,
        )
    }
}
