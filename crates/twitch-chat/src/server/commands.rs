// SPDX-License-Identifier: MIT
//! The built-in commands that ask something of Twitch. Ported from
//! `src/controllers/commands/builtin/twitch/` and the Twitch parts of `builtin/Misc.cpp`.

mod moderation;
mod stream;

use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chat_model::channel::Channel;
use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::Message;
use chat_model::message_sink::MessageContext;
use chat_util::command_line::Options;
use chat_util::helpers::{now_ms, parse_duration_to_seconds};
use chat_util::link_parser;
use emote_providers::seventv::Platform;
use twitch_helix::{AnnouncementColor, ErrorKind, HelixError, SendMessage, User};
use twitch_irc::IrcMessage;

use super::{TwitchServer, lock};
use crate::accounts::TwitchAccount;
use crate::channel::TwitchChannel;
use crate::channel_messages::{current_pin_message, pinned_message};
use crate::message_builder::WordPart;
use crate::names::{COLORS, clean_color_name, strip_channel_name};
use crate::system_messages::{finish, start, system_text};

const MISSING_SCOPE: &str = "Missing required scope. Re-login with your account and try again.";
/// For how long Twitch pins a message that is sent as a pin.
const SENT_PIN_DURATION: Duration = Duration::from_secs(20 * 60);

const PRESENCE_WAIT: Duration = Duration::from_secs(10);

/// Where a command was written.
#[derive(Debug)]
pub enum Place<Img: Send + Sync + 'static, Set: Send + Sync + 'static> {
    /// A Twitch channel.
    Twitch(Arc<TwitchChannel<Img, Set>>),
    /// A special channel such as `/whispers`, or a channel of another platform.
    Other(Arc<Channel<Img, Set>>),
}

impl<Img: Send + Sync, Set: Send + Sync> Clone for Place<Img, Set> {
    fn clone(&self) -> Self {
        match self {
            Self::Twitch(channel) => Self::Twitch(channel.clone()),
            Self::Other(channel) => Self::Other(channel.clone()),
        }
    }
}

impl<Img: Send + Sync, Set: Send + Sync> Place<Img, Set> {
    pub(super) fn channel(&self) -> &Channel<Img, Set> {
        match self {
            Self::Twitch(channel) => channel.channel(),
            Self::Other(channel) => channel,
        }
    }

    fn say(&self, text: &str) {
        self.channel().add_system_message(text);
    }
}

/// A command that was written in a Twitch channel by somebody with an account.
struct Call<Img: Send + Sync + 'static, Set: Send + Sync + 'static> {
    channel: Arc<TwitchChannel<Img, Set>>,
    room_id: String,
    user: Arc<TwitchAccount>,
}

/// A line to show, and the login name of the user that it is about, if any.
struct Line {
    text: String,
    about: String,
}

impl From<String> for Line {
    fn from(text: String) -> Self {
        let about = String::new();
        Self { text, about }
    }
}

/// What a failed command shows, where it has no words of its own.
pub(super) fn reason(error: &HelixError) -> &str {
    match error.kind {
        ErrorKind::UserMissingScope => MISSING_SCOPE,
        ErrorKind::UserNotAuthorized => "You don't have permission to perform that action.",
        ErrorKind::Ratelimited => {
            "You are being ratelimited by Twitch. Try again in a few seconds."
        }
        ErrorKind::Forwarded => &error.message,
        _ => "An unknown error has occurred.",
    }
}

fn message_or_empty(error: &HelixError) -> &str {
    match error.message.as_str() {
        "" => "(empty message)",
        message => message,
    }
}

fn only_in_twitch(name: &str) -> String {
    format!("The {name} command only works in Twitch channels.")
}

