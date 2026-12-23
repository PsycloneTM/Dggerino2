// SPDX-License-Identifier: MIT
//! The splits of one tab: rows and columns that nest, and the share of room each takes.
//!
//! Ported from `SplitContainer::Node` in `src/widgets/splits/SplitContainer.*`, without the
//! widgets. A split is any `S` that compares equal only to itself.

use crate::window_layout::{LayoutNode, Node, SplitDescriptor};

/// Where a split goes, seen from the one it is put beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Before it, in a row.
    Left,
    /// After it, in a row.
    Right,
    /// Before it, in a column.
    Above,
    /// After it, in a column.
    Below,
}

impl Direction {
    fn vertical(self) -> bool {
        matches!(self, Self::Above | Self::Below)
    }

    fn before(self) -> bool {
        matches!(self, Self::Left | Self::Above)
    }
}

/// The room a split has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Branch<S> {
    flex_h: f64,
    flex_v: f64,
    kind: Kind<S>,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind<S> {
    Split(S),
    Container {
        vertical: bool,
        items: Vec<Branch<S>>,
    },
}

impl<S: PartialEq> Branch<S> {
    fn leaf(split: S) -> Self {
        Self {
            flex_h: 1.0,
            flex_v: 1.0,
            kind: Kind::Split(split),
        }
    }

    fn is_split(&self, wanted: &S) -> bool {
        matches!(&self.kind, Kind::Split(split) if split == wanted)
    }

    /// Turns this node into a row or column of what it was and `split`.
    fn wrap(&mut self, split: S, direction: Direction) {
        let empty = Kind::Container {
            vertical: direction.vertical(),
            items: Vec::new(),
        };
        let old = Self {
            flex_h: 1.0,
            flex_v: 1.0,
            kind: std::mem::replace(&mut self.kind, empty),
        };
        if let Kind::Container { items, .. } = &mut self.kind {
            items.push(old);
            let index = usize::from(!direction.before());
            items.insert(index, Self::leaf(split));
        }
    }

    /// Gives `split` back if `relative` isn't in this node.
    fn insert_beside(&mut self, split: S, relative: &S, direction: Direction) -> Result<(), S> {
        if self.is_split(relative) {
            self.wrap(split, direction);
            return Ok(());
        }
        let Kind::Container { vertical, items } = &mut self.kind else {
            return Err(split);
        };
        if *vertical == direction.vertical()
            && let Some(at) = items.iter().position(|item| item.is_split(relative))
        {
            let at = at + usize::from(!direction.before());
            items.insert(at, Self::leaf(split));
            return Ok(());
        }
        let mut split = split;
        for item in items {
            match item.insert_beside(split, relative, direction) {
                Ok(()) => return Ok(()),
                Err(back) => split = back,
            }
        }
        Err(split)
    }

    fn remove(&mut self, wanted: &S) -> Option<S> {
        let Kind::Container { items, .. } = &mut self.kind else {
            return None;
        };
        let Some(at) = items.iter().position(|item| item.is_split(wanted)) else {
            return items.iter_mut().find_map(|item| item.remove(wanted));
        };
        let Kind::Split(removed) = items.remove(at).kind else {
            return None;
        };
        // A row or column of one is just that one, in this node's room.
        if items.len() == 1
            && let Some(only) = items.pop()
        {
            self.kind = only.kind;
        }
        Some(removed)
    }

    fn collect<'a>(&'a self, out: &mut Vec<&'a S>) {
        match &self.kind {
            Kind::Split(split) => out.push(split),
            Kind::Container { items, .. } => items.iter().for_each(|item| item.collect(out)),
        }
    }

    fn layout<'a>(&'a self, area: Area, out: &mut Vec<(&'a S, Area)>) {
        match &self.kind {
            Kind::Split(split) => out.push((split, area)),
            Kind::Container { vertical, items } => {
                let flex = |item: &Self| {
                    let flex = if *vertical { item.flex_v } else { item.flex_h };
                    if flex.is_finite() && flex > 0.0 {
                        flex
                    } else {
                        1.0
                    }
                };
                let total: f64 = items.iter().map(flex).sum();
                let mut next = area;
                for item in items {
                    let share = flex(item) / total;
                    if *vertical {
                        next.height = area.height * share;
                        item.layout(next, out);
                        next.y += next.height;
                    } else {
                        next.width = area.width * share;
                        item.layout(next, out);
                        next.x += next.width;
                    }
                }
            }
        }
    }

    fn load(node: LayoutNode, open: &mut impl FnMut(SplitDescriptor) -> S) -> Option<Self> {
        let kind = match node.node {
            Node::Split(descriptor) => Kind::Split(open(descriptor)),
            Node::Container { vertical, items } => {
                let items: Vec<_> = items
                    .into_iter()
                    .filter_map(|item| Self::load(item, open))
                    .collect();
                if items.is_empty() {
                    return None;
                }
                Kind::Container { vertical, items }
            }
        };
        Some(Self {
            flex_h: node.flex_h,
            flex_v: node.flex_v,
            kind,
        })
    }

    fn save(&self, describe: &mut impl FnMut(&S) -> SplitDescriptor) -> LayoutNode {
        let node = match &self.kind {
            Kind::Split(split) => Node::Split(describe(split)),
            Kind::Container { vertical, items } => Node::Container {
                vertical: *vertical,
                items: items.iter().map(|item| item.save(describe)).collect(),
            },
        };
        LayoutNode {
            flex_h: self.flex_h,
            flex_v: self.flex_v,
            node,
        }
    }
}

