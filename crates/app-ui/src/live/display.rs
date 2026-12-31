// SPDX-License-Identifier: MIT
//! The controls of the General page for how chat looks and moves: scrolling, pausing, emote
//! size, timestamps, links, names and the send button. A change reaches open chats at once.

use std::rc::Rc;

use app_core::notebook::TabId;
use gpui::{Context, Div, Entity, Modifiers};
use serde_json::Value;

use super::{BannerView, ChatWindow, banner_flags};
use crate::appearance::{self as keys, Appearance};
use crate::channel_view::{Clicks, NameClick, Preview, Search};
use crate::more_settings as more;
use crate::online::{Online, OnlineSettings};
use crate::painted_name::Shadows;
use chat_layout::message_layout::HideSettings;
use chat_model::element_flags::MessageElementFlags as Flags;

/// `Qt::ShiftModifier`, `Qt::ControlModifier` and `Qt::AltModifier`.
const QT_SHIFT: u64 = 0x0200_0000;
const QT_CONTROL: u64 = 0x0400_0000;
const QT_ALT: u64 = 0x0800_0000;

/// The dropdowns handled here that the General page lists as boxes one can type in.
pub(super) const COMBOS: [&str; 6] = [
    "Show thumbnails of streams",
    "Username font weight",
    "Pause on mouse hover",
    "Mousewheel scroll speed",
    "Message timestamp format",
    "Size",
];

/// The formats of the C++ dropdown, after "Disable".
const TIMESTAMP_FORMATS: [&str; 12] = [
    "h:mm",
    "hh:mm",
    "h:mm a",
    "hh:mm a",
    "h:mm:ss",
    "hh:mm:ss",
    "h:mm:ss a",
    "hh:mm:ss a",
    "h:mm:ss.zzz",
    "h:mm:ss.zzz a",
    "hh:mm:ss.zzz",
    "hh:mm:ss.zzz a",
];

/// The elements a chat shows.
pub(super) fn chat_flags(appearance: &Appearance) -> Flags {
    let mut flags = Flags::USERNAME | Flags::TEXT | Flags::EMOJI_TEXT | Flags::ALWAYS_SHOW;
    flags |= if appearance.emote_images {
        Flags::EMOTE_IMAGE
    } else {
        Flags::EMOTE_TEXT
    };
    flags |= Flags::MENTION | Flags::BITS_AMOUNT | Flags::COLLAPSED;
    if !appearance.more.is_on(more::REPLY_CONTEXT) {
        flags |= Flags::REPLIED_MESSAGE;
    }
    flags |= Flags::CHANNEL_POINT_REWARD | Flags::TWITCH_GIF | Flags::BADGE_SHARED_CHANNEL;
    flags |= if appearance.animate {
        Flags::BITS_ANIMATED
    } else {
        Flags::BITS_STATIC
    };
    if appearance.vanity_badges {
        flags |= Flags::BADGE_VANITY;
    }
    for (path, shown) in [
        (more::AUTHORITY_BADGES, Flags::BADGE_GLOBAL_AUTHORITY),
        (more::PREDICTION_BADGES, Flags::BADGE_PREDICTIONS),
        (more::CHANNEL_BADGES, Flags::BADGE_CHANNEL_AUTHORITY),
        (more::SUBSCRIPTION_BADGES, Flags::BADGE_SUBSCRIPTION),
        (more::CHATTERINO_BADGES, Flags::BADGE_CHATTERINO),
        (more::FFZ_BADGES, Flags::BADGE_FFZ),
        (more::SEVENTV_BADGES, Flags::BADGE_SEVEN_TV),
        (more::BTTV_BADGES, Flags::BADGE_BTTV),
        (more::WATCH_STREAK_HEADER, Flags::WATCH_STREAK_HEADER),
        (more::REPLY_BUTTON, Flags::REPLY_BUTTON),
    ] {
        if appearance.more.is_on(path) {
            flags |= shown;
        }
    }
    if appearance.timestamps && !(appearance.hide_live_timestamps && appearance.live) {
        flags |= Flags::TIMESTAMP;
    }
    if appearance.header_timestamps {
        flags |= Flags::HEADER_TIMESTAMP;
    }
    // Without these the headers of broadcasts, subscriptions and the like are not drawn.
    if appearance.announcement_header {
        flags |= Flags::ANNOUNCEMENT_HEADER;
    }
    if appearance.subscription_header {
        flags |= Flags::SUBSCRIPTION_HEADER;
    }
    flags
}

