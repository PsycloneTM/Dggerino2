// SPDX-License-Identifier: MIT
//! What the saved settings say about looks: the theme, the chat font and the UI scale.
//!
//! Read once when the window opens. Following changes belongs to the settings UI (WP-303).

use std::path::PathBuf;

use app_core::SettingsStore;
use chat_layout::ElementSettings;
use chat_model::color::Rgba;
use chat_model::message_similarity::SimilarityConfig;
use serde_json::Value;

use crate::{
    channel_view::{MessageLook, Scrolling},
    fonts::FontSettings,
    poll_banner::PollSize,
    theme::Theme,
};

/// What was saved by this application or the C++ one.
#[derive(Debug)]
pub struct Saved {
    /// `settings.json` as it was at start.
    pub settings: SettingsStore,
    /// Where to keep changes; `None` if this run must not save.
    pub file: Option<PathBuf>,
    /// The directory of the custom themes.
    pub themes: PathBuf,
}

impl Saved {
    /// Upgrades the settings just loaded from `file`, and writes them if `may_save`.
    #[must_use]
    pub fn new(settings: SettingsStore, file: PathBuf, themes: PathBuf, may_save: bool) -> Self {
        // saved at once, because later changes read the file again
        if settings.upgrade()
            && may_save
            && let Err(error) = settings.save()
        {
            tracing::warn!(%error, "could not save the upgraded settings");
        }
        Self {
            settings,
            file: may_save.then_some(file),
            themes,
        }
    }
}

/// What the header says about a live stream (`/appearance/splitheader/*`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HeaderParts {
    pub uptime: bool,
    pub viewers: bool,
    pub game: bool,
    pub title: bool,
}

/// Where the tabs are (`NotebookTabLocation`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabPosition {
    #[default]
    Top,
    Left,
    Right,
    Bottom,
}

impl TabPosition {
    /// The C++ saves the place as a number.
    pub fn from_number(number: Option<u64>) -> Self {
        match number {
            Some(1) => Self::Left,
            Some(2) => Self::Right,
            Some(3) => Self::Bottom,
            _ => Self::Top,
        }
    }

    pub fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabSettings {
    /// `/appearance/showTabCloseButton`.
    pub close_button: bool,
    /// Off with `/behaviour/disableTabRenamingOnClick`.
    pub rename_on_click: bool,
    /// `/appearance/tabDirection`.
    pub position: TabPosition,
    /// `/appearance/tabVisibility`: only tabs that are live are shown.
    pub live_only: bool,
    /// `/misc/lockNotebookLayout`: tabs can't be dragged to another place.
    pub locked: bool,
}

impl Default for TabSettings {
    fn default() -> Self {
        Self {
            close_button: true,
            rename_on_click: true,
            position: TabPosition::Top,
            live_only: false,
            locked: false,
        }
    }
}

/// The `/streamerMode/*` settings of the General page.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StreamerOptions {
    /// `enabled`: 0 off, 1 on, 2 while streaming software runs.
    pub mode: u64,
    pub hide_avatars: bool,
    pub hide_mod_actions: bool,
    pub hide_notes: bool,
    pub mute_mentions: bool,
    /// `hideViewerCountAndDuration`: in the header's tooltip.
    pub hide_viewers: bool,
}

impl Default for StreamerOptions {
    fn default() -> Self {
        Self {
            mode: 2,
            hide_avatars: true,
            hide_mod_actions: true,
            hide_notes: true,
            mute_mentions: true,
            hide_viewers: false,
        }
    }
}

fn streamer_options(settings: &SettingsStore) -> StreamerOptions {
    let default = StreamerOptions::default();
    StreamerOptions {
        mode: settings
            .value(STREAMER_MODE)
            .and_then(|value| value.as_u64())
            .unwrap_or(default.mode),
        hide_avatars: flag(settings, HIDE_AVATARS, default.hide_avatars),
        hide_mod_actions: flag(settings, HIDE_MOD_ACTIONS, default.hide_mod_actions),
        hide_notes: flag(settings, HIDE_NOTES, default.hide_notes),
        mute_mentions: flag(settings, MUTE_MENTIONS, default.mute_mentions),
        hide_viewers: flag(settings, HIDE_VIEWERS, default.hide_viewers),
    }
}

pub(crate) const OVERLAY_SCALE: &str = "/appearance/overlay/scaleFactor";
pub(crate) const OVERLAY_OPACITY: &str = "/appearance/overlay/backgroundOpacity";
pub(crate) const OVERLAY_SHADOW: &str = "/appearance/overlay/shadow";

/// The shadow under an overlay's text: its colour and how far it is moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shadow {
    pub color: Rgba,
    pub x: f32,
    pub y: f32,
}

/// `/appearance/overlay/*`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlaySettings {
    /// On top of the UI scale.
    pub scale: f32,
    pub background_opacity: u8,
    /// `None` if turned off.
    pub shadow: Option<Shadow>,
    /// The shadow the saved settings describe, for turning it on again.
    saved_shadow: Shadow,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        let shadow = Shadow {
            color: Rgba::new(0, 0, 0, 0xff),
            x: 2.0,
            y: 2.0,
        };
        Self {
            scale: 1.0,
            background_opacity: 50,
            shadow: Some(shadow),
            saved_shadow: shadow,
        }
    }
}

