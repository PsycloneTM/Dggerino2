// SPDX-License-Identifier: MIT
//! What the user card has for users of Twitch: what Twitch, 7TV and others know of them, blocking
//! and moderating them. Ports the Twitch parts of `UserInfoPopup`. Owner: WP-410.

use app_core::window_layout::SplitDescriptor;
use chat_images::Image;
use chat_model::channel::ChannelType;
use chat_util::aliases::Url;
use chat_util::format_time::format_long_friendly_duration;
use chat_util::helpers::localize_number;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, EntityId, Stateful, Window, div, img, rgb, rgba};
use twitch_helix::User;

use super::kick_card::LEAST_TIMEOUT;
use super::user_card::{
    AVATAR_SIZE, LOADING, MenuAction, Seventv, UNAVAILABLE, UserCard, local_date,
};
use super::{ChatWindow, Place, PopupKind, change_channel, editors, surfaces::MAIN, tabs};
use crate::more_settings::{PRONOUNS, SEVENTV_AVATARS};
use crate::twitch::{CardFact, CardRequest, Chat, Listening, MessagesChange};

const TIMEOUTS: &str = "/timeouts/timeoutButtons";
pub(super) const NOT_OPEN: &str = "A usercard can only be displayed for a channel that is currently opened in \
                        Chatterino.";
/// What the row of the moderation buttons needs, with the card's margins, before the zoom.
pub(super) const MODERATION_WIDTH: f32 = 434.0;

/// Whether the user of a card is known by now.
enum Known {
    Loading,
    Missing,
    User(Box<User>),
}

/// The names and ID in the first line of a card.
pub(super) struct Names {
    pub(super) name: String,
    /// One more, beside it.
    pub(super) other: Option<String>,
    /// How many watch the user's stream, if they are live.
    pub(super) viewers: Option<i64>,
    pub(super) id: Option<String>,
    /// What stands there without one.
    pub(super) no_id: String,
}

/// What the lines under the names say. Days come with how long ago they were.
pub(super) struct Details {
    /// There is no such user.
    pub(super) missing: bool,
    pub(super) followers: Option<String>,
    pub(super) created: Option<(String, String)>,
    pub(super) following: Option<(String, String)>,
    pub(super) subscription: String,
}

pub(super) struct TwitchCard {
    /// The chat that the card is about.
    chat: Chat,
    /// The chat that it was opened in, which is told of blocking.
    opened_in: Chat,
    user: Known,
    followers: Option<i64>,
    /// How many watch the user's stream, if they are live.
    viewers: Option<i64>,
    followed_at: String,
    subscription: String,
    /// `None` if the card doesn't show them.
    pronouns: Option<String>,
    /// Twitch was asked to block or unblock them.
    blocking: bool,
    /// The question whether to block them is open.
    pub(super) asking: bool,
    _listening: Option<Listening>,
}

impl TwitchCard {
    fn known(&self) -> Option<&User> {
        match &self.user {
            Known::User(user) => Some(user),
            Known::Loading | Known::Missing => None,
        }
    }

    /// The user's ID, for the notes.
    pub(super) fn user_id(&self) -> Option<&str> {
        self.known().map(|user| user.id.as_str())
    }

    /// The name of the chat that it is about.
    pub(super) fn chat_name(&self) -> &str {
        self.chat.channel().name()
    }

    pub(super) fn messages(&self) -> Vec<super::ChatMessage> {
        self.chat.channel().message_snapshot()
    }

    /// The name for the window's title.
    pub(super) fn display_name(&self) -> Option<&str> {
        self.known().map(|user| user.display_name.as_str())
    }
}

/// Where a click on the picture goes.
pub(super) fn channel_url(login: &str) -> String {
    format!("https://www.twitch.tv/{}", login.to_lowercase())
}

/// The seconds of a timeout button (`calculateTimeoutDuration`).
fn timeout_seconds(unit: &str, count: u32) -> u64 {
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 604_800,
        _ => 0,
    };
    u64::from(count) * seconds
}

/// Whether a card opened in a chat of this kind has a page on Twitch.
fn has_popout_card(kind: ChannelType) -> bool {
    !matches!(
        kind,
        ChannelType::TwitchLive | ChannelType::TwitchWhispers | ChannelType::Misc
    )
}

