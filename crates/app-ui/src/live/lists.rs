// SPDX-License-Identifier: MIT
//! The emote menu and the chatter list, laid out as Chatterino's.

use std::sync::Arc;

use chat_images::{ImagePtr, ImageSet, emoji::Emojis};
use chat_model::{
    color::MessageColor,
    element::MessageElement,
    element_flags::MessageElementFlags as Flags,
    emote::EmotePtr,
    flags::MessageFlags,
    font_style::FontStyle,
    link::{Link, LinkType},
    message::{AtomicMessageFlags, Message},
};
use dgg::DggUser;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Subscription, Window, div};

use super::{BannerView, ChatMessage, ChatWindow, PANEL_ROWS};
use crate::{appearance::Appearance, images::ImageSetSource};

/// Emotes in one row of the emote menu, which wraps if they don't fit.
const EMOTES_PER_ROW: usize = 6;

/// The chatter list's sections and their flairs, in the order of chat-gui's user menu. A user
/// goes to the first one it has a flair of, except that a bot is always a bot.
const SECTIONS: [(&str, &[&str]); 13] = [
    ("Admins", &["admin"]),
    ("Moderators", &["moderator"]),
    ("Broadcasters", &["flair12"]),
    ("VIPs", &["vip"]),
    ("Trusted Users", &["flair4"]),
    ("Contributors", &["flair5", "flair16"]),
    ("Subscriber Tier 5s", &["flair42"]),
    ("Subscriber Tier 4s", &["flair8"]),
    ("Subscriber Tier 3s", &["flair3"]),
    ("Subscriber Tier 2s", &["flair1"]),
    ("Subscriber Tier 1s", &["flair13"]),
    ("Users", &[]),
    ("Bots", &["bot", "flair11"]),
];
const USERS: usize = 11;
const BOTS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EmoteTab {
    Subs,
    Channel,
    Emojis,
}

/// A view for one of the lists. A click on a name or an emote reaches the chat's input.
pub(super) fn list_view(
    appearance: &Appearance,
    window: &Window,
    cx: &mut Context<ChatWindow>,
) -> (gpui::Entity<BannerView>, Subscription) {
    let view = cx.new(|_| {
        let mut view = BannerView::new(
            PANEL_ROWS,
            appearance.theme.clone(),
            Box::new(ImageSetSource),
        );
        view.set_fonts(appearance.fonts.clone(), appearance.scale);
        view.set_elements(appearance.elements.clone());
        view.set_scrolling(appearance.scrolling);
        view.set_flags(Flags::TEXT | Flags::EMOTE_IMAGE | Flags::ALWAYS_SHOW);
        view.set_list();
        view.open_at_top();
        view
    });
    let events = cx.subscribe_in(
        &view,
        window,
        |this: &mut ChatWindow, _, event, window, cx| this.view_event(event, window, cx),
    );
    (view, events)
}

pub(super) fn text_element(text: &str, color: MessageColor) -> MessageElement<ImagePtr, ImageSet> {
    MessageElement::text(text, Flags::TEXT, color, FontStyle::ChatMedium)
}

fn line(text: &str, color: MessageColor, centered: bool) -> ChatMessage {
    let mut message = Message::new();
    if centered {
        message.flags = AtomicMessageFlags::new(MessageFlags::CENTERED);
    }
    message.message_text = text.to_owned();
    message.elements.push(text_element(text, color));
    Arc::new(message)
}

/// Centered rows of images that insert their text.
fn grid<'a>(items: impl Iterator<Item = (&'a str, &'a EmotePtr<ImageSet>)>) -> Vec<ChatMessage> {
    let items: Vec<_> = items.collect();
    items
        .chunks(EMOTES_PER_ROW)
        .map(|chunk| {
            let mut message = Message::new();
            message.flags = AtomicMessageFlags::new(MessageFlags::CENTERED);
            for (insert, emote) in chunk {
                let mut element =
                    MessageElement::emote((*emote).clone(), Flags::EMOTE_IMAGE, MessageColor::Text);
                element.set_link(Link::new(LinkType::InsertText, format!("{insert} ")));
                message.elements.push(element);
            }
            Arc::new(message)
        })
        .collect()
}

fn section_of(user: &DggUser) -> usize {
    let has = |flairs: &[&str]| {
        flairs
            .iter()
            .any(|flair| user.features.iter().any(|feature| feature == flair))
    };
    if has(SECTIONS[BOTS].1) {
        return BOTS;
    }
    SECTIONS
        .iter()
        .take(USERS)
        .position(|(_, flairs)| has(flairs))
        .unwrap_or(USERS)
}