/// The splits of one tab.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitTree<S> {
    root: Option<Branch<S>>,
}

impl<S: PartialEq> Default for SplitTree<S> {
    fn default() -> Self {
        Self { root: None }
    }
}

impl<S: PartialEq> SplitTree<S> {
    /// A saved layout, with `open` making each split.
    pub fn from_layout(
        layout: Option<LayoutNode>,
        mut open: impl FnMut(SplitDescriptor) -> S,
    ) -> Self {
        Self {
            root: layout.and_then(|node| Branch::load(node, &mut open)),
        }
    }

    /// What to save, with `describe` describing each split.
    pub fn to_layout(&self, mut describe: impl FnMut(&S) -> SplitDescriptor) -> Option<LayoutNode> {
        self.root.as_ref().map(|root| root.save(&mut describe))
    }

    /// The splits, left to right and top to bottom as they nest.
    #[must_use]
    pub fn splits(&self) -> Vec<&S> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect(&mut out);
        }
        out
    }

    /// Adds `split` at an edge of the whole tab.
    pub fn insert(&mut self, split: S, direction: Direction) {
        let Some(root) = &mut self.root else {
            self.root = Some(Branch::leaf(split));
            return;
        };
        match &mut root.kind {
            // As in C++, a row or column that already runs that way takes it at its end.
            Kind::Container { vertical, items } if *vertical == direction.vertical() => {
                items.push(Branch::leaf(split));
            }
            _ => root.wrap(split, direction),
        }
    }

    /// Adds `split` beside `relative`. Gives it back if `relative` isn't here.
    ///
    /// # Errors
    ///
    /// `split` itself, when there is no `relative`.
    pub fn insert_beside(&mut self, split: S, relative: &S, direction: Direction) -> Result<(), S> {
        match &mut self.root {
            Some(root) => root.insert_beside(split, relative, direction),
            None => Err(split),
        }
    }

    /// Takes a split out.
    pub fn remove(&mut self, split: &S) -> Option<S> {
        if self.root.as_ref()?.is_split(split) {
            return match self.root.take()?.kind {
                Kind::Split(split) => Some(split),
                Kind::Container { .. } => None,
            };
        }
        self.root.as_mut()?.remove(split)
    }

    /// Where each split goes within `area`.
    #[must_use]
    pub fn layout(&self, area: Area) -> Vec<(&S, Area)> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.layout(area, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };

    #[test]
    fn inserts_nest_and_removals_collapse() {
        let mut tree = SplitTree::default();
        tree.insert(1, Direction::Right);
        tree.insert(2, Direction::Right);
        assert_eq!(tree.insert_beside(3, &2, Direction::Below), Ok(()));
        assert_eq!(tree.splits(), [&1, &2, &3]);
        let areas = tree.layout(AREA);
        assert_eq!(areas[0].1.width, 50.0);
        assert_eq!(areas[2].1.y, 50.0);
        assert_eq!(tree.remove(&2), Some(2));
        assert_eq!(tree.layout(AREA)[1].1.height, 100.0);
    }

    #[test]
    fn unknown_neighbour_gives_the_split_back() {
        let mut tree = SplitTree::default();
        assert_eq!(tree.insert_beside(1, &9, Direction::Left), Err(1));
        tree.insert(1, Direction::Left);
        tree.insert(2, Direction::Left);
        assert_eq!(tree.splits(), [&2, &1]);
        assert_eq!(tree.remove(&9), None);
    }
}
