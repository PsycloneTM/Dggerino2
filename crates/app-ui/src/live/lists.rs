// SPDX-License-Identifier: MIT
//! The emote menu and the chatter list, laid out as Chatterino's.

use std::{collections::BTreeMap, sync::Arc};

use chat_images::{
    ImagePtr, ImageSet,
    emoji::{EmojiData, Emojis},
};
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
use dgg::{DggUser, EmoteAccess};
use gpui::prelude::*;
use gpui::{
    Bounds, ClickEvent, Context, Div, Pixels, Stateful, Subscription, UniformListScrollHandle,
    Window, div, point, px, size, uniform_list,
};
use serde_json::Value;

use super::{
    BannerView, ChatMessage, ChatWindow, PANEL_ROWS,
    twitch_lists::{self, Chatters},
};
use crate::{appearance::Appearance, images::ImageSetSource};

pub(super) const FAVOURITE_EMOTES: &str = "/emotes/favouriteEmotes";
pub(super) const FAVOURITE_EMOJIS: &str = "/emotes/favouriteEmojis";
/// The least width of the chatter list (`setMinimumWidth`).
const LEAST_WIDTH: f32 = 300.0;
const USER_ROW: f32 = 18.0;
/// The title bar of the system, which the C++ draws itself in the emote menu.
pub(super) const TITLE_BAR: f32 = 31.0;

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

/// The pages of the emote menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EmoteTab {
    Favourite,
    Subs,
    Channel,
    /// Empty for destiny.gg, which has only its own emotes.
    Global,
    Emojis,
}

impl EmoteTab {
    const ALL: [(Self, &str); 5] = [
        (Self::Favourite, "Favourite"),
        (Self::Subs, "Subs"),
        (Self::Channel, "Channel"),
        (Self::Global, "Global"),
        (Self::Emojis, "Emojis"),
    ];

    /// The page that the argument of the hotkey "openTab" names.
    fn named(self, argument: &str) -> Option<Self> {
        let last = Self::ALL.len() - 1;
        let now = Self::ALL.iter().position(|(tab, _)| *tab == self)?;
        let place = match argument {
            "last" => last,
            "next" => (now + 1) % Self::ALL.len(),
            "previous" => now.checked_sub(1).unwrap_or(last),
            place => place.parse().ok()?,
        };
        Self::ALL.get(place).map(|(tab, _)| *tab)
    }
}

/// An emote of the emote menu.
pub(super) struct EmoteEntry {
    pub(super) name: String,
    pub(super) emote: EmotePtr<ImageSet>,
    pub(super) access: EmoteAccess,
}

/// A row of the chatter list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum UserRow {
    Heading(String),
    Name(String),
    Gap,
}

/// The chatter list's window.
#[derive(Default)]
pub(super) struct UserList {
    rows: std::rc::Rc<Vec<UserRow>>,
    selected: Option<String>,
    /// The chatters of a channel of Twitch, or `None` for destiny.gg.
    pub(super) chatters: Option<Chatters>,
    scroll: UniformListScrollHandle,
    drag: std::rc::Rc<std::cell::Cell<Option<gpui::Pixels>>>,
}

/// A view for the emote menu. A click on an emote reaches the chat's input.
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
        view.set_flags(Flags::TEXT | Flags::EMOTE_IMAGE | Flags::EMOJI_IMAGE | Flags::ALWAYS_SHOW);
        view.set_list();
        view.open_at_top();
        view
    });
    let events = cx.subscribe_in(
        &view,
        window,
        |this: &mut ChatWindow, view, event, window, cx| this.view_event(view, event, window, cx),
    );
    (view, events)
}

pub(super) fn text_element(text: &str, color: MessageColor) -> MessageElement<ImagePtr, ImageSet> {
    MessageElement::text(text, Flags::TEXT, color, FontStyle::ChatMedium)
}

/// A centered line of text.
fn line(text: &str, color: MessageColor) -> ChatMessage {
    let mut message = Message::new();
    message.flags = AtomicMessageFlags::new(MessageFlags::CENTERED);
    message.message_text = text.to_owned();
    message.elements.push(text_element(text, color));
    Arc::new(message)
}

pub(super) fn text_line(text: &str) -> ChatMessage {
    line(text, MessageColor::Text)
}