/// The engines the General page offers: name and address.
const SEARCH_PRESETS: [(&str, &str); 3] = [
    ("DuckDuckGo", "https://duckduckgo.com/?q="),
    ("Bing", "https://www.bing.com/search?q="),
    ("Google", "https://www.google.com/search?q="),
];

/// What clicks and the right-click menu do in a chat.
pub(super) fn chat_clicks(appearance: &Appearance) -> Clicks {
    let searches = appearance.search_enabled && !appearance.search_url.is_empty();
    let action = |number| match number {
        0 => NameClick::Reply,
        2 => NameClick::Ignore,
        _ => NameClick::Mention,
    };
    let mut modifier = Modifiers::default();
    match appearance.name_click_modifier {
        QT_CONTROL if cfg!(target_os = "macos") => modifier.platform = true,
        QT_CONTROL => modifier.control = true,
        QT_ALT => modifier.alt = true,
        _ => modifier.shift = true,
    }
    Clicks {
        name_click: action(appearance.name_click),
        modified_name_click: action(appearance.modified_name_click),
        modifier,
        preview: match appearance.preview {
            0 => Preview::Never,
            2 => Preview::WithShift,
            _ => Preview::Always,
        },
        preview_scale: match appearance.preview_size.as_str() {
            "Small" => 0.5,
            "Large" => 1.5,
            "Huge" => 2.0,
            _ => 1.0,
        },
        double_click_links: appearance.double_click_links,
        search: searches.then(|| Search {
            label: if appearance.search_name.is_empty() {
                "Search".into()
            } else {
                // a painted line cannot hold a line break
                format!("Search with {}", appearance.search_name.replace('\n', " ")).into()
            },
            url: appearance.search_url.clone(),
        }),
    }
}

/// The keys that pause chat while held. Qt's Control is Command on macOS.
pub(super) fn pause_modifiers(appearance: &Appearance) -> Option<Modifiers> {
    let mut keys = Modifiers::default();
    match appearance.pause_modifier {
        QT_SHIFT => keys.shift = true,
        QT_CONTROL if cfg!(target_os = "macos") => keys.platform = true,
        QT_CONTROL => keys.control = true,
        QT_ALT => keys.alt = true,
        _ => return None,
    }
    Some(keys)
}

/// `1` as "Default", another factor as "1.5x".
fn factor_label(factor: f64) -> String {
    if (factor - 1.0).abs() < 0.001 {
        "Default".to_owned()
    } else {
        format!("{factor}x")
    }
}

fn hover_label(seconds: f32) -> String {
    if seconds < -0.5 {
        "Indefinite".to_owned()
    } else if seconds < 0.001 {
        "Disabled".to_owned()
    } else {
        format!("{seconds}s")
    }
}

impl ChatWindow {
    /// Saves a setting of the General page and shows its effect.
    pub(super) fn set_display_option(
        &mut self,
        path: &'static str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        self.appearance.set_option(path, &value);
        // the search engine's text boxes show what a preset chose
        // and the font's box what Cancel put back
        if [keys::SEARCH_URL, keys::SEARCH_NAME, keys::FONT_FAMILY].contains(&path) {
            self.tables.insert(path, value.clone());
        }
        self.save(path, value);
        self.apply_display(cx);
        if [
            keys::BOLD_SCALE,
            keys::FONT_FAMILY,
            keys::FONT_SIZE,
            keys::FONT_WEIGHT,
        ]
        .contains(&path)
        {
            self.apply_scale(cx);
        } else if path == keys::MESSAGE_OVERFLOW {
            self.style_inputs(cx);
        }
    }

    /// Draws the last-read line in the open tab of window `id`.
    pub(super) fn mark_last_read(&mut self, id: u64, cx: &mut Context<Self>) {
        let views = self.in_window(id, |this| {
            this.tabs
                .selected()
                .map_or_else(Vec::new, |tab| this.tab_views(tab))
        });
        for view in views.unwrap_or_default() {
            view.update(cx, |view, cx| view.mark_last_read(cx));
        }
    }