/// The day of a time as Twitch writes it, and how long ago that was.
fn day_and_age(time: &str) -> Option<(String, String)> {
    day_and_age_at(time.parse().ok()?)
}

/// The same for a Unix time in milliseconds.
pub(super) fn day_and_age_of(time_ms: i64) -> Option<(String, String)> {
    day_and_age_at(jiff::Timestamp::from_millisecond(time_ms).ok()?)
}

fn day_and_age_at(time: jiff::Timestamp) -> Option<(String, String)> {
    let age = format_long_friendly_duration(time, jiff::Timestamp::now());
    Some((local_date(time), format!("{age} ago")))
}

/// What the hotkey `execModeratorAction` runs on `name`; `timeouts` are the buttons.
fn moderation_line(argument: &str, name: &str, timeouts: &[(String, u32)]) -> Option<String> {
    Some(match argument {
        "ban" => format!("/ban {name}"),
        "unban" => format!("/unban {name}"),
        number => {
            let index = number.parse::<usize>().ok()?.checked_sub(1)?;
            let (unit, count) = timeouts.get(index)?;
            // a number alone would be minutes on Kick
            format!("/timeout {name} {}s", timeout_seconds(unit, *count))
        }
    })
}

impl ChatWindow {
    /// Shows the card of a user of Twitch: a name, or `id:` and an ID. `channel` is where their
    /// message was sent, and `view` the chat that was clicked.
    pub(super) fn open_twitch_card(
        &mut self,
        user: &str,
        channel: &str,
        view: EntityId,
        cx: &mut Context<Self>,
    ) {
        let of_card = self
            .user_card
            .as_ref()
            .filter(|_| view == self.card_view.entity_id());
        let (pane, opened_in) =
            match of_card.and_then(|card| Some((card.pane, card.twitch.as_ref()?))) {
                // a name in the messages of a card
                Some((pane, card)) => (pane, Some(card.opened_in.clone())),
                None => {
                    let twitch = self.pane_of(view).and_then(|pane| pane.twitch.as_ref());
                    let chat = twitch.map(|twitch| twitch.chat.clone());
                    (Some(view), chat.or_else(|| self.active_twitch()))
                }
            };
        let named = self.open_twitch_channel(channel);
        let (Some(chat), Some(opened_in)) = (
            named.clone().or_else(|| opened_in.clone()),
            opened_in.or(named),
        ) else {
            return;
        };
        self.show_twitch_card(user, chat, opened_in, pane, cx);
    }

    /// The channel of Twitch with this name, if a split shows it.
    fn open_twitch_channel(&self, name: &str) -> Option<Chat> {
        self.twitch.as_ref()?.server.channel(name).map(Chat::Twitch)
    }

    /// The command `/usercard`.
    pub(super) fn run_user_card(
        &mut self,
        user: &str,
        channel: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(slug) = self.active_kick() {
            return self.run_kick_user_card(user, channel, slug, cx);
        }
        let chat = match channel {
            Some(name) => match self.open_twitch_channel(&name.to_lowercase()) {
                Some(chat) => Some(chat),
                None => return self.notice(NOT_OPEN, cx),
            },
            None => self.active_twitch(),
        };
        match chat {
            Some(chat) => {
                let pane = Some(self.view.entity_id());
                self.show_twitch_card(user, chat.clone(), chat, pane, cx);
            }
            None => self.open_user_card(user, cx),
        }
    }