pub(super) fn note(text: &str) -> ChatMessage {
    line(text, MessageColor::System)
}

/// Emotes in the order of their names.
pub(super) fn emote_group(mut emotes: Vec<EmotePtr<ImageSet>>) -> ChatMessage {
    emotes.sort_by(|a, b| by_name(a.name.as_str(), b.name.as_str()));
    let items = emotes
        .iter()
        .map(|emote| (emote_link(emote.name.as_str()), emote));
    images(items, Flags::EMOTE_IMAGE)
}

/// Centered images that insert their link, in one message that wraps where the window ends.
fn images<'a>(
    items: impl IntoIterator<Item = (String, &'a EmotePtr<ImageSet>)>,
    flag: Flags,
) -> ChatMessage {
    let mut message = Message::new();
    message.flags =
        AtomicMessageFlags::new(MessageFlags::CENTERED | MessageFlags::DISABLE_COMPACT_EMOTES);
    for (link, emote) in items {
        let mut element = MessageElement::emote(emote.clone(), flag, MessageColor::Text);
        element.set_link(Link::new(LinkType::InsertText, link));
        message.elements.push(element);
    }
    Arc::new(message)
}

/// What a click on an emote or an emoji inserts.
fn emote_link(name: &str) -> String {
    format!("{name} ")
}

fn emoji_link(code: &str) -> String {
    format!(":{code}: ")
}

/// The short code of an emoji's link.
fn code_of(link: &str) -> Option<&str> {
    let code = link.trim_end().strip_prefix(':')?.strip_suffix(':')?;
    (!code.is_empty()).then_some(code)
}

/// The word looked for and the `tag:`s. Of several words only the first counts.
fn word_and_tags(query: &str) -> (String, Vec<String>) {
    let mut word = String::new();
    let mut tags = Vec::new();
    for part in query.to_lowercase().split_whitespace() {
        match part.strip_prefix("tag:") {
            Some(tag) if !tag.is_empty() => tags.push(tag.to_owned()),
            _ if word.is_empty() => part.clone_into(&mut word),
            _ => {}
        }
    }
    (word, tags)
}

