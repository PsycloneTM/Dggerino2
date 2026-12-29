// SPDX-License-Identifier: MIT
//! Emotes and badges of BetterTTV, FrankerFaceZ and 7TV in Twitch channels. Ported from
//! `src/providers/twitch/TwitchChannel.cpp`, `TwitchIrcServer.cpp` and `TwitchAccount.cpp`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chat_model::message::Message;
use chat_model::message_sink::MessageContext;
use chat_util::helpers::now_ms;
use emote_providers::seventv::events::EmoteSetChanged;
use emote_providers::seventv::{Platform, SeventvUser};
use emote_providers::{EmoteProviders, ProviderEvent, SeventvChannel};

use super::{TwitchServer, lock};
use crate::channel::TwitchChannel;
use crate::channel_messages::{emote_renamed_message, emote_set_message};

/// How often the providers are told that the user is in a channel, while they write there.
const ACTIVITY_INTERVAL: Duration = Duration::from_secs(60);
/// The same for 7TV if it doesn't answer.
const FAILED_ACTIVITY_INTERVAL: Duration = Duration::from_secs(300);

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// The emotes, badges and paints of the other providers.
    pub fn providers(&self) -> &Arc<EmoteProviders<Set>> {
        &self.providers
    }

    /// The ID of the current account at 7TV. Empty if it has none.
    pub fn seventv_user_id(&self) -> String {
        lock(&self.seventv_user_id).clone()
    }

    pub(super) async fn load_seventv_user(&self) {
        let user_id = self.user().user_id.clone();
        let providers = &self.providers;
        if let Some(id) = providers.load_own_user(Platform::Twitch, &user_id).await {
            *lock(&self.seventv_user_id) = id;
            // the emote menu may be open already
            self.host.account_emotes_changed();
        }
    }

    // ---- loading ----

    /// Loads the emotes of a new channel, and asks for their changes.
    pub(super) fn load_provider_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        self.refresh_ffz_emotes(channel, false);
        self.refresh_bttv_emotes(channel, false);
        self.refresh_seventv_emotes(channel, false);
        let user = self.user();
        let user_id = if user.is_anonymous() {
            ""
        } else {
            &user.user_id
        };
        let room_id = channel.room_id();
        let subscriptions = (self.providers).subscribe_channel(Platform::Twitch, &room_id, user_id);
        channel.keep_provider_subscriptions(subscriptions);
    }

    /// Loads a channel's BetterTTV emotes. `manual` is whether the user asked for it.
    pub fn refresh_bttv_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>, manual: bool) {
        let channel = channel.clone();
        self.spawn(|server| async move {
            let (id, name) = (channel.room_id(), channel.localized_name());
            let apply = |emotes| channel.update_emotes(|all| all.bttv = emotes);
            let lines = server
                .providers
                .load_bttv_channel(&id, &name, manual, apply);
            for line in lines.await {
                channel.add_system_message(&line);
            }
        });
    }

    /// Loads a channel's FrankerFaceZ emotes and badges. `manual` is whether the user asked for it.
    pub fn refresh_ffz_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>, manual: bool) {
        let channel = channel.clone();
        self.spawn(|server| async move {
            let id = channel.room_id();
            let lines = server.providers.load_ffz_channel(&id, manual, |loaded| {
                channel.update_emotes(|all| all.ffz = loaded.emotes);
                if let Some(badges) = loaded.badges {
                    channel.set_ffz_role_badges(badges.moderator, badges.vip);
                    channel.set_ffz_user_badges(badges.users);
                }
            });
            for line in lines.await {
                channel.add_system_message(&line);
            }
        });
    }

    /// Loads a channel's 7TV emotes. `manual` is whether the user asked for it.
    pub fn refresh_seventv_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>, manual: bool) {
        let channel = channel.clone();
        self.spawn(|server| async move {
            let id = channel.room_id();
            let apply = |emotes, seventv| {
                channel.update_emotes(|all| all.seventv = emotes);
                if let Some(seventv) = seventv {
                    server.set_seventv(&channel, seventv);
                }
            };
            let lines =
                (server.providers).load_seventv_channel(Platform::Twitch, &id, manual, apply);
            for line in lines.await {
                channel.add_system_message(&line);
            }
        });
    }

    // ---- changes ----

    /// Follows the changes that providers report.
    pub(super) fn listen_to_providers(&self) {
        let weak = self.this.clone();
        self.providers.listen(move |event| {
            if let Some(server) = weak.upgrade() {
                server.handle_provider_event(event);
            }
        });
    }

    fn channels_with_set(&self, set_id: &str) -> Vec<Arc<TwitchChannel<Img, Set>>> {
        let mut channels = self.channels();
        channels.retain(|channel| channel.seventv().set_id == set_id);
        channels
    }

    fn handle_provider_event(&self, event: &ProviderEvent<Set>) {
        let providers = &self.providers;
        let now = now_ms();
        let time = self.host.time_of_day(now);
        let changed =
            |channel: &TwitchChannel<Img, Set>, is_added, platform, actor: &str, name: &str| {
                channel.add_emote_change(is_added, platform, actor, name, now, time);
            };
        let add = |channel: &TwitchChannel<Img, Set>, line: Message<Img, Set>| {
            channel.add_message(Arc::new(line), MessageContext::Original, None);
        };
        match event {
            ProviderEvent::BttvAdded { channel_id, emote } => {
                if let Some(channel) = self.channel_by_id(channel_id) {
                    let owner = channel.display_name();
                    let added = channel.update_emotes(|all| {
                        providers.add_bttv_emote(&mut all.bttv, emote, &owner)
                    });
                    changed(&channel, true, "BTTV", "", added.name.as_str());
                }
            }
            ProviderEvent::BttvUpdated { channel_id, emote } => {
                let Some(channel) = self.channel_by_id(channel_id) else {
                    return;
                };
                let owner = channel.display_name();
                let updated = channel
                    .update_emotes(|all| providers.update_bttv_emote(&mut all.bttv, emote, &owner));
                // It can also have another author only.
                if let Some((old, new)) = updated.filter(|(old, new)| old.name != new.name) {
                    let (old, new) = (old.name.as_str(), new.name.as_str());
                    add(&channel, emote_renamed_message("BTTV", "", new, old, time));
                }
            }
            ProviderEvent::BttvRemoved {
                channel_id,
                emote_id,
            } => {
                if let Some(channel) = self.channel_by_id(channel_id)
                    && let Some(removed) = channel
                        .update_emotes(|all| providers.remove_bttv_emote(&mut all.bttv, emote_id))
                {
                    changed(&channel, false, "BTTV", "", removed.name.as_str());
                }
            }
            ProviderEvent::SeventvAdded(event) => {
                for channel in self.channels_with_set(&event.set_id) {
                    let added = channel
                        .update_emotes(|all| providers.add_seventv_emote(&mut all.seventv, event));
                    if let Some(added) = added {
                        changed(&channel, true, "7TV", &event.actor, added.name.as_str());
                    }
                }
            }
            ProviderEvent::SeventvRenamed(event) => {
                for channel in self.channels_with_set(&event.set_id) {
                    let renamed = channel.update_emotes(|all| {
                        providers.rename_seventv_emote(&mut all.seventv, event)
                    });
                    if renamed.is_some() {
                        let (actor, name) = (&event.actor, &event.name);
                        let line = emote_renamed_message("7TV", actor, name, &event.old_name, time);
                        add(&channel, line);
                    }
                }
            }
            ProviderEvent::SeventvRemoved(event) => {
                for channel in self.channels_with_set(&event.set_id) {
                    let removed = channel.update_emotes(|all| {
                        providers.remove_seventv_emote(&mut all.seventv, event)
                    });
                    if let Some(removed) = removed {
                        changed(&channel, false, "7TV", &event.actor, removed.name.as_str());
                    }
                }
            }
            ProviderEvent::SeventvSetChanged(event) => self.change_emote_set(event),
            ProviderEvent::PersonalEmotes { users, emotes } => {
                let open = self.channels();
                let open = open.iter().map(|channel| &***channel);
                let special = self.special.all().into_iter().map(|channel| &**channel);
                let channels: Vec<_> = open.chain(special).collect();
                for user in users {
                    if let SeventvUser::Twitch { id, name } = user {
                        if *id == self.user().user_id {
                            self.host.account_emotes_changed();
                        }
                        for channel in &channels {
                            channel.upsert_personal_seventv_emotes(name, emotes);
                        }
                    }
                }
            }
            ProviderEvent::KickAccount { .. } | ProviderEvent::PaintsChanged => {}
        }
    }

    fn set_seventv(&self, channel: &TwitchChannel<Img, Set>, seventv: SeventvChannel) {
        if channel.seventv() != seventv {
            channel.set_seventv(seventv.clone());
            channel.keep_seventv_subscription(self.providers.follow_seventv(&seventv));
        }
    }

    /// Switches channels to another 7TV emote set.
    fn change_emote_set(&self, event: &EmoteSetChanged) {
        for channel in self.channels() {
            let old = channel.seventv();
            if (&old.user_id, old.connection_index) != (&event.user_id, event.connection_index) {
                continue;
            }
            let set_id = event.set_id.clone();
            self.set_seventv(&channel, SeventvChannel { set_id, ..old });
            let event = event.clone();
            self.spawn(|server| async move {
                match server.providers.emote_set(&event.set_id).await {
                    Ok((emotes, name)) => {
                        channel.update_emotes(|all| all.seventv = emotes);
                        let time = server.host.time_of_day(now_ms());
                        let line = emote_set_message("7TV", &event.actor, &name, time);
                        channel.add_message(Arc::new(line), MessageContext::Original, None);
                    }
                    Err(error) => {
                        channel.update_emotes(|all| all.seventv = Arc::default());
                        let line = format!("Failed updating 7TV emote set ({error}).");
                        channel.add_system_message(&line);
                    }
                }
            });
        }
    }

    // ---- activity ----

    /// Tells BetterTTV and 7TV that the user wrote in a channel, so that others get their badges
    /// and emotes there.
    pub(super) fn send_provider_activity(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let (room_id, user_id) = (channel.room_id(), self.user().user_id.clone());
        let now = Instant::now();
        if channel.next_activity(|next| &mut next.bttv, now, ACTIVITY_INTERVAL) {
            self.providers.send_bttv_activity(&room_id, &user_id);
        }
        let seventv_id = self.seventv_user_id();
        if seventv_id.is_empty()
            || !self.providers.sends_seventv_activity()
            || !channel.next_activity(|next| &mut next.seventv, now, FAILED_ACTIVITY_INTERVAL)
        {
            return;
        }
        let channel = channel.clone();
        self.spawn(|server| async move {
            let platform = Platform::Twitch;
            let sent = (server.providers).send_seventv_activity(platform, &room_id, &seventv_id);
            if sent.await.is_ok() {
                channel.set_next_activity(
                    |next| &mut next.seventv,
                    Instant::now() + ACTIVITY_INTERVAL,
                );
            }
        });
    }
}