impl ChatWindow {
    pub(super) fn fill_emotes(&mut self, cx: &mut Context<Self>) {
        let query = self.emote_query.to_lowercase();
        let matches = |name: &str| name.to_lowercase().contains(&query);
        let (title, images) = match self.emote_tab {
            EmoteTab::Emojis => {
                let set = &self.appearance.emoji_set;
                let emojis = self.emojis.get_or_insert_with(|| load_emojis(set));
                let found = emojis.iter().filter(|(_, names, _)| matches(names));
                (
                    "Emojis",
                    grid(found.map(|(value, _, emote)| (value.as_str(), emote))),
                )
            }
            tab => {
                let subs = tab == EmoteTab::Subs;
                let found = self
                    .emotes
                    .iter()
                    .filter(|(name, _, locked)| (!subs || *locked) && matches(name));
                (
                    "Destiny.gg",
                    grid(found.map(|(name, emote, _)| (name.as_str(), emote))),
                )
            }
        };
        let empty = images.is_empty();
        let mut rows = vec![line(title, MessageColor::Text, true)];
        rows.extend(images);
        if empty {
            rows.push(line("Nothing to show.", MessageColor::System, true));
        }
        self.emote_view.update(cx, |view, cx| {
            view.clear(cx);
            for row in rows {
                view.push(row, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn fill_users(&mut self, cx: &mut Context<Self>) {
        let query = self.user_query.to_lowercase();
        let mut sections: [Vec<&str>; SECTIONS.len()] = Default::default();
        for user in &self.users {
            if user.nick.to_lowercase().contains(&query) {
                sections[section_of(user)].push(&user.nick);
            }
        }
        let mut rows = Vec::new();
        for ((title, _), mut nicks) in SECTIONS.iter().zip(sections) {
            if nicks.is_empty() {
                continue;
            }
            nicks.sort_by_cached_key(|nick| nick.to_lowercase());
            let title = format!("{title} ({})", nicks.len());
            rows.push(line(&title, MessageColor::Link, false));
            for nick in nicks {
                let mut element = text_element(nick, MessageColor::Text);
                element.set_link(Link::new(LinkType::InsertText, format!("{nick} ")));
                let mut message = Message::new();
                message.message_text = nick.to_owned();
                message.elements.push(element);
                rows.push(Arc::new(message));
            }
            // A gap before the next section.
            rows.push(line("\u{a0}", MessageColor::Text, false));
        }
        if rows.is_empty() {
            rows.push(line("Nothing to show.", MessageColor::System, false));
        }
        self.user_view.update(cx, |view, cx| {
            view.clear(cx);
            for row in rows {
                view.push(row, cx);
            }
        });
        cx.notify();
    }

    /// The search box above a list or the settings.
    pub(super) fn search_box(&self, input: &gpui::Entity<crate::input::TextInput>) -> Div {
        div().flex_none().p(self.scaled(8.0)).child(input.clone())
    }

    pub(super) fn emote_body(&self, cx: &mut Context<Self>) -> Div {
        let tabs = [
            ("tab-subs", "Subs", EmoteTab::Subs),
            ("tab-channel", "Channel", EmoteTab::Channel),
            ("tab-emojis", "Emojis", EmoteTab::Emojis),
        ]
        .map(|(id, label, tab)| {
            let on = self.emote_tab == tab;
            div()
                .id(id)
                .cursor_pointer()
                .px(self.scaled(8.0))
                .py(self.scaled(4.0))
                .border_t_2()
                .border_color(if on {
                    self.color("accent")
                } else {
                    self.color("splits.background")
                })
                .when(on, |tab| tab.bg(self.color("splits.messageSeperator")))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.emote_tab = tab;
                    this.fill_emotes(cx);
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.search_box(&self.emote_search))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .border_b_1()
                    .border_color(self.color("splits.messageSeperator"))
                    .children(tabs),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.emote_view.clone()),
            )
    }

    pub(super) fn user_body(&self) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.search_box(&self.user_search))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.user_view.clone()),
            )
    }
}

/// Every emoji without its skin tones: what inserts it, its names and its image.
fn load_emojis(set: &str) -> Vec<(String, String, EmotePtr<ImageSet>)> {
    let mut emojis = match Emojis::embedded() {
        Ok(emojis) => emojis,
        Err(error) => {
            tracing::warn!(%error, "could not load the emoji");
            return Vec::new();
        }
    };
    emojis.set_emoji_set(set);
    emojis
        .emojis()
        .iter()
        .filter(|emoji| !emoji.short_codes.iter().any(|code| code.contains("_tone")))
        .filter_map(|emoji| {
            let emote = emoji.emote.clone()?;
            Some((emoji.value.clone(), emoji.short_codes.join(" "), emote))
        })
        .collect()
}
