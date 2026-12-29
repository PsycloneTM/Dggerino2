// SPDX-License-Identifier: MIT
//! What the user card has for users of Kick: what the site and 7TV know of them, and moderating
//! them. Ports the Kick parts of `UserInfoPopup`. Owner: WP-501.

use chat_images::Image;
use chat_util::aliases::Url;
use chat_util::helpers::localize_number;
use gpui::{AnyElement, Context, EntityId};
use kick::api::{clean_slug, page_url};
use kick::user::{Fact, User};

use super::ChatWindow;
use super::panes::Source;
use super::twitch_card::{Details, NOT_OPEN, Names, day_and_age_of};
use super::user_card::{AVATAR_SIZE, LOADING, UNAVAILABLE, UserCard};
use crate::more_settings::SEVENTV_AVATARS;

/// Kick has no shorter timeouts (`setMinTimeout`).
pub(super) const LEAST_TIMEOUT: u64 = 60;

/// Whether the user of a card is known by now.
enum Known {
    Loading,
    Missing,
    User(Box<User>),
}

pub(super) struct KickCard {
    /// The channel that the card is about.
    pub(super) slug: String,
    user: Known,
    /// Since when they follow the channel.
    following_ms: Option<i64>,
    subscribed_months: Option<u64>,
}

impl KickCard {
    fn known(&self) -> Option<&User> {
        match &self.user {
            Known::User(user) => Some(user),
            Known::Loading | Known::Missing => None,
        }
    }

    /// Where the notes on the user are kept.
    pub(super) fn notes_id(&self) -> Option<String> {
        self.known().map(|user| format!("kick:{}", user.user_id))
    }

    /// The name of the user's own channel. `nick` is what the card calls them.
    pub(super) fn own_slug(&self, nick: &str) -> String {
        self.known()
            .map_or_else(|| clean_slug(nick), |user| user.slug.clone())
    }

    /// The page of the user's own channel.
    pub(super) fn page(&self, nick: &str) -> String {
        page_url(&self.own_slug(nick))
    }
}

impl ChatWindow {
    /// The command `/usercard` in the Kick chat of `slug`.
    pub(super) fn run_kick_user_card(
        &mut self,
        user: &str,
        channel: Option<&str>,
        slug: String,
        cx: &mut Context<Self>,
    ) {
        let slug = channel.map_or(slug, clean_slug);
        if self.kick.backlog(&slug).is_none() {
            return self.notice(NOT_OPEN, cx);
        }
        let view = self.view.entity_id();
        self.open_kick_card(user, &slug, view, cx);
    }

    /// Shows the card of a user of Kick. `channel` is where their message was sent, and `view`
    /// the chat that was clicked.
    pub(super) fn open_kick_card(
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
        let (pane, opened_in) = match of_card {
            // a name in the messages of a card
            Some(card) => (card.pane, card.kick.as_ref().map(|card| card.slug.as_str())),
            None => {
                let pane = self.pane_of(view);
                (Some(view), pane.and_then(|pane| pane.source.kick_slug()))
            }
        };
        // some lines don't say where they are from
        let slug = Some(channel)
            .filter(|slug| self.kick.backlog(slug).is_some())
            .or(opened_in)
            .unwrap_or(channel)
            .to_owned();
        let number = self.cards;
        self.cards += 1;
        // the lookup by ID needs an account
        let by_id = user.starts_with("id:");
        if !by_id {
            self.kick.describe(number, user, &slug);
        }
        let mut card = self.new_card(user, pane);
        card.number = Some(number);
        card.kick = Some(Box::new(KickCard {
            slug,
            user: if by_id {
                Known::Missing
            } else {
                Known::Loading
            },
            following_ms: None,
            subscribed_months: None,
        }));
        self.show_card(card, cx);
    }

    /// Something about the user of card `number` arrived.
    pub(super) fn kick_card_fact(&mut self, number: u64, fact: Fact, cx: &mut Context<Self>) {
        let card = self.user_card.as_mut();
        let Some(card) = card.filter(|card| card.number == Some(number)) else {
            return;
        };
        let Some(kick) = &mut card.kick else {
            return;
        };
        let picture = |url: String| {
            let image = Image::from_autoscaled_url(&Url::from(url.as_str()), AVATAR_SIZE);
            Some((url, image))
        };
        match fact {
            Fact::User(None) => kick.user = Known::Missing,
            Fact::User(Some(user)) => {
                // as they write it, and not the name in the address
                card.nick.clone_from(&user.username);
                card.avatar = picture(user.picture.clone());
                let (nick, id) = (card.nick.clone(), user.user_id);
                kick.user = Known::User(user);
                let ignored = self.ignored(&nick);
                if let Some(card) = &mut self.user_card {
                    card.ignored = ignored;
                }
                self.fill_card_messages(cx);
                self.load_card_notes();
                if let Some(twitch) = &self.twitch
                    && self.appearance.more.is_on(SEVENTV_AVATARS)
                {
                    twitch.ask_for_kick_picture(number, id);
                }
            }
            Fact::Picture(url) => card.avatar = picture(url),
            Fact::Following(since) => kick.following_ms = Some(since),
            Fact::Subscribed(months) => kick.subscribed_months = Some(months),
        }
        cx.notify();
    }

    /// Whether the card is about a user in the chat of `source`, which has its own messages for it.
    pub(super) fn card_is_in(&self, source: &Source) -> bool {
        let card = self.user_card.as_ref().and_then(|card| card.kick.as_ref());
        card.is_some_and(|card| source.kick_slug() == Some(card.slug.as_str()))
    }

    /// Whether the card has buttons for timeouts and bans.
    pub(super) fn kick_card_moderates(&self, card: &UserCard, kick: &KickCard) -> bool {
        let is_own = self.kick_name().eq_ignore_ascii_case(&card.nick);
        !is_own && self.moderates_on_kick(&kick.slug)
    }

    /// The names and ID in the first line.
    pub(super) fn kick_names_line(
        &self,
        card: &UserCard,
        kick: &KickCard,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let user = kick.known();
        let other = user.filter(|user| !user.username.eq_ignore_ascii_case(&user.slug));
        let names = Names {
            name: card.nick.clone(),
            other: other.map(|user| user.slug.clone()),
            viewers: None,
            id: user.map(|user| user.user_id.to_string()),
            no_id: match kick.user {
                Known::Missing => format!("ID {UNAVAILABLE}"),
                _ => format!("ID: {LOADING}"),
            },
        };
        self.names_line(names, cx)
    }

    /// The lines under the name.
    pub(super) fn kick_details(&self, kick: &KickCard) -> Vec<AnyElement> {
        let user = kick.known();
        self.detail_lines(Details {
            missing: matches!(kick.user, Known::Missing),
            followers: user.map(|user| localize_number(user.followers)),
            created: user.and_then(|user| day_and_age_of(user.created_at_ms?)),
            following: kick.following_ms.and_then(day_and_age_of),
            subscription: kick
                .subscribed_months
                .map(|months| format!("★ Subscribed for {months} months"))
                .unwrap_or_default(),
        })
    }
}
