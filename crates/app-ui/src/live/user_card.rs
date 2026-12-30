// SPDX-License-Identifier: MIT
//! The user card: a user's picture, what chat and the site know of them, links to their profile
//! and logs, whispering, ignoring their highlights, notes on them and their latest messages. Ports
//! `UserInfoPopup`; `twitch_card.rs` and `kick_card.rs` have what is only for those.

use std::cell::Cell;
use std::rc::Rc;

use app_core::window_layout::SplitDescriptor;
use chat_images::{Image, ImagePtr};
use chat_model::flags::MessageFlags;
use chat_util::aliases::Url;
use chat_util::format_time::format_long_friendly_duration;
use dgg::site::{bigscreen_url, logs_url, profile_url};
use dgg::{DggProfile, DggUser};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, Div, EntityId, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Point, SharedString, Stateful, Window, WindowControlArea, canvas, div, img, px, rgb,
    rgba, size,
};
use serde_json::{Value, json};

use super::kick_card::KickCard;
use super::twitch_card::{self, TwitchCard};
use super::{ChatMessage, ChatWindow, Command, PopupKind, Tip};
use crate::icons::sharp_svg;
use crate::saved::{self, BLACKLIST};

const LOGIN_WANTED: &str =
    "destiny.gg did not give out profile details (it wants a login it did not accept).";

pub(super) const LOADING: &str = "(loading...)";
pub(super) const UNAVAILABLE: &str = "(not available)";

pub(super) struct UserCard {
    /// As asked for, then as the user spells it.
    pub(super) nick: String,
    /// Tells its answers from those for the cards before it. `None` on destiny.gg, where the name
    /// does.
    pub(super) number: Option<u64>,
    /// Set for users of Twitch.
    pub(super) twitch: Option<Box<TwitchCard>>,
    /// Set for users of Kick.
    pub(super) kick: Option<Box<KickCard>>,
    /// What 7TV has of them, for users of those two.
    pub(super) seventv: Option<Seventv>,
    /// The view of the split that it was opened in.
    pub(super) pane: Option<EntityId>,
    /// `None` until the chat thread has answered, and for a user not seen in chat.
    user: Option<DggUser>,
    /// What the site said; the error is the HTTP status. `None` until it answers.
    profile: Option<Result<Box<DggProfile>, Option<u16>>>,
    /// Whether the message list holds anything.
    has_messages: bool,
    /// The picture's address and image.
    pub(super) avatar: Option<(String, ImagePtr)>,
    /// Their highlights are ignored.
    pub(super) ignored: Ignored,
    /// The notes on them; `None` until their id is known.
    notes: Option<Notes>,
    /// The notes box is open.
    editing: bool,
    /// Whether it was opened with `/usercard`, which puts it right at the pointer.
    pub(super) typed: bool,
    /// Closes when another window gets the keyboard, unless pinned.
    auto_close: bool,
    /// The height the window was last fitted to; resizing it by hand stays until this changes.
    fitted: Rc<Cell<Pixels>>,
    /// Where the picture's right-click menu is open.
    menu: Option<Point<Pixels>>,
}

/// The user's picture at 7TV.
pub(super) struct Seventv {
    pub(super) id: String,
    /// `None` if they have none there, or the same one.
    pub(super) picture: Option<(String, ImagePtr)>,
    /// That one is shown, not the site's own.
    pub(super) shown: bool,
}

/// What an entry of the picture's menu does with its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MenuAction {
    Open(String),
    Copy(String),
    /// Shows a channel in a new popup window.
    Popup(SplitDescriptor),
    /// Shows a channel in a new tab.
    Tab(SplitDescriptor),
}

/// The picture's menu (`UserInfoPopup::onDggProfilePictureClick`); the picture's own entries
/// need its address.
fn avatar_menu(nick: &str, photo: Option<&str>) -> Vec<(&'static str, MenuAction)> {
    let mut entries = vec![
        (
            "Open profile in browser",
            MenuAction::Open(profile_url(nick).as_str().to_owned()),
        ),
        (
            "Open logs in browser",
            MenuAction::Open(logs_url(nick).as_str().to_owned()),
        ),
    ];
    if let Some(photo) = photo {
        entries.push(("Open avatar in browser", MenuAction::Open(photo.to_owned())));
        entries.push(("Copy avatar link", MenuAction::Copy(photo.to_owned())));
    }
    entries
}

/// The least height of the card's messages (`latestMessages->setMinimumSize`).
const MESSAGES_HEIGHT: f32 = 275.0;

/// The most the part above the messages may take before it scrolls.
const MAX_HEAD_HEIGHT: f32 = 420.0;