fn by_name(a: &str, b: &str) -> std::cmp::Ordering {
    // so that "LuL" comes before "LUL"
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// The heading of the emotes that `access` lets in.
fn access_title(access: EmoteAccess) -> String {
    match access {
        EmoteAccess::Everyone => "Destiny.gg".to_owned(),
        EmoteAccess::Tier(tier) => format!("Destiny.gg (Tier {tier})"),
        EmoteAccess::Patreon => "Destiny.gg (Patreon)".to_owned(),
    }
}

/// Every emoji under the heading of its category, "Component" last (`loadEmojis`).
fn emoji_pages(emojis: &Emojis) -> Vec<ChatMessage> {
    let mut categories: BTreeMap<&str, Vec<&EmojiData>> = BTreeMap::new();
    for emoji in emojis.emojis() {
        categories.entry(&emoji.category).or_default().push(emoji);
    }
    let last = categories.remove_entry("Component");
    categories
        .into_iter()
        .chain(last)
        .flat_map(|(title, emojis)| [line(title, MessageColor::Text), emoji_images(emojis)])
        .collect()
}

fn emoji_images<'a>(emojis: impl IntoIterator<Item = &'a EmojiData>) -> ChatMessage {
    let items = emojis.into_iter().filter_map(|emoji| {
        let code = emoji.short_codes.first()?;
        Some((emoji_link(code), emoji.emote.as_ref()?))
    });
    images(items, Flags::EMOJI_IMAGE)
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
    /// The emoji, loaded when first needed.
    pub(super) fn emoji_table(&mut self) -> std::rc::Rc<Emojis> {
        let set = &self.appearance.emoji_set;
        self.emojis
            .get_or_insert_with(|| std::rc::Rc::new(load_emojis(set)))
            .clone()
    }

    /// `text` with emoji for the short codes in it (`replaceShortCodes`).
    pub(super) fn with_emojis(&mut self, text: &str) -> String {
        if text.matches(':').count() < 2 {
            return text.to_owned();
        }
        self.emoji_table().replace_short_codes(text)
    }

    fn emotes_heading(&self, access: EmoteAccess) -> String {
        if self.emotes_of.is_some() {
            "Kick".to_owned()
        } else {
            access_title(access)
        }
    }

    /// The headings and emotes of those that `keep` lets through.
    fn emote_groups(&self, keep: impl Fn(&EmoteEntry) -> bool) -> Vec<ChatMessage> {
        let mut groups: BTreeMap<EmoteAccess, Vec<&EmoteEntry>> = BTreeMap::new();
        for entry in self.emotes.iter().filter(|entry| keep(entry)) {
            groups.entry(entry.access).or_default().push(entry);
        }
        groups
            .into_iter()
            .flat_map(|(access, mut entries)| {
                entries.sort_by(|a, b| by_name(&a.name, &b.name));
                let items = entries
                    .into_iter()
                    .map(|entry| (emote_link(&entry.name), &entry.emote));
                [
                    line(&self.emotes_heading(access), MessageColor::Text),
                    images(items, Flags::EMOTE_IMAGE),
                ]
            })
            .collect()
    }

    fn favourites(&self, path: &str) -> Vec<String> {
        let names = self.tables.get(path).and_then(Value::as_array);
        let names = names.into_iter().flatten().filter_map(Value::as_str);
        names.map(str::to_owned).collect()
    }

    /// The emote that `name` stands for in the chat of the emote menu.
    fn menu_emote(&self, name: &str) -> Option<EmotePtr<ImageSet>> {
        match (&self.emote_chat, &self.twitch) {
            (Some(chat), Some(twitch)) => twitch_lists::find(twitch, chat, name),
            _ => {
                let entry = self.emotes.iter().find(|entry| entry.name == name);
                let global = || {
                    let twitch = self.twitch.as_ref().filter(|_| self.emotes_of.is_some())?;
                    twitch.server.providers().global_emote(name)
                };
                entry.map(|entry| entry.emote.clone()).or_else(global)
            }
        }
    }

    /// `updateFavouriteEmotesAndEmojis`
    fn favourite_page(&mut self) -> Vec<ChatMessage> {
        let names = self.favourites(FAVOURITE_EMOTES);
        let codes = self.favourites(FAVOURITE_EMOJIS);
        let mut rows = Vec::new();
        let (mut found, mut missing) = (Vec::new(), Vec::new());
        for name in &names {
            match self.menu_emote(name) {
                Some(emote) => found.push((emote_link(name), emote)),
                None => missing.push(name),
            }
        }
        if !found.is_empty() {
            let found = found.iter().map(|(link, emote)| (link.clone(), emote));
            rows.push(images(found, Flags::EMOTE_IMAGE));
        }
        if !codes.is_empty() {
            let table = self.emoji_table();
            let emojis: Vec<_> = codes
                .iter()
                .filter_map(|code| {
                    let mut emojis = table.emojis().iter();
                    emojis.find(|emoji| emoji.short_codes.contains(code))
                })
                .collect();
            if !emojis.is_empty() {
                rows.push(emoji_images(emojis));
            }
        }
        if rows.is_empty() && missing.is_empty() {
            let hint = "No favourites. You can add them by Ctrl+clicking on an Emote or marking \
                        it as favourite in the context menu";
            rows.push(line(hint, MessageColor::System));
        }
        if !missing.is_empty() {
            for text in [
                "Currently unavailable favourite emotes",
                "Emotes can be unavailable because they are specific for a particular channel, \
                 you are no longer subscribed to a channel that provides the emotes or we were \
                 unable to verify that you have access to an emote due to network issues.",
            ] {
                rows.push(line(text, MessageColor::System));
            }
            let mut message = Message::new();
            message.flags = AtomicMessageFlags::new(MessageFlags::CENTERED);
            for name in missing {
                let mut element = text_element(name, MessageColor::Text);
                element.set_link(Link::new(LinkType::InsertText, emote_link(name)));
                message.elements.push(element);
            }
            rows.push(Arc::new(message));
        }
        rows
    }

    /// `filterEmotes`: what is found on every page at once.
    fn found_emotes(&mut self) -> Vec<ChatMessage> {
        let (word, tags) = word_and_tags(&self.emote_query);
        let keep = |emote: &EmotePtr<ImageSet>| {
            let tagged = |tag: &String| {
                let mut own = emote.tags.iter();
                own.any(|own| own.to_lowercase().contains(tag))
            };
            let base = emote.base_name.as_ref().map(|name| name.as_str());
            let named = |name: &str| name.to_lowercase().contains(&word);
            (named(emote.name.as_str()) || base.is_some_and(named))
                && (tags.is_empty() || tags.iter().any(tagged))
        };
        let mut rows = match (&self.emote_chat, &self.twitch) {
            (Some(chat), Some(twitch)) => twitch_lists::found(twitch, chat, keep),
            (_, twitch) => {
                let mut rows = self.emote_groups(|entry| keep(&entry.emote));
                if let Some(twitch) = twitch.as_ref().filter(|_| self.emotes_of.is_some()) {
                    rows.extend(twitch_lists::found_global(twitch, keep));
                }
                rows
            }
        };
        if tags.is_empty() {
            let table = self.emoji_table();
            let found: Vec<_> = table
                .emojis()
                .iter()
                .filter(|emoji| {
                    let code = emoji.short_codes.first();
                    code.is_some_and(|code| code.to_lowercase().contains(&word))
                })
                .collect();
            if !found.is_empty() {
                rows.push(line("Emojis", MessageColor::Text));
                rows.push(emoji_images(found));
            }
        }
        rows
    }

    /// The emotes that everybody may use, on the page they belong to. Those of Kick work in every
    /// channel (the page of a Kick channel is for its 7TV emotes), those of destiny.gg only there.
    pub(super) fn free_emotes(&self, tab: EmoteTab) -> Vec<ChatMessage> {
        let place = if self.emotes_of.is_some() {
            EmoteTab::Global
        } else {
            EmoteTab::Channel
        };
        if tab != place {
            return Vec::new();
        }
        let mut rows = self.emote_groups(|entry| entry.access == EmoteAccess::Everyone);
        if let Some(twitch) = self.twitch.as_ref().filter(|_| self.emotes_of.is_some()) {
            rows.extend(twitch_lists::global(twitch));
        }
        rows
    }

    pub(super) fn fill_emotes(&mut self, cx: &mut Context<Self>) {
        let rows = if self.emote_query.is_empty() {
            match self.emote_tab {
                EmoteTab::Favourite => self.favourite_page(),
                EmoteTab::Emojis => emoji_pages(&self.emoji_table()),
                tab if let (Some(chat), Some(twitch)) = (&self.emote_chat, &self.twitch) => {
                    twitch_lists::page(twitch, chat, tab)
                }
                EmoteTab::Subs => {
                    let rows = self.emote_groups(|entry| entry.access != EmoteAccess::Everyone);
                    if rows.is_empty() {
                        let text = "no subscription emotes available";
                        vec![line(text, MessageColor::System)]
                    } else {
                        rows
                    }
                }
                tab @ (EmoteTab::Channel | EmoteTab::Global) => self.free_emotes(tab),
            }
        } else {
            self.found_emotes()
        };
        let emotes = self.favourites(FAVOURITE_EMOTES);
        let emojis = self.favourites(FAVOURITE_EMOJIS);
        let links = emotes
            .iter()
            .map(|name| emote_link(name))
            .chain(emojis.iter().map(|code| emoji_link(code)))
            .collect();
        self.emote_view.update(cx, |view, cx| {
            view.set_favourites(links);
            view.clear(cx);
            for row in rows {
                view.push(row, cx);
            }
        });
        cx.notify();
    }

    /// Makes the emote or emoji with this link a favourite, or not one any more.
    pub(super) fn set_favourite(&mut self, link: &str, add: Option<bool>, cx: &mut Context<Self>) {
        // a click with Ctrl adds, except on the page of the favourites
        let searching = !self.emote_query.is_empty();
        let add = add.unwrap_or(searching || self.emote_tab != EmoteTab::Favourite);
        let (path, name) = match code_of(link) {
            Some(code) => (FAVOURITE_EMOJIS, code),
            None => (FAVOURITE_EMOTES, link.trim_end()),
        };
        let mut names = self.favourites(path);
        if add == names.iter().any(|known| known == name) {
            return;
        }
        if add {
            names.push(name.to_owned());
        } else {
            names.retain(|known| known != name);
        }
        self.put(path, names.into(), cx);
        if self.emote_tab == EmoteTab::Favourite && !searching {
            self.fill_emotes(cx);
        } else {
            let mut links: Vec<_> = self.favourites(FAVOURITE_EMOTES);
            links = links.iter().map(|name| emote_link(name)).collect();
            let codes = self.favourites(FAVOURITE_EMOJIS);
            links.extend(codes.iter().map(|code| emoji_link(code)));
            self.emote_view
                .update(cx, |view, _| view.set_favourites(links));
        }
    }

    /// Shows another page of the emote menu.
    pub(super) fn open_emote_tab(&mut self, tab: EmoteTab, cx: &mut Context<Self>) {
        self.emote_tab = tab;
        self.fill_emotes(cx);
    }

    /// The hotkey "openTab" in the emote menu.
    pub(super) fn emote_tab_hotkey(&mut self, argument: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.emote_tab.named(argument) {
            self.open_emote_tab(tab, cx);
        }
    }

    /// A new emote menu starts with the emotes of subscribers.
    pub(super) fn reset_emotes(&mut self, cx: &mut Context<Self>) {
        if !self.tables.contains_key(FAVOURITE_EMOTES) {
            self.load_tables();
        }
        self.emote_query.clear();
        self.open_emote_tab(EmoteTab::Subs, cx);
    }

    pub(super) fn fill_users(&mut self, cx: &mut Context<Self>) {
        let rows = match &self.user_list.chatters {
            Some(chatters) => chatters.rows(&self.user_query),
            None => user_rows(&self.users, &self.user_query),
        };
        self.user_list.rows = std::rc::Rc::new(rows);
        cx.notify();
    }

    /// Where the chatter list opens: over the split, half as wide (`Split::showViewerList`).
    /// `window` is the corner of the window that the split is in.
    pub(super) fn user_list_bounds(
        &self,
        window: gpui::Point<Pixels>,
        cx: &gpui::App,
    ) -> Bounds<Pixels> {
        let split = self.view.read(cx).painted_bounds();
        let top = self.header_bottom.get().min(split.top());
        let height = split.bottom() - top;
        Bounds::new(
            window + point(split.left(), top),
            size(
                (split.size.width * 0.5).max(px(LEAST_WIDTH)),
                height.max(px(LEAST_WIDTH)),
            ),
        )
    }

    pub(super) fn emote_body(&self, cx: &mut Context<Self>) -> Div {
        let tabs = EmoteTab::ALL.map(|(tab, label)| {
            let on = self.emote_tab == tab;
            let kind = if on { "selected" } else { "regular" };
            let part = |part: &str| self.color(&format!("tabs.{kind}.{part}"));
            div()
                .id(label)
                .flex()
                .items_center()
                .h(self.scaled(if on { 28.0 } else { 26.0 }))
                .px(self.scaled(8.0))
                .map(|tab| {
                    if on {
                        tab.border_t_2()
                    } else {
                        tab.border_t_1()
                    }
                })
                .border_color(part("line.regular"))
                .bg(part("backgrounds.regular"))
                .text_color(part("text"))
                .text_size(self.scaled(12.0))
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_emote_tab(tab, cx);
                }))
        });
        let search = if self.appearance.theme.is_light() {
            div().child(self.emote_search.clone())
        } else {
            // with its ring 24 high, as the line edit of the C++
            self.clearable_box("clear-emote-search", &self.emote_search, cx)
                .h(self.scaled(22.0))
        };
        // what is found takes the place of the pages
        let strip = self.emote_query.is_empty().then(|| {
            div()
                .flex()
                .flex_none()
                .items_end()
                .gap(self.scaled(1.0))
                .pl(self.scaled(2.0))
                .h(self.scaled(30.0))
                .border_b_2()
                .border_color(self.color("tabs.dividerLine"))
                .children(tabs)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(if self.appearance.theme.is_light() {
                self.color("window.background")
            } else {
                gpui::rgb(0x0016_1616)
            })
            .child(div().flex_none().p(self.scaled(8.0)).child(search))
            .children(strip)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(self.color("splits.background"))
                    .child(self.emote_view.clone()),
            )
    }

    fn user_row(&self, index: usize, row: &UserRow, cx: &mut Context<Self>) -> Stateful<Div> {
        let line = div()
            .id(index)
            .h(self.scaled(USER_ROW))
            .w_full()
            .px(self.scaled(3.0))
            .whitespace_nowrap();
        match row {
            UserRow::Gap => line,
            UserRow::Heading(title) => line.text_color(self.color("accent")).child(title.clone()),
            UserRow::Name(name) => {
                let chosen = self.user_list.selected.as_ref() == Some(name);
                let nick = name.clone();
                line.child(name.clone())
                    .when(chosen, |line| {
                        line.bg(self.color("tabs.selected.backgrounds.regular"))
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.user_list.selected = Some(nick.clone());
                        if event.click_count() == 2 {
                            this.open_card_of_chatter(&nick, cx);
                        }
                        cx.notify();
                    }))
            }
        }
    }

    pub(super) fn user_body(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.user_list.rows.clone();
        let chatters = self.user_list.chatters.as_ref();
        let loading = chatters.map_or(self.users.is_empty(), Chatters::are_loading);
        let scroll = self.user_list.scroll.0.borrow().base_handle.clone();
        // known from the last frame, so watched for a change
        let scrolls = scroll.max_offset().y > px(0.0);
        let flat = !self.appearance.theme.is_light();
        let bar =
            scrolls.then(|| self.styled_scrollbar(&scroll, &self.user_list.drag, USER_ROW, flat));
        let list = uniform_list(
            "chatters",
            rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|index| Some((index, rows.get(index)?)))
                    .map(|(index, row)| this.user_row(index, row, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.user_list.scroll)
        .flex_1()
        .h_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(self.scaled(9.0))
            .p(self.scaled(11.0))
            .bg(self.color("splits.input.background"))
            .child(div().flex_none().child(self.user_search.clone()))
            .child(self.bar_watch(&scroll, scrolls, cx))
            .when(loading, |body| body.child("Loading..."))
            .child(div().flex().flex_1().min_h_0().child(list).children(bar))
    }
}