/// Whether this can be the ID of a message, which is a UUID.
fn is_uuid(text: &str) -> bool {
    let inner = text
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'));
    let text = inner.unwrap_or(text);
    let groups: Vec<_> = text.split('-').collect();
    let lengths = groups.iter().map(|group| group.len());
    lengths.eq([8, 4, 4, 4, 12])
        && text.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
        && text.contains(|c| c != '-' && c != '0')
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Runs a built-in command. `words` are those of the message, with the command first. Returns
    /// false if this is no command of Twitch.
    pub fn run_command(&self, place: &Place<Img, Set>, words: &[&str]) -> bool {
        let Some((&name, args)) = words.split_first() else {
            return false;
        };
        match name {
            "/reply" => self.reply(place, args),
            "/shield" | "/shieldoff" => self.update_shield_mode(place, name),
            "/mods" => self.list_moderators(place),
            "/vips" => self.list_vips(place),
            "/chatters" | "/test-chatters" => self.show_chatters(place, name),
            "/color" => self.update_color(place, args),
            "/vip" | "/unvip" | "/mod" | "/unmod" => self.change_role(place, name, args),
            "/shoutout" => self.send_shoutout(place, args),
            "/clear" => self.clear_chat(place),
            "/delete" => self.delete_one_message(place, args),
            "/announce" => self.announce(place, "", AnnouncementColor::Primary, args),
            "/announceblue" => self.announce(place, "blue", AnnouncementColor::Blue, args),
            "/announcegreen" => self.announce(place, "green", AnnouncementColor::Green, args),
            "/announceorange" => self.announce(place, "orange", AnnouncementColor::Orange, args),
            "/announcepurple" => self.announce(place, "purple", AnnouncementColor::Purple, args),
            "/block" | "/unblock" => self.change_block(place, name, args),
            "/ignore" | "/unignore" => {
                let (old, renamed) = match name {
                    "/ignore" => ("Ignore", "/block"),
                    _ => ("Unignore", "/unblock"),
                };
                place.say(&format!(
                    "{old} command has been renamed to {renamed}, please use it from now \
                     on as {name} is going to be removed soon."
                ));
                self.change_block(place, renamed, args);
            }
            "/monitor" | "/restrict" | "/unmonitor" | "/unrestrict" => {
                self.change_treatment(place, name, args);
            }
            "/ban" | "/timeout" | "/warn" | "/unban" | "/untimeout" => {
                self.moderate(place, name, args);
            }
            "/banid" => self.ban_id(place, args),
            "/emoteonly" | "/emoteonlyoff" | "/subscribers" | "/subscribersoff" | "/slow"
            | "/slowoff" | "/followers" | "/followersoff" | "/uniquechat" | "/uniquechatoff"
            | "/r9kbeta" | "/r9kbetaoff" => self.change_chat_mode(place, name, args),
            "/pin" => self.pin(place, args),
            "/unpin" => self.unpin(place, args),
            "/w" => self.whisper(place, args),
            "/settitle" => self.set_title(place, args),
            "/setgame" => self.set_game(place, args),
            "/commercial" => self.start_commercial(place, args),
            "/raid" => self.start_raid(place, args),
            "/unraid" => self.cancel_raid(place, args),
            "/marker" => self.create_marker(place, args),
            "/clip" => self.clip(place, args),
            "/uptime" => self.show_uptime(place),
            "/poll" | "/prediction" => self.start_vote(place, name, args),
            "/endpoll" | "/cancelpoll" => self.end_poll(place, name),
            "/lockprediction" | "/cancelprediction" => self.end_prediction(place, name),
            "/completeprediction" => self.complete_prediction(place, args),
            "/follow" | "/unfollow" => {
                if let Place::Twitch(channel) = place {
                    let verb = &name[1..];
                    channel.add_system_message(&format!(
                        "Twitch has removed the ability to {verb} users through third-party \
                         applications. For more information, see \
                         https://github.com/Chatterino/chatterino2/issues/3076"
                    ));
                }
            }
            "/raw" if place.channel().is_twitch_channel() => {
                self.send_raw(&args.join(" "));
            }
            "/fakemsg" => self.fake_message(place, args),
            "/debug-update-to-no-stream" => match place {
                Place::Twitch(channel) => self.update_stream(channel, None),
                Place::Other(_) => {
                    place.say(&format!("The {name} command only works in Twitch channels"))
                }
            },
            "/unstable-set-user-color" => match (place, args) {
                (Place::Other(_), _) => place.say(&only_in_twitch(name)),
                (_, []) => place.say(&format!("Usage: {name} <TwitchUserID> [color]")),
                (_, [user_id, rest @ ..]) => {
                    let color = rest.first().copied().unwrap_or_default();
                    self.host.set_custom_user_color(user_id, color);
                }
            },
            "/debug-seventv-presence" => self.update_presence(place, args),
            "/debug-eventsub" => {
                let connections = self.connections.get();
                if let Some(event_sub) = connections.and_then(|c| c.event_sub.as_ref()) {
                    event_sub.log();
                }
            }
            "/debug-test" if args.first() == Some(&"pubsub-reconnect") => {
                let connections = self.connections.get();
                if let Some(pub_sub) = connections.and_then(|c| c.pub_sub.as_ref()) {
                    pub_sub.reconnect();
                }
            }
            "/debug-test" if args.first() == Some(&"7tv-reconnect") => {
                self.providers.reconnect_seventv(false);
            }
            "/debug-test" if args.first() == Some(&"7tv-reconnect-random") => {
                self.providers.reconnect_seventv(true);
            }
            "/debug-test" if args.first() == Some(&"timeout-irc") => {
                let time = now_ms() / 1000;
                self.handle_text(&format!(
                    "@tmi-sent-ts={time};room-id=117166826;user-id=11148817;badges=;badge-info=;\
                     flags=;user-type=;emotes=;target-user-id=11148817;ban-duration=1 \
                     :tmi.twitch.tv CLEARCHAT #testaccount_420 pajlada"
                ));
            }
            _ => return false,
        }
        true
    }

    // ---- what the commands share ----

    /// The channel of a command that works in Twitch channels, else says `refusal`.
    fn twitch<'a>(
        &self,
        place: &'a Place<Img, Set>,
        refusal: &str,
    ) -> Option<&'a Arc<TwitchChannel<Img, Set>>> {
        match place {
            Place::Twitch(channel) => Some(channel),
            Place::Other(_) => {
                place.say(refusal);
                None
            }
        }
    }

    /// What a command that asks Twitch for something needs. Without an account, says `refusal`.
    fn call(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        refusal: &str,
    ) -> Option<Call<Img, Set>> {
        if self.user().is_anonymous() {
            channel.add_system_message(refusal);
            return None;
        }
        Some(self.call_or_anonymous(channel))
    }

    /// The same for a command that also asks without an account.
    fn call_or_anonymous(&self, channel: &Arc<TwitchChannel<Img, Set>>) -> Call<Img, Set> {
        Call {
            channel: channel.clone(),
            room_id: channel.room_id(),
            user: self.user(),
        }
    }

    /// Does something in the background and shows what comes of it.
    fn answer<F>(&self, place: Place<Img, Set>, task: impl FnOnce(Arc<Self>) -> F + Send + 'static)
    where
        F: Future<Output = Option<Line>> + Send + 'static,
    {
        self.spawn(|server| async move {
            if let Some(line) = task(server.clone()).await {
                server.show(&place, &line);
            }
        });
    }

    fn show(&self, place: &Place<Img, Set>, line: &Line) {
        let mut message = self.builder.system_message(&line.text);
        message.timeout_user.clone_from(&line.about);
        let channel = place.channel();
        channel.add_message(Arc::new(message), MessageContext::Original, None);
    }

    /// Like [`Self::answer`], for a user by name. Says `unknown` if there is no such user.
    fn answer_about<F>(
        &self,
        place: Place<Img, Set>,
        name: &str,
        unknown: String,
        task: impl FnOnce(Arc<Self>, User) -> F + Send + 'static,
    ) where
        F: Future<Output = Option<Line>> + Send + 'static,
    {
        let name = name.to_owned();
        self.answer(place, |server| async move {
            match server.helix.get_user_by_name(&name).await {
                Ok(user) => task(server, user).await,
                Err(_) => Some(unknown.into()),
            }
        });
    }

    // ---- messages ----

    fn reply(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/reply")) else {
            return;
        };
        let [name, text @ ..] = args else {
            return place.say("Usage: /reply <username> <message>");
        };
        if text.is_empty() {
            return place.say("Usage: /reply <username> <message>");
        }
        let name = strip_channel_name(name).to_lowercase();
        let messages = channel.message_snapshot();
        let mut messages = messages.iter().rev();
        let Some(message) = messages.find(|line| line.login_name.to_lowercase() == name) else {
            return place.say("A message from that user wasn't found.");
        };
        self.send_message(channel.name(), &text.join(" "), Some(&message.id));
    }

    fn clear_chat(&self, place: &Place<Img, Set>) {
        let refusal = "You must be logged in to use the /clear command.";
        if let Some(channel) = self.twitch(place, &only_in_twitch("/clear"))
            && self.call(channel, refusal).is_some()
        {
            self.delete_message(channel, "");
        }
    }

    fn delete_one_message(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/delete")) else {
            return;
        };
        let Some(&id) = args.first() else {
            return place.say("Usage: /delete <msg-id> - Deletes the specified message.");
        };
        if !is_uuid(id) {
            return place.say(&format!("Invalid msg-id: \"{id}\""));
        }
        let message = channel.find_message_by_id(id);
        let is_streamers = message.is_some_and(|message| message.login_name == channel.name());
        if is_streamers && !channel.is_broadcaster() {
            return place.say(
                "You cannot delete the broadcaster's messages unless you are the broadcaster.",
            );
        }
        let refusal = "You must be logged in to use the /delete command.";
        if self.call(channel, refusal).is_some() {
            self.delete_message(channel, id);
        }
    }

    fn announce(
        &self,
        place: &Place<Img, Set>,
        color_name: &str,
        color: AnnouncementColor,
        args: &[&str],
    ) {
        let refusal = "This command can only be used in Twitch channels.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        if args.is_empty() {
            let highlight = match color_name {
                "" => "highlight".to_owned(),
                color => format!("{color} highlight"),
            };
            return place.say(&format!(
                "Usage: /announce{color_name} <message> - Call attention to your message with a \
                 {highlight}."
            ));
        }
        let refusal = format!("You must be logged in to use the /announce{color_name} command.");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        let text = args.join(" ");
        self.answer(place.clone(), move |server| async move {
            let (room_id, user_id) = (&call.room_id, &call.user.user_id);
            let sent = server
                .helix
                .send_chat_announcement(room_id, user_id, &text, color);
            let error = sent.await.err()?;
            Some(format!("Failed to send announcement - {}", reason(&error)).into())
        });
    }

    fn fake_message(&self, place: &Place<Img, Set>, args: &[&str]) {
        if !place.channel().is_twitch_channel() {
            return place.say(&only_in_twitch("/fakemsg"));
        }
        if args.is_empty() {
            return place.say(
                "Usage: /fakemsg (raw irc text) - injects raw irc text as if it was a message \
                 received from TMI",
            );
        }
        self.handle_text(&args.join(" "));
    }

    /// Acts as if Twitch had sent this line (`addFakeMessage`).
    fn handle_text(&self, line: &str) {
        if let Ok(line) = IrcMessage::parse(line) {
            self.handle_line(&line, now_ms());
        }
    }

    /// Tells 7TV that a user is here.
    fn update_presence(&self, place: &Place<Img, Set>, args: &[&str]) {
        let refusal = "/debug-seventv-presence must be used in a Twitch or Kick channel.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let now = Instant::now();
        let last = *lock(&self.last_presence);
        let since = last.map_or(PRESENCE_WAIT, |last| now - last);
        if since < PRESENCE_WAIT {
            let left = (PRESENCE_WAIT - since).as_secs();
            return place.say(&format!("Command is on cooldown, try in {left}s again."));
        }
        *lock(&self.last_presence) = Some(now);
        let own_id = self.seventv_user_id();
        let name = args.first().map(|name| (*name).to_owned());
        if name.is_none() {
            if self.user().is_anonymous() {
                return place.say("You must be logged in to update your presence.");
            }
            if own_id.is_empty() {
                return place.say("Your Twitch account is not connected with 7TV");
            }
        }
        let room_id = channel.room_id();
        self.answer(place.clone(), move |server| async move {
            let providers = &server.providers;
            let id = match name {
                None => own_id,
                Some(name) => {
                    let Ok(user) = server.helix.get_user_by_name(&name).await else {
                        return Some("Failed to find user.".to_owned().into());
                    };
                    match providers.seventv_user_id(Platform::Twitch, &user.id).await {
                        Ok(id) => id,
                        Err(error) => {
                            return Some(format!("Failed to find 7TV user: {error}").into());
                        }
                    }
                }
            };
            let sent = providers.send_seventv_activity(Platform::Twitch, &room_id, &id);
            let line = match sent.await {
                Ok(()) => "Updated presence.".to_owned(),
                Err(error) => format!("Failed to update presence: {error}"),
            };
            Some(line.into())
        });
    }

    // ---- whispers ----

    fn whisper(&self, place: &Place<Img, Set>, args: &[&str]) {
        let ([name, text @ ..], false) = (args, args.len() < 2) else {
            return place.say("Usage: /w <username> <message>");
        };
        if !self.is_logged_in() {
            return place.say("You must be logged in to send a whisper!");
        }
        if !place.channel().is_twitch_channel() {
            return;
        }
        let user = self.user();
        let (shown_name, text) = ((*name).to_owned(), text.join(" "));
        let unknown = "No user matching that username.".to_owned();
        let name = strip_channel_name(name);
        self.answer_about(place.clone(), name, unknown, |server, target| async move {
            let sent = server
                .helix
                .send_whisper(&user.user_id, &target.id, &text)
                .await;
            let Err(error) = sent else {
                server.add_whisper_user(&target.login);
                server.show_own_whisper(&user.username, &shown_name, &text);
                return None;
            };
            let reason = match error.kind {
                ErrorKind::NoVerifiedPhone => {
                    "Due to Twitch restrictions, you are now required to have a verified phone \
                     number to send whispers. You can add a phone number in Twitch settings. \
                     https://www.twitch.tv/settings/security"
                }
                ErrorKind::RecipientBlockedUser => {
                    "The recipient doesn't allow whispers from strangers or you directly."
                }
                ErrorKind::WhisperSelf => "You cannot whisper yourself.",
                ErrorKind::Ratelimited => {
                    "You may only whisper a maximum of 40 unique recipients per day. Within the \
                     per day limit, you may whisper a maximum of 3 whispers per second and a \
                     maximum of 100 whispers per minute."
                }
                _ => reason(&error),
            };
            Some(format!("Failed to send whisper - {reason}").into())
        });
    }

    /// Remembers somebody who whispered with the user, to complete their name.
    pub(super) fn add_whisper_user(&self, login: &str) {
        lock(&self.whisper_users).insert(login.to_lowercase());
    }

    /// The login names of those who whispered with the user.
    pub fn whisper_users(&self) -> HashSet<String> {
        lock(&self.whisper_users).clone()
    }

    /// Shows a whisper that the user sent (`appendWhisperMessageWordsLocally`).
    fn show_own_whisper(&self, from: &str, to: &str, text: &str) {
        let time = self.host.time_of_day(now_ms());
        let flags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION | MessageFlags::WHISPER;
        let mut builder = start(time, flags);
        let bold = |name: &str| {
            MessageElement::text(
                name,
                MessageElementFlags::TEXT,
                MessageColor::Text,
                FontStyle::ChatMediumBold,
            )
        };
        builder.append(bold(from));
        builder.append(system_text("->"));
        builder.append(bold(&format!("{to}:")));
        let account_emotes = self.account_emotes();
        let [bttv, ffz, _] = self.providers.global_emotes();
        for word in text.split(' ') {
            let emote = [&account_emotes.emotes, &bttv, &ffz]
                .iter()
                .find_map(|emotes| emotes.0.get(word).cloned());
            if let Some(emote) = emote {
                builder.append(MessageElement::emote(
                    emote,
                    MessageElementFlags::EMOTE,
                    MessageColor::Text,
                ));
                continue;
            }
            for part in self.host.parse_emoji(word) {
                match part {
                    WordPart::Emoji(emoji) => {
                        builder.append(MessageElement::emote(
                            emoji,
                            MessageElementFlags::EMOJI_ALL,
                            MessageColor::Text,
                        ));
                    }
                    WordPart::Text(text) => match link_parser::parse(&text) {
                        Some(link) => builder.add_link(&link, &text),
                        None => {
                            builder.append(MessageElement::text(
                                &text,
                                MessageElementFlags::TEXT,
                                MessageColor::Text,
                                FontStyle::ChatMedium,
                            ));
                        }
                    },
                }
            }
        }
        // C++ leaves these empty.
        let message: Message<Img, Set> = finish(builder, String::new());
        message.flags.remove(MessageFlags::SYSTEM);
        self.add_whisper(&Arc::new(message), MessageFlags::empty());
    }

    // ---- users ----

    fn update_color(&self, place: &Place<Img, Set>, args: &[&str]) {
        if !place.channel().is_twitch_channel() {
            return place.say(&only_in_twitch("/color"));
        }
        let user = self.user();
        if user.is_anonymous() {
            return place.say("You must be logged in to use the /color command.");
        }
        let choices = format!(
            "olor must be one of Twitch's supported colors ({}) or a hex code (#000000) if you \
             have Turbo or Prime.",
            COLORS.join(", ")
        );
        let Some(color) = args.first() else {
            return place.say(&format!("Usage: /color <color> - C{choices}"));
        };
        let color = clean_color_name(color);
        self.answer(place.clone(), move |server| async move {
            let updated = server
                .helix
                .update_user_chat_color(&user.user_id, &color)
                .await;
            let Err(error) = updated else {
                return Some(format!("Your color has been changed to {color}.").into());
            };
            let reason = match error.kind {
                ErrorKind::InvalidColor => format!("C{choices}"),
                ErrorKind::Forwarded => format!("{}.", error.message),
                _ => reason(&error).to_owned(),
            };
            Some(format!("Failed to change color to {color} - {reason}").into())
        });
    }

    /// `/block` and `/unblock`.
    fn change_block(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let verb = name.trim_start_matches('/');
        let Some(channel) = self.twitch(place, &only_in_twitch(name)) else {
            return;
        };
        let Some(target) = args.first() else {
            return place.say(&format!("Usage: {name} <user>"));
        };
        let refusal = format!("You must be logged in to {verb} someone!");
        if self.call(channel, &refusal).is_none() {
            return;
        }
        let target = strip_channel_name(target).to_owned();
        let is_block = verb == "block";
        let failed = format!("User {target} couldn't be {verb}ed");
        let unknown = format!("{failed}, no user with that name found!");
        let name = target.clone();
        self.answer_about(
            place.clone(),
            &name,
            unknown,
            move |server, user| async move {
                let (blocks, helix) = (&server.blocks, &server.helix);
                let changed = if is_block {
                    blocks.block(helix, &user.id, &user.login).await
                } else {
                    blocks.unblock(helix, &user.id, &user.login).await
                };
                let line = match changed {
                    Ok(()) if is_block => format!("You successfully blocked user {target}"),
                    Ok(()) => format!("You successfully unblocked user {target}"),
                    Err(_) => format!("{failed}, an unknown error occurred!"),
                };
                Some(line.into())
            },
        );
    }

    // ---- pins ----

    fn pin(&self, place: &Place<Img, Set>, args: &[&str]) {
        let refusal = "The /pin command only works in Twitch channels";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let refusal = "You must be logged in to pin messages!";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        if matches!(args, ["-h" | "--help"]) {
            return place.say(
                "Pin a chat message or show the currently pinned one.Usage: /pin [--duration \
                 <seconds|until-end|none>] [message]... OR /pin --id <message-id> [--duration \
                 <seconds|until-end|none>]",
            );
        }
        if args.is_empty() {
            return self.show_pin(call);
        }
        const ID: usize = 0;
        const DURATION: usize = 1;
        let options = Options::parse(args, &[&["id"], &["d", "duration"]], false);
        let duration = options.value(DURATION);
        let until_end = matches!(duration, "until-end" | "none");
        let duration = if duration.is_empty() || until_end {
            None
        } else {
            let seconds = parse_duration_to_seconds(duration, 1);
            let seconds = u64::try_from(seconds).ok().filter(|seconds| *seconds > 0);
            let Some(seconds) = seconds else {
                return place.say("Duration must be positive.");
            };
            Some(Duration::from_secs(seconds))
        };
        let text = options.positional.join(" ");
        if options.is_set(ID) {
            if !text.is_empty() {
                return place.say("No positional arguments can be specified when using --id.");
            }
            let id = options.value(ID);
            if !id.is_empty() {
                return self.pin_message(channel, id, duration, "", false);
            }
            return self.send_pin(call, text, duration);
        }
        let duration = duration.or((!until_end).then_some(SENT_PIN_DURATION));
        self.send_pin(call, text, duration);
    }

    /// Sends a message that is pinned.
    fn send_pin(&self, call: Call<Img, Set>, text: String, duration: Option<Duration>) {
        let place = Place::Twitch(call.channel.clone());
        if text.is_empty() {
            return place.say("You can't pin an empty message.");
        }
        let message = SendMessage {
            broadcaster_id: call.room_id,
            sender_id: call.user.user_id.clone(),
            message: text.clone(),
            reply_parent_message_id: String::new(),
            pin: true,
        };
        self.answer(place, move |server| async move {
            let sent = match server.helix.send_chat_message(&message).await {
                Ok(sent) if sent.is_sent => sent,
                Ok(sent) => {
                    let reason = sent.drop_reason.map(|reason| reason.message);
                    let reason = reason.unwrap_or("Your message was not pinned.".to_owned());
                    return Some(reason.into());
                }
                Err(error) => {
                    let message = message_or_empty(&error);
                    let line = match error.kind {
                        ErrorKind::BadRequest => format!("Failed to pin message: {message}"),
                        ErrorKind::Forbidden => {
                            "You are not allowed to pin messages in this channel.".to_owned()
                        }
                        ErrorKind::MessageTooLarge => "Your message was too long.".to_owned(),
                        ErrorKind::UserMissingScope => MISSING_SCOPE.to_owned(),
                        ErrorKind::Forwarded => message.to_owned(),
                        _ => format!("Unknown error: {message}"),
                    };
                    return Some(line.into());
                }
            };
            if duration == Some(SENT_PIN_DURATION) {
                let time = server.host.time_of_day(now_ms());
                let line = Arc::new(pinned_message(&text, &sent.id, time));
                (call.channel).add_message(line, MessageContext::Original, None);
            } else {
                server.pin_message(&call.channel, &sent.id, duration, &text, true);
            }
            None
        });
    }

    fn show_pin(&self, call: Call<Img, Set>) {
        let place = Place::Twitch(call.channel.clone());
        self.answer(place, |server| async move {
            let (helix, channel) = (&server.helix, &call.channel);
            let pin = helix.get_pinned_chat_message(&call.room_id, &call.user.user_id);
            let pin = match pin.await {
                Ok(Some(pin)) => pin,
                Ok(None) => return Some("There is no pinned message.".to_owned().into()),
                Err(error) => {
                    return Some(format!("Failed to get pinned message: {error}").into());
                }
            };
            let now = now_ms();
            let color = |user: &str| channel.chatters().user_color(user);
            let time = server.host.time_of_day(now);
            let line = current_pin_message(&pin, channel.name(), color, now / 1000, time);
            channel.add_message(Arc::new(line), MessageContext::Original, None);
            None
        });
    }

    fn unpin(&self, place: &Place<Img, Set>, args: &[&str]) {
        let refusal = "The /unpin command only works in Twitch channels";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let refusal = "You must be logged in to unpin messages!";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        if let Some(id) = args.first() {
            return self.unpin_message(channel, id);
        }
        self.answer(place.clone(), |server| async move {
            let helix = &server.helix;
            let pin = helix.get_pinned_chat_message(&call.room_id, &call.user.user_id);
            match pin.await {
                Ok(Some(pin)) => {
                    server.unpin_message(&call.channel, &pin.message_id);
                    None
                }
                Ok(None) => Some("There is no pinned message".to_owned().into()),
                Err(error) => Some(format!("Failed to get pinned message: {error}").into()),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::is_uuid;

    #[test]
    fn message_ids() {
        assert!(is_uuid("0f8fad5b-d9cb-469f-a165-70867728950e"));
        assert!(is_uuid("{0F8FAD5B-d9cb-469f-a165-70867728950e}"));
        for wrong in [
            "",
            "abc",
            "00000000-0000-0000-0000-000000000000",
            "0f8fad5bd9cb-469f-a165-70867728950e",
            "0f8fad5b-d9cb-469f-a165-70867728950g",
        ] {
            assert!(!is_uuid(wrong), "{wrong}");
        }
    }
}