    fn show_twitch_card(
        &mut self,
        user: &str,
        chat: Chat,
        opened_in: Chat,
        pane: Option<EntityId>,
        cx: &mut Context<Self>,
    ) {
        let flag = |path, default| {
            let value = self.saved_value(path);
            value.and_then(|value| value.as_bool()).unwrap_or(default)
        };
        let pronouns = flag(PRONOUNS, false);
        let seventv = flag(SEVENTV_AVATARS, true);
        let number = self.cards;
        self.cards += 1;
        let listening = self.twitch.as_ref().map(|twitch| {
            twitch.ask_for_card(CardRequest {
                card: number,
                user: user.to_owned(),
                channel: match &chat {
                    Chat::Twitch(channel) => Some(channel.clone()),
                    Chat::Special(_) => None,
                },
                pronouns,
                seventv,
            });
            twitch.listen(self.card_view.entity_id(), &chat)
        });
        let mut card = self.new_card(user, pane);
        card.number = Some(number);
        card.twitch = Some(Box::new(TwitchCard {
            chat,
            opened_in,
            user: Known::Loading,
            followers: None,
            viewers: None,
            followed_at: String::new(),
            subscription: String::new(),
            pronouns: pronouns.then(|| LOADING.to_owned()),
            blocking: false,
            asking: false,
            _listening: listening,
        }));
        self.show_card(card, cx);
    }

    /// Something about the user of card `number` arrived.
    pub(super) fn card_fact(&mut self, number: u64, fact: CardFact, cx: &mut Context<Self>) {
        let card = self.user_card.as_mut();
        let Some(card) = card.filter(|card| card.number == Some(number)) else {
            return;
        };
        let fact = match fact {
            // users of Kick have it too
            CardFact::Seventv { id, avatar } => {
                let known = card.avatar.as_ref().map(|(photo, _)| photo);
                let picture = Some(avatar)
                    .filter(|avatar| !avatar.is_empty() && known != Some(avatar))
                    .map(|avatar| {
                        let url = Url::from(avatar.as_str());
                        (avatar, Image::from_autoscaled_url(&url, AVATAR_SIZE))
                    });
                let shown = picture.is_some();
                card.seventv = Some(Seventv { id, picture, shown });
                cx.notify();
                return;
            }
            fact => fact,
        };
        let Some(twitch) = &mut card.twitch else {
            return;
        };
        match fact {
            CardFact::User(None) => twitch.user = Known::Missing,
            CardFact::User(Some(user)) => {
                let by_id = card.nick.starts_with("id:");
                if by_id {
                    card.nick.clone_from(&user.login);
                }
                let photo = user.profile_image_url.clone();
                if !photo.is_empty() {
                    let image = Image::from_autoscaled_url(&Url::from(photo.as_str()), AVATAR_SIZE);
                    card.avatar = Some((photo, image));
                }
                twitch.user = Known::User(user);
                if by_id {
                    let nick = card.nick.clone();
                    let ignored = self.ignored(&nick);
                    if let Some(card) = &mut self.user_card {
                        card.ignored = ignored;
                    }
                    self.fill_card_messages(cx);
                }
                self.load_card_notes();
            }
            CardFact::Followers(count) => twitch.followers = Some(count),
            CardFact::Live(viewers) => twitch.viewers = viewers,
            CardFact::Subscription(line) => twitch.subscription = line,
            CardFact::Following(since) => twitch.followed_at = since,
            CardFact::Pronouns(pronouns) => {
                twitch.pronouns = Some(match pronouns.as_str() {
                    "" => "(unspecified)".to_owned(),
                    _ => pronouns,
                });
            }
            // taken above
            CardFact::Seventv { .. } => {}
            CardFact::BlockChanged => twitch.blocking = false,
        }
        cx.notify();
    }

    /// The channel of the card has other messages.
    pub(super) fn card_messages_changed(&mut self, change: MessagesChange, cx: &mut Context<Self>) {
        if self
            .user_card
            .as_ref()
            .is_none_or(|card| card.twitch.is_none())
        {
            return;
        }
        match change {
            MessagesChange::Added(message, _) => {
                if !super::twitch::holds(&self.card_view, &message, cx) {
                    self.add_card_message(&message, cx);
                }
            }
            MessagesChange::Replaced {
                previous,
                replacement,
            } => self
                .card_view
                .update(cx, |view, cx| view.replace(&previous, replacement, cx)),
            MessagesChange::Reloaded => self.fill_card_messages(cx),
            // the card keeps them
            MessagesChange::Cleared => {}
        }
    }

    /// Whether the card is the user's own.
    fn is_own_card(&self, card: &UserCard) -> bool {
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        user.is_some_and(|user| user.username.eq_ignore_ascii_case(&card.nick))
    }

