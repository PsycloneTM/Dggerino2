// SPDX-License-Identifier: MIT
//! The filters of a split (`Split::setFiltersDialog`, `SelectChannelFiltersDialog`): which
//! messages each split shows, and the window that picks them.

use chat_rules::filters::{FilterSet, Subject};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Entity, div};

use super::{BannerView, ChatMessage, ChatWindow, panes::Source, popup::PopupKind, tabs};
use crate::saved::Rules;

/// What decides which new messages a split takes.
#[derive(Debug, Clone, Default)]
pub(super) struct SplitFilters {
    set: FilterSet,
    /// Some saved filter is in `set`.
    active: bool,
    /// The user whose messages show whatever the filters say, if any.
    own: Option<String>,
}

impl SplitFilters {
    /// The filters with these `ids`. An id no filter has is skipped.
    pub(super) fn new(rules: &Rules, user: &str, ids: &[String]) -> Self {
        if ids.is_empty() {
            return Self::default();
        }
        let records = rules.filters();
        let active = records.iter().any(|record| ids.contains(&record.id));
        let own = (active && rules.excludes_own() && user != "anonymous").then(|| user.to_owned());
        Self {
            set: FilterSet::new(&records, ids),
            active,
            own,
        }
    }

    /// Whether the header says so.
    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn shows(&self, message: &ChatMessage) -> bool {
        self.own
            .as_deref()
            .is_some_and(|own| own.eq_ignore_ascii_case(&message.login_name))
            || self.set.filter(&Subject::of(message))
    }
}

/// What the open filter window is choosing.
pub(super) struct FilterPick {
    /// The view of the split, which stays its own when splits move.
    view: Entity<BannerView>,
    /// The ids ticked.
    chosen: Vec<String>,
}

impl ChatWindow {
    /// Opens the filter window for the selected split, if it is a chat split.
    pub(super) fn open_filters(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(self.selected_split()) else {
            return;
        };
        self.filter_pick = Some(FilterPick {
            view: pane.view.clone(),
            chosen: pane.filter_ids.clone(),
        });
        self.open_popup(PopupKind::Filters, cx);
    }

    /// Reads every split's filters again after they, or what they depend on, changed. As in
    /// C++ (`ChannelView::setFilters`) only messages that arrive from now on are affected.
    pub(super) fn refresh_filters(&mut self, cx: &mut Context<Self>) {
        let twitch_name = self.twitch_name();
        let kick_name = self.kick_name();
        let user_name = self.user_name.clone();
        let user_of = |source: &Source| match source.kind.as_str() {
            "dgg" => &user_name,
            "kick" => &kick_name,
            _ => &twitch_name,
        };
        let parked = self
            .parked
            .iter_mut()
            .flat_map(|surface| surface.panes.values_mut());
        for pane in self.panes.values_mut().chain(parked).flatten().flatten() {
            let user = user_of(&pane.source);
            pane.filters = SplitFilters::new(&self.rules, user, &pane.filter_ids);
        }
        for overlay in &mut self.overlays {
            let user = user_of(&overlay.source);
            overlay.filters = SplitFilters::new(&self.rules, user, &overlay.filter_ids);
        }
        cx.notify();
    }

    /// Gives the split of `view` these filters, if it is in the current window, and saves.
    fn set_filters_here(&mut self, view: &Entity<BannerView>, ids: &[String]) -> bool {
        let found = self.panes.iter_mut().find_map(|(&tab, panes)| {
            panes.iter_mut().enumerate().find_map(|(index, pane)| {
                pane.as_mut()
                    .filter(|pane| pane.view == *view)
                    .map(|pane| (tab, index, pane))
            })
        });
        let Some((tab, index, pane)) = found else {
            return false;
        };
        pane.filter_ids = ids.to_vec();
        let Some(content) = self.tabs.content_mut(tab) else {
            return false;
        };
        let (tree, mut splits) = tabs::indexed(content.root.take());
        if let Some(split) = splits.get_mut(index) {
            split.filters = ids.to_vec();
        }
        content.root = tree.to_layout(|&at| splits[at].clone());
        self.save_layout();
        true
    }

    /// Puts what was ticked in use. Nothing happens if the split has been closed.
    fn apply_filter_pick(&mut self, cx: &mut Context<Self>) {
        let Some(FilterPick { view, mut chosen }) = self.filter_pick.take() else {
            return;
        };
        // those deleted since are dropped
        chosen.retain(|id| self.rules.filters().iter().any(|record| record.id == *id));
        for id in self.window_ids() {
            if self.in_window(id, |this| this.set_filters_here(&view, &chosen)) == Some(true) {
                break;
            }
        }
        self.refresh_filters(cx);
    }

    /// The content of the filter window.
    pub(super) fn filters_body(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self
            .filter_pick
            .as_ref()
            .map_or(&[][..], |pick| pick.chosen.as_slice());
        let rows: Vec<_> = self
            .rules
            .filters()
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let on = chosen.contains(&record.id);
                let id = record.id.clone();
                let name = record.name.clone();
                div()
                    .id(("filter", index))
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(3.0))
                    .cursor_pointer()
                    .child(self.settings_check(on))
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(pick) = &mut this.filter_pick {
                            if on {
                                pick.chosen.retain(|chosen| *chosen != id);
                            } else {
                                pick.chosen.push(id.clone());
                            }
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let none = rows.is_empty();
        div()
            .size_full()
            .p(self.scaled(10.0))
            .flex()
            .flex_col()
            .gap(self.scaled(8.0))
            .child(
                div()
                    .id("filter-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(none, |list| list.child("No filters defined")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(self.scaled(8.0))
                    .child(
                        self.dialog_button("filters-ok", "Ok", "buttons/dialog-ok.svg")
                            .border_color(gpui::rgb(0x2a_82_da))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.apply_filter_pick(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.dialog_button("filters-cancel", "Cancel", "buttons/dialog-cancel.svg")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, _| {
                                this.filter_pick = None;
                                window.remove_window();
                            })),
                    ),
            )
    }
}
