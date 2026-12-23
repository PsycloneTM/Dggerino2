// SPDX-License-Identifier: MIT
//! The splits that were closed, so that the last one can be brought back.
//!
//! Ported from `src/widgets/splits/ClosedSplits.*`. A tab is named by its [`TabId`], which is
//! never reused, so there is nothing to invalidate when a tab goes: it is just not found.

use crate::notebook::TabId;
use crate::window_layout::SplitDescriptor;

/// A closed split and the tab it was in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedSplit {
    /// What it showed.
    pub split: SplitDescriptor,
    /// Where it was.
    pub tab: TabId,
}

/// Closed splits, the latest last.
#[derive(Debug, Default)]
pub struct ClosedSplits(Vec<ClosedSplit>);

impl ClosedSplits {
    /// Remembers `split`, closed in `tab`. As in C++, only its channel and filters are kept.
    pub fn push(&mut self, split: &SplitDescriptor, tab: TabId) {
        let split = SplitDescriptor {
            kind: split.kind.clone(),
            channel: split.channel.clone(),
            filters: split.filters.clone(),
            ..SplitDescriptor::default()
        };
        self.0.push(ClosedSplit { split, tab });
    }

    /// Takes the split closed last.
    pub fn pop(&mut self) -> Option<ClosedSplit> {
        self.0.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notebook::Notebook;

    #[test]
    fn the_latest_comes_back_first_without_its_other_options() {
        let mut book = Notebook::default();
        let tab = book.add(());
        let mut closed = ClosedSplits::default();
        for channel in ["a", "b"] {
            let split = SplitDescriptor {
                channel: channel.to_owned(),
                moderation_mode: true,
                ..SplitDescriptor::default()
            };
            closed.push(&split, tab);
        }
        let last = closed.pop().map(|closed| closed.split);
        assert_eq!(
            last.map(|split| (split.channel, split.moderation_mode)),
            Some(("b".to_owned(), false))
        );
        assert!(closed.pop().is_some());
        assert_eq!(closed.pop(), None);
    }
}