/// The width of the picture's menu before the zoom.
const MENU_WIDTH: f32 = 230.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ignored {
    No,
    /// By an entry with their name.
    ByName,
    /// By a pattern, which the card leaves alone.
    ByPattern,
}

struct Notes {
    /// Where `user-data.json` keeps them.
    path: String,
    text: String,
}

/// The picture's width and height before the zoom, as in C++.
pub(super) const AVATAR_SIZE: u16 = 100;

/// The file of the notes, beside the settings, as the C++ names it.
const USER_DATA: &str = "user-data.json";

impl UserCard {
    /// The picture to show, with its address.
    pub(super) fn picture(&self) -> Option<&(String, ImagePtr)> {
        let seventv = self.seventv.as_ref().filter(|seventv| seventv.shown);
        let seventv = seventv.and_then(|seventv| seventv.picture.as_ref());
        seventv.or(self.avatar.as_ref())
    }

    /// The window's title.
    pub(super) fn title(&self) -> String {
        let twitch = self.twitch.as_ref();
        let name = twitch.and_then(|card| card.display_name());
        let name = name.unwrap_or(&self.nick);
        let kick = self.kick.as_ref().map(|card| card.slug.as_str());
        let chat = twitch.map(|card| card.chat_name()).or(kick);
        let chat = chat.unwrap_or("destiny.gg");
        format!("{name}'s Usercard - #{chat}")
    }

    fn is_of_dgg(&self) -> bool {
        self.twitch.is_none() && self.kick.is_none()
    }
}

impl ChatWindow {
    /// Shows the card of `nick` on destiny.gg.
    pub(super) fn open_user_card(&mut self, nick: &str, cx: &mut Context<Self>) {
        let active = Some(self.view.entity_id());
        let pane = active
            .filter(|&view| self.pane_of(view).is_some_and(|pane| pane.is_dgg()))
            .or_else(|| Some(self.dgg_views().first()?.entity_id()));
        let card = self.new_card(nick, pane);
        // Fails only if the chat thread is gone.
        let _ = self.typed.send(Command::UserCard(nick.to_owned()));
        self.show_card(card, cx);
    }

    /// The card of `nick`, opened in the split with the view `pane`.
    pub(super) fn new_card(&self, nick: &str, pane: Option<EntityId>) -> UserCard {
        let auto_close = self.card_auto_closes();
        let ignored = self.ignored(nick);
        UserCard {
            nick: nick.to_owned(),
            number: None,
            twitch: None,
            kick: None,
            seventv: None,
            pane,
            user: None,
            profile: None,
            has_messages: false,
            avatar: None,
            ignored,
            notes: None,
            editing: false,
            typed: false,
            auto_close,
            fitted: Rc::default(),
            menu: None,
        }
    }

    /// Shows a card. There is one card window, which moves on to the next user.
    pub(super) fn show_card(&mut self, card: UserCard, cx: &mut Context<Self>) {
        self.user_card = Some(card);
        self.fill_card_messages(cx);
        self.load_card_notes();
        self.open_popup(PopupKind::UserCard, cx);
        cx.notify();
    }

    pub(super) fn user_card_arrived(
        &mut self,
        nick: &str,
        user: Option<DggUser>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.card_of(nick) else {
            return;
        };
        if let Some(user) = &user
            && !user.nick.is_empty()
        {
            card.nick.clone_from(&user.nick);
        }
        card.user = user;
        self.load_card_notes();
        cx.notify();
    }

    pub(super) fn user_profile_arrived(
        &mut self,
        nick: &str,
        profile: Result<Box<DggProfile>, Option<u16>>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.card_of(nick) else {
            return;
        };
        if let Ok(profile) = &profile
            && !profile.user.nick.is_empty()
        {
            card.nick.clone_from(&profile.user.nick);
        }
        card.profile = Some(profile);
        self.load_card_notes();
        cx.notify();
    }