/// The chatters under their headings, or those that `query` finds without them.
fn user_rows(users: &[DggUser], query: &str) -> Vec<UserRow> {
    let query = query.to_lowercase();
    let mut sections: [Vec<&str>; SECTIONS.len()] = Default::default();
    for user in users {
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
        if query.is_empty() {
            rows.push(UserRow::Heading(format!("{title} ({})", nicks.len())));
        }
        rows.extend(nicks.into_iter().map(|nick| UserRow::Name(nick.to_owned())));
        if query.is_empty() {
            rows.push(UserRow::Gap);
        }
    }
    rows
}

fn load_emojis(set: &str) -> Emojis {
    let mut emojis = Emojis::embedded().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not load the emoji");
        Emojis::default()
    });
    emojis.set_emoji_set(set);
    emojis
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_has_one_word_and_any_tags() {
        let (word, tags) = word_and_tags("tag:Foo Bar tag:baz ta");
        assert_eq!(word, "bar");
        assert_eq!(tags, ["foo", "baz"]);
    }

    #[test]
    fn links_tell_emoji_from_emotes() {
        assert_eq!(code_of(&emoji_link("joy")), Some("joy"));
        assert_eq!(code_of(&emote_link("LUL")), None);
    }

    #[test]
    fn hotkeys_name_the_pages() {
        let tab = EmoteTab::Favourite;
        assert_eq!(tab.named("previous"), Some(EmoteTab::Emojis));
        assert_eq!(tab.named("next"), Some(EmoteTab::Subs));
        assert_eq!(tab.named("2"), Some(EmoteTab::Channel));
        assert_eq!(tab.named("9"), None);
    }

    #[test]
    fn chatters_have_headings_unless_searched() {
        let user = |nick: &str, feature: &str| DggUser {
            nick: nick.to_owned(),
            features: vec![feature.to_owned()],
            ..DggUser::default()
        };
        let users = [user("bob", "vip"), user("Al", "vip"), user("bot", "bot")];
        let name = |name: &str| UserRow::Name(name.to_owned());
        assert_eq!(
            user_rows(&users, "")[..4],
            [
                UserRow::Heading("VIPs (2)".to_owned()),
                name("Al"),
                name("bob"),
                UserRow::Gap,
            ]
        );
        assert_eq!(user_rows(&users, "BO"), [name("bob"), name("bot")]);
    }

    #[test]
    fn components_are_the_last_emoji() {
        let pages = emoji_pages(&load_emojis("Twitter"));
        let title = |index: usize| pages[index].message_text.as_str();
        assert_eq!(title(0), "Activities");
        assert_eq!(title(pages.len() - 2), "Component");
    }
}