    /// Whether the card has buttons for timeouts and bans.
    pub(super) fn card_moderates(&self, card: &UserCard) -> bool {
        if let Some(kick) = &card.kick {
            return self.kick_card_moderates(card, kick);
        }
        let Some(Chat::Twitch(channel)) = card.twitch.as_ref().map(|card| &card.chat) else {
            return false;
        };
        channel.channel().has_mod_rights() && !self.is_own_card(card)
    }

    /// Whether the user may make this one a moderator or VIP.
    fn card_promotes(&self, card: &UserCard) -> bool {
        let Some(Chat::Twitch(channel)) = card.twitch.as_ref().map(|card| &card.chat) else {
            return false;
        };
        let user = self.twitch.as_ref().map(|twitch| twitch.server.user());
        let user = user.unwrap_or_default();
        user.username.eq_ignore_ascii_case(channel.name()) && !self.is_own_card(card)
    }

    fn timeout_buttons(&self) -> Vec<(String, u32)> {
        editors::timeouts(self.saved_value(TIMEOUTS).as_ref()).to_vec()
    }

    /// Runs `line` in the chat of the card, as if the user had typed it there.
    fn run_in_card_chat(&mut self, line: &str, cx: &mut Context<Self>) {
        let Some(card) = &self.user_card else {
            return;
        };
        let place = match (&card.twitch, &card.kick) {
            (Some(card), _) => Place::Twitch(card.chat.clone()),
            (_, Some(card)) => Place::Kick(card.slug.clone()),
            _ => Place::Dgg,
        };
        let before = self.acting_in.replace(place);
        if let Some(line) = self.execute(line, cx)
            && !line.is_empty()
        {
            self.say(line, None, cx);
        }
        self.acting_in = before;
    }

    /// The hotkey `execModeratorAction` in the card's window.
    pub(super) fn card_moderation_hotkey(&mut self, argument: &str, cx: &mut Context<Self>) {
        let Some(card) = &self.user_card else {
            return;
        };
        let line = moderation_line(argument, &card.nick, &self.timeout_buttons());
        if let Some(line) = line {
            self.run_in_card_chat(&line, cx);
        }
    }

    // ---- blocking ----

