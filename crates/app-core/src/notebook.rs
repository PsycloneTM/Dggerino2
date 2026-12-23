// SPDX-License-Identifier: MIT
//! The tabs of one window: which is open, their order, closing and going back.
//!
//! Ported from the page handling of `src/widgets/Notebook.*`, without the widgets.

use chat_util::tab_history::TabHistory;

/// Closed tabs that can be brought back.
const MAX_CLOSED: usize = 16;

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
    /// Closed tabs and where they were, the latest last.
    closed: Vec<(usize, Tab<C>)>,
}

impl<C> Default for Notebook<C> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            selected: None,
            next_id: 0,
            history: TabHistory::new(),
            closed: Vec::new(),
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

    /// Opens the tab `by` places further, going round at the ends.
    fn select_offset(&mut self, by: usize) {
        let Some(at) = self.selected.and_then(|id| self.index_of(id)) else {
            return;
        };
        let id = self.tabs[(at + by) % self.tabs.len()].id;
        self.select(id);
    }

    /// Opens the next tab.
    pub fn select_next(&mut self) {
        self.select_offset(1);
    }

    /// Opens the previous tab.
    pub fn select_previous(&mut self) {
        self.select_offset(self.tabs.len().saturating_sub(1));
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
        let tab = self.tabs.remove(at);
        self.history.remove_page(&id);
        if self.selected == Some(id) {
            let neighbour = self.tabs.get(at).or_else(|| self.tabs.last());
            self.selected = neighbour.map(|tab| tab.id);
        }
        if self.closed.len() == MAX_CLOSED {
            self.closed.remove(0);
        }
        self.closed.push((at, tab));
    }

    /// Whether a closed tab can be brought back.
    #[must_use]
    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Brings the tab closed last back to its place, and opens it.
    pub fn reopen(&mut self) -> Option<TabId> {
        let (at, tab) = self.closed.pop()?;
        let id = tab.id;
        self.tabs.insert(at.min(self.tabs.len()), tab);
        if self.selected.is_none() {
            self.selected = Some(id);
        } else {
            self.select(id);
        }
        Some(id)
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
    fn closing_selects_a_neighbour_and_reopen_restores() {
        let mut book = Notebook::default();
        let [a, b, c] = ["a", "b", "c"].map(|name| book.add(name));
        assert_eq!(book.selected(), Some(a));
        book.select(b);
        book.close(b);
        assert_eq!(book.selected(), Some(c));
        book.close(c);
        assert_eq!(book.selected(), Some(a));
        assert_eq!(book.reopen(), Some(c));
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