    /// The chat views of the splits of `tab`, in the window in use.
    fn tab_views(&self, tab: TabId) -> Vec<Entity<BannerView>> {
        let panes = self.panes.get(&tab).into_iter().flatten().flatten();
        panes.map(|pane| pane.view.clone()).collect()
    }

    /// Leaving a tab marks where its chats were read to.
    pub(super) fn mark_left_tab(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.tabs.selected() else {
            return;
        };
        match self.shown_tabs.insert(self.current, selected) {
            Some(left) if left != selected => {
                for view in self.tab_views(left) {
                    view.update(cx, |view, cx| view.mark_last_read(cx));
                }
            }
            _ => {}
        }
    }

    /// Which messages chats leave out now.
    pub(super) fn hide_settings(&self) -> HideSettings {
        let more = &self.appearance.more;
        HideSettings {
            moderated: self.appearance.hide_deleted,
            moderation_actions: self.appearance.hide_moderation
                || (self.streaming && self.appearance.streamer.hide_mod_actions),
            blocked_term_automod: more.chosen_name(more::BLOCKED_TERM_MESSAGES) == Some("Never"),
            similar: more.is_on(more::HIDE_SIMILAR),
            restricted: self.streaming && more.is_on(more::HIDE_RESTRICTED),
        }
    }

    /// Where chats look up links and paints, and whether paints are shown.
    pub(super) fn online(&self) -> (Option<Rc<Online>>, bool) {
        let more = &self.appearance.more;
        let paints = more.is_on(more::PAINTS);
        let size = more.number(more::THUMBNAIL_SIZE).unwrap_or(0);
        let settings = OnlineSettings {
            links: more.is_on(more::LINK_TIPS.path),
            thumbnail_size: size.clamp(0, 1000).unsigned_abs() as u32,
            hide_thumbnails: self.streaming && more.is_on(more::HIDE_THUMBNAILS),
            paints,
            shadows: Shadows {
                shown: more.is_on(more::PAINT_SHADOWS),
                large: more.is_on(more::LARGE_SHADOWS),
            },
        };
        let online = self.twitch.as_ref().map(|twitch| {
            let providers = twitch.server.providers().clone();
            Rc::new(Online::new(settings, twitch.links.clone(), providers))
        });
        (online, paints)
    }

    /// Looks whether streamer mode is on and shows its effect in every chat.
    pub(super) fn apply_streaming(&mut self, cx: &mut Context<Self>) {
        self.streaming = self.rules.is_streaming();
        let hide = self.hide_settings();
        let chats = self.chat_views();
        for view in chats.iter().chain([&self.search_view, &self.card_view]) {
            view.update(cx, |view, cx| view.set_hide(hide, cx));
        }
        let (online, paints) = self.online();
        let others = [&self.search_view, &self.card_view, &self.pin_view];
        for view in chats.iter().chain(others) {
            view.update(cx, |view, _| view.set_online(online.clone(), paints));
        }
        cx.notify();
    }

    pub(super) fn apply_display(&mut self, cx: &mut Context<Self>) {
        let streamer = self.appearance.streamer;
        self.rules
            .set_streaming(streamer.mode, streamer.mute_mentions);
        self.apply_streaming(cx);
        self.completion.colon_popup = self.appearance.colon_popup;
        self.completion.user_popup = self.appearance.user_popup;
        self.completion.prefix_only = self.appearance.prefix_only;
        self.completion.smart = self.appearance.smart_emotes;
        let elements = self.appearance.elements.clone();
        let scrolling = self.appearance.scrolling;
        let flags = chat_flags(&self.appearance);
        let collapse = self.appearance.more.number(more::COLLAPSE_LINES);
        let collapse = collapse
            .and_then(|lines| lines.try_into().ok())
            .unwrap_or(0);
        let look = self.appearance.look;
        let clicks = chat_clicks(&self.appearance);
        let pause = (
            self.appearance.pause_on_hover,
            pause_modifiers(&self.appearance),
        );
        let chats = self.chat_views();
        // the user card never pauses
        let pausing = chats.iter().chain([&self.search_view]);
        for view in pausing {
            view.update(cx, |view, _| view.set_pause(pause.0, pause.1));
        }
        for view in chats.iter().chain([&self.search_view, &self.card_view]) {
            view.update(cx, |view: &mut BannerView, cx| {
                view.set_elements(elements.clone());
                view.set_scrolling(scrolling);
                view.set_flags(flags);
                view.set_collapse(collapse);
                view.set_look(look, cx);
                view.set_clicks(clicks.clone());
                view.relayout(cx);
            });
        }
        self.style_overlays(cx);
        for view in std::iter::once(&self.pin_view).chain(&self.poll_views) {
            view.update(cx, |view, cx| {
                view.set_elements(elements.clone());
                view.set_flags(banner_flags(&self.appearance));
                view.relayout(cx);
            });
        }
        cx.notify();
    }

