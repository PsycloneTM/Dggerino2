// SPDX-License-Identifier: MIT
//! What the server asks Twitch for. Ported from `src/providers/twitch/TwitchChannel.cpp`,
//! `TwitchAccountManager.cpp`, `TwitchAccount.cpp`, `TwitchBadges.cpp`,
//! `src/providers/recentmessages/` and `src/controllers/twitch/LiveController.cpp`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chat_model::emote::EmoteMap;
use chat_model::flags::MessageFlags;
use chat_model::message_sink::MessageContext;
use chat_net::{NetworkRequestType, NetworkResult};
use chat_util::helpers::now_ms;
use twitch_helix::{ErrorKind, HelixError, MinimalUser, Stream};

use super::commands::Place;
use super::{TwitchServer, lock, set};
use crate::accounts::TwitchAccount;
use crate::badges::TwitchBadges;
use crate::channel::TwitchChannel;
use crate::channel_messages::{
    clip_error_message, clip_message, live_message, missing_scopes_message, offline_message,
    pinned_message,
};
use crate::cheermotes::CheerEmotes;
use crate::emotes::AccountEmotes;
use crate::history::{HistoryRequest, has_gaps, parse_history};
use crate::host::LiveChange;

/// More chatters aren't loaded.
const MAX_CHATTERS: usize = 5000;
/// How many streams Twitch tells about at once.
const STREAM_BATCH: usize = 100;
/// After a reconnect, only this many messages are loaded for each second without a connection.
const MISSED_PER_SECOND: i64 = 10;
/// Requests for missed messages are spread over this time.
const MAX_JITTER_MS: i64 = 100;

const MISSING_SCOPE: &str = "Missing required scope. Re-login with your account and try again.";

