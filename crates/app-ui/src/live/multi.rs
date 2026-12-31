// SPDX-License-Identifier: MIT
//! A split that shows several channels as one (`util/MultiChannel.*`). Its pane is that of the
//! channel typed into, so what acts on a split's chat acts there; only the messages are of all.

use app_core::window_layout::SplitDescriptor;
use chat_model::{element_flags::MessageElementFlags as Flags, message::MessagePlatform};
use gpui::{Context, Entity, EntityId, Window};
use kick::api::clean_slug;

use super::{
    BannerView, ChatMessage, ChatWindow, Place,
    filters::SplitFilters,
    menus::{Entry, item},
    panes::{Pane, Source, TwitchPane},
    scrollback, tabs,
};
use crate::channel_view::{ViewEvent, message_key};
use crate::twitch::Chat;

/// How the messages of a combined chat say where they are from
/// (`MultiChannelIndicatorMode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Indicator {
    None,
    /// The service's badge, unless the message is of the one typed into.
    #[default]
    BadgeIfUnselected,
    Badge,
    ChannelName,
}

impl Indicator {
    pub(super) const ALL: [Self; 4] = [
        Self::None,
        Self::BadgeIfUnselected,
        Self::Badge,
        Self::ChannelName,
    ];

    /// The name in a saved layout.
    pub(super) fn saved(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::BadgeIfUnselected => "PlatformBadgeIfUnselected",
            Self::Badge => "PlatformBadgeAlways",
            Self::ChannelName => "ChannelName",
        }
    }

    pub(super) fn read(saved: &str) -> Self {
        let found = Self::ALL.into_iter().find(|mode| mode.saved() == saved);
        found.unwrap_or_default()
    }

    /// The name in the dialog.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::BadgeIfUnselected => "Platform badge if unselected",
            Self::Badge => "Platform badge",
            Self::ChannelName => "Channel name",
        }
    }
}

/// The name a saved layout has for the service of a channel of the type `kind`.
pub(super) fn platform_name(kind: &str) -> &'static str {
    match kind {
        "dgg" => "Dgg",
        "kick" => "Kick",
        _ => "Twitch",
    }
}

fn platform(source: &Source) -> MessagePlatform {
    match source.kind.as_str() {
        "dgg" => MessagePlatform::Dgg,
        "kick" => MessagePlatform::Kick,
        _ => MessagePlatform::AnyOrTwitch,
    }
}

/// The channel's own name, as `Channel::getName`.
pub(super) fn channel_name(source: &Source) -> String {
    match source.kind.as_str() {
        "dgg" => "destiny.gg".to_owned(),
        "kick" => source.channel.clone(),
        _ => source.channel.to_lowercase(),
    }
}

