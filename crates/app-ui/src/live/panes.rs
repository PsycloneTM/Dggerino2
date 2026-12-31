// SPDX-License-Identifier: MIT
//! Each split with a chat has its own view, input box and sent messages. `ChatWindow::view`,
//! `input` and `history` are those of the split last selected, so what acts on "the chat" acts
//! there.

use app_core::{
    input_history::InputHistory,
    notebook::TabId,
    window_layout::{LayoutNode, Node, SplitDescriptor},
};
use gpui::{Context, Entity, EntityId, Subscription, Window};
use kick::api::clean_slug;

use super::{
    BannerView, ChatMessage, ChatWindow, Place, chat_input_style, chat_view,
    filters::SplitFilters,
    menu_commands,
    multi::{self, Indicator, Multi},
    replies::{Reply, ThreadPane, can_reply},
    scrollback,
    stream_tip::HeaderThumbnail,
    tabs,
    twitch::is_twitch,
    twitch_menu::Reloaded,
    twitch_pin::PinBanner,
};
use crate::channel_view::Rights;
use crate::input;
use crate::twitch::{Chat, Listening};

/// The channel that a pane shows, as saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Source {
    pub(super) kind: String,
    pub(super) channel: String,
    /// The channels of a combined split, and how it marks their messages.
    pub(super) parts: Vec<Source>,
    pub(super) indicator: Indicator,
}

impl Source {
    pub(super) fn of(split: &SplitDescriptor) -> Self {
        let channel = match split.kind.as_str() {
            // there is only one
            "dgg" => String::new(),
            "kick" => clean_slug(&split.channel),
            _ => split.channel.clone(),
        };
        let (parts, indicator) = if split.kind == "multi" {
            let indicator = Indicator::read(&split.indicator_mode);
            (multi::parts_of(split), indicator)
        } else {
            Default::default()
        };
        Self {
            kind: split.kind.clone(),
            channel,
            parts,
            indicator,
        }
    }

