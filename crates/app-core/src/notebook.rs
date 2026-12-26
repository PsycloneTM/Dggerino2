// SPDX-License-Identifier: MIT
//! The tabs of one window: which is open, their order, closing and going back.
//!
//! Ported from the page handling of `src/widgets/Notebook.*`, without the widgets.

use chat_util::tab_history::TabHistory;

/// Names a tab for as long as it exists, wherever it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(u64);

/// One tab.
#[derive(Debug)]
pub struct Tab<C> {
    /// Its name.
    pub id: TabId,
    /// A title the user gave it.
    pub custom_title: Option<String>,
    /// Whether new messages highlight it.
    pub highlights_enabled: bool,
    /// Whether it stays when others are hidden.
    pub always_show: bool,
    /// What it shows.
    pub content: C,
}

/// The tabs of one window. While there are any, one is selected.
#[derive(Debug)]
pub struct Notebook<C> {
    tabs: Vec<Tab<C>>,
    selected: Option<TabId>,
    next_id: u64,
    history: TabHistory<TabId>,
}

impl<C> Default for Notebook<C> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            selected: None,
            next_id: 0,
            history: TabHistory::new(),
        }
    }
}

impl<C> Notebook<C> {
    /// The tabs, in order.
    #[must_use]
    pub fn tabs(&self) -> &[Tab<C>] {
        &self.tabs
    }

    /// The open tab.
    #[must_use]
    pub fn selected(&self) -> Option<TabId> {
        self.selected
    }

    fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// What the tab `id` shows, to change it.
    pub fn content_mut(&mut self, id: TabId) -> Option<&mut C> {
        let tab = self.tabs.iter_mut().find(|tab| tab.id == id)?;
        Some(&mut tab.content)
    }

    /// Adds a tab at the end. It is selected only if it is the only one.
    pub fn add(&mut self, content: C) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            custom_title: None,
            highlights_enabled: true,
            always_show: false,
            content,
        });
        self.selected.get_or_insert(id);
        id
    }

    /// Opens a tab.
    pub fn select(&mut self, id: TabId) {
        if self.selected == Some(id) || self.index_of(id).is_none() {
            return;
        }
        self.history.record_navigation(self.selected, Some(id));
        self.selected = Some(id);
    }

    /// Whether the tab `id` is still there.
    #[must_use]
    pub fn contains(&self, id: TabId) -> bool {
        self.index_of(id).is_some()
    }

    /// Opens the tab at `index`, counted from 0, if there is one.
    pub fn select_index(&mut self, index: usize) {
        if let Some(id) = self.tabs.get(index).map(|tab| tab.id) {
            self.select(id);
        }
    }

    /// Opens the last tab.
    pub fn select_last(&mut self) {
        if let Some(id) = self.tabs.last().map(|tab| tab.id) {
            self.select(id);
        }
    }

    /// Opens the tab `by` places further, going round at the ends.
    fn select_offset(&mut self, by: usize) {
        let Some(at) = self.selected.and_then(|id| self.index_of(id)) else {
            return;
        };
        let id = self.tabs[(at + by) % self.tabs.len()].id;
        self.select(id);
    }

    /// Puts the tabs in the order of their keys, keeping the order of equal ones. The open tab
    /// stays open.
    pub fn sort_by_key<K: Ord>(&mut self, key: impl Fn(&Tab<C>) -> K) {
        self.tabs.sort_by_cached_key(key);
    }

    /// Opens the next tab.
    pub fn select_next(&mut self) {
        self.select_offset(1);
    }

    /// Opens the previous tab.
    pub fn select_previous(&mut self) {
        self.select_offset(self.tabs.len().saturating_sub(1));
    }

    /// The tabs that going back would open, the latest first. A tab can be there twice.
    #[must_use]
    pub fn visited(&self) -> Vec<TabId> {
        self.history.back_stack_most_recent_first()
    }

    /// Goes back to the tab that was open before.
    pub fn go_back(&mut self) {
        if let Some(id) = self.history.go_back() {
            self.selected = Some(id);
        }
    }

    /// Undoes [`Self::go_back`].
    pub fn go_forward(&mut self) {
        if let Some(id) = self.history.go_forward() {
            self.selected = Some(id);
        }
    }

    /// Closes a tab. If it was open, the next one opens, or the previous one at the end.
    pub fn close(&mut self, id: TabId) {
        let Some(at) = self.index_of(id) else {
            return;
        };
        self.tabs.remove(at);
        self.history.remove_page(&id);
        if self.selected == Some(id) {
            let neighbour = self.tabs.get(at).or_else(|| self.tabs.last());
            self.selected = neighbour.map(|tab| tab.id);
        }
    }

    /// Moves a tab to `index`, or to the end if that is past it.
    pub fn move_tab(&mut self, id: TabId, index: usize) {
        if let Some(at) = self.index_of(id) {
            let tab = self.tabs.remove(at);
            self.tabs.insert(index.min(self.tabs.len()), tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_selects_a_neighbour() {
        let mut book = Notebook::default();
        let [a, b, c] = ["a", "b", "c"].map(|name| book.add(name));
        assert_eq!(book.selected(), Some(a));
        book.select(b);
        book.close(b);
        assert_eq!(book.selected(), Some(c));
        book.close(c);
        assert_eq!(book.selected(), Some(a));
        book.close(a);
        assert_eq!(book.selected(), None);
    }

    #[test]
    fn selecting_by_place_ignores_places_past_the_end() {
        let mut book = Notebook::default();
        let [a, b, c] = [1, 2, 3].map(|content| book.add(content));
        book.select_index(1);
        assert_eq!(book.selected(), Some(b));
        book.select_index(3);
        assert_eq!(book.selected(), Some(b));
        book.select_last();
        assert_eq!(book.selected(), Some(c));
        book.close(a);
        assert!(!book.contains(a));
        assert!(book.contains(c));
    }

    #[test]
    fn sorting_keeps_the_open_tab() {
        let mut book = Notebook::default();
        let [b, c, a] = ["b", "C", "a"].map(|name| book.add(name));
        book.select(c);
        book.sort_by_key(|tab| tab.content.to_lowercase());
        let order: Vec<_> = book.tabs().iter().map(|tab| tab.id).collect();
        assert_eq!(order, [a, b, c]);
        assert_eq!(book.selected(), Some(c));
    }

    #[test]
    fn next_wraps_and_back_returns() {
        let mut book = Notebook::default();
        let [a, b] = [1, 2].map(|content| book.add(content));
        book.select_next();
        assert_eq!(book.selected(), Some(b));
        book.select_next();
        assert_eq!(book.selected(), Some(a));
        book.go_back();
        assert_eq!(book.selected(), Some(b));
    }
}