    fn toggle_blocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(card), Some(twitch)) = (&mut self.user_card, &self.twitch) else {
            return;
        };
        let nick = card.nick.clone();
        let (Some(number), Some(of_twitch)) = (card.number, card.twitch.as_mut()) else {
            return;
        };
        let Some(user) = of_twitch.known().cloned() else {
            return;
        };
        if of_twitch.blocking || of_twitch.asking {
            return;
        }
        if twitch.server.blocks().has_id(&user.id) {
            of_twitch.blocking = true;
            twitch.set_blocked(number, &of_twitch.opened_in, &user, false);
            cx.notify();
            return;
        }
        of_twitch.asking = true;
        let question = format!(
            "Blocking {nick} can cause unintended side-effects like unfollowing.\n\nAre you sure \
             you want to block {nick}?"
        );
        let title = format!("Blocking {nick}");
        let answer = self.ask(&title, &question, ["Yes", "Cancel"], window, cx);
        cx.spawn(async move |this, cx| {
            let yes = matches!(answer.await, Ok(0));
            // fails only once the window is gone
            let _ = this.update(cx, |this: &mut Self, cx| {
                let (Some(card), Some(twitch)) = (&mut this.user_card, &this.twitch) else {
                    return;
                };
                if card.number != Some(number) {
                    return;
                }
                let Some(card) = &mut card.twitch else {
                    return;
                };
                card.asking = false;
                if yes {
                    card.blocking = true;
                    twitch.set_blocked(number, &card.opened_in, &user, true);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The checkbox that blocks the user, first in the middle row.
    fn block_box(&self, card: &TwitchCard, cx: &mut Context<Self>) -> Stateful<Div> {
        let server = self.twitch.as_ref().map(|twitch| &twitch.server);
        let blocked = card
            .known()
            .is_some_and(|user| server.is_some_and(|server| server.blocks().has_id(&user.id)));
        let ready = card.known().is_some() && !card.blocking;
        self.checkbox("usercard-block", "Block", blocked)
            .h(self.scaled(20.0))
            .pr(self.scaled(6.0))
            .when(!ready, |check| check.opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_blocked(window, cx)))
    }

    /// What Twitch cards have in the middle row before and after what all cards have.
    pub(super) fn twitch_actions(
        &self,
        card: &UserCard,
        twitch: &TwitchCard,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let mut before = Vec::new();
        if !self.is_own_card(card) {
            before.push(self.block_box(twitch, cx).into_any_element());
        }
        let mut after = Vec::new();
        let kind = twitch.opened_in.channel().channel_type();
        if has_popout_card(kind) {
            let url = format!(
                "https://www.twitch.tv/popout/{}/viewercard/{}",
                twitch.chat_name(),
                card.nick
            );
            after.push(
                self.flat_button("usercard-popout", "Usercard")
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
                    .into_any_element(),
            );
        }
        if self.card_promotes(card) {
            let buttons = [
                ("usercard-mod", "buttons/mod.png", "/mod"),
                ("usercard-unmod", "buttons/unmod.png", "/unmod"),
                ("usercard-vip", "buttons/vip.png", "/vip"),
                ("usercard-unvip", "buttons/unvip.png", "/unvip"),
            ];
            for (id, picture, command) in buttons {
                let line = format!("{command} {}", card.nick);
                after.push(
                    self.picture_button(id, picture, 30.0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_in_card_chat(&line, cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        (before, after)
    }

    /// A `PixmapButton`, `side` wide and high with a margin of 3.
    fn picture_button(&self, id: &'static str, picture: &'static str, side: f32) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .flex_none()
            .size(self.scaled(side))
            .p(self.scaled(3.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(img(picture).size_full())
    }

    /// The row with the timeouts and bans (`TimeoutWidget`).
    pub(super) fn moderation_row(&self, card: &UserCard, cx: &mut Context<Self>) -> Div {
        let titled = |title: &'static str, buttons: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(self.scaled(6.0))
                .child(div().text_color(rgb(0xbb_bb_bb)).child(title))
                .child(div().flex().children(buttons))
        };
        let nick = &card.nick;
        let picture = |id, picture, line: String, cx: &mut Context<Self>| {
            self.picture_button(id, picture, 32.0)
                .border_1()
                .border_color(rgba(0xff_ff_ff_7f))
                .on_click(cx.listener(move |this, _, _, cx| this.run_in_card_chat(&line, cx)))
                .into_any_element()
        };
        let hover = self.color("splits.messageSeperator");
        let least = card.kick.as_ref().map_or(0, |_| LEAST_TIMEOUT);
        let timeouts = self.timeout_buttons();
        let timeouts = timeouts
            .iter()
            .filter(|(unit, count)| timeout_seconds(unit, *count) >= least);
        let timeouts = timeouts.enumerate().map(|(index, (unit, count))| {
            let line = format!("/timeout {nick} {}s", timeout_seconds(unit, *count));
            div()
                .id(("usercard-timeout", index))
                .flex_none()
                .w(self.scaled(40.0))
                .h(self.scaled(32.0))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(rgba(0xff_ff_ff_50))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(format!("{count}{unit}"))
                .on_click(cx.listener(move |this, _, _, cx| this.run_in_card_chat(&line, cx)))
                .into_any_element()
        });
        let timeouts = timeouts.collect();
        let unban = picture(
            "usercard-unban",
            "buttons/unban.png",
            format!("/unban {nick}"),
            cx,
        );
        let ban = picture(
            "usercard-ban",
            "buttons/ban.png",
            format!("/ban {nick}"),
            cx,
        );
        div()
            .flex()
            .justify_center()
            .gap(self.scaled(16.0))
            .child(titled("Unban", vec![unban]))
            .child(titled("Timeouts", timeouts))
            .child(titled("Ban", vec![ban]))
    }

    /// The names and ID in the first line: what to show, and what to copy.
    pub(super) fn twitch_names_line(
        &self,
        card: &UserCard,
        twitch: &TwitchCard,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let user = twitch.known();
        // a name in another script stands beside the login name
        let localized = user.filter(|user| user.display_name.to_lowercase() != user.login);
        let name = match user {
            Some(user) if localized.is_none() => user.display_name.clone(),
            _ => card.nick.clone(),
        };
        let names = Names {
            name,
            other: localized.map(|user| user.display_name.clone()),
            viewers: twitch.viewers,
            id: user.map(|user| user.id.clone()),
            no_id: match &twitch.user {
                Known::Missing => format!("ID {UNAVAILABLE}"),
                _ => format!("ID: {LOADING}"),
            },
        };
        self.names_line(names, cx)
    }

    pub(super) fn names_line(&self, names: Names, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Names {
            name,
            other,
            viewers,
            id,
            no_id,
        } = names;
        let mut line = vec![self.card_name(name.clone()).into_any_element()];
        if let Some(viewers) = viewers {
            let dot = div()
                .id("usercard-live")
                .flex_none()
                .size(self.scaled(5.0))
                .mr(self.scaled(1.0))
                .rounded_full()
                .bg(self.color("tabs.liveIndicator"));
            let tip = format!("Live with {} viewers", localize_number(viewers));
            line.push(self.with_tip(dot, tip).into_any_element());
        }
        let copy = self.copy_button("usercard-copy-name", "Copy name", name, cx);
        line.push(copy.into_any_element());
        if let Some(name) = other {
            line.push(div().flex_1().into_any_element());
            line.push(self.card_name(name.clone()).into_any_element());
            let copy = self.copy_button("usercard-copy-localized", "Copy localized name", name, cx);
            line.push(copy.into_any_element());
        }
        line.push(div().flex_1().into_any_element());
        let shown = id.as_ref().map_or(no_id, |id| format!("ID: {id}"));
        line.push(self.card_id(shown).into_any_element());
        if let Some(id) = id {
            let copy = self.copy_button("usercard-copy-id", "Copy ID", id, cx);
            line.push(copy.into_any_element());
        }
        line
    }

    /// The lines under the name.
    pub(super) fn twitch_details(&self, twitch: &TwitchCard) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        if let Some(pronouns) = &twitch.pronouns {
            let line = div().min_h(self.scaled(16.0));
            let line = line.child(format!("Pronouns: {pronouns}"));
            lines.push(line.into_any_element());
        }
        let known = twitch.known();
        lines.extend(self.detail_lines(Details {
            missing: matches!(twitch.user, Known::Missing),
            followers: twitch.followers.map(localize_number),
            created: known.and_then(|user| day_and_age(&user.created_at)),
            following: day_and_age(&twitch.followed_at),
            subscription: twitch.subscription.clone(),
        }));
        lines
    }

    pub(super) fn detail_lines(&self, details: Details) -> Vec<AnyElement> {
        // the C++ keeps the room of empty labels
        let row = self.scaled(16.0);
        let line = |text: String| div().min_h(row).child(text).into_any_element();
        let missing = details.missing;
        let followers = match details.followers {
            _ if missing => UNAVAILABLE.to_owned(),
            count => count.unwrap_or_default(),
        };
        let mut lines = Vec::new();
        lines.push(line(format!("Followers: {followers}")));
        lines.push(match details.created {
            Some((day, age)) => {
                let created = div()
                    .id("usercard-created")
                    .child(format!("Created: {day}"));
                self.with_tip(created, age).into_any_element()
            }
            None if missing => line(format!("Created: {UNAVAILABLE}")),
            None => line("Created: ".to_owned()),
        });
        lines.push(match details.following {
            Some((day, age)) => {
                let since = format!("❤ Following since {day}");
                let since = div().id("usercard-following").min_h(row).child(since);
                self.with_tip(since, age).into_any_element()
            }
            None => line(String::new()),
        });
        lines.push(line(details.subscription));
        lines
    }

    /// The button under the picture that goes between that of the site and that of 7TV.
    pub(super) fn switch_picture(
        &self,
        card: &UserCard,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let seventv = card.seventv.as_ref()?;
        seventv.picture.as_ref()?;
        let label = match (seventv.shown, &card.kick) {
            (false, _) => "Show 7TV",
            (true, None) => "Show Twitch",
            (true, Some(_)) => "Show Kick",
        };
        // a press on it must not move the window, as one beside it does
        let button = self.flat_button("usercard-switch-avatar", label).occlude();
        Some(button.on_click(cx.listener(|this, _, _, cx| {
            let card = this.user_card.as_mut();
            if let Some(seventv) = card.and_then(|card| card.seventv.as_mut()) {
                seventv.shown = !seventv.shown;
                cx.notify();
            }
        })))
    }

    /// Opens a channel in a new tab of the main window.
    pub(super) fn open_in_new_tab(&mut self, split: SplitDescriptor, cx: &mut Context<Self>) {
        self.in_window(MAIN, |this| {
            this.change_tabs(cx, |book| {
                let id = book.add(tabs::empty_tab());
                tabs::insert_split(book, id, split);
                book.select(id);
            });
        });
    }

    /// Runs `action` in the window that has the split with this view, or else in the main one.
    pub(super) fn in_window_of(
        &self,
        view: Option<EntityId>,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let holds = |panes: &std::collections::HashMap<_, Vec<Option<super::panes::Pane>>>| {
            let mut panes = panes.values().flatten().flatten();
            panes.any(|pane| Some(pane.view.entity_id()) == view)
        };
        let parked = self.parked.iter().find(|surface| holds(&surface.panes));
        let id = match parked {
            Some(surface) => surface.id,
            None if holds(&self.panes) => self.current,
            None => MAIN,
        };
        let popup = self
            .popups
            .iter()
            .find(|(kind, _)| *kind == PopupKind::Window(id));
        let action = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.in_window(id, |this| action(this, window, cx));
        };
        let Some(popup) = popup.and_then(|(_, handle)| *handle) else {
            return self.in_main(cx, action);
        };
        let chat = cx.entity();
        cx.defer(move |cx| {
            // fails if it was closed
            let _ = popup.update(cx, |_, window, cx| {
                chat.update(cx, |chat, cx| action(chat, window, cx));
            });
        });
    }
}

/// The picture's menu, once it has an address.
pub(super) fn avatar_menu(card: &UserCard) -> Vec<(&'static str, MenuAction)> {
    let Some((photo, _)) = card.picture() else {
        return Vec::new();
    };
    let login = card.nick.to_lowercase();
    let (split, page) = match &card.kick {
        Some(kick) => {
            let split = change_channel::kick_split(kick.own_slug(&card.nick));
            (split, kick.page(&card.nick))
        }
        None => (change_channel::named_split(&login), channel_url(&login)),
    };
    let mut entries = vec![
        ("Open avatar in browser", MenuAction::Open(photo.clone())),
        ("Copy avatar link", MenuAction::Copy(photo.clone())),
        (
            "Open channel in a new popup window",
            MenuAction::Popup(split.clone()),
        ),
        ("Open channel in a new tab", MenuAction::Tab(split)),
        ("Open channel in browser", MenuAction::Open(page)),
    ];
    if let Some(seventv) = &card.seventv {
        let url = format!("https://7tv.app/users/{}", seventv.id);
        entries.push(("Open 7TV user in browser", MenuAction::Open(url)));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_moderate() {
        let buttons = [("s".to_owned(), 30), ("w".to_owned(), 2)];
        let line = |argument| moderation_line(argument, "forsen", &buttons);
        assert_eq!(line("ban").as_deref(), Some("/ban forsen"));
        assert_eq!(line("unban").as_deref(), Some("/unban forsen"));
        assert_eq!(line("1").as_deref(), Some("/timeout forsen 30s"));
        assert_eq!(line("2").as_deref(), Some("/timeout forsen 1209600s"));
        for argument in ["0", "3", "-1", "", "timeout"] {
            assert_eq!(line(argument), None, "{argument}");
        }
    }

    #[test]
    fn times_of_twitch() {
        let (day, age) = day_and_age("2011-05-19T00:28:28Z").unwrap();
        // the day depends on the time zone
        assert!(day == "2011-05-19" || day == "2011-05-18", "{day}");
        assert!(age.ends_with(" ago"), "{age}");
        assert_eq!(day_and_age(""), None);
    }
}