    pub(super) fn twitch(channel: &str) -> Self {
        Self {
            kind: "twitch".to_owned(),
            channel: channel.to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn is_multi(&self) -> bool {
        self.kind == "multi"
    }

    /// Whether what arrives in the chat `from` is shown here.
    pub(super) fn receives(&self, from: &Self) -> bool {
        self == from || self.parts.contains(from)
    }

    pub(super) fn dgg() -> Self {
        Self {
            kind: "dgg".to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn kick(slug: &str) -> Self {
        Self {
            kind: "kick".to_owned(),
            channel: slug.to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn is_dgg(&self) -> bool {
        self.kind == "dgg"
    }

    /// The name of the Kick channel, if it is one.
    pub(super) fn kick_slug(&self) -> Option<&str> {
        Some(self.channel.as_str()).filter(|slug| self.kind == "kick" && !slug.is_empty())
    }

    /// Whether a split can show it.
    pub(super) fn has_chat(&self) -> bool {
        self.is_dgg() || self.is_multi() || is_twitch(&self.kind) || self.kick_slug().is_some()
    }

    /// Whether it has messages of several channels, which are named then.
    pub(super) fn is_mixed(&self) -> bool {
        ["mentions", "live", "automod"].contains(&self.kind.as_str())
    }
}

/// The Twitch chat of a pane.
pub(super) struct TwitchPane {
    pub(super) chat: Chat,
    /// The picture of its stream, for the header.
    pub(super) thumbnail: HeaderThumbnail,
    _listening: Listening,
}

#[cfg(test)]
impl TwitchPane {
    pub(super) fn stop_forwarding(&self) {
        self._listening.stop_forwarding();
    }
}

pub(super) struct Pane {
    pub(super) view: Entity<BannerView>,
    pub(super) input: Entity<input::TextInput>,
    /// Of a combined split, the channel typed into.
    pub(super) source: Source,
    /// Set if the split is a combined one.
    pub(super) multi: Option<Multi>,
    /// `None` for destiny.gg and Kick.
    pub(super) twitch: Option<TwitchPane>,
    /// The ids of the split's filters, as saved.
    pub(super) filter_ids: Vec<String>,
    pub(super) filters: SplitFilters,
    /// What its input box replies to.
    pub(super) reply: Option<Reply>,
    /// Set if it is not a split but the window of a reply thread.
    pub(super) thread: Option<ThreadPane>,
    /// Whether the moderation buttons are shown, as saved.
    pub(super) moderation: bool,
    pub(super) pin: PinBanner,
    pub(super) reloaded: Reloaded,
    /// The input box pulses since then, for a message of the user. Counted, to tell them apart.
    pub(super) pulse: Option<(usize, std::time::Instant)>,
    /// Swapped into the window while this split is the selected one.
    history: InputHistory,
    _events: [Subscription; 2],
}

impl Pane {
    pub(super) fn is_dgg(&self) -> bool {
        self.source.is_dgg()
    }

    /// What the split shows, as saved.
    pub(super) fn shown(&self) -> &Source {
        self.multi
            .as_ref()
            .map_or(&self.source, |multi| &multi.source)
    }

    /// The Twitch chat it shows, if any.
    pub(super) fn twitch_chat(&self) -> Option<&Chat> {
        self.twitch.as_ref().map(|twitch| &twitch.chat)
    }
}

/// The input box's hint for the account `name`.
pub(super) fn placeholder(name: &str) -> String {
    if name == "anonymous" {
        "Log in to send messages...".to_owned()
    } else {
        format!("Send message as {name}...")
    }
}

/// The hint in the window of a reply thread.
pub(super) fn thread_placeholder(name: &str) -> String {
    if name == "anonymous" {
        placeholder(name)
    } else {
        format!("Reply as {name}...")
    }
}

/// Whether a split below `node` shows something of Twitch.
/// The hint of a combined split's input box, which names the channel typed into
/// (`Split::updateInputPlaceholder`).
fn multi_placeholder(part: &Source, user: &str) -> String {
    if part.is_multi() {
        return String::new();
    }
    let name = multi::channel_name(part);
    if part.is_dgg() && user == "anonymous" {
        format!("Log in to send messages in {name}...")
    } else {
        format!("Send message in {name}...")
    }
}

fn part_at(source: &Source, index: u64) -> usize {
    let index = usize::try_from(index).unwrap_or_default();
    if index < source.parts.len() { index } else { 0 }
}

/// Sets what the pane shows, before it is filled.
fn set_source(pane: &mut Pane, source: Source, active: u64) {
    if !source.is_multi() {
        pane.multi = None;
        pane.source = source;
        return;
    }
    let active = part_at(&source, active);
    // without any channel nothing can be typed into
    pane.source = source.parts.get(active).unwrap_or(&source).clone();
    pane.multi = Some(Multi {
        source,
        active,
        idle: Vec::new(),
    });
}

fn shows_twitch(node: &LayoutNode) -> bool {
    match &node.node {
        Node::Split(split) => {
            is_twitch(&split.kind) || multi::parts_of(split).iter().any(|p| is_twitch(&p.kind))
        }
        Node::Container { items, .. } => items.iter().any(shows_twitch),
    }
}

impl ChatWindow {
    /// The panes of every tab of every window, and those of reply threads.
    pub(super) fn all_panes(&self) -> impl Iterator<Item = &Pane> {
        std::iter::once(&self.panes)
            .chain(self.parked.iter().map(|surface| &surface.panes))
            .flat_map(|panes| panes.values().flatten().flatten())
            .chain(&self.threads)
    }

    /// The pane with the view of this ID, on any tab.
    pub(super) fn pane_of(&self, view: EntityId) -> Option<&Pane> {
        self.all_panes().find(|pane| pane.view.entity_id() == view)
    }

    pub(super) fn pane_of_mut(&mut self, view: EntityId) -> Option<&mut Pane> {
        let parked = self.parked.iter_mut().map(|surface| &mut surface.panes);
        std::iter::once(&mut self.panes)
            .chain(parked)
            .flat_map(|panes| panes.values_mut().flatten().flatten())
            .chain(&mut self.threads)
            .find(|pane| pane.view.entity_id() == view)
    }

    /// The ID of the view above `input`.
    pub(super) fn view_of_input(&self, input: &Entity<input::TextInput>) -> Option<EntityId> {
        let mut panes = self.all_panes();
        let pane = panes.find(|pane| pane.input == *input)?;
        Some(pane.view.entity_id())
    }

    /// The input boxes of the splits that `which` picks.
    pub(super) fn inputs_of(&self, which: impl Fn(&Pane) -> bool) -> Vec<Entity<input::TextInput>> {
        let panes = self.all_panes().filter(|pane| which(pane));
        panes.map(|pane| pane.input.clone()).collect()
    }

    /// Every split's view, on any tab, those of reply threads and every overlay's.
    pub(super) fn chat_views(&self) -> Vec<Entity<BannerView>> {
        let overlays = self.overlays.iter().map(|overlay| overlay.view.clone());
        self.all_panes()
            .map(|pane| pane.view.clone())
            .chain(overlays)
            .collect()
    }

    /// The views that show destiny.gg's chat.
    pub(super) fn dgg_views(&self) -> Vec<Entity<BannerView>> {
        let overlays = self.overlays.iter();
        let overlays = overlays.filter(|overlay| overlay.source.is_dgg());
        self.all_panes()
            .filter(|pane| pane.is_dgg())
            .map(|pane| pane.view.clone())
            .chain(overlays.map(|overlay| overlay.view.clone()))
            .collect()
    }

    /// What the user may do to the messages in the chat of `pane`.
    fn rights_in(&self, pane: &Pane) -> Rights {
        let twitch = pane.twitch.as_ref().map(|twitch| &twitch.chat);
        if let Some(Chat::Twitch(channel)) = twitch
            && channel.channel().has_mod_rights()
        {
            return Rights::DeleteAndPin;
        }
        match pane.source.kick_slug() {
            Some(slug) if self.moderates_on_kick(slug) => Rights::Delete,
            _ => Rights::None,
        }
    }

    /// The Kick channel of the split in use, if it shows one.
    pub(super) fn active_kick(&self) -> Option<String> {
        match &self.acting_in {
            Some(Place::Kick(slug)) => return Some(slug.clone()),
            Some(Place::Twitch(_) | Place::Dgg) => return None,
            None => {}
        }
        let pane = self.pane_of(self.view.entity_id())?;
        pane.source.kick_slug().map(str::to_owned)
    }

    /// Every split's view, on any tab.
    pub(super) fn split_views(&self) -> Vec<Entity<BannerView>> {
        let splits = self.all_panes().filter(|pane| pane.thread.is_none());
        splits.map(|pane| pane.view.clone()).collect()
    }

    /// Every split's input box, on any tab.
    pub(super) fn chat_inputs(&self) -> Vec<Entity<input::TextInput>> {
        self.all_panes().map(|pane| pane.input.clone()).collect()
    }

    /// The pane of the split at `index` in the open tab.
    pub(super) fn pane(&self, index: usize) -> Option<&Pane> {
        let panes = self.panes.get(&self.tabs.selected()?)?;
        panes.get(index)?.as_ref()
    }

    /// Adds a message to every destiny.gg split, and keeps it for splits added later.
    pub(super) fn push_message(&mut self, message: ChatMessage, cx: &mut Context<Self>) {
        if self.backlog.len() >= scrollback() {
            self.backlog.pop_front();
        }
        self.backlog.push_back(message.clone());
        self.push_card_message(&message, cx);
        self.show_message(&Source::dgg(), &message, cx);
    }

    /// Puts a message of the chat `source` in the splits and overlays that show it.
    pub(super) fn show_message(
        &mut self,
        source: &Source,
        message: &ChatMessage,
        cx: &mut Context<Self>,
    ) {
        let shown: Vec<_> = self
            .all_panes()
            .filter(|pane| pane.shown().receives(source) && pane.filters.shows(message))
            .map(|pane| pane.view.clone())
            .collect();
        let overlaid = self.overlays.iter();
        let overlaid = overlaid
            .filter(|overlay| overlay.source.receives(source) && overlay.filters.shows(message));
        for view in shown
            .into_iter()
            .chain(overlaid.map(|overlay| overlay.view.clone()))
        {
            view.update(cx, |view, cx| view.push(message.clone(), cx));
        }
    }

    /// Puts `replacement` in the place of a message of the chat `source`.
    pub(super) fn replace_message(
        &mut self,
        source: &Source,
        previous: &ChatMessage,
        replacement: ChatMessage,
        cx: &mut Context<Self>,
    ) {
        // a split whose filters reject the new version keeps the old one
        let overlaid = self.overlays.iter();
        let overlaid = overlaid.filter(|overlay| {
            overlay.source.receives(source) && overlay.filters.shows(&replacement)
        });
        let views: Vec<_> = self
            .all_panes()
            .filter(|pane| pane.shown().receives(source) && pane.filters.shows(&replacement))
            .map(|pane| pane.view.clone())
            .chain(overlaid.map(|overlay| overlay.view.clone()))
            .collect();
        for view in views {
            view.update(cx, |view, cx| {
                view.replace(previous, replacement.clone(), cx);
            });
        }
        if source.is_dgg() || self.card_is_in(source) {
            self.card_view.update(cx, |view, cx| {
                view.replace(previous, replacement.clone(), cx);
            });
        }
        if !source.is_dgg() {
            return;
        }
        let held = self
            .backlog
            .iter_mut()
            .find(|held| std::sync::Arc::ptr_eq(held, previous));
        if let Some(held) = held {
            *held = replacement;
        }
    }

    /// A split was put in at `index` of the tab, so those after it moved down.
    pub(super) fn pane_inserted(&mut self, tab: TabId, index: usize) {
        if let Some(panes) = self.panes.get_mut(&tab) {
            panes.insert(index.min(panes.len()), None);
        }
    }

    /// The split at `index` of the tab went.
    pub(super) fn pane_removed(&mut self, tab: TabId, index: usize) {
        if let Some(panes) = self.panes.get_mut(&tab)
            && index < panes.len()
        {
            panes.remove(index);
        }
    }

    /// The tab's splits changed places; `order` has where each one was.
    pub(super) fn panes_reordered(&mut self, tab: TabId, order: &[usize]) {
        if let Some(panes) = self.panes.get_mut(&tab) {
            let mut old = std::mem::take(panes);
            *panes = order
                .iter()
                .map(|&at| old.get_mut(at).and_then(Option::take))
                .collect();
        }
    }

    /// Who the user is where `source` comes from.
    pub(super) fn user_of(&self, source: &Source) -> String {
        match source.kind.as_str() {
            "dgg" => self.user_name.clone(),
            "kick" => self.kick_name(),
            _ => self.twitch_name(),
        }
    }

    /// The messages kept of the chat of `source`, those that `filters` let through.
    pub(super) fn kept_messages(
        &self,
        source: &Source,
        twitch: Option<&Chat>,
        filters: &SplitFilters,
    ) -> Vec<ChatMessage> {
        let lines = if source.is_dgg() {
            Some(&self.backlog)
        } else if let Some(slug) = source.kick_slug() {
            self.kick.backlog(slug)
        } else {
            let messages = twitch.map(|chat| chat.channel().message_snapshot());
            let mut messages = messages.unwrap_or_default();
            messages.retain(|message| filters.shows(message));
            return messages;
        };
        let shown = lines.into_iter().flatten();
        let shown = shown.filter(|message| filters.shows(message));
        shown.cloned().collect()
    }

    fn new_pane(
        &self,
        split: &SplitDescriptor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        let mut pane = self.empty_pane(Source::of(split), &split.filters, window, cx);
        set_source(&mut pane, Source::of(split), split.active_index);
        self.show_source(&mut pane, cx);
        pane
    }

    /// The pane of the window of a reply thread, still without its messages.
    pub(super) fn new_thread_pane(
        &self,
        source: Source,
        thread: ThreadPane,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        let mut pane = self.empty_pane(source, &[], window, cx);
        self.show_source(&mut pane, cx);
        pane.view.update(cx, |view, cx| {
            view.clear_messages(cx);
            view.set_replies(false);
            view.set_thread();
        });
        let hint = thread_placeholder(&self.twitch_name());
        pane.input
            .update(cx, |input, cx| input.set_placeholder(hint, cx));
        pane.reply = Some(reply);
        pane.thread = Some(thread);
        pane
    }

    fn empty_pane(
        &self,
        source: Source,
        filters: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        let (view, view_events) = chat_view(&self.appearance, window, cx);
        let hide = self.hide_settings();
        let (online, paints) = self.online();
        view.update(cx, |view, cx| {
            view.set_hide(hide, cx);
            view.set_online(online, paints);
            view.set_menu_commands(menu_commands(self.rules.clone()));
        });
        let input = input::new(
            "",
            "Send a message",
            "Chat message",
            chat_input_style(&self.appearance),
            cx,
        );
        // before anything listens, so that a new box does not have the parts built twice
        let hint = placeholder(&self.user_of(&source));
        input.update(cx, |input, cx| {
            input.set_chat_draft();
            input.set_placeholder(hint, cx);
        });
        let input_events = cx.observe_in(&input, window, |this: &mut Self, input, window, cx| {
            this.parts_changed();
            this.limit_input(&input, window, cx);
            this.check_reply(&input, cx);
            this.complete_whisper(&input, window, cx);
            if input == this.input {
                this.update_names(cx);
            }
        });
        Pane {
            view,
            input,
            source,
            multi: None,
            twitch: None,
            filter_ids: filters.to_vec(),
            filters: SplitFilters::default(),
            reply: None,
            thread: None,
            moderation: false,
            pin: PinBanner::default(),
            reloaded: Reloaded::default(),
            pulse: None,
            history: InputHistory::default(),
            _events: [view_events, input_events],
        }
    }

    /// Has the pane show the channel of its `source` (`Split::setChannel`).
    fn show_source(&self, pane: &mut Pane, cx: &mut Context<Self>) {
        let user = self.user_of(&pane.source);
        pane.filters = SplitFilters::new(&self.rules, &user, &pane.filter_ids);
        // listens before the messages are read, so that none is missed
        let view = pane.view.entity_id();
        let listened = |source: &Source| {
            let twitch = self.twitch.as_ref().zip(self.chat_of(source));
            twitch.map(|(twitch, chat)| TwitchPane {
                _listening: twitch.listen(view, &chat),
                chat,
                thumbnail: HeaderThumbnail::default(),
            })
        };
        pane.twitch = listened(&pane.source);
        if let Some(multi) = &mut pane.multi {
            let parts = multi.source.parts.iter().enumerate();
            multi.idle = parts
                .map(|(at, part)| listened(part).filter(|_| at != multi.active))
                .collect();
        }
        let messages = self.history_of(pane.shown(), pane.twitch_chat(), &pane.filters);
        // it was in the channel shown before
        if pane.reply.take().is_some() {
            pane.input
                .update(cx, |input, _| input.set_dimmed(String::new()));
        }
        let replies = pane.twitch.is_some() && can_reply(&pane.source.kind);
        Self::mark_origins(pane, cx);
        let mixed = pane.source.is_mixed();
        pane.view.update(cx, |view, cx| {
            view.set_channel_names(mixed, cx);
            view.set_replies(replies);
            view.clear_reply_target(false, cx);
            view.clear_messages(cx);
            for message in messages {
                view.push(message, cx);
            }
        });
        let hint = if pane.multi.is_some() {
            multi_placeholder(&pane.source, &user)
        } else {
            placeholder(&user)
        };
        pane.input
            .update(cx, |input, cx| input.set_placeholder(hint, cx));
        pane.pin = PinBanner::default();
        pane.refresh_pin(self.always_shows_pin(), cx);
    }

    /// Names the channel typed into in every combined split's box again.
    pub(super) fn hint_combined(&self, cx: &mut Context<Self>) {
        for pane in self.all_panes().filter(|pane| pane.multi.is_some()) {
            let hint = multi_placeholder(&pane.source, &self.user_of(&pane.source));
            pane.input
                .update(cx, |input, cx| input.set_placeholder(hint, cx));
        }
    }

    /// Types into another channel of a combined split.
    fn switch_part(&self, pane: &mut Pane, index: u64, cx: &mut Context<Self>) {
        let Some(multi) = &mut pane.multi else {
            return;
        };
        let index = part_at(&multi.source, index);
        if index == multi.active {
            return;
        }
        let Some(part) = multi.source.parts.get(index) else {
            return;
        };
        if let Some(slot) = multi.idle.get_mut(multi.active) {
            *slot = pane.twitch.take();
        }
        pane.twitch = multi.idle.get_mut(index).and_then(Option::take);
        multi.active = index;
        pane.source = part.clone();
        // it was to a message of the channel left
        if pane.reply.take().is_some() {
            pane.input
                .update(cx, |input, _| input.set_dimmed(String::new()));
        }
        let user = self.user_of(&pane.source);
        let hint = multi_placeholder(&pane.source, &user);
        pane.input
            .update(cx, |input, cx| input.set_placeholder(hint, cx));
        let replies = pane.twitch.is_some() && can_reply(&pane.source.kind);
        pane.view.update(cx, |view, _| view.set_replies(replies));
        Self::mark_origins(pane, cx);
        pane.pin = PinBanner::default();
        pane.refresh_pin(self.always_shows_pin(), cx);
    }

    /// Makes the panes of `tab` and returns the selected split's view and input. Does not change
    /// the active input.
    pub(super) fn sync_tab_panes(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Entity<BannerView>, Entity<input::TextInput>)> {
        let root = self
            .tabs
            .tabs()
            .iter()
            .find(|item| item.id == tab)?
            .content
            .root
            .clone();
        let (_, splits) = tabs::indexed(root);
        let mut panes = self.panes.remove(&tab).unwrap_or_default();
        panes.resize_with(splits.len(), || None);
        for (pane, split) in panes.iter_mut().zip(&splits) {
            let source = Source::of(split);
            let active = split.active_index;
            if !source.has_chat() {
                *pane = None;
                continue;
            }
            match pane {
                Some(pane) if *pane.shown() != source => {
                    set_source(pane, source, active);
                    pane.filter_ids.clone_from(&split.filters);
                    self.show_source(pane, cx);
                }
                Some(pane) => self.switch_part(pane, active, cx),
                None => *pane = Some(self.new_pane(split, window, cx)),
            }
        }
        // a pane kept from before may be given other filters
        let mut stale = false;
        for (pane, split) in panes.iter_mut().zip(&splits) {
            if let Some(pane) = pane
                && pane.filter_ids != split.filters
            {
                pane.filter_ids.clone_from(&split.filters);
                stale = true;
            }
            if let Some(pane) = pane
                && pane.moderation != split.moderation_mode
            {
                pane.moderation = split.moderation_mode;
                let on = pane.moderation;
                pane.view.update(cx, |view, cx| view.set_moderation(on, cx));
            }
            if let Some(pane) = pane {
                let rights = self.rights_in(pane);
                pane.view.update(cx, |view, _| view.set_rights(rights));
            }
        }
        let selected = self
            .selections
            .get(&tab)
            .map_or(0, |selection| selection.current());
        // A split without chat leaves typing where it was, or in the tab's first chat.
        let found = panes
            .get(selected)
            .and_then(Option::as_ref)
            .or_else(|| panes.iter().flatten().find(|pane| pane.view == self.view))
            .or_else(|| panes.iter().flatten().next())
            .map(|pane| (pane.view.clone(), pane.input.clone()));
        self.panes.insert(tab, panes);
        if stale {
            self.refresh_filters(cx);
        }
        found
    }

    /// Makes the panes of the open tab, and turns to that of the selected split.
    pub(super) fn sync_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panes.retain(|&tab, _| self.tabs.contains(tab));
        self.close_orphaned_threads(cx);
        self.tell_visible_channels();
        // The channels of the tabs that were not opened yet are joined too.
        let tabs = self.tabs.tabs().iter();
        let closed: Vec<_> = tabs
            .filter(|tab| !self.panes.contains_key(&tab.id))
            .filter(|tab| tab.content.root.as_ref().is_some_and(shows_twitch))
            .map(|tab| tab.id)
            .collect();
        for tab in closed {
            self.sync_tab_panes(tab, window, cx);
        }
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        if let Some((view, input)) = self.sync_tab_panes(tab, window, cx) {
            self.activate(view, input, window, cx);
        }
    }

    pub(super) fn activate(
        &mut self,
        view: Entity<BannerView>,
        input: Entity<input::TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input == input {
            return;
        }
        let typing = self.input.read(cx).focus_handle.is_focused(window)
            || self.history_search.read(cx).focus_handle.is_focused(window);
        // what belongs to the box left behind
        self.end_history_search(window, cx);
        self.switch_input(view, input);
        if typing {
            let focus = self.input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
        }
    }

    /// Makes `view` and `input` those in use, with what was sent from there.
    pub(super) fn switch_input(
        &mut self,
        view: Entity<BannerView>,
        input: Entity<input::TextInput>,
    ) {
        self.cycle = None;
        self.names = None;
        self.names_for = Default::default();
        for used in [&self.view, &view] {
            let splits = self.panes.values_mut().flatten().flatten();
            for pane in splits.chain(&mut self.threads) {
                if pane.view == *used {
                    std::mem::swap(&mut self.history, &mut pane.history);
                }
            }
        }
        self.view = view;
        self.input = input;
    }

    /// Selects the split that `view` is in, for what was clicked in it.
    pub(super) fn select_view(
        &mut self,
        view: &Entity<BannerView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(thread) = self.threads.iter().find(|pane| pane.view == *view) {
            self.activate(view.clone(), thread.input.clone(), window, cx);
            return;
        }
        let found = self.panes.iter().find_map(|(&tab, panes)| {
            panes.iter().enumerate().find_map(|(index, pane)| {
                pane.as_ref()
                    .filter(|pane| pane.view == *view)
                    .map(|_| (tab, index))
            })
        });
        let Some((tab, index)) = found else {
            return;
        };
        if self.tabs.selected() == Some(tab) {
            self.select_split(index, cx);
            self.sync_panes(window, cx);
        }
    }
}