    pub(super) fn user_avatar_arrived(
        &mut self,
        nick: &str,
        photo: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(card), Some(photo)) = (self.card_of(nick), photo) else {
            return;
        };
        if card.avatar.as_ref().is_some_and(|(held, _)| *held == photo) {
            return;
        }
        let image = Image::from_autoscaled_url(&Url::from(photo.as_str()), AVATAR_SIZE);
        card.avatar = Some((photo, image));
        cx.notify();
    }

    pub(super) fn has_card_avatar(&self) -> bool {
        self.user_card
            .as_ref()
            .is_some_and(|card| card.avatar.is_some())
    }

    /// The height the card asked its window to have, once it has been drawn.
    pub(super) fn card_height(&self) -> Option<Pixels> {
        let height = self.user_card.as_ref()?.fitted.get();
        (height > Pixels::default()).then_some(height)
    }

    /// Whether the card closes by itself; such a card has no title bar (`DraggablePopup`).
    pub(super) fn card_auto_closes(&self) -> bool {
        self.settings_value("/behaviour/autoCloseUserPopup")
            .and_then(|value| value.as_bool())
            .unwrap_or(true)
    }

    /// Whether the card's picture moves, so that its window has to keep repainting.
    pub(super) fn card_avatar_animated(&self) -> bool {
        self.user_card
            .as_ref()
            .and_then(UserCard::picture)
            .is_some_and(|(_, image)| image.animated())
    }

    /// Closes the picture's menu; false if it was not open.
    pub(super) fn close_card_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self
            .user_card
            .as_mut()
            .is_some_and(|card| card.menu.take().is_some());
        if open {
            cx.notify();
        }
        open
    }

    /// The picture, or nothing until there is one. A click opens the profile, a right click
    /// the menu.
    fn avatar_box(&self, card: &UserCard, cx: &mut Context<Self>) -> Stateful<Div> {
        let size = self.scaled(f32::from(AVATAR_SIZE));
        let profile = match (&card.twitch, &card.kick) {
            (Some(_), _) => twitch_card::channel_url(&card.nick),
            (_, Some(kick)) => kick.page(&card.nick),
            _ => profile_url(&card.nick).to_string(),
        };
        let picture = card
            .picture()
            .and_then(|(_, image)| image.bitmap_or_load())
            .and_then(|bitmap| self.card_images.borrow_mut().get(bitmap));
        let hidden = self.rules.is_streaming() && self.appearance.streamer.hide_avatars;
        let picture = picture.filter(|_| !hidden);
        div()
            .id("usercard-avatar")
            .flex_none()
            .self_center()
            .size(size)
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .when_some(picture, |frame, picture| {
                // `PixmapButton` keeps a margin of 6 around its picture.
                frame.child(img(picture).size(self.scaled(f32::from(AVATAR_SIZE) - 12.0)))
            })
            .when(hidden, |frame| {
                frame
                    .child(img("streamerMode.png").size(self.scaled(f32::from(AVATAR_SIZE) - 12.0)))
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&profile)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if let Some(card) = &mut this.user_card {
                        card.menu = Some(event.position);
                        cx.notify();
                    }
                }),
            )
    }

    /// The open menu; a click anywhere else closes it.
    fn card_menu(&self, card: &UserCard, cx: &mut Context<Self>) -> Option<Div> {
        let at = card.menu?;
        let entries = if card.is_of_dgg() {
            let photo = card.avatar.as_ref().map(|(photo, _)| photo.as_str());
            avatar_menu(&card.nick, photo)
        } else {
            twitch_card::avatar_menu(card)
        };
        if entries.is_empty() {
            return None;
        }
        let hover = self.color("splits.messageSeperator");
        let rows = entries.into_iter().map(|(label, action)| {
            div()
                .id(label)
                .px(self.scaled(12.0))
                .py(self.scaled(3.0))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    match &action {
                        MenuAction::Open(url) => cx.open_url(url),
                        MenuAction::Copy(text) => {
                            crate::clipboard::write(cx, ClipboardItem::new_string(text.clone()));
                        }
                        MenuAction::Popup(split) => this.popup_channel(split.clone(), cx),
                        MenuAction::Tab(split) => this.open_in_new_tab(split.clone(), cx),
                    }
                    this.close_card_menu(cx);
                }))
        });
        let close =
            |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.close_card_menu(cx);
            };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(close))
                .on_mouse_down(MouseButton::Right, cx.listener(close))
                .child(
                    div()
                        .absolute()
                        .left(at.x)
                        .top(at.y)
                        .w(self.scaled(MENU_WIDTH))
                        .py(self.scaled(4.0))
                        .flex()
                        .flex_col()
                        .bg(self.color("splits.header.background"))
                        .border_1()
                        .border_color(hover)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(rows),
                ),
        )
    }

    /// A small picture that is clicked, with a tooltip.
    pub(super) fn card_icon(
        &self,
        id: &'static str,
        path: &'static str,
        tip: &'static str,
    ) -> Stateful<Div> {
        let background = self.color("splits.background");
        let foreground = self.color("messages.textColors.regular");
        div()
            .id(id)
            .flex_none()
            .occlude()
            .cursor_pointer()
            // `setScaleIndependentSize(18, 18)` with a margin of 3
            .p(self.scaled(3.0))
            .child(sharp_svg(path, self.scaled(12.0)))
            .tooltip(move |_, cx| {
                cx.new(|_| Tip {
                    text: tip.into(),
                    background,
                    foreground,
                })
                .into()
            })
    }

    /// `element` with a tooltip.
    pub(super) fn with_tip(
        &self,
        element: Stateful<Div>,
        tip: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let text = tip.into();
        let background = self.color("splits.background");
        let foreground = self.color("messages.textColors.regular");
        element.tooltip(move |_, cx| {
            cx.new(|_| Tip {
                text: text.clone(),
                background,
                foreground,
            })
            .into()
        })
    }

    /// The button that copies `text`.
    pub(super) fn copy_button(
        &self,
        id: &'static str,
        tip: &'static str,
        text: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = if self.appearance.theme.is_light() {
            "raw/buttons/copyDark.svg"
        } else {
            "raw/buttons/copyLight.svg"
        };
        self.card_icon(id, path, tip)
            // `DimButton::Dim::Lots`
            .opacity(0.15)
            .hover(|style| style.opacity(1.0))
            .on_click(cx.listener(move |_, _, _, cx| {
                crate::clipboard::write(cx, ClipboardItem::new_string(text.clone()));
            }))
    }

    /// Pins a card that would close itself.
    fn pin_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let path = if self.card_pinned {
            "buttons/pinEnabled.svg"
        } else if self.appearance.theme.is_light() {
            "buttons/pinDisabled-lightMode.svg"
        } else {
            "buttons/pinDisabled-darkMode.svg"
        };
        let tip = if self.card_pinned {
            "Unpin Window"
        } else {
            "Pin Window"
        };
        self.card_icon("usercard-pin", path, tip)
            .on_click(cx.listener(|this, _, _, cx| this.pin_card(cx)))
    }

    /// Pins the card, or unpins it.
    pub(super) fn pin_card(&mut self, cx: &mut Context<Self>) {
        self.card_pinned = !self.card_pinned;
        cx.notify();
    }

    /// The first line: the name, the id and the buttons for them.
    fn title_line(&self, card: &UserCard, cx: &mut Context<Self>) -> Div {
        let line = div().flex().items_center().h(self.scaled(18.0));
        let pin = card.auto_close.then(|| self.pin_button(cx));
        if let Some(twitch) = &card.twitch {
            let parts = self.twitch_names_line(card, twitch, cx);
            return line.children(parts).children(pin);
        }
        if let Some(kick) = &card.kick {
            let parts = self.kick_names_line(card, kick, cx);
            return line.children(parts).children(pin);
        }
        let id = card
            .profile
            .as_ref()
            .and_then(|answer| answer.as_ref().ok())
            .map(|profile| profile.user.id)
            .or_else(|| card.user.as_ref().map(|user| user.id))
            .filter(|&id| id > 0);
        line.child(self.card_name(card.nick.clone()))
            .child(self.copy_button("usercard-copy-name", "Copy name", card.nick.clone(), cx))
            .child(div().flex_1())
            .child(self.card_id(match id {
                Some(id) => format!("ID: {id}"),
                None if card.profile.is_none() => format!("ID: {LOADING}"),
                None => format!("ID {UNAVAILABLE}"),
            }))
            .when_some(id, |line, id| {
                line.child(self.copy_button("usercard-copy-id", "Copy ID", id.to_string(), cx))
            })
            .children(pin)
    }

    /// A name in the first line.
    pub(super) fn card_name(&self, name: String) -> Div {
        div()
            .min_w_0()
            .truncate()
            .mr(self.scaled(8.0))
            .font_weight(FontWeight::BOLD)
            .child(name)
    }

    /// The ID in the first line.
    pub(super) fn card_id(&self, text: String) -> Div {
        div()
            .flex_none()
            .mr(self.scaled(8.0))
            .text_color(rgb(0xaa_aa_aa))
            .child(text)
    }

    /// Whether there is someone to whisper: a login, and not one's own card.
    fn can_whisper(&self, card: &UserCard) -> bool {
        if card.twitch.is_some() {
            // the C++ always offers it there
            return true;
        }
        if card.kick.is_some() {
            // Kick has no whispers
            return false;
        }
        let account = self.accounts.current();
        !account.is_anonymous() && !account.username().eq_ignore_ascii_case(&card.nick)
    }

    /// Starts a whisper to the card's user in the input box of the split that it was opened in.
    fn whisper(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &self.user_card else {
            return;
        };
        let (nick, pane) = (card.nick.clone(), card.pane);
        self.in_window_of(pane, cx, move |this, window, cx| {
            window.activate_window();
            let pane = pane.and_then(|view| this.pane_of(view));
            let (view, input) = match pane {
                Some(pane) => (pane.view.clone(), pane.input.clone()),
                None => (this.view.clone(), this.input.clone()),
            };
            this.select_view(&view, window, cx);
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            let text = crate::input::whisper_text(&input.read(cx).content, &nick);
            input.update(cx, |input, cx| input.set_text(&text, window, cx));
        });
    }

    pub(super) fn card_closes_on_blur(&self) -> bool {
        !self.card_pinned
            && self.user_card.as_ref().is_some_and(|card| {
                let asking = card.twitch.as_ref().is_some_and(|card| card.asking);
                card.auto_close && !card.editing && !asking
            })
    }

    fn settings_value(&self, path: &str) -> Option<Value> {
        saved::read_value(self.settings_file.as_ref()?, path)
    }

    fn blacklist_rows(&self) -> Vec<Value> {
        match self.settings_value(BLACKLIST) {
            Some(Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn ignored(&self, nick: &str) -> Ignored {
        if self
            .blacklist_rows()
            .iter()
            .any(|row| is_name_entry(row, nick))
        {
            return Ignored::ByName;
        }
        let blacklist = self.rules.blacklist.read();
        let matched = blacklist
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|entry| entry.is_match(nick));
        if matched {
            Ignored::ByPattern
        } else {
            Ignored::No
        }
    }

    /// Puts the card's user on the list of those who never highlight, or takes them off it.
    fn toggle_ignored(&mut self, cx: &mut Context<Self>) {
        let Some(nick) = self.user_card.as_ref().map(|card| card.nick.clone()) else {
            return;
        };
        let mut rows = self.blacklist_rows();
        let before = rows.len();
        rows.retain(|row| !is_name_entry(row, &nick));
        if rows.len() == before {
            rows.push(json!({"pattern": nick, "regex": false}));
        }
        self.rules.set_list(BLACKLIST, &rows);
        // The settings window holds a copy of the list while it has been open.
        if let Some(table) = self.tables.get_mut(BLACKLIST) {
            *table = Value::Array(rows.clone());
        }
        self.save(BLACKLIST, Value::Array(rows));
        let ignored = self.ignored(&nick);
        if let Some(card) = &mut self.user_card {
            card.ignored = ignored;
        }
        cx.notify();
    }

    /// Reads the notes once the user's id is known. They are kept by id, as in C++.
    pub(super) fn load_card_notes(&mut self) {
        let Some(card) = &self.user_card else {
            return;
        };
        if card.notes.is_some() {
            return;
        }
        let profile = card
            .profile
            .as_ref()
            .and_then(|answer| answer.as_ref().ok());
        let id = profile
            .map(|profile| profile.user.id)
            .filter(|&id| id > 0)
            .or_else(|| card.user.as_ref().map(|user| user.id))
            .filter(|&id| id > 0);
        let id = match (&card.twitch, &card.kick) {
            (Some(card), _) => card.user_id().map(str::to_owned),
            (_, Some(card)) => card.notes_id(),
            _ => id.map(|id| format!("dgg:{id}")),
        };
        let (Some(id), Some(settings)) = (id, &self.settings_file) else {
            return;
        };
        let path = format!("/users/{id}/notes");
        let text = saved::read_value(&settings.with_file_name(USER_DATA), &path)
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        if let Some(card) = &mut self.user_card {
            card.notes = Some(Notes { path, text });
        }
    }

    fn edit_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = &mut self.user_card else {
            return;
        };
        let Some(notes) = &card.notes else {
            return;
        };
        card.editing = true;
        let text = notes.text.clone();
        let focus = self.note_input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        self.note_input
            .update(cx, |input, cx| input.set_text(&text, window, cx));
        cx.notify();
    }

    fn close_notes(&mut self, keep: bool, cx: &mut Context<Self>) {
        let typed = self.note_input.read(cx).content.trim().to_owned();
        let Some(card) = &mut self.user_card else {
            return;
        };
        card.editing = false;
        if keep
            && let Some(notes) = &mut card.notes
            && let Some(settings) = &self.settings_file
        {
            saved::save_value(
                &settings.with_file_name(USER_DATA),
                &notes.path,
                Value::from(typed.as_str()),
            );
            notes.text = typed;
        }
        cx.notify();
    }

    /// Whether streamer mode keeps the notes off the screen.
    fn hides_notes(&self) -> bool {
        self.rules.is_streaming() && self.appearance.streamer.hide_notes
    }

    /// The notes, or the box they are written in.
    fn notes_section(&self, card: &UserCard, cx: &mut Context<Self>) -> Option<Div> {
        let notes = card.notes.as_ref()?;
        let section = div().flex().flex_col().gap(self.scaled(6.0));
        if self.hides_notes() {
            return Some(section.child("Notes hidden in streamer mode."));
        }
        let buttons = div().flex().gap(self.scaled(8.0));
        if card.editing {
            let input = div()
                .border_1()
                .border_color(self.color("splits.messageSeperator"))
                .p(self.scaled(4.0))
                .child(self.note_input.clone());
            let buttons = buttons
                .child(
                    self.button("usercard-notes-save", "Save")
                        .on_click(cx.listener(|this, _, _, cx| this.close_notes(true, cx))),
                )
                .child(
                    self.button("usercard-notes-cancel", "Cancel")
                        .on_click(cx.listener(|this, _, _, cx| this.close_notes(false, cx))),
                );
            return Some(section.child(input).child(buttons));
        }
        (!notes.text.is_empty()).then(|| section.child(notes.text.clone()))
    }

    /// A button without a frame, as `LabelButton` draws it.
    pub(super) fn flat_button(&self, id: &'static str, label: &'static str) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .px(self.scaled(6.0))
            .py(self.scaled(2.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(label)
    }

    /// The centred row between the lines: ignoring, notes, whisper and logs.
    fn actions(&self, card: &UserCard, cx: &mut Context<Self>) -> Div {
        let logs = card.is_of_dgg().then(|| logs_url(&card.nick));
        let (before, after) = match &card.twitch {
            Some(twitch) => self.twitch_actions(card, twitch, cx),
            None => Default::default(),
        };
        // Twitch users come with the checkbox to block them, unless it's the user
        let may_ignore = card.twitch.is_none() || !before.is_empty();
        let label = match card.ignored {
            Ignored::ByPattern => "Highlights ignored by a pattern",
            Ignored::No | Ignored::ByName => "Ignore highlights",
        };
        let notes = card
            .notes
            .as_ref()
            .filter(|_| !self.hides_notes() && !card.editing);
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(self.scaled(6.0))
            .min_h(self.scaled(27.0))
            .children(before)
            .when(may_ignore && self.settings_file.is_some(), |row| {
                let ignored = card.ignored != Ignored::No;
                row.child(
                    self.checkbox("usercard-ignore", label, ignored)
                        .h(self.scaled(20.0))
                        .pr(self.scaled(6.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let by_pattern = this
                                .user_card
                                .as_ref()
                                .is_some_and(|card| card.ignored == Ignored::ByPattern);
                            if !by_pattern {
                                this.toggle_ignored(cx);
                            }
                        })),
                )
            })
            .when_some(notes, |row, notes| {
                let label = if notes.text.is_empty() {
                    "Add notes"
                } else {
                    "Edit notes"
                };
                row.child(
                    self.flat_button("usercard-notes-edit", label)
                        .on_click(cx.listener(|this, _, window, cx| this.edit_notes(window, cx))),
                )
            })
            .when(self.can_whisper(card), |row| {
                row.child(
                    self.flat_button("usercard-whisper", "Whisper")
                        .on_click(cx.listener(|this, _, _, cx| this.whisper(cx))),
                )
            })
            .children(after)
            .when_some(logs, |row, logs| {
                row.child(
                    self.with_tip(
                        self.flat_button("usercard-logs", "Logs"),
                        "Open the user's logs on RustleSearch",
                    )
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(logs.as_str()))),
                )
            })
    }

    /// Puts the user's messages among the recent ones in the card.
    pub(super) fn fill_card_messages(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &mut self.user_card else {
            return;
        };
        let mut found: Vec<ChatMessage> = match (&card.twitch, &card.kick) {
            (Some(card), _) => card.messages(),
            (_, Some(card)) => {
                let lines = self.kick.backlog(&card.slug).into_iter().flatten();
                lines.cloned().collect()
            }
            _ => self.backlog.iter().cloned().collect(),
        };
        found.retain(|message| is_about(message, &card.nick));
        card.has_messages = !found.is_empty();
        self.card_view.update(cx, |view, cx| {
            view.clear_messages(cx);
            for message in found {
                view.push(message, cx);
            }
        });
    }

    /// Adds a new message of destiny.gg to the card if it is about its user.
    pub(super) fn push_card_message(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        if self.user_card.as_ref().is_some_and(UserCard::is_of_dgg) {
            self.add_card_message(message, cx);
        }
    }

    pub(super) fn add_card_message(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        let Some(card) = &mut self.user_card else {
            return;
        };
        if !is_about(message, &card.nick) {
            return;
        }
        if !card.has_messages {
            card.has_messages = true;
            cx.notify();
        }
        self.card_view
            .update(cx, |view, cx| view.push(message.clone(), cx));
    }

    /// The chat was emptied for another account.
    pub(super) fn clear_card_messages(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = &mut self.user_card {
            if !card.is_of_dgg() {
                return;
            }
            card.has_messages = false;
        }
        self.card_view
            .update(cx, |view, cx| view.clear_messages(cx));
    }

    /// The card, if it still shows `nick` of destiny.gg: it may have moved on to someone else.
    fn card_of(&mut self, nick: &str) -> Option<&mut UserCard> {
        self.user_card
            .as_mut()
            .filter(|card| card.is_of_dgg() && card.nick.eq_ignore_ascii_case(nick))
    }

    pub(super) fn user_card_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = div().size_full().relative().flex().flex_col();
        let Some(card) = &self.user_card else {
            return body.into_any_element();
        };
        let line_color = self.color("splits.messageSeperator");
        // The C++ draws the edge inside the margin of 9.
        let edge = if card.auto_close { px(1.0) } else { px(0.0) };
        let margin = self.scaled(9.0) - edge;
        // `Line`: a thin grey line in the middle of 8 pixels.
        let height = self.scaled(8.0);
        let separator = move || {
            div()
                .flex_none()
                .h(height)
                .flex()
                .items_center()
                .child(div().w_full().h(px(1.0)).bg(rgba(0x99_99_99_99)))
        };
        // Without a title bar the window is moved by its head and needs an edge.
        let head = div()
            .flex()
            .gap(self.scaled(6.0))
            .when(card.auto_close, |head| {
                head.window_control_area(WindowControlArea::Drag)
                    .when(!cfg!(windows), |head| {
                        head.on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.start_window_move();
                        })
                    })
            })
            .child(
                div()
                    .flex_none()
                    .self_center()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(self.avatar_box(card, cx))
                    .children(self.switch_picture(card, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(9.0))
                    .pl(self.scaled(17.0))
                    .pr(self.scaled(9.0))
                    .child(self.title_line(card, cx))
                    .children(self.user_card_details(card, cx)),
            );
        // The window is as high as the head needs plus the messages, as C++ sizes it.
        let fitted = card.fitted.clone();
        let below = self.scaled(6.0 + MESSAGES_HEIGHT + 9.0);
        let moderates = self.card_moderates(card);
        let least_width = if moderates {
            self.scaled(twitch_card::MODERATION_WIDTH)
        } else {
            px(0.0)
        };
        let measure = canvas(
            move |bounds, window, cx| {
                let height = (bounds.bottom() + below).ceil();
                if fitted.replace(height) != height {
                    let width = window.viewport_size().width.max(least_width);
                    window.defer(cx, move |window, _| window.resize(size(width, height)));
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        // A long bio scrolls, so that the messages keep their room.
        let about = div()
            .id("usercard")
            .max_h(self.scaled(MAX_HEAD_HEIGHT))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(self.scaled(6.0))
            .px(margin)
            .pt(margin)
            .text_size(self.scaled(12.0))
            .line_height(self.scaled(16.0))
            .child(head)
            .child(separator())
            .child(self.actions(card, cx))
            .children(self.notes_section(card, cx))
            .when(moderates, |about| {
                about
                    .child(separator())
                    .child(self.moderation_row(card, cx))
            })
            .child(separator());
        let messages = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .mx(margin)
            .mt(self.scaled(6.0))
            .mb(margin);
        let messages = if card.has_messages {
            messages.child(self.card_view.clone())
        } else {
            messages.p(self.scaled(12.0)).child("No recent messages")
        };
        body.bg(self.color("window.background"))
            .when(card.auto_close, |body| {
                body.border_1().border_color(line_color)
            })
            .child(div().relative().flex_none().child(about).child(measure))
            .child(messages)
            .children(self.card_menu(card, cx))
            .into_any_element()
    }

    /// The lines under the name, in the order of the C++ card.
    fn user_card_details(&self, card: &UserCard, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(twitch) = &card.twitch {
            return self.twitch_details(twitch);
        }
        if let Some(kick) = &card.kick {
            return self.kick_details(kick);
        }
        let line = |text: String| div().child(text).into_any_element();
        let row = self.scaled(16.0);
        let blank = || div().flex_none().h(row).into_any_element();
        let mut lines = Vec::new();
        let profile = card
            .profile
            .as_ref()
            .and_then(|answer| answer.as_ref().ok());
        // What the site says, else what chat already knows.
        let nobody = DggUser::default();
        let user = profile
            .map(|profile| &profile.user)
            .or(card.user.as_ref())
            .unwrap_or(&nobody);

        if !user.watching_platform.is_empty() {
            let (platform, id) = (&user.watching_platform, &user.watching_id);
            let stream = bigscreen_url(platform, id);
            let link = div()
                .id("usercard-watching")
                .occlude()
                .cursor_pointer()
                .text_color(self.color("messages.textColors.link"))
                .child(format!("{id} on {platform}"))
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(stream.as_str())));
            lines.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(self.scaled(4.0))
                    // a `MarkdownLabel` has a margin of 4 around its text
                    .min_h(self.scaled(24.0))
                    .pl(self.scaled(4.0))
                    .child("Watching:")
                    .child(link)
                    .into_any_element(),
            );
        }
        let created = user.created.and_then(|created| {
            let created = jiff::Timestamp::from_second(created).ok()?;
            let ago = format_long_friendly_duration(created, jiff::Timestamp::now());
            Some((local_date(created), format!("{ago} ago")))
        });
        lines.push(match created {
            Some((date, ago)) => self
                .with_tip(
                    div()
                        .id("usercard-created")
                        .child(format!("Created: {date}")),
                    ago,
                )
                .into_any_element(),
            None if card.profile.is_none() => line(format!("Created: {LOADING}")),
            None => line(format!("Created: {UNAVAILABLE}")),
        });
        // The site has `subscriber` among the features but no tier.
        if user.sub_tier > 0 {
            lines.push(line(format!("Subscriber, tier {}", user.sub_tier)));
        } else if user.features.iter().any(|feature| feature == "subscriber") {
            lines.push(line("Subscriber".to_owned()));
        } else {
            // the C++ keeps the room of an empty label
            lines.push(blank());
        }

        let Some(profile) = profile else {
            lines.push(blank());
            if let Some(Err(Some(401 | 403))) = &card.profile {
                lines.push(line(LOGIN_WANTED.to_owned()));
            }
            return lines;
        };
        let about: Vec<String> = [("Age", &profile.age), ("Gender", &profile.gender)]
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(label, value)| format!("{label}: {value}"))
            .collect();
        lines.push(if about.is_empty() {
            blank()
        } else {
            line(about.join("  ·  "))
        });
        if !profile.bio.is_empty() {
            lines.push(line(format!("Bio: {}", profile.bio)));
        }
        lines
    }
}