fn message_or_empty(error: &HelixError) -> &str {
    match error.message.as_str() {
        "" => "(empty message)",
        message => message,
    }
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Loads everything about a channel whose ID became known (`roomIdChanged`).
    pub(super) fn room_id_changed(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        self.refresh_badges(channel);
        self.refresh_cheer_emotes(channel);
        self.refresh_follower_emotes(channel);
        lock(&self.unchecked_streams).push(channel.room_id());
        self.refresh_pinned_message(channel);
        self.refresh_subscriptions(channel);
        self.listen_to_pubsub(channel);
        self.load_provider_emotes(channel);
        self.load_history(channel);
    }

    // ---- the account ----

    /// Loads what belongs to the current account.
    pub(super) fn load_account(&self) {
        for task in lock(&self.account_tasks).drain(..) {
            task.abort();
        }
        self.blocks.clear();
        set(&self.account_emotes, AccountEmotes::default());
        lock(&self.seventv_user_id).clear();
        let user = self.user();
        if user.is_anonymous() {
            return;
        }
        let blocks = self.spawn(|server| async move {
            let id = server.user().user_id.clone();
            server.blocks.load(&server.helix, &id).await;
        });
        let scopes = self.spawn(|server| async move { server.check_login().await });
        let emotes = self.spawn(|server| async move { server.load_account_emotes(None).await });
        let seventv = self.spawn(|server| async move { server.load_seventv_user().await });
        lock(&self.account_tasks).extend([blocks, scopes, emotes, seventv].into_iter().flatten());
    }

    /// Asks whether the login has all permissions, and whether the user has another name now.
    async fn check_login(&self) {
        let user_id = self.user().user_id.clone();
        let answer = match self.helix.validate_token().await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::warn!(target: "twitch", "failed to check for missing scopes: {error}");
                return;
            }
        };
        let validation = {
            let mut accounts = lock(&self.accounts);
            let validation = accounts.validated(&user_id, &answer);
            if validation.renamed {
                set(&self.user, accounts.current().clone());
                self.host.save_accounts(&accounts);
            }
            validation
        };
        if !validation.missing_scopes.is_empty() {
            let time = self.host.time_of_day(now_ms());
            let line = missing_scopes_message(&validation.missing_scopes, time);
            self.add_to_all(&Arc::new(line));
        }
    }

    /// Loads the emotes that the user can send. `asked_in` is the channel where the user asked for
    /// it, which is told that it worked.
    async fn load_account_emotes(&self, asked_in: Option<Arc<TwitchChannel<Img, Set>>>) {
        let user = self.user();
        let mut emotes = AccountEmotes::default();
        let loaded = self.helix.get_user_emotes(&user.user_id, "", |page, _| {
            for emote in &page {
                emotes.add(emote, &|id, name| self.twitch_emote(id, name));
            }
        });
        if let Err(error) = loaded.await {
            let text = format!("Failed to load Twitch subscriber emotes: {}", error.message);
            match asked_in {
                Some(channel) => channel.add_system_message(&text),
                None => self.add_global_system_message(&text),
            }
            return;
        }
        for owner in emotes.sets.values().filter_map(|set| set.owner_id.as_ref()) {
            // the emote menu needs their names
            self.users.get(owner);
        }
        set(&self.account_emotes, emotes);
        self.host.account_emotes_changed();
        for channel in self.channels() {
            // The user's emotes have them now.
            if self.has_emotes_of(&channel) {
                channel.update_emotes(|emotes| emotes.twitch = Arc::default());
            }
        }
        if let Some(channel) = asked_in {
            channel.add_system_message("Twitch subscriber emotes reloaded.");
        }
    }

    /// Whether the user's emotes include those of a channel.
    fn has_emotes_of(&self, channel: &TwitchChannel<Img, Set>) -> bool {
        let set_id = format!("x-c2-s-{}", channel.room_id());
        self.account_emotes().sets.contains_key(&set_id)
    }

    /// Loads the channel's follower emotes, if the user follows it.
    pub(super) fn refresh_follower_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let user_id = self.user().user_id.clone();
        let room_id = channel.room_id();
        if self.has_emotes_of(channel) {
            channel.update_emotes(|emotes| emotes.twitch = Arc::default());
            return;
        }
        if room_id.is_empty() {
            return;
        }
        let channel = channel.clone();
        self.spawn(|server| async move {
            match server.helix.get_followed_channel(&user_id, &room_id).await {
                Ok(Some(_)) => {}
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!(target: "twitch", "failed to get following status: {error}");
                    return;
                }
            }
            let Ok(emotes) = server.helix.get_channel_emotes(&room_id).await else {
                channel.add_system_message("Failed to load follower emotes.");
                return;
            };
            let emotes = emotes.iter().filter(|emote| emote.kind == "follower");
            let emotes = emotes.map(|emote| {
                let made = server.twitch_emote(&emote.id, &emote.name);
                (emote.name.as_str().into(), made)
            });
            let emotes = EmoteMap(emotes.collect::<HashMap<_, _>>());
            channel.update_emotes(|all| all.twitch = Arc::new(emotes));
        });
    }

    /// Blocks or unblocks a user for the user card. `place` is told how that went, and `done` is
    /// called when it ended.
    pub fn set_blocked(
        &self,
        place: &Place<Img, Set>,
        user_id: &str,
        login: &str,
        block: bool,
        done: impl FnOnce() + Send + 'static,
    ) where
        Img: 'static,
        Set: 'static,
    {
        let (place, id, login) = (place.clone(), user_id.to_owned(), login.to_owned());
        self.spawn(move |server| async move {
            let (blocks, helix) = (&server.blocks, &server.helix);
            let changed = if block {
                blocks.block(helix, &id, &login).await
            } else {
                blocks.unblock(helix, &id, &login).await
            };
            let verb = if block { "blocked" } else { "unblocked" };
            let line = match changed {
                Ok(()) => format!("You successfully {verb} user {login}"),
                Err(_) => {
                    format!("User {login} couldn't be {verb}, an unknown error occurred!")
                }
            };
            place.channel().add_system_message(&line);
            done();
        });
    }

    /// Loads the user's Twitch emotes again, because the user asked for it in `channel`.
    pub fn reload_twitch_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        if self.is_logged_in() {
            let asked_in = Some(channel.clone());
            self.spawn(|server| async move { server.load_account_emotes(asked_in).await });
        }
        self.refresh_follower_emotes(channel);
    }

    pub(super) async fn load_moderated_channels(&self) {
        let user = self.user();
        if user.is_anonymous() {
            return;
        }
        let moderated = match self.helix.get_moderated_channels(&user.user_id).await {
            Ok(moderated) => moderated,
            Err(error) => {
                tracing::warn!(target: "twitch", "failed to fetch moderated channels: {error}");
                return;
            }
        };
        {
            // Checked with the lock held, as another account clears the list.
            let mut known = lock(&self.moderated);
            if *self.user() != *user {
                return;
            }
            known.clone_from(&moderated);
        }
        // C++ keeps the old roles if the list is empty.
        for channel in self.channels() {
            if channel.name() == user.username {
                continue;
            }
            let is_mod = moderated.contains(channel.name());
            if channel.update_user_state(|user| user.is_mod = is_mod) {
                self.refresh_pinned_message(&channel);
                self.refresh_subscriptions(&channel);
            }
        }
    }

    // ---- images ----

    pub(super) async fn load_global_badges(&self) {
        let make_images = |images| self.host.image_set(images);
        let badges = match self.helix.get_global_badges().await {
            Ok(sets) => TwitchBadges::new(&sets, &make_images),
            Err(error) => {
                tracing::warn!(target: "twitch", "failed to load Twitch badges: {error}");
                if !self.global_badges().is_empty() {
                    return;
                }
                TwitchBadges::local(&make_images)
            }
        };
        set(&self.global_badges, badges);
    }

    /// Loads the badges of a channel.
    pub fn refresh_badges(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let channel = channel.clone();
        self.spawn(|server| async move {
            match server.helix.get_channel_badges(&channel.room_id()).await {
                Ok(sets) => {
                    let make_images = |images| server.host.image_set(images);
                    channel.set_badges(TwitchBadges::new(&sets, &make_images));
                }
                Err(error) => {
                    let reason = match error.kind {
                        ErrorKind::Forwarded => &error.message,
                        _ => "An unknown error has occurred.",
                    };
                    channel
                        .add_system_message(&format!("Failed to load channel badges - {reason}"));
                }
            }
        });
    }

    pub(super) fn refresh_cheer_emotes(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let channel = channel.clone();
        self.spawn(|server| async move {
            if let Ok(sets) = server.helix.get_cheermotes(&channel.room_id()).await {
                let make_images = |images| server.host.image_set(images);
                channel.set_cheer_emotes(CheerEmotes::new(&sets, &make_images));
            }
        });
    }

    // ---- history ----

    fn load_history(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let request = HistoryRequest {
            limit: self.settings().history_limit,
            ..HistoryRequest::default()
        };
        self.request_history(channel, request, 0);
    }

    /// Loads the messages since `since_ms`, when the channel was last connected.
    pub(super) fn load_missed_history(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        since_ms: i64,
    ) {
        let now = now_ms();
        let missed = ((now - since_ms) / 1000 + 1).saturating_mul(MISSED_PER_SECOND);
        let limit = self.settings().history_limit;
        let request = HistoryRequest {
            limit: u32::try_from(missed).map_or(limit, |missed| missed.min(limit)),
            after_ms: Some(since_ms),
            before_ms: Some(now),
        };
        // Not random, but channels that rejoin together differ.
        let jitter = now.wrapping_add(i64::from(
            channel.name().bytes().map(u32::from).sum::<u32>(),
        ));
        self.request_history(
            channel,
            request,
            jitter.rem_euclid(MAX_JITTER_MS).unsigned_abs(),
        );
    }

    fn request_history(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        request: HistoryRequest,
        delay_ms: u64,
    ) {
        let settings = self.settings();
        if !settings.load_history || !channel.start_loading_history() {
            return;
        }
        let task_channel = channel.clone();
        let task = self.spawn(|server| async move {
            let channel = task_channel;
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            server
                .fetch_history(&channel, &request, &settings.history_url)
                .await;
            channel.finish_loading_history();
        });
        if task.is_none() {
            channel.finish_loading_history();
        }
    }

    async fn fetch_history(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        request: &HistoryRequest,
        url_template: &str,
    ) {
        let unavailable = |reason: &str| {
            channel.add_system_message(&format!(
                "Message history service unavailable (Error: {reason})"
            ));
        };
        let Some(url) = request.url(url_template, channel.name()) else {
            unavailable("Invalid URL");
            return;
        };
        let get = NetworkRequestType::Get;
        let answer = match self.network.request(get, url.as_str()).send().await {
            Ok(answer) if answer.is_success() => answer,
            Ok(answer) => return unavailable(&answer.format_error()),
            Err(error) => {
                return unavailable(&NetworkResult::err(error, None).format_error());
            }
        };
        let answer = answer.parse_json().unwrap_or_default();
        let messages = self.build_history(channel, &parse_history(&answer));
        if has_gaps(&answer) && !messages.is_empty() {
            channel.add_system_message(
                "Message history service recovering, there may be gaps in the message history.",
            );
        }
        if request.after_ms.is_some() {
            channel.fill_in_missing_messages(&messages);
            return;
        }
        channel.add_messages_at_start(&messages);
        let wanted = MessageFlags::HIGHLIGHTED | MessageFlags::SHOW_IN_MENTIONS;
        let mentions = messages.into_iter();
        let mentions: Vec<_> = mentions
            .filter(|message| message.flags.get().contains(wanted))
            .collect();
        self.special.mentions.fill_in_missing_messages(&mentions);
    }

    // ---- streams ----

    /// Tells the application if a request for streams or channels, made with this account, failed
    /// because its login expired.
    pub fn note_expired_login(&self, account: &TwitchAccount, error: &HelixError) {
        if !account.is_anonymous() && error.status == Some(401) {
            self.host.login_expired(account);
        }
    }

    /// Asks which of the channels with these IDs are live, and what their titles and names are.
    pub(super) fn check_streams(&self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.spawn(|server| async move {
            for batch in ids.chunks(STREAM_BATCH) {
                let batch: Vec<&str> = batch.iter().map(String::as_str).collect();
                let user = server.user();
                let (streams, channels) = tokio::join!(
                    server.helix.fetch_streams(&batch, &[]),
                    server.helix.fetch_channels(&batch),
                );
                match streams {
                    Ok(streams) => {
                        for id in batch {
                            if let Some(channel) = server.channel_by_id(id) {
                                let stream = streams.iter().find(|stream| stream.user_id == id);
                                server.update_stream(&channel, stream);
                            }
                        }
                    }
                    Err(error) => {
                        server.note_expired_login(&user, &error);
                        tracing::warn!(target: "twitch", "failed stream check request: {error}");
                    }
                }
                let channels =
                    channels.inspect_err(|error| server.note_expired_login(&user, error));
                for info in channels.unwrap_or_default() {
                    if let Some(channel) = server.channel_by_id(&info.user_id) {
                        channel.set_title(&info.title);
                        channel.set_display_name(&info.name);
                    }
                }
            }
        });
    }

    pub(super) fn update_stream(&self, channel: &TwitchChannel<Img, Set>, stream: Option<&Stream>) {
        let is_initial = channel.is_first_stream_check();
        let now = now_ms();
        if !channel.set_stream(stream, now / 1000) {
            return;
        }
        let settings = self.settings();
        let mode = settings.lines.message.username_display_mode;
        let time = self.host.time_of_day(now);
        let names = channel.names();
        let title = channel.stream_status().title;
        let line = if stream.is_some() {
            let shown_title = settings.show_title_in_live_message.then_some(&*title);
            live_message(&names, shown_title, mode, true, time)
        } else {
            offline_message(&names, mode, time)
        };
        channel.add_message(Arc::new(line), MessageContext::Original, None);
        self.host.live_changed(&LiveChange {
            channel: names,
            stream_id: stream.map(|stream| stream.id.clone()),
            title,
            is_initial,
        });
    }

    // ---- chatters and shared chat ----

    pub(super) fn refresh_chatters(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let room_id = channel.room_id();
        if room_id.is_empty() || !channel.has_mod_rights() {
            return;
        }
        let stream = channel.stream_status();
        let max_viewers = self.settings().max_viewers_for_chatters;
        if stream.live && max_viewers.is_some_and(|max| stream.viewer_count > max) {
            return;
        }
        let channel = channel.clone();
        self.spawn(|server| async move {
            let user = server.user();
            let chatters = server
                .helix
                .get_chatters(&room_id, &user.user_id, MAX_CHATTERS);
            if let Ok(chatters) = chatters.await {
                channel.chatters().update_online_chatters(&chatters.logins);
                channel.set_chatter_count(chatters.total);
            }
        });
    }

    /// Asks which channels share their chat with this one, and keeps asking while any do.
    pub(super) fn probe_shared_chat(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        if !channel.should_probe_shared_chat() {
            return;
        }
        let channel = Arc::downgrade(channel);
        let server = self.this.clone();
        self.spawn(|_| async move {
            loop {
                let interval = {
                    let (Some(server), Some(channel)) = (server.upgrade(), channel.upgrade())
                    else {
                        return;
                    };
                    server.refresh_shared_chat(&channel).await;
                    if !channel.is_watching_shared_chat() {
                        return;
                    }
                    server.settings().shared_chat_refresh_seconds.clamp(5, 999)
                };
                tokio::time::sleep(Duration::from_secs(interval)).await;
            }
        });
    }

    async fn refresh_shared_chat(&self, channel: &TwitchChannel<Img, Set>) {
        let ids = match self.helix.get_shared_chat_session(&channel.room_id()).await {
            Ok(ids) => ids,
            Err(error) => {
                tracing::warn!(target: "twitch", "failed to get shared chat session: {error}");
                return;
            }
        };
        if !channel.check_shared_chat(&ids) {
            return;
        }
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        match self.helix.fetch_users(&ids, &[]).await {
            Ok(users) => channel.set_shared_chat(users.into_iter().map(|user| MinimalUser {
                id: user.id,
                login: user.login,
                display_name: user.display_name,
            })),
            Err(error) => tracing::warn!(target: "twitch", "failed to get user info: {error}"),
        }
    }

    // ---- what the user does ----

    /// Makes a clip of the last seconds.
    pub fn create_clip(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        title: &str,
        duration: Option<u32>,
    ) {
        if !channel.is_live() {
            channel.add_system_message("Cannot create clip while the channel is offline!");
            return;
        }
        if !channel.start_clip() {
            return;
        }
        channel.add_system_message("Creating clip...");
        let (channel, title) = (channel.clone(), title.to_owned());
        self.spawn(|server| async move {
            let room_id = channel.room_id();
            let clip = server.helix.create_clip(&room_id, &title, duration).await;
            let time = server.host.time_of_day(now_ms());
            let line = match clip {
                Ok(clip) => clip_message(&clip.id, &clip.edit_url, time),
                Err(error) => clip_error_message(&error, time),
            };
            channel.add_message(Arc::new(line), MessageContext::Original, None);
            channel.finish_clip();
        });
    }

    /// Allows or denies the message `id` that AutoMod held (`TwitchAccount::autoModAllow`).
    pub fn answer_automod(&self, place: &Place<Img, Set>, id: &str, allow: bool) {
        let (place, id) = (place.clone(), id.to_owned());
        self.spawn(|server| async move {
            let user = server.user();
            let action = if allow { "ALLOW" } else { "DENY" };
            let answered = server
                .helix
                .manage_automod_message(&user.user_id, &id, action);
            let Err(error) = answered.await else {
                return;
            };
            let reason = match error.kind {
                ErrorKind::MessageAlreadyProcessed => "message has already been processed.",
                ErrorKind::UserNotAuthenticated => "you need to re-authenticate.",
                ErrorKind::UserNotAuthorized => "you don't have permission to perform that action",
                ErrorKind::MessageNotFound => "target message not found.",
                _ => "an unknown error occurred.",
            };
            let action = action.to_lowercase();
            let text = format!("Failed to {action} AutoMod message - {reason}");
            place.channel().add_system_message(&text);
        });
    }

    /// Deletes a message, or all of them if `id` is empty.
    pub fn delete_message(&self, channel: &Arc<TwitchChannel<Img, Set>>, id: &str) {
        let (channel, id) = (channel.clone(), id.to_owned());
        self.spawn(|server| async move {
            let (room_id, user) = (channel.room_id(), server.user());
            let deleted = server
                .helix
                .delete_chat_messages(&room_id, &user.user_id, &id);
            let Err(error) = deleted.await else {
                return;
            };
            let reason = match error.kind {
                ErrorKind::UserMissingScope => MISSING_SCOPE,
                ErrorKind::UserNotAuthorized => "you don't have permission to perform that action.",
                ErrorKind::MessageUnavailable => {
                    channel.add_system_message(&format!(
                        "The message {id} does not exist, was deleted, or is too old to be deleted."
                    ));
                    return;
                }
                ErrorKind::UserNotAuthenticated => "you need to re-authenticate.",
                ErrorKind::Forwarded => &error.message,
                _ => "An unknown error has occurred.",
            };
            channel.add_system_message(&format!("Failed to delete chat messages - {reason}"));
        });
    }

    /// Pins a message, or with `update` changes for how long it is pinned. `text` is what the
    /// message says, as far as that is known.
    pub fn pin_message(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        id: &str,
        duration: Option<Duration>,
        text: &str,
        update: bool,
    ) {
        let (channel, id, text) = (channel.clone(), id.to_owned(), text.to_owned());
        self.spawn(|server| async move {
            let (room_id, user) = (channel.room_id(), server.user());
            let (helix, user_id) = (&server.helix, &user.user_id);
            let pinned = if update {
                let update = helix.update_pinned_chat_message(&room_id, user_id, &id, duration);
                update.await
            } else {
                helix
                    .pin_chat_message(&room_id, user_id, &id, duration)
                    .await
            };
            let Err(error) = pinned else {
                let line = pinned_message(&text, &id, server.host.time_of_day(now_ms()));
                channel.add_message(Arc::new(line), MessageContext::Original, None);
                return;
            };
            let message = message_or_empty(&error);
            channel.add_system_message(&match error.kind {
                ErrorKind::InvalidParameter => format!("Failed to pin message: {message}"),
                ErrorKind::UserMissingScope => MISSING_SCOPE.to_owned(),
                ErrorKind::Forbidden => {
                    "You are not allowed to pin messages in this channel.".to_owned()
                }
                ErrorKind::NotFound => format!("Failed to find message with id \"{id}\"."),
                ErrorKind::AlreadyPinned => "The message is already pinned.".to_owned(),
                ErrorKind::Forwarded => message.to_owned(),
                _ => format!("Unknown error: {message}"),
            });
        });
    }

    /// Unpins a message.
    pub fn unpin_message(&self, channel: &Arc<TwitchChannel<Img, Set>>, id: &str) {
        let (channel, id) = (channel.clone(), id.to_owned());
        self.spawn(|server| async move {
            let (room_id, user) = (channel.room_id(), server.user());
            let unpinned = server
                .helix
                .unpin_chat_message(&room_id, &user.user_id, &id);
            let Err(error) = unpinned.await else {
                channel.add_system_message("Unpinned message.");
                return;
            };
            let message = message_or_empty(&error);
            channel.add_system_message(&match error.kind {
                ErrorKind::UserMissingScope => MISSING_SCOPE.to_owned(),
                ErrorKind::Forbidden => {
                    "You are not allowed to unpin messages in this channel.".to_owned()
                }
                ErrorKind::NotFound => format!("Failed to find message with id \"{id}\"."),
                ErrorKind::Forwarded => message.to_owned(),
                _ => format!("Unknown error: {message}"),
            });
        });
    }

    /// Loads the pinned message.
    pub fn refresh_pinned_message(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let user = self.user();
        if user.is_anonymous() {
            return;
        }
        let request = channel.start_loading_pin();
        let channel = channel.clone();
        self.spawn(|server| async move {
            let room_id = channel.room_id();
            let pin = server
                .helix
                .get_pinned_chat_message(&room_id, &user.user_id);
            match pin.await {
                Ok(pin) => channel.set_pinned_message(request, pin),
                Err(error) => {
                    tracing::warn!(target: "twitch", "failed to fetch pinned message: {error}");
                }
            }
        });
    }

    /// Unpins the message that is pinned, without a line about it.
    pub fn unpin_current_message(&self, channel: &Arc<TwitchChannel<Img, Set>>) {
        let user = self.user();
        let Some(pin) = channel.pinned_message().filter(|_| !user.is_anonymous()) else {
            return;
        };
        let channel = channel.clone();
        self.spawn(|server| async move {
            let (room_id, id) = (channel.room_id(), &pin.message_id);
            let unpinned = server.helix.unpin_chat_message(&room_id, &user.user_id, id);
            match unpinned.await {
                Ok(()) => channel.clear_pinned_message(),
                Err(error) => tracing::warn!(target: "twitch", "failed to unpin message: {error}"),
            }
        });
    }
}