/// The channels of a combined split. There is only one chat of destiny.gg, and one listed twice
/// would only show every message once.
pub(super) fn parts_of(split: &SplitDescriptor) -> Vec<Source> {
    let mut parts: Vec<Source> = Vec::new();
    for child in &split.children {
        let part = match child.platform.as_str() {
            "Dgg" => Source::dgg(),
            "Kick" => Source::kick(&clean_slug(&child.channel)),
            "Twitch" if !child.channel.is_empty() => Source::twitch(&child.channel),
            _ => continue,
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    parts
}

/// The title of a combined chat: the names in order, each once (`makeChannelName`).
pub(super) fn title(parts: &[Source]) -> String {
    let mut names: Vec<String> = parts.iter().map(channel_name).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    if names.is_empty() {
        return "empty".to_owned();
    }
    names.join(", ")
}

/// What a combined split's pane keeps beside the channel typed into.
pub(super) struct Multi {
    /// The whole split.
    pub(super) source: Source,
    /// Which of its channels is typed into.
    pub(super) active: usize,
    /// The Twitch chats of the others, listened to for their messages. That of the one typed
    /// into is the pane's.
    pub(super) idle: Vec<Option<TwitchPane>>,
}

impl ChatWindow {
    /// The channel of the combined split with `view` that `message` is from
    /// (`ChannelView::inferChannel`), by its place in the split's list.
    fn part_of(&self, view: EntityId, message: &ChatMessage) -> Option<(usize, Source)> {
        let multi = self.pane_of(view)?.multi.as_ref()?;
        let name = message.channel_name.trim_start_matches(":kick:");
        let name = name.trim_start_matches('#');
        let parts = multi.source.parts.iter().enumerate();
        let mut matching = parts.filter(|(_, part)| {
            platform(part) == message.platform && channel_name(part).eq_ignore_ascii_case(name)
        });
        matching.next().map(|(index, part)| (index, part.clone()))
    }

    /// What is done to a message of a combined chat is done in the chat it is from. A reply is
    /// also typed, so its channel becomes the one typed into.
    pub(super) fn act_where_clicked(
        &mut self,
        view: &Entity<BannerView>,
        event: &ViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = view.entity_id();
        if self.pane_of(id).is_none_or(|pane| pane.multi.is_none()) {
            return;
        }
        let held = |wanted: &dyn Fn(&ChatMessage) -> bool| {
            view.read(cx).messages().find(|held| wanted(held)).cloned()
        };
        let message = match event {
            ViewEvent::Reply { message, .. }
            | ViewEvent::ViewThread(message)
            | ViewEvent::Follow(_, message) => held(&|held| message_key(held) == *message),
            ViewEvent::MessageCommand(run) if !run.message_id.is_empty() => {
                held(&|held| held.id == run.message_id)
            }
            _ => None,
        };
        let Some((index, part)) = message.and_then(|message| self.part_of(id, &message)) else {
            return;
        };
        if matches!(event, ViewEvent::Reply { .. } | ViewEvent::ViewThread(_)) {
            self.set_context(index, window, cx);
            return;
        }
        self.acting_in = match part.kind.as_str() {
            "dgg" => Some(Place::Dgg),
            "kick" => Some(Place::Kick(part.channel.clone())),
            _ => self.chat_of(&part).map(Place::Twitch),
        };
    }

    /// The channels the selected split can type into, if it is a combined one, with the one in
    /// use checked.
    pub(super) fn context_entries(&self) -> Vec<Entry> {
        let Some(multi) = self.split_pane().and_then(|pane| pane.multi.as_ref()) else {
            return Vec::new();
        };
        let parts = multi.source.parts.iter().enumerate();
        parts
            .map(|(index, part)| {
                let label = format!("{} ({})", channel_name(part), platform_name(&part.kind));
                item(label, move |this, window, cx| {
                    this.set_context(index, window, cx);
                })
                .check(index == multi.active)
                .into()
            })
            .collect()
    }

    /// Types into the channel at `index` of the selected split, and saves that.
    pub(super) fn set_context(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let split = self.selected_split();
        self.change_tabs(cx, |tabs| {
            let Some(content) = tabs.content_mut(tab) else {
                return;
            };
            let (tree, mut splits) = tabs::indexed(content.root.take());
            if let Some(split) = splits.get_mut(split) {
                split.active_index = index as u64;
            }
            content.root = tree.to_layout(|&at| splits[at].clone());
        });
        self.sync_panes(window, cx);
        // names are completed from the channel typed into
        self.cycle = None;
        self.names = None;
        self.names_for = Default::default();
    }

    /// `changeMultichannelContext`: `next`, `prev` or a number from 0. False if the split
    /// isn't a combined one.
    pub(super) fn change_context(
        &mut self,
        which: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(multi) = self.split_pane().and_then(|pane| pane.multi.as_ref()) else {
            return false;
        };
        let (count, active) = (multi.source.parts.len(), multi.active);
        if count == 0 {
            return false;
        }
        let next = match which {
            Some("next") => (active + 1) % count,
            Some("prev") => (active + count - 1) % count,
            Some(number) => match number.parse::<usize>() {
                Ok(index) if index < count => index,
                _ => return false,
            },
            None => return false,
        };
        self.set_context(next, window, cx);
        true
    }

    /// The Twitch chat of `source`, if it is of Twitch.
    pub(super) fn chat_of(&self, source: &Source) -> Option<Chat> {
        self.twitch_chat(&SplitDescriptor {
            kind: source.kind.clone(),
            channel: source.channel.clone(),
            ..SplitDescriptor::default()
        })
    }

    /// The messages kept of what a split shows, of all its channels in the order they were sent
    /// (`Channel::mergeFrom`). `twitch` is the chat of a split with only one.
    pub(super) fn history_of(
        &self,
        shown: &Source,
        twitch: Option<&Chat>,
        filters: &SplitFilters,
    ) -> Vec<ChatMessage> {
        if !shown.is_multi() {
            return self.kept_messages(shown, twitch, filters);
        }
        let parts = shown.parts.iter();
        let mut messages: Vec<ChatMessage> = parts
            .flat_map(|part| self.kept_messages(part, self.chat_of(part).as_ref(), filters))
            .collect();
        messages.sort_by_key(|message| message.timestamp_ms);
        let extra = messages.len().saturating_sub(scrollback());
        messages.split_off(extra)
    }

    /// Has the view of the pane say where messages are from, as its indicator asks.
    pub(super) fn mark_origins(pane: &Pane, cx: &mut Context<Self>) {
        let marks = |indicator| match indicator {
            Indicator::None => Flags::empty(),
            Indicator::BadgeIfUnselected => Flags::PLATFORM_BADGE_IF_UNSELECTED,
            Indicator::Badge => Flags::PLATFORM_BADGE_ALWAYS,
            Indicator::ChannelName => Flags::CHANNEL_NAME,
        };
        let multi = pane.multi.as_ref();
        let mode = multi.map(|multi| (marks(multi.source.indicator), platform(&pane.source)));
        pane.view.update(cx, |view, cx| view.set_origins(mode, cx));
    }
}