/// The day of a time, where the user is.
pub(super) fn local_date(time: jiff::Timestamp) -> String {
    time.to_zoned(jiff::tz::TimeZone::system())
        .date()
        .to_string()
}

/// Whether the card of `nick` lists the message (`checkMessageUserName`): what they said, what was
/// done to them and their subscriptions, but no whispers.
fn is_about(message: &ChatMessage, nick: &str) -> bool {
    let flags = message.flags.get();
    if flags.intersects(MessageFlags::WHISPER) {
        return false;
    }
    let subscription = flags.intersects(MessageFlags::SUBSCRIPTION)
        && message.login_name.is_empty()
        && message
            .message_text
            .split(' ')
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case(nick));
    subscription
        || message.login_name.eq_ignore_ascii_case(nick)
        || message.timeout_user.eq_ignore_ascii_case(nick)
}

/// Whether the blacklist entry is for this very name, not a pattern.
fn is_name_entry(row: &Value, nick: &str) -> bool {
    row.get("regex").and_then(Value::as_bool) != Some(true)
        && row
            .get("pattern")
            .and_then(Value::as_str)
            .is_some_and(|pattern| pattern.eq_ignore_ascii_case(nick))
}

#[cfg(test)]
mod tests {
    use super::{MenuAction, avatar_menu};

    #[test]
    fn the_picture_menu_offers_its_address_once_known() {
        let labels = |photo| -> Vec<&str> {
            avatar_menu("Nick", photo)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        assert_eq!(
            labels(None),
            ["Open profile in browser", "Open logs in browser"]
        );
        let entries = avatar_menu("Nick", Some("https://a/b.gif"));
        assert_eq!(
            entries[2..],
            [
                (
                    "Open avatar in browser",
                    MenuAction::Open("https://a/b.gif".to_owned())
                ),
                (
                    "Copy avatar link",
                    MenuAction::Copy("https://a/b.gif".to_owned())
                ),
            ]
        );
    }
}
