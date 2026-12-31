// SPDX-License-Identifier: MIT
//! The parts of a chat window around its messages: the title bar, the tabs, and the header and
//! input box of each split.
//!
//! A moving emote redraws the window many times a second, while these parts stay as they are. So
//! each is a view of its own, which GPUI draws again from what it kept of the last frame. That
//! is only done while nothing but the messages has changed. Any change to the [`ChatWindow`] or
//! to an input box ([`ChatWindow::parts_changed`]) builds them anew, in the size they then need.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, EntityId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Size, StyleRefinement, WeakEntity,
};

use super::*;

/// How long parts are kept without being built again, should a change go unnoticed.
const KEPT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    TitleBar,
    Tabs,
    /// The header of the split with this view.
    Header {
        view: EntityId,
        selected: bool,
        filtered: bool,
        /// It has the `+`.
        plus: bool,
    },
    /// The input box of the split with this view.
    Input(EntityId),
}

/// Which window a part is in, which kind it is, and of which split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key(u64, u8, Option<EntityId>);

impl Part {
    fn key(self, surface: u64) -> Key {
        match self {
            Self::TitleBar => Key(surface, 0, None),
            Self::Tabs => Key(surface, 1, None),
            Self::Header { view, .. } => Key(surface, 2, Some(view)),
            Self::Input(view) => Key(surface, 3, Some(view)),
        }
    }
}

/// What the parts of a window were last built for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Built {
    revision: u64,
    viewport: Size<Pixels>,
    scale: f32,
    at: Instant,
}

/// A part, drawn by the [`ChatWindow`].
pub(super) struct PartView {
    chat: WeakEntity<ChatWindow>,
    surface: u64,
    part: Part,
    /// The part lies in a row, so its width is its own and its height that of the row.
    in_row: bool,
    size: Rc<Cell<Option<Size<Pixels>>>>,
}

impl Render for PartView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (surface, part) = (self.surface, self.part);
        let drawn = self.chat.update(cx, |chat, cx| {
            chat.in_window(surface, |chat| chat.draw_part(part, window, cx))
        });
        // The root of a kept view is not stretched, so this frame does it.
        div()
            .flex()
            .flex_none()
            .map(|frame| {
                if self.in_row {
                    frame.h_full()
                } else {
                    frame.flex_col().w_full()
                }
            })
            .children(drawn.ok().flatten().flatten())
    }
}

/// An element that notes how large it is.
struct Measured {
    content: AnyElement,
    size: Rc<Cell<Option<Size<Pixels>>>>,
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.content.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.size.set(Some(bounds.size));
        self.content.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.paint(window, cx);
    }
}

impl ChatWindow {
    /// How many of the headers that were built have the `+`.
    #[cfg(test)]
    pub(super) fn headers_with_plus(&self, cx: &App) -> usize {
        let parts = self.parts.borrow();
        let parts = parts.values().map(|view| view.read(cx).part);
        parts
            .filter(|part| matches!(part, Part::Header { plus: true, .. }))
            .count()
    }

    /// The parts have to be built again.
    pub(super) fn parts_changed(&mut self) {
        self.revision += 1;
    }

    /// Decides, before the current window is drawn, whether its parts can be kept. Returns that.
    pub(super) fn keep_parts(&mut self, window: &Window) -> bool {
        let (revision, viewport) = (self.revision, window.viewport_size());
        let scale = window.scale_factor();
        self.parts_kept = self.built.get(&self.current).is_some_and(|built| {
            built.revision == revision
                && built.viewport == viewport
                && built.scale.to_bits() == scale.to_bits()
                && built.at.elapsed() < KEPT
        });
        if !self.parts_kept {
            let built = Built {
                revision,
                viewport,
                scale,
                at: Instant::now(),
            };
            self.built.insert(self.current, built);
            // those of splits and windows that are gone
            let views: Vec<_> = self.chat_views().iter().map(Entity::entity_id).collect();
            let windows: Vec<_> = std::iter::once(self.current)
                .chain(self.parked.iter().map(|surface| surface.id))
                .collect();
            self.built.retain(|id, _| windows.contains(id));
            self.parts.borrow_mut().retain(|key, _| {
                windows.contains(&key.0) && key.2.is_none_or(|view| views.contains(&view))
            });
        }
        self.parts_kept
    }

    /// A part of the current window: as it was drawn last if it can be kept, else a new one.
    pub(super) fn part(&self, part: Part, cx: &mut Context<Self>) -> AnyElement {
        let in_row = part == Part::Tabs && self.appearance.tabs.position.is_side();
        let surface = self.current;
        let view = self
            .parts
            .borrow_mut()
            .entry(part.key(surface))
            .or_insert_with(|| {
                let chat = cx.weak_entity();
                cx.new(|_| PartView {
                    chat,
                    surface,
                    part,
                    in_row,
                    size: Rc::default(),
                })
            })
            .clone();
        let (same, size) = view.update(cx, |view, _| {
            let same = view.part == part && view.in_row == in_row;
            view.part = part;
            view.in_row = in_row;
            (same, view.size.clone())
        });
        // the tooltip of the stream lies outside its header, and changes on its own
        let hovered =
            matches!(part, Part::Header { view, .. } if self.header_hovered == Some(view));
        match size.get() {
            Some(room) if self.parts_kept && same && !hovered => {
                let style = StyleRefinement::default().flex_none();
                view.cached(if in_row {
                    style.w(room.width).h_full()
                } else {
                    style.w_full().h(room.height)
                })
                .into_any_element()
            }
            _ => Measured {
                content: view.into_any_element(),
                size,
            }
            .into_any_element(),
        }
    }

    fn draw_part(&self, part: Part, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match part {
            Part::TitleBar => self.title_bar(window, cx).into_any_element(),
            Part::Tabs => self.tab_strip(window, cx).into_any_element(),
            Part::Header {
                view,
                selected,
                plus,
                ..
            } => {
                let pane = self.shown_pane(view)?;
                self.header(selected, plus, pane, cx).into_any_element()
            }
            Part::Input(view) => {
                let pane = self.shown_pane(view)?;
                self.input_row(pane, cx).into_any_element()
            }
        })
    }

    /// The split of the open tab with this view.
    fn shown_pane(&self, view: EntityId) -> Option<&panes::Pane> {
        let panes = self.panes.get(&self.tabs.selected()?)?;
        let mut panes = panes.iter().flatten();
        panes.find(|pane| pane.view.entity_id() == view)
    }
}
