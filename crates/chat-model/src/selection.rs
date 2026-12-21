// SPDX-License-Identifier: MIT
//! Text selection over a message list (port of `messages/Selection.hpp`).

/// A position: message index plus character index. Orders by message, then character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SelectionItem {
    /// Index of the message.
    pub message_index: usize,
    /// Index of the character in that message.
    pub char_index: usize,
}

impl SelectionItem {
    /// Creates an item.
    pub const fn new(message_index: usize, char_index: usize) -> Self {
        Self {
            message_index,
            char_index,
        }
    }

    fn shifted(mut self, offset: usize) -> Self {
        if offset > self.message_index {
            self.message_index = 0;
            self.char_index = 0;
        } else {
            self.message_index -= offset;
        }
        self
    }
}

/// A selection with its anchor (`start`/`end`) and normalised bounds (`min`/`max`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Selection {
    /// Where the drag started.
    pub start: SelectionItem,
    /// Where the drag currently is.
    pub end: SelectionItem,
    /// The smaller of start/end.
    pub selection_min: SelectionItem,
    /// The larger of start/end.
    pub selection_max: SelectionItem,
}

impl PartialEq for Selection {
    /// Like C++, only `start` and `end` are compared.
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start && self.end == other.end
    }
}

impl Eq for Selection {}

impl Selection {
    /// Creates a selection from a start and end.
    pub fn new(start: SelectionItem, end: SelectionItem) -> Self {
        let (selection_min, selection_max) = if start > end {
            (end, start)
        } else {
            (start, end)
        };
        Self {
            start,
            end,
            selection_min,
            selection_max,
        }
    }

    /// Union of both selections' bounds.
    pub fn union(&self, other: &Self) -> Self {
        Self::new(
            self.selection_min.min(other.selection_min),
            self.selection_max.max(other.selection_max),
        )
    }

    /// True if start equals end.
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// True if the selection lies within one message.
    pub fn is_single_message(&self) -> bool {
        self.selection_min.message_index == self.selection_max.message_index
    }

    /// Shifts all message indices back by `offset`, clamping at the first message.
    pub fn shift_message_index(&mut self, offset: usize) {
        self.selection_min = self.selection_min.shifted(offset);
        self.selection_max = self.selection_max.shifted(offset);
        self.start = self.start.shifted(offset);
        self.end = self.end.shifted(offset);
    }
}