impl OverlaySettings {
    /// `getClampedOverlayScale`.
    pub(crate) fn clamp_scale(scale: f32) -> f32 {
        scale.clamp(0.2, 10.0)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn load(settings: &SettingsStore) -> Self {
        let default = Self::default();
        let byte = |path, default: u8| {
            number(settings, path).map_or(default, |value| value.clamp(0.0, 255.0) as u8)
        };
        let offset = |path, default| number(settings, path).map_or(default, |v| v as f32);
        let mut color = hex_color(&text(
            settings,
            "/appearance/overlay/shadowColor",
            "#000000",
        ))
        .unwrap_or(default.saved_shadow.color);
        color.a = byte("/appearance/overlay/shadowOpacity", 0xff);
        let shadow = Shadow {
            color,
            x: offset("/appearance/overlay/shadowOffsetX", default.saved_shadow.x),
            y: offset("/appearance/overlay/shadowOffsetY", default.saved_shadow.y),
        };
        Self {
            scale: number(settings, OVERLAY_SCALE)
                .map_or(default.scale, |scale| Self::clamp_scale(scale as f32)),
            background_opacity: byte(OVERLAY_OPACITY, default.background_opacity),
            shadow: flag(settings, OVERLAY_SHADOW, true).then_some(shadow),
            saved_shadow: shadow,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn set(&mut self, path: &str, value: &Value) {
        match path {
            OVERLAY_SCALE => {
                if let Some(scale) = value.as_f64() {
                    self.scale = Self::clamp_scale(scale as f32);
                }
            }
            OVERLAY_OPACITY => {
                if let Some(opacity) = value.as_u64() {
                    self.background_opacity = u8::try_from(opacity).unwrap_or(0xff);
                }
            }
            OVERLAY_SHADOW => {
                if let Some(on) = value.as_bool() {
                    self.shadow = on.then_some(self.saved_shadow);
                }
            }
            _ => {}
        }
    }
}

/// The looks of a window.
#[derive(Debug, Clone)]
pub(crate) struct Appearance {
    pub theme: Theme,
    pub fonts: FontSettings,
    /// How messages are built: timestamps, emote sizes, names.
    pub elements: ElementSettings,
    /// `/appearance/uiScale2`.
    pub scale: f32,
    pub scrolling: Scrolling,
    pub poll_size: PollSize,
    pub header: HeaderParts,
    /// `/emotes/emojiSet`.
    pub emoji_set: String,
    /// `/appearance/windowAlwaysOnTop`.
    pub always_on_top: bool,
    pub overlay: OverlaySettings,
    /// `/ui/showSendButton`.
    pub send_button: bool,
    /// `/appearance/hidePreferencesButton`: not on Windows, as in C++.
    pub hide_preferences_button: bool,
    /// `/appearance/hideUserButton`: not on Windows, as in C++.
    pub hide_user_button: bool,
    /// `/appearance/showEmptyInputBox`.
    pub show_empty_input: bool,
    /// `/appearance/messages/showMessageLength`.
    pub show_message_length: bool,
    pub streamer: StreamerOptions,
    pub look: MessageLook,
    /// `/appearance/messages/hideModerated`.
    pub hide_deleted: bool,
    /// `/appearance/messages/hideModerationActions`.
    pub hide_moderation: bool,
    /// `/appearance/messages/hideDeletionActions`.
    pub hide_deletion_actions: bool,
    /// `/appearance/messages/showSendWaitTimer`.
    pub show_send_wait: bool,
    /// `/extraChannels/live/showTitle`.
    pub live_title: bool,
    /// The settings under `/similarity`.
    pub similarity: SimilarityConfig,
    /// `/similarity/hideSimilar`.
    pub hide_similar: bool,
    /// `/similarity/shownSimilarTriggerHighlights`.
    pub similar_highlights: bool,
    /// `/appearance/messages/header/showTimestamps`.
    pub header_timestamps: bool,
    /// `/appearance/messages/announcements/showHeader`.
    pub announcement_header: bool,
    /// `/appearance/messages/subscriptions/showHeader`.
    pub subscription_header: bool,
    /// `/appearance/messages/hideMessageTimestampsWhenLive`.
    pub hide_live_timestamps: bool,
    /// Whether the stream is live now. Not a setting.
    pub live: bool,
    /// `/behaviour/autocompletion/emoteCompletionWithColon`.
    pub colon_popup: bool,
    /// `/behaviour/autocompletion/showUsernameCompletionMenu`.
    pub user_popup: bool,
    /// `/behaviour/autocompletion/prefixOnlyCompletion`.
    pub prefix_only: bool,
    /// `/emotes/enableEmoteImages`: without them emotes are written out.
    pub emote_images: bool,
    /// `/appearance/badges/vanity`: destiny.gg's flairs.
    pub vanity_badges: bool,
    /// `/links/doubleClickToOpen`.
    pub double_click_links: bool,
    /// `/behaviour/autoCloseUserPopup`.
    pub auto_close_card: bool,
    /// `/behaviour/search/enabled`.
    pub search_enabled: bool,
    /// `/behaviour/search/engineUrl`.
    pub search_url: String,
    /// `/behaviour/search/engineName`.
    pub search_name: String,
    /// `/behaviour/usernameRightClickBehavior`: 0 reply, 1 mention, 2 ignore.
    pub name_click: u64,
    /// `/behaviour/usernameRightClickBehaviorWithModifier`.
    pub modified_name_click: u64,
    /// `/behaviour/usernameRightClickModifier`: a `Qt::KeyboardModifier`.
    pub name_click_modifier: u64,
    /// `/misc/emotesTooltipPreview`: 0 never, 1 always, 2 with Shift.
    pub preview: u64,
    /// `/emotes/tooltipScale`.
    pub preview_size: String,
    /// `/appearance/showTabLiveButton`: a dot on tabs whose stream is live.
    pub mark_live_tabs: bool,
    /// `/appearance/growWrappedNotebookLines`: wrapped rows of tabs fill the width.
    pub grow_tabs: bool,
    /// `/appearance/thumbnailSizeStream`: 0 off, then small, medium and large.
    pub stream_thumbnails: u64,
    /// `/experiments/useSmartEmoteCompletion`.
    pub smart_emotes: bool,
    /// `/appearance/tabStyle` is "Compact".
    pub compact_tabs: bool,
    /// `/appearance/messages/messageOverflow`: 0 highlight, 1 prevent, 2 allow.
    pub message_overflow: u64,
    /// `/misc/scrollback/splitLimit`, as saved. A change applies after a restart.
    pub split_limit: u64,
    /// `/misc/scrollback/usercardLimit`, as saved. A change applies after a restart.
    pub card_limit: u64,
    /// `/emotes/enableGifAnimations`.
    pub animate: bool,
    /// `/appearance/enableAnimationsWhenFocused`.
    pub animate_focused_only: bool,
    /// `/appearance/messages/showTimestamps`.
    pub timestamps: bool,
    /// `/behaviour/pauseOnHoverDuration`: seconds, negative for as long as the pointer stays.
    pub pause_on_hover: f32,
    /// `/behaviour/pauseChatModifier`: a `Qt::KeyboardModifier`.
    pub pause_modifier: u64,
    pub tabs: TabSettings,
    /// The light and the dark theme, if the theme follows the system.
    system_themes: Option<(Theme, Theme)>,
    /// The themes `System` stands for.
    system_pair: (Theme, Theme),
    /// The names of that pair, light first, as saved.
    system_names: [String; 2],
}

impl Appearance {
    /// The defaults for whatever isn't saved. `dark_system` picks the theme of `System`.
    pub fn load(saved: Option<&Saved>, dark_system: bool) -> Self {
        let Some(saved) = saved else {
            return Self {
                theme: Theme::built_in("Dark"),
                fonts: FontSettings::default(),
                elements: ElementSettings::default(),
                scale: 1.0,
                scrolling: Scrolling::default(),
                poll_size: PollSize::default(),
                header: HeaderParts::default(),
                emoji_set: "Twitter".to_owned(),
                always_on_top: false,
                overlay: OverlaySettings::default(),
                send_button: false,
                hide_preferences_button: false,
                hide_user_button: false,
                show_empty_input: true,
                show_message_length: false,
                streamer: StreamerOptions::default(),
                look: MessageLook::default(),
                hide_deleted: false,
                hide_moderation: false,
                hide_deletion_actions: false,
                show_send_wait: false,
                live_title: false,
                similarity: similarity(None),
                hide_similar: false,
                similar_highlights: false,
                header_timestamps: false,
                announcement_header: true,
                subscription_header: true,
                hide_live_timestamps: false,
                live: false,
                colon_popup: true,
                user_popup: true,
                prefix_only: true,
                emote_images: true,
                vanity_badges: true,
                double_click_links: false,
                auto_close_card: true,
                search_enabled: false,
                search_url: String::new(),
                search_name: String::new(),
                name_click: 1,
                modified_name_click: 0,
                name_click_modifier: SHIFT_MODIFIER,
                preview: 1,
                preview_size: "Medium".to_owned(),
                mark_live_tabs: true,
                grow_tabs: false,
                stream_thumbnails: 2,
                smart_emotes: false,
                compact_tabs: false,
                message_overflow: 0,
                split_limit: DEFAULT_SCROLLBACK,
                card_limit: DEFAULT_SCROLLBACK,
                animate: true,
                animate_focused_only: false,
                timestamps: true,
                pause_on_hover: 0.0,
                pause_modifier: 0,
                tabs: TabSettings::default(),
                system_themes: None,
                system_pair: (Theme::built_in("Light"), Theme::built_in("Dark")),
                system_names: ["Light".to_owned(), "Dark".to_owned()],
            };
        };
        let settings = &saved.settings;
        let theme = |dark| Theme::load(&theme_key(settings, dark), &saved.themes);
        let follows = text(settings, "/appearance/theme/name", "Dark") == "System";
        Self {
            theme: theme(dark_system),
            emoji_set: text(settings, EMOJI_SET, "Twitter"),
            always_on_top: flag(settings, "/appearance/windowAlwaysOnTop", false),
            overlay: OverlaySettings::load(settings),
            send_button: flag(settings, SEND_BUTTON, false),
            hide_preferences_button: flag(settings, HIDE_PREFERENCES_BUTTON, false),
            hide_user_button: flag(settings, HIDE_USER_BUTTON, false),
            show_empty_input: flag(settings, EMPTY_INPUT, true),
            show_message_length: flag(settings, MESSAGE_LENGTH, false),
            streamer: streamer_options(settings),
            look: message_look(settings),
            hide_deleted: flag(settings, HIDE_DELETED, false),
            hide_moderation: flag(settings, HIDE_MODERATION, false),
            hide_deletion_actions: flag(settings, HIDE_DELETION_ACTIONS, false),
            show_send_wait: flag(settings, SEND_WAIT, false),
            live_title: flag(settings, LIVE_TITLE, false),
            similarity: similarity(Some(settings)),
            hide_similar: flag(settings, "/similarity/hideSimilar", false),
            similar_highlights: flag(settings, "/similarity/shownSimilarTriggerHighlights", false),
            header_timestamps: flag(settings, HEADER_TIMESTAMPS, false),
            announcement_header: flag(settings, ANNOUNCEMENT_HEADER, true),
            subscription_header: flag(settings, SUBSCRIPTION_HEADER, true),
            hide_live_timestamps: flag(settings, HIDE_LIVE_TIMESTAMPS, false),
            live: false,
            colon_popup: flag(settings, COLON_POPUP, true),
            user_popup: flag(settings, USER_POPUP, true),
            prefix_only: flag(settings, PREFIX_ONLY, true),
            emote_images: flag(settings, EMOTE_IMAGES, true),
            vanity_badges: flag(settings, VANITY_BADGES, true),
            double_click_links: flag(settings, DOUBLE_CLICK_LINKS, false),
            auto_close_card: flag(settings, AUTO_CLOSE_CARD, true),
            search_enabled: flag(settings, SEARCH_ENABLED, false),
            search_url: text(settings, SEARCH_URL, ""),
            search_name: text(settings, SEARCH_NAME, ""),
            name_click: whole(settings, NAME_CLICK, 1),
            modified_name_click: whole(settings, MODIFIED_NAME_CLICK, 0),
            name_click_modifier: whole(settings, NAME_CLICK_MODIFIER, SHIFT_MODIFIER),
            preview: whole(settings, PREVIEW, 1),
            preview_size: text(settings, PREVIEW_SIZE, "Medium"),
            mark_live_tabs: flag(settings, MARK_LIVE_TABS, true),
            grow_tabs: flag(settings, GROW_TABS, false),
            stream_thumbnails: whole(settings, STREAM_THUMBNAILS, 2),
            smart_emotes: flag(settings, SMART_EMOTES, false),
            compact_tabs: text(settings, TAB_STYLE, "Normal") == "Compact",
            message_overflow: whole(settings, MESSAGE_OVERFLOW, 0),
            split_limit: whole(settings, SPLIT_LIMIT, DEFAULT_SCROLLBACK),
            card_limit: whole(settings, CARD_LIMIT, DEFAULT_SCROLLBACK),
            animate: flag(settings, ANIMATE, true),
            animate_focused_only: flag(settings, ANIMATE_FOCUSED, false),
            timestamps: flag(settings, SHOW_TIMESTAMPS, true),
            pause_on_hover: number(settings, PAUSE_ON_HOVER).map_or(0.0, |time| time as f32),
            pause_modifier: settings
                .value(PAUSE_MODIFIER)
                .and_then(|value| value.as_u64())
                .unwrap_or(0),
            tabs: TabSettings {
                live_only: settings
                    .value("/appearance/tabVisibility")
                    .and_then(|value| value.as_u64())
                    == Some(1),
                locked: flag(settings, "/misc/lockNotebookLayout", false),
                close_button: flag(settings, "/appearance/showTabCloseButton", true),
                rename_on_click: !flag(settings, "/behaviour/disableTabRenamingOnClick", false),
                position: TabPosition::from_number(
                    settings
                        .value("/appearance/tabDirection")
                        .and_then(|value| value.as_u64()),
                ),
            },
            system_themes: follows.then(|| (theme(false), theme(true))),
            system_names: [
                text(settings, LIGHT_SYSTEM_THEME, "Light"),
                text(settings, DARK_SYSTEM_THEME, "Dark"),
            ],
            system_pair: (
                Theme::load(
                    &text(settings, "/appearance/theme/lightSystem", "Light"),
                    &saved.themes,
                ),
                Theme::load(
                    &text(settings, "/appearance/theme/darkSystem", "Dark"),
                    &saved.themes,
                ),
            ),
            fonts: fonts(settings),
            elements: elements(settings),
            scale: scale(settings),
            scrolling: scrolling(settings),
            header: header_parts(settings),
            poll_size: PollSize::from_name(&text(settings, "/x-dggerino/poll-size", "Large")),
        }
    }

    /// The settings of the General page that [`Appearance::set_option`] takes, as they are.
    pub fn options(&self) -> [(&'static str, Value); OPTIONS] {
        let elements = &self.elements;
        let scrolling = self.scrolling;
        [
            (SMOOTH, scrolling.smooth.into()),
            (SMOOTH_NEW, scrolling.smooth_new_messages.into()),
            (SCROLL_SPEED, scrolling.multiplier.into()),
            (HIDE_THUMB, scrolling.hide_thumb.into()),
            (HIDE_HIGHLIGHTS, scrolling.hide_highlights.into()),
            (PAUSE_ON_HOVER, f64::from(self.pause_on_hover).into()),
            (PAUSE_MODIFIER, self.pause_modifier.into()),
            (EMOTE_SCALE, f64::from(elements.emote_scale).into()),
            (SHOW_TIMESTAMPS, self.timestamps.into()),
            (TIMESTAMP_FORMAT, elements.timestamp_format.clone().into()),
            (LOWERCASE_DOMAINS, elements.lowercase_domains.into()),
            (BOLD_NAMES, elements.bold_usernames.into()),
            (COLOR_NAMES, elements.color_usernames.into()),
            (SEND_BUTTON, self.send_button.into()),
            (HIDE_PREFERENCES_BUTTON, self.hide_preferences_button.into()),
            (HIDE_USER_BUTTON, self.hide_user_button.into()),
            (EMPTY_INPUT, self.show_empty_input.into()),
            (MESSAGE_LENGTH, self.show_message_length.into()),
            (STREAMER_MODE, self.streamer.mode.into()),
            (HIDE_AVATARS, self.streamer.hide_avatars.into()),
            (HIDE_MOD_ACTIONS, self.streamer.hide_mod_actions.into()),
            (HIDE_NOTES, self.streamer.hide_notes.into()),
            (MUTE_MENTIONS, self.streamer.mute_mentions.into()),
            (ALTERNATE, self.look.alternate.into()),
            (SEPARATORS, self.look.separators.into()),
            (FADE_HISTORY, self.look.fade_history.into()),
            (LAST_LINE, self.look.last_line.into()),
            (
                LINE_PATTERN,
                if self.look.dotted_line { DOTTED } else { SOLID }.into(),
            ),
            (HIDE_DELETED, self.hide_deleted.into()),
            (HIDE_MODERATION, self.hide_moderation.into()),
            (SEND_WAIT, self.show_send_wait.into()),
            (LIVE_TITLE, self.live_title.into()),
            (SIMILARITY, self.similarity.enabled.into()),
            (HEADER_TIMESTAMPS, self.header_timestamps.into()),
            (ANNOUNCEMENT_HEADER, self.announcement_header.into()),
            (SUBSCRIPTION_HEADER, self.subscription_header.into()),
            (HIDE_LIVE_TIMESTAMPS, self.hide_live_timestamps.into()),
            (COLON_POPUP, self.colon_popup.into()),
            (USER_POPUP, self.user_popup.into()),
            (PREFIX_ONLY, self.prefix_only.into()),
            (EMOTE_IMAGES, self.emote_images.into()),
            (REMOVE_EMOTE_SPACES, elements.remove_emote_spaces.into()),
            (VANITY_BADGES, self.vanity_badges.into()),
            (DOUBLE_CLICK_LINKS, self.double_click_links.into()),
            (AUTO_CLOSE_CARD, self.auto_close_card.into()),
            (SEARCH_ENABLED, self.search_enabled.into()),
            (SEARCH_URL, self.search_url.clone().into()),
            (SEARCH_NAME, self.search_name.clone().into()),
            (NAME_CLICK, self.name_click.into()),
            (MODIFIED_NAME_CLICK, self.modified_name_click.into()),
            (NAME_CLICK_MODIFIER, self.name_click_modifier.into()),
            (PREVIEW, self.preview.into()),
            (PREVIEW_SIZE, self.preview_size.clone().into()),
            (MARK_LIVE_TABS, self.mark_live_tabs.into()),
            (GROW_TABS, self.grow_tabs.into()),
            (STREAM_THUMBNAILS, self.stream_thumbnails.into()),
            (HIDE_VIEWERS, self.streamer.hide_viewers.into()),
            (ANIMATE, self.animate.into()),
            (ANIMATE_FOCUSED, self.animate_focused_only.into()),
            (SMART_EMOTES, self.smart_emotes.into()),
            (
                TAB_STYLE,
                if self.compact_tabs {
                    "Compact"
                } else {
                    "Normal"
                }
                .into(),
            ),
            (MESSAGE_OVERFLOW, self.message_overflow.into()),
            (BOLD_SCALE, f64::from(self.fonts.bold_scale).into()),
            (FONT_FAMILY, self.fonts.family.to_string().into()),
            (FONT_SIZE, self.fonts.size.into()),
            (FONT_WEIGHT, self.fonts.weight.into()),
            (EMOJI_SET, self.emoji_set.clone().into()),
            (SPLIT_LIMIT, self.split_limit.into()),
            (CARD_LIMIT, self.card_limit.into()),
        ]
    }

    /// Takes a new value for the setting at `path`. A value of the wrong kind changes nothing.
    pub fn set_option(&mut self, path: &str, value: &Value) {
        let flag = |field: &mut bool| *field = value.as_bool().unwrap_or(*field);
        match path {
            OVERLAY_SCALE | OVERLAY_OPACITY | OVERLAY_SHADOW => self.overlay.set(path, value),
            SMOOTH => flag(&mut self.scrolling.smooth),
            SMOOTH_NEW => flag(&mut self.scrolling.smooth_new_messages),
            HIDE_THUMB => flag(&mut self.scrolling.hide_thumb),
            HIDE_HIGHLIGHTS => flag(&mut self.scrolling.hide_highlights),
            SHOW_TIMESTAMPS => flag(&mut self.timestamps),
            LOWERCASE_DOMAINS => flag(&mut self.elements.lowercase_domains),
            BOLD_NAMES => flag(&mut self.elements.bold_usernames),
            COLOR_NAMES => flag(&mut self.elements.color_usernames),
            SEND_BUTTON => flag(&mut self.send_button),
            HIDE_PREFERENCES_BUTTON => flag(&mut self.hide_preferences_button),
            HIDE_USER_BUTTON => flag(&mut self.hide_user_button),
            EMPTY_INPUT => flag(&mut self.show_empty_input),
            MESSAGE_LENGTH => flag(&mut self.show_message_length),
            STREAMER_MODE => {
                self.streamer.mode = value.as_u64().unwrap_or(self.streamer.mode);
            }
            HIDE_AVATARS => flag(&mut self.streamer.hide_avatars),
            HIDE_MOD_ACTIONS => flag(&mut self.streamer.hide_mod_actions),
            HIDE_NOTES => flag(&mut self.streamer.hide_notes),
            MUTE_MENTIONS => flag(&mut self.streamer.mute_mentions),
            ALTERNATE => flag(&mut self.look.alternate),
            SEPARATORS => flag(&mut self.look.separators),
            FADE_HISTORY => flag(&mut self.look.fade_history),
            LAST_LINE => flag(&mut self.look.last_line),
            // not a `#RRGGBB` or `#AARRGGBB` colour: no line, as with C++'s invalid `QColor`
            LINE_COLOR => {
                if let Some(name) = value.as_str() {
                    self.look.line_color = hex_color(name);
                }
            }
            LINE_PATTERN => {
                if let Some(pattern) = value.as_u64() {
                    self.look.dotted_line = pattern == DOTTED;
                }
            }
            HIDE_DELETED => flag(&mut self.hide_deleted),
            HIDE_MODERATION => flag(&mut self.hide_moderation),
            SEND_WAIT => flag(&mut self.show_send_wait),
            LIVE_TITLE => flag(&mut self.live_title),
            SIMILARITY => flag(&mut self.similarity.enabled),
            HEADER_TIMESTAMPS => flag(&mut self.header_timestamps),
            ANNOUNCEMENT_HEADER => flag(&mut self.announcement_header),
            SUBSCRIPTION_HEADER => flag(&mut self.subscription_header),
            HIDE_LIVE_TIMESTAMPS => flag(&mut self.hide_live_timestamps),
            COLON_POPUP => flag(&mut self.colon_popup),
            USER_POPUP => flag(&mut self.user_popup),
            PREFIX_ONLY => flag(&mut self.prefix_only),
            EMOTE_IMAGES => flag(&mut self.emote_images),
            REMOVE_EMOTE_SPACES => flag(&mut self.elements.remove_emote_spaces),
            VANITY_BADGES => flag(&mut self.vanity_badges),
            DOUBLE_CLICK_LINKS => flag(&mut self.double_click_links),
            AUTO_CLOSE_CARD => flag(&mut self.auto_close_card),
            SEARCH_ENABLED => flag(&mut self.search_enabled),
            SEARCH_URL => {
                if let Some(url) = value.as_str() {
                    url.clone_into(&mut self.search_url);
                }
            }
            SEARCH_NAME => {
                if let Some(name) = value.as_str() {
                    name.clone_into(&mut self.search_name);
                }
            }
            NAME_CLICK => self.name_click = value.as_u64().unwrap_or(self.name_click),
            MODIFIED_NAME_CLICK => {
                self.modified_name_click = value.as_u64().unwrap_or(self.modified_name_click);
            }
            NAME_CLICK_MODIFIER => {
                self.name_click_modifier = value.as_u64().unwrap_or(self.name_click_modifier);
            }
            PREVIEW => self.preview = value.as_u64().unwrap_or(self.preview),
            PREVIEW_SIZE => {
                if let Some(size) = value.as_str() {
                    size.clone_into(&mut self.preview_size);
                }
            }
            MARK_LIVE_TABS => flag(&mut self.mark_live_tabs),
            GROW_TABS => flag(&mut self.grow_tabs),
            STREAM_THUMBNAILS => {
                self.stream_thumbnails = value.as_u64().unwrap_or(self.stream_thumbnails);
            }
            HIDE_VIEWERS => flag(&mut self.streamer.hide_viewers),
            ANIMATE => flag(&mut self.animate),
            ANIMATE_FOCUSED => flag(&mut self.animate_focused_only),
            SMART_EMOTES => flag(&mut self.smart_emotes),
            TAB_STYLE => {
                if let Some(style) = value.as_str() {
                    self.compact_tabs = style == "Compact";
                }
            }
            MESSAGE_OVERFLOW => {
                self.message_overflow = value.as_u64().unwrap_or(self.message_overflow);
            }
            BOLD_SCALE => {
                self.fonts.bold_scale = value
                    .as_f64()
                    .map_or(self.fonts.bold_scale, |bold| bold as f32);
            }
            FONT_FAMILY => {
                if let Some(family) = value.as_str() {
                    self.fonts.family = family_or_default(family).to_owned().into();
                }
            }
            // a size that can't be drawn would hide the chat
            FONT_SIZE => {
                if let Some(size) = value.as_i64().filter(|size| (1..=200).contains(size)) {
                    self.fonts.size = size as i32;
                }
            }
            FONT_WEIGHT => {
                if let Some(weight) = value.as_i64().filter(|weight| (1..=1000).contains(weight)) {
                    self.fonts.weight = weight as i32;
                }
            }
            EMOJI_SET => {
                if let Some(set) = value.as_str() {
                    set.clone_into(&mut self.emoji_set);
                }
            }
            SPLIT_LIMIT => self.split_limit = value.as_u64().unwrap_or(self.split_limit),
            CARD_LIMIT => self.card_limit = value.as_u64().unwrap_or(self.card_limit),
            SCROLL_SPEED => {
                self.scrolling.multiplier = value.as_f64().unwrap_or(self.scrolling.multiplier);
            }
            PAUSE_ON_HOVER => {
                self.pause_on_hover = value
                    .as_f64()
                    .map_or(self.pause_on_hover, |time| time as f32);
            }
            PAUSE_MODIFIER => {
                self.pause_modifier = value.as_u64().unwrap_or(self.pause_modifier);
            }
            EMOTE_SCALE => {
                self.elements.emote_scale = value
                    .as_f64()
                    .map_or(self.elements.emote_scale, |scale| scale as f32);
            }
            TIMESTAMP_FORMAT => {
                if let Some(format) = value.as_str() {
                    format.clone_into(&mut self.elements.timestamp_format);
                }
            }
            _ => {}
        }
    }

    /// Takes a chosen theme, which no longer follows the system.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.system_themes = None;
    }

    /// The name of the theme `System` takes on a dark or a light system.
    pub fn system_theme(&self, dark: bool) -> &str {
        &self.system_names[usize::from(dark)]
    }

    /// Chooses that theme. What is on screen changes at the next [`Self::set_system`].
    pub fn set_system_theme(&mut self, dark: bool, name: &str, theme: Theme) {
        name.clone_into(&mut self.system_names[usize::from(dark)]);
        if dark {
            self.system_pair.1 = theme;
        } else {
            self.system_pair.0 = theme;
        }
    }

    /// The light and the dark theme of `System`.
    pub fn system_pair(&self) -> (Theme, Theme) {
        self.system_pair.clone()
    }

    /// Makes the theme follow the system from now on.
    pub fn set_system(&mut self, dark: bool) {
        self.system_themes = Some(self.system_pair.clone());
        self.follow_system(dark);
    }

    /// Takes the theme for the system's appearance. False if the theme doesn't follow it.
    pub fn follow_system(&mut self, dark: bool) -> bool {
        let Some((light_theme, dark_theme)) = &self.system_themes else {
            return false;
        };
        self.theme = if dark { dark_theme } else { light_theme }.clone();
        true
    }
}

pub(crate) const SMOOTH: &str = "/appearance/smoothScrolling";
pub(crate) const SMOOTH_NEW: &str = "/appearance/smoothScrollingNewMessages";
pub(crate) const SCROLL_SPEED: &str = "/behaviour/mouseScrollMultiplier";
pub(crate) const HIDE_THUMB: &str = "/appearance/scrollbar/hideThumb";
pub(crate) const HIDE_HIGHLIGHTS: &str = "/appearance/scrollbar/hideHighlights";
pub(crate) const PAUSE_ON_HOVER: &str = "/behaviour/pauseOnHoverDuration";
pub(crate) const PAUSE_MODIFIER: &str = "/behaviour/pauseChatModifier";
pub(crate) const EMOTE_SCALE: &str = "/emotes/scale";
pub(crate) const SHOW_TIMESTAMPS: &str = "/appearance/messages/showTimestamps";
pub(crate) const TIMESTAMP_FORMAT: &str = "/appearance/messages/timestampFormat";
pub(crate) const LOWERCASE_DOMAINS: &str = "/links/linkLowercase";
pub(crate) const BOLD_NAMES: &str = "/appearance/messages/boldUsernames";
pub(crate) const COLOR_NAMES: &str = "/appearance/messages/colorUsernames";
pub(crate) const SEND_BUTTON: &str = "/ui/showSendButton";
pub(crate) const HIDE_PREFERENCES_BUTTON: &str = "/appearance/hidePreferencesButton";
pub(crate) const HIDE_USER_BUTTON: &str = "/appearance/hideUserButton";
pub(crate) const STREAMER_MODE: &str = "/streamerMode/enabled";
pub(crate) const HIDE_AVATARS: &str = "/streamerMode/hideUsercardAvatars";
pub(crate) const HIDE_MOD_ACTIONS: &str = "/streamerMode/hideModActions";
pub(crate) const HIDE_NOTES: &str = "/streamerMode/hideUserNotes";
pub(crate) const MUTE_MENTIONS: &str = "/streamerMode/muteMentions";
pub(crate) const ALTERNATE: &str = "/appearance/messages/alternateMessageBackground";
pub(crate) const SEPARATORS: &str = "/appearance/messages/separateMessages";
pub(crate) const FADE_HISTORY: &str = "/appearance/messages/fadeMessageHistory";
pub(crate) const FONT_FAMILY: &str = "/appearance/currentFontFamily";
pub(crate) const FONT_SIZE: &str = "/appearance/currentFontSize";
pub(crate) const FONT_WEIGHT: &str = "/appearance/currentFontWeight";
pub(crate) const EMOJI_SET: &str = "/emotes/emojiSet";
pub(crate) const HIDE_DELETED: &str = "/appearance/messages/hideModerated";
pub(crate) const HIDE_MODERATION: &str = "/appearance/messages/hideModerationActions";
const HIDE_DELETION_ACTIONS: &str = "/appearance/messages/hideDeletionActions";
pub(crate) const SEND_WAIT: &str = "/appearance/messages/showSendWaitTimer";
pub(crate) const LIVE_TITLE: &str = "/extraChannels/live/showTitle";
pub(crate) const SIMILARITY: &str = "/similarity/similarityEnabled";
pub(crate) const HEADER_TIMESTAMPS: &str = "/appearance/messages/header/showTimestamps";
pub(crate) const ANNOUNCEMENT_HEADER: &str = "/appearance/messages/announcements/showHeader";
pub(crate) const SUBSCRIPTION_HEADER: &str = "/appearance/messages/subscriptions/showHeader";
pub(crate) const EMPTY_INPUT: &str = "/appearance/showEmptyInputBox";
pub(crate) const MESSAGE_LENGTH: &str = "/appearance/messages/showMessageLength";
pub(crate) const LAST_LINE: &str = "/appearance/messages/showLastMessageIndicator";
pub(crate) const LINE_PATTERN: &str = "/appearance/messages/lastMessagePattern";
pub(crate) const LINE_COLOR: &str = "/appearance/messages/lastMessageColor";
/// `Qt::SolidPattern` and `Qt::VerPattern`, as the C++ saves the line style.
pub(crate) const SOLID: u64 = 1;
pub(crate) const DOTTED: u64 = 10;
pub(crate) const HIDE_LIVE_TIMESTAMPS: &str = "/appearance/messages/hideMessageTimestampsWhenLive";
pub(crate) const ANIMATE: &str = "/emotes/enableGifAnimations";
pub(crate) const ANIMATE_FOCUSED: &str = "/appearance/enableAnimationsWhenFocused";
pub(crate) const MARK_LIVE_TABS: &str = "/appearance/showTabLiveButton";
pub(crate) const GROW_TABS: &str = "/appearance/growWrappedNotebookLines";
pub(crate) const STREAM_THUMBNAILS: &str = "/appearance/thumbnailSizeStream";
pub(crate) const HIDE_VIEWERS: &str = "/streamerMode/hideViewerCountAndDuration";
pub(crate) const COLON_POPUP: &str = "/behaviour/autocompletion/emoteCompletionWithColon";
pub(crate) const USER_POPUP: &str = "/behaviour/autocompletion/showUsernameCompletionMenu";
pub(crate) const PREFIX_ONLY: &str = "/behaviour/autocompletion/prefixOnlyCompletion";
pub(crate) const EMOTE_IMAGES: &str = "/emotes/enableEmoteImages";
pub(crate) const LIGHT_SYSTEM_THEME: &str = "/appearance/theme/lightSystem";
pub(crate) const DARK_SYSTEM_THEME: &str = "/appearance/theme/darkSystem";
pub(crate) const REMOVE_EMOTE_SPACES: &str = "/emotes/removeSpacesBetweenEmotes";
pub(crate) const VANITY_BADGES: &str = "/appearance/badges/vanity";
pub(crate) const DOUBLE_CLICK_LINKS: &str = "/links/doubleClickToOpen";
pub(crate) const AUTO_CLOSE_CARD: &str = "/behaviour/autoCloseUserPopup";
pub(crate) const SEARCH_ENABLED: &str = "/behaviour/search/enabled";
pub(crate) const SEARCH_URL: &str = "/behaviour/search/engineUrl";
pub(crate) const SEARCH_NAME: &str = "/behaviour/search/engineName";
pub(crate) const NAME_CLICK: &str = "/behaviour/usernameRightClickBehavior";
pub(crate) const MODIFIED_NAME_CLICK: &str = "/behaviour/usernameRightClickBehaviorWithModifier";
pub(crate) const NAME_CLICK_MODIFIER: &str = "/behaviour/usernameRightClickModifier";
pub(crate) const PREVIEW: &str = "/misc/emotesTooltipPreview";
pub(crate) const PREVIEW_SIZE: &str = "/emotes/tooltipScale";
pub(crate) const SMART_EMOTES: &str = "/experiments/useSmartEmoteCompletion";
pub(crate) const TAB_STYLE: &str = "/appearance/tabStyle";
pub(crate) const MESSAGE_OVERFLOW: &str = "/appearance/messages/messageOverflow";
pub(crate) const BOLD_SCALE: &str = "/appearance/boldScale";
pub(crate) const SPLIT_LIMIT: &str = "/misc/scrollback/splitLimit";
pub(crate) const CARD_LIMIT: &str = "/misc/scrollback/usercardLimit";
/// How many messages a chat keeps unless set otherwise.
pub(crate) const DEFAULT_SCROLLBACK: u64 = 1000;
/// `Qt::ShiftModifier`.
const SHIFT_MODIFIER: u64 = 0x0200_0000;
/// How many settings [`Appearance::options`] lists.
pub(crate) const OPTIONS: usize = 69;

fn whole(settings: &SettingsStore, path: &str, default: u64) -> u64 {
    settings
        .value(path)
        .and_then(|value| value.as_u64())
        .unwrap_or(default)
}

fn text(settings: &SettingsStore, path: &str, default: &str) -> String {
    match settings.value(path) {
        Some(Value::String(value)) if !value.is_empty() => value,
        _ => default.to_owned(),
    }
}

fn number(settings: &SettingsStore, path: &str) -> Option<f64> {
    settings.value(path)?.as_f64()
}

fn theme_key(settings: &SettingsStore, dark_system: bool) -> String {
    let name = text(settings, "/appearance/theme/name", "Dark");
    if name != "System" {
        name
    } else if dark_system {
        text(settings, "/appearance/theme/darkSystem", "Dark")
    } else {
        text(settings, "/appearance/theme/lightSystem", "Light")
    }
}

/// The default family, if `family` names none.
fn family_or_default(family: &str) -> &str {
    if family.trim().is_empty() {
        crate::fonts::DEFAULT_FAMILY
    } else {
        family
    }
}

fn fonts(settings: &SettingsStore) -> FontSettings {
    let default = FontSettings::default();
    FontSettings {
        family: family_or_default(&text(settings, FONT_FAMILY, &default.family))
            .to_owned()
            .into(),
        // A size that can't be drawn would hide the chat.
        size: number(settings, FONT_SIZE)
            .filter(|size| (1.0..=200.0).contains(size))
            .map_or(default.size, |size| size as i32),
        weight: number(settings, FONT_WEIGHT)
            .filter(|weight| (1.0..=1000.0).contains(weight))
            .map_or(default.weight, |weight| weight as i32),
        bold_scale: number(settings, "/appearance/boldScale")
            .map_or(default.bold_scale, |bold| bold as f32),
    }
}

fn elements(settings: &SettingsStore) -> ElementSettings {
    let default = ElementSettings::default();
    // A factor that can't be drawn would hide the emotes.
    let factor = |path, default| {
        number(settings, path)
            .filter(|factor| (0.1..=20.0).contains(factor))
            .map_or(default, |factor| factor as f32)
    };
    ElementSettings {
        emote_scale: factor("/emotes/scale", default.emote_scale),
        gigantified_emote_scale: factor(
            "/emotes/gigantifiedScale",
            default.gigantified_emote_scale,
        ),
        twitch_gif_scale: factor(
            "/appearance/messages/twitchGifScale",
            default.twitch_gif_scale,
        ),
        timestamp_format: text(
            settings,
            "/appearance/messages/timestampFormat",
            &default.timestamp_format,
        ),
        remove_emote_spaces: flag(settings, REMOVE_EMOTE_SPACES, default.remove_emote_spaces),
        lowercase_domains: flag(settings, "/links/linkLowercase", default.lowercase_domains),
        color_usernames: flag(
            settings,
            "/appearance/messages/colorUsernames",
            default.color_usernames,
        ),
        bold_usernames: flag(
            settings,
            "/appearance/messages/boldUsernames",
            default.bold_usernames,
        ),
    }
}

/// The similarity settings, with the C++ defaults where there are none saved.
fn similarity(settings: Option<&SettingsStore>) -> SimilarityConfig {
    let on = |path, default| settings.map_or(default, |settings| flag(settings, path, default));
    let number = |path| settings.and_then(|settings| number(settings, path));
    let whole = |path, default: u32| {
        number(path).map_or(i64::from(default), |number| number.max(0.0) as i64)
    };
    SimilarityConfig {
        enabled: on(SIMILARITY, false),
        hide_myself: on("/similarity/hideSimilarMyself", false),
        by_same_user: on("/similarity/hideSimilarBySameUser", true),
        max_messages_to_check: usize::try_from(whole(
            "/similarity/hideSimilarMaxMessagesToCheck",
            3,
        ))
        .unwrap_or(3),
        max_delay_secs: whole("/similarity/hideSimilarMaxDelay", 5),
        percentage: number("/similarity/similarityPercentage").map_or(0.9, |number| number as f32),
        color_disabled: on("/similarity/colorSimilarDisabled", true),
    }
}

fn flag(settings: &SettingsStore, path: &str, default: bool) -> bool {
    settings
        .value(path)
        .and_then(|value| value.as_bool())
        .unwrap_or(default)
}

fn scrolling(settings: &SettingsStore) -> Scrolling {
    let default = Scrolling::default();
    Scrolling {
        smooth: flag(settings, "/appearance/smoothScrolling", default.smooth),
        smooth_new_messages: flag(
            settings,
            "/appearance/smoothScrollingNewMessages",
            default.smooth_new_messages,
        ),
        multiplier: number(settings, "/behaviour/mouseScrollMultiplier")
            .filter(|multiplier| multiplier.is_finite())
            .unwrap_or(default.multiplier),
        hide_thumb: flag(
            settings,
            "/appearance/scrollbar/hideThumb",
            default.hide_thumb,
        ),
        hide_highlights: flag(
            settings,
            "/appearance/scrollbar/hideHighlights",
            default.hide_highlights,
        ),
    }
}

fn message_look(settings: &SettingsStore) -> MessageLook {
    let default = MessageLook::default();
    MessageLook {
        alternate: flag(settings, ALTERNATE, default.alternate),
        separators: flag(settings, SEPARATORS, default.separators),
        fade_history: flag(settings, FADE_HISTORY, default.fade_history),
        last_line: flag(settings, LAST_LINE, default.last_line),
        dotted_line: settings
            .value(LINE_PATTERN)
            .and_then(|value| value.as_u64())
            == Some(DOTTED),
        line_color: match settings.value(LINE_COLOR) {
            Some(Value::String(name)) => hex_color(&name),
            _ => default.line_color,
        },
    }
}

/// `QColor` of `#RRGGBB` or `#AARRGGBB`.
fn hex_color(name: &str) -> Option<Rgba> {
    let digits = name.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [a, r, g, b] = value.to_be_bytes();
    match digits.len() {
        6 => Some(Rgba::new(r, g, b, 0xff)),
        8 => Some(Rgba::new(r, g, b, a)),
        _ => None,
    }
}

fn header_parts(settings: &SettingsStore) -> HeaderParts {
    let shown = |name| flag(settings, &format!("/appearance/splitheader/{name}"), false);
    HeaderParts {
        uptime: shown("showUptime"),
        viewers: shown("showViewerCount"),
        game: shown("showGame"),
        title: shown("showTitle"),
    }
}

/// `getClampedUiScale`.
fn scale(settings: &SettingsStore) -> f32 {
    number(settings, "/appearance/uiScale2").map_or(1.0, |scale| (scale as f32).clamp(0.2, 10.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn empty() -> SettingsStore {
        let file = std::env::temp_dir().join("dggerino-appearance-none/settings.json");
        SettingsStore::load(&file).unwrap()
    }

    #[test]
    fn missing_settings_give_the_defaults() {
        let settings = empty();
        assert_eq!(theme_key(&settings, false), "Dark");
        assert_eq!(fonts(&settings), FontSettings::default());
        assert!((scale(&settings) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn system_theme_follows_the_system() {
        let settings = empty();
        settings
            .set_value("/appearance/theme/name", json!("System"))
            .unwrap();
        assert_eq!(theme_key(&settings, true), "Dark");
        assert_eq!(theme_key(&settings, false), "Light");
    }

    #[test]
    fn scroll_settings_and_poll_size_are_read() {
        let settings = empty();
        assert_eq!(scrolling(&settings), Scrolling::default());
        settings
            .set_value("/appearance/scrollbar/hideThumb", json!(true))
            .unwrap();
        assert!(scrolling(&settings).hide_thumb);
        assert_eq!(PollSize::from_name("small"), PollSize::Small);
        assert_eq!(PollSize::from_name("huge"), PollSize::Large);
    }

    /// The keys a C++ `settings.json` has, so that its choices are kept.
    #[test]
    fn cpp_keys_are_read() {
        let settings = empty();
        for (path, value) in [
            (
                "/behaviour/usernameRightClickBehaviorWithModifier",
                json!(2),
            ),
            ("/appearance/hidePreferencesButton", json!(true)),
            ("/appearance/hideUserButton", json!(true)),
        ] {
            settings.set_value(path, value).unwrap();
        }
        let saved = Saved {
            settings,
            file: None,
            themes: std::env::temp_dir(),
        };
        let appearance = Appearance::load(Some(&saved), false);
        assert_eq!(appearance.modified_name_click, 2);
        assert!(appearance.hide_preferences_button);
        assert!(appearance.hide_user_button);
    }

    #[test]
    fn options_are_taken_back_as_given() {
        let mut appearance = Appearance::load(None, false);
        let before = appearance.options();
        appearance.set_option(SCROLL_SPEED, &json!(2.0));
        appearance.set_option(SHOW_TIMESTAMPS, &json!(false));
        appearance.set_option(SMOOTH, &json!("not a flag"));
        assert!(!appearance.timestamps);
        assert_eq!(appearance.scrolling.smooth, Scrolling::default().smooth);
        for (path, value) in &before {
            appearance.set_option(path, value);
        }
        assert_eq!(appearance.options(), before);
    }

    #[test]
    fn line_color_and_emote_spaces_are_taken() {
        let mut appearance = Appearance::load(None, false);
        assert!(!appearance.elements.remove_emote_spaces);
        appearance.set_option(REMOVE_EMOTE_SPACES, &json!(true));
        assert!(appearance.elements.remove_emote_spaces);
        appearance.set_option(LINE_COLOR, &json!("#80102030"));
        assert_eq!(
            appearance.look.line_color,
            Some(Rgba::new(0x10, 0x20, 0x30, 0x80))
        );
        appearance.set_option(LINE_COLOR, &json!("no colour"));
        assert_eq!(appearance.look.line_color, None);
    }

    #[test]
    fn system_follows_the_chosen_themes() {
        let mut appearance = Appearance::load(None, false);
        appearance.set_system_theme(true, "Black", Theme::built_in("Black"));
        appearance.set_system_theme(false, "White", Theme::built_in("White"));
        assert_eq!(appearance.system_theme(true), "Black");
        appearance.set_system(true);
        assert!(!appearance.theme.is_light());
        assert!(appearance.follow_system(false));
        assert!(appearance.theme.is_light());
    }

    #[test]
    fn saved_values_are_read_and_bounded() {
        let settings = empty();
        settings
            .set_value("/appearance/currentFontSize", json!(14))
            .unwrap();
        settings
            .set_value("/appearance/currentFontWeight", json!("bold"))
            .unwrap();
        settings
            .set_value("/appearance/uiScale2", json!(50))
            .unwrap();
        let fonts = fonts(&settings);
        assert_eq!((fonts.size, fonts.weight), (14, 400));
        assert!((scale(&settings) - 10.0).abs() < f32::EPSILON);
    }
}