    /// The setting of the checkbox `label` and whether it is on, if it is one handled here.
    pub(super) fn display_check(&self, label: &str) -> Option<(&'static str, bool)> {
        let appearance = &self.appearance;
        Some(match label {
            "Enable Shadow" => (
                crate::appearance::OVERLAY_SHADOW,
                appearance.overlay.shadow.is_some(),
            ),
            "Smooth scrolling" => (keys::SMOOTH, appearance.scrolling.smooth),
            "Smooth scrolling on new messages" => {
                (keys::SMOOTH_NEW, appearance.scrolling.smooth_new_messages)
            }
            "Hide scrollbar thumb" => (keys::HIDE_THUMB, appearance.scrolling.hide_thumb),
            "Hide scrollbar highlights" => {
                (keys::HIDE_HIGHLIGHTS, appearance.scrolling.hide_highlights)
            }
            "Lowercase domains (anti-phishing)" => (
                keys::LOWERCASE_DOMAINS,
                appearance.elements.lowercase_domains,
            ),
            "Bold @usernames" => (keys::BOLD_NAMES, appearance.elements.bold_usernames),
            "Color @usernames" => (keys::COLOR_NAMES, appearance.elements.color_usernames),
            "Show send message button" => (keys::SEND_BUTTON, appearance.send_button),
            "Show input when it's empty" => (keys::EMPTY_INPUT, appearance.show_empty_input),
            "Show message length while typing" => {
                (keys::MESSAGE_LENGTH, appearance.show_message_length)
            }
            "Hide usercard avatars" => (keys::HIDE_AVATARS, appearance.streamer.hide_avatars),
            "Hide moderation actions" => {
                (keys::HIDE_MOD_ACTIONS, appearance.streamer.hide_mod_actions)
            }
            "Hide user notes" => (keys::HIDE_NOTES, appearance.streamer.hide_notes),
            "Hide viewer count and stream length while hovering over split header" => {
                (keys::HIDE_VIEWERS, appearance.streamer.hide_viewers)
            }
            "Extend wrapped tabs" => (keys::GROW_TABS, appearance.grow_tabs),
            "Mute mention sounds" => (keys::MUTE_MENTIONS, appearance.streamer.mute_mentions),
            "Alternate background color" => (keys::ALTERNATE, appearance.look.alternate),
            "Separate with lines" => (keys::SEPARATORS, appearance.look.separators),
            "Reduce opacity of message history" => {
                (keys::FADE_HISTORY, appearance.look.fade_history)
            }
            "Hide message timestamps when channel is live" => {
                (keys::HIDE_LIVE_TIMESTAMPS, appearance.hide_live_timestamps)
            }
            "Mark tabs with live channels" => (keys::MARK_LIVE_TABS, appearance.mark_live_tabs),
            "Enable emote completion by typing :" => (keys::COLON_POPUP, appearance.colon_popup),
            "Show username autocompletion popup menu" => (keys::USER_POPUP, appearance.user_popup),
            "Only search for emote autocompletion at the start of emote names" => {
                (keys::PREFIX_ONLY, appearance.prefix_only)
            }
            "Use experimental smarter emote completion." => {
                (keys::SMART_EMOTES, appearance.smart_emotes)
            }
            "Remove spaces between emotes" => (
                keys::REMOVE_EMOTE_SPACES,
                appearance.elements.remove_emote_spaces,
            ),
            "Vanity" => (keys::VANITY_BADGES, appearance.vanity_badges),
            "Double click to open links and other elements in chat" => {
                (keys::DOUBLE_CLICK_LINKS, appearance.double_click_links)
            }
            "Automatically close user popup when it loses focus" => {
                (keys::AUTO_CLOSE_CARD, appearance.auto_close_card)
            }
            "Enable search in right-click context menu" => {
                (keys::SEARCH_ENABLED, appearance.search_enabled)
            }
            "Animate" => (keys::ANIMATE, appearance.animate),
            "Animate only when Dggerino is focused" => {
                (keys::ANIMATE_FOCUSED, appearance.animate_focused_only)
            }
            "Hide deleted messages" => (keys::HIDE_DELETED, appearance.hide_deleted),
            "Show header timestamps" => (keys::HEADER_TIMESTAMPS, appearance.header_timestamps),
            "Show announcement header" => {
                (keys::ANNOUNCEMENT_HEADER, appearance.announcement_header)
            }
            "Show subscription header" => {
                (keys::SUBSCRIPTION_HEADER, appearance.subscription_header)
            }
            "Draw a line below the most recent message before switching applications." => {
                (keys::LAST_LINE, appearance.look.last_line)
            }
            _ => {
                let flag = more::FLAGS.iter().find(|flag| flag.label == label)?;
                (flag.path, appearance.more.is_on(flag.path) != flag.inverted)
            }
        })
    }

    /// The dropdown `label`, if it is one handled here.
    pub(super) fn display_pick(
        &self,
        label: &'static str,
        hint: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let appearance = &self.appearance;
        Some(match label {
            "Enable Streamer Mode" => {
                let choices = [
                    ("Disabled", 0_u64),
                    ("Enabled", 1),
                    ("Automatic (Detect streaming software)", 2),
                ]
                .map(|(name, mode)| (name.to_owned(), mode))
                .to_vec();
                let value = choices
                    .iter()
                    .find(|(_, mode)| *mode == appearance.streamer.mode)
                    .unwrap_or(&choices[2])
                    .0
                    .clone();
                let choose = |this: &mut Self, mode: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::STREAMER_MODE, mode.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Show thumbnails of streams" => {
                let names = ["Off", "Small", "Medium", "Large"];
                let choices: Vec<(String, u64)> = (0_u64..)
                    .zip(names)
                    .map(|(number, name)| (name.to_owned(), number))
                    .collect();
                let value = choices
                    .iter()
                    .find(|(_, number)| *number == appearance.stream_thumbnails)
                    .map_or_else(|| "Medium".to_owned(), |(name, _)| name.clone());
                let choose = |this: &mut Self, size: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::STREAM_THUMBNAILS, size.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Line style" => {
                let choices = [("Solid", keys::SOLID), ("Dotted", keys::DOTTED)]
                    .map(|(name, pattern)| (name.to_owned(), pattern))
                    .to_vec();
                let value = if appearance.look.dotted_line {
                    "Dotted"
                } else {
                    "Solid"
                };
                let choose = |this: &mut Self, pattern: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::LINE_PATTERN, pattern.into(), cx);
                };
                self.dropdown(label, hint, value.to_owned(), choices, choose, cx)
            }
            "Search engine preset" => {
                let choices = SEARCH_PRESETS
                    .iter()
                    .enumerate()
                    .map(|(at, (name, _))| ((*name).to_owned(), at))
                    .collect();
                // Unlike the C++, which goes back to "Select...", this shows the engine in use.
                let value = if appearance.search_name.is_empty() {
                    "Select...".to_owned()
                } else {
                    appearance.search_name.clone()
                };
                let choose = |this: &mut Self, at: usize, cx: &mut Context<Self>| {
                    if let Some(&(name, url)) = SEARCH_PRESETS.get(at) {
                        this.set_display_option(keys::SEARCH_URL, url.into(), cx);
                        this.set_display_option(keys::SEARCH_NAME, name.into(), cx);
                    }
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Username right-click behavior" | "Username right-click with modifier behavior" => {
                let modified = label == "Username right-click with modifier behavior";
                let choices: Vec<(String, u64)> = [("Reply", 0), ("Mention", 1), ("Ignore", 2)]
                    .map(|(name, number)| (name.to_owned(), number))
                    .to_vec();
                let current = if modified {
                    appearance.modified_name_click
                } else {
                    appearance.name_click
                };
                let value = choices
                    .iter()
                    .find(|(_, number)| *number == current)
                    .map_or_else(|| "Mention".to_owned(), |(name, _)| name.clone());
                let choose: fn(&mut Self, u64, &mut Context<Self>) = if modified {
                    |this, number, cx| {
                        this.set_display_option(keys::MODIFIED_NAME_CLICK, number.into(), cx);
                    }
                } else {
                    |this, number, cx| {
                        this.set_display_option(keys::NAME_CLICK, number.into(), cx);
                    }
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Modifier for alternate right-click action" => {
                let choices: Vec<(String, u64)> = [
                    ("Shift", QT_SHIFT),
                    ("Control", QT_CONTROL),
                    ("Alt", QT_ALT),
                ]
                .map(|(name, key)| (name.to_owned(), key))
                .to_vec();
                let value = choices
                    .iter()
                    .find(|(_, key)| *key == appearance.name_click_modifier)
                    .map_or_else(|| "Shift".to_owned(), |(name, _)| name.clone());
                let choose = |this: &mut Self, key: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::NAME_CLICK_MODIFIER, key.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Show emote & badge thumbnail on hover" => {
                let names = ["Don't show", "Always show", "Hold shift"];
                let choices: Vec<(String, u64)> = (0_u64..)
                    .zip(names)
                    .map(|(number, name)| (name.to_owned(), number))
                    .collect();
                let value = choices
                    .iter()
                    .find(|(_, number)| *number == appearance.preview)
                    .map_or_else(|| "Always show".to_owned(), |(name, _)| name.clone());
                let choose = |this: &mut Self, number: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::PREVIEW, number.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Emote & badge thumbnail size on hover" => {
                let named = |size: &str| match size {
                    "Medium" => "Medium (default)".to_owned(),
                    other => other.to_owned(),
                };
                let choices: Vec<(String, &'static str)> = ["Small", "Medium", "Large", "Huge"]
                    .map(|size| (named(size), size))
                    .to_vec();
                let choose = |this: &mut Self, size: &'static str, cx: &mut Context<Self>| {
                    this.set_display_option(keys::PREVIEW_SIZE, size.into(), cx);
                };
                let value = named(&appearance.preview_size);
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Tab style" => {
                let choices = ["Normal", "Compact"]
                    .map(|style| (style.to_owned(), style))
                    .to_vec();
                let value = if appearance.compact_tabs {
                    "Compact"
                } else {
                    "Normal"
                };
                let choose = |this: &mut Self, style: &'static str, cx: &mut Context<Self>| {
                    this.set_display_option(keys::TAB_STYLE, style.into(), cx);
                };
                self.dropdown(label, hint, value.to_owned(), choices, choose, cx)
            }
            "Message overflow" => {
                let names = ["Highlight", "Prevent", "Allow"];
                let choices: Vec<(String, u64)> = (0_u64..)
                    .zip(names)
                    .map(|(number, name)| (name.to_owned(), number))
                    .collect();
                let value = choices
                    .iter()
                    .find(|(_, number)| *number == appearance.message_overflow)
                    .map_or_else(|| "Highlight".to_owned(), |(name, _)| name.clone());
                let choose = |this: &mut Self, number: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::MESSAGE_OVERFLOW, number.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Emoji style" => {
                let choices: Vec<(String, &'static str)> =
                    ["Twitter", "Facebook", "Apple", "Google"]
                        .map(|set| (set.to_owned(), set))
                        .to_vec();
                let choose = |this: &mut Self, set: &'static str, cx: &mut Context<Self>| {
                    this.set_display_option(keys::EMOJI_SET, set.into(), cx);
                };
                let value = appearance.emoji_set.clone();
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Username font weight" => {
                let choices = [("50", 50_u64), ("Default", 63), ("75", 75), ("100", 100)]
                    .map(|(name, weight)| (name.to_owned(), weight))
                    .to_vec();
                let value = choices
                    .iter()
                    .find(|(_, weight)| *weight == appearance.fonts.bold_scale as u64)
                    .map_or_else(
                        || appearance.fonts.bold_scale.to_string(),
                        |(name, _)| name.clone(),
                    );
                let choose = |this: &mut Self, weight: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::BOLD_SCALE, weight.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Split message scrollback limit (requires restart)"
            | "Usercard scrollback limit (requires restart)" => {
                let card = label == "Usercard scrollback limit (requires restart)";
                // Fixed choices where the C++ has a number box.
                let choices: Vec<(String, u64)> =
                    [100, 500, 1000, 2000, 5000, 10_000, 50_000, 100_000]
                        .map(|limit: u64| (limit.to_string(), limit))
                        .to_vec();
                let value = if card {
                    appearance.card_limit
                } else {
                    appearance.split_limit
                };
                let choose: fn(&mut Self, u64, &mut Context<Self>) = if card {
                    |this, limit, cx| {
                        this.set_display_option(keys::CARD_LIMIT, limit.into(), cx);
                    }
                } else {
                    |this, limit, cx| {
                        this.set_display_option(keys::SPLIT_LIMIT, limit.into(), cx);
                    }
                };
                self.dropdown(label, hint, value.to_string(), choices, choose, cx)
            }
            "Pause on mouse hover" => {
                let choices = [0.0_f32, 0.5, 1.0, 2.0, 5.0, -1.0]
                    .map(|time| (hover_label(time), time))
                    .to_vec();
                let value = hover_label(appearance.pause_on_hover);
                let choose = |this: &mut Self, time: f32, cx: &mut Context<Self>| {
                    this.set_display_option(keys::PAUSE_ON_HOVER, f64::from(time).into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Pause while holding a key" => {
                let choices = [
                    ("None", 0),
                    ("Shift", QT_SHIFT),
                    ("Control", QT_CONTROL),
                    ("Alt", QT_ALT),
                ]
                .map(|(name, key)| (name.to_owned(), key))
                .to_vec();
                let value = choices
                    .iter()
                    .find(|(_, key)| *key == appearance.pause_modifier)
                    .map_or_else(|| "None".to_owned(), |(name, _)| name.clone());
                let choose = |this: &mut Self, key: u64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::PAUSE_MODIFIER, key.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Mousewheel scroll speed" => {
                let choices = [0.5_f64, 0.75, 1.0, 1.5, 2.0]
                    .map(|speed| (factor_label(speed), speed))
                    .to_vec();
                let value = factor_label(appearance.scrolling.multiplier);
                let choose = |this: &mut Self, speed: f64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::SCROLL_SPEED, speed.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Size" => {
                let choices = [0.5_f64, 0.75, 1.0, 1.25, 1.5, 2.0]
                    .map(|scale| (factor_label(scale), scale))
                    .to_vec();
                let value = factor_label(appearance.elements.emote_scale.into());
                let choose = |this: &mut Self, scale: f64, cx: &mut Context<Self>| {
                    this.set_display_option(keys::EMOTE_SCALE, scale.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Message timestamp format" => {
                let choices = std::iter::once("Disable")
                    .chain(TIMESTAMP_FORMATS)
                    .map(|format| (format.to_owned(), format))
                    .collect();
                let value = if appearance.timestamps {
                    appearance.elements.timestamp_format.clone()
                } else {
                    "Disable".to_owned()
                };
                // as in C++, "Disable" keeps the format for later
                let choose = |this: &mut Self, format: &'static str, cx: &mut Context<Self>| {
                    let on = format != "Disable";
                    this.set_display_option(keys::SHOW_TIMESTAMPS, on.into(), cx);
                    if on {
                        this.set_display_option(keys::TIMESTAMP_FORMAT, format.into(), cx);
                    }
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            _ => {
                let place = more::PICKS.iter().position(|pick| pick.label == label)?;
                let pick = &more::PICKS[place];
                let names = pick.values().into_iter().enumerate();
                let choices = names.map(|(at, (name, _))| (name, (place, at))).collect();
                let choose =
                    |this: &mut Self, (place, at): (usize, usize), cx: &mut Context<Self>| {
                        let pick = &more::PICKS[place];
                        if let Some((_, value)) = pick.values().into_iter().nth(at) {
                            this.set_display_option(pick.path, value, cx);
                        }
                    };
                let value = appearance.more.chosen(pick);
                self.dropdown(label, hint, value, choices, choose, cx)
            }
        })
    }
}
