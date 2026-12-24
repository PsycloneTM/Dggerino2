// SPDX-License-Identifier: MIT
//! Dragging the dividers between splits (`SplitContainer::ResizeHandle`). As in C++, they are
//! there while Ctrl (Cmd on macOS) alone is held, and a right or double click evens them out.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use app_core::notebook::TabId;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, Div, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div, px,
};

use super::ChatWindow;

/// Where each cell of a split row or column was last drawn, by its path from the root.
pub(super) type Cells = Rc<RefCell<HashMap<Vec<usize>, Bounds<Pixels>>>>;

/// The divider being dragged.
pub(super) struct Drag {
    tab: TabId,
    /// The row or column it is in.
    path: Vec<usize>,
    /// The cell after it.
    at: usize,
    vertical: bool,
    /// Where the cell before it starts, along the row or column.
    start: Pixels,
    /// Where the cell after it ends.
    end: Pixels,
}

/// Whether `modifiers` show the dividers' handles (`SHOW_RESIZE_HANDLES_MODIFIERS`).
pub(super) fn shows_handles(modifiers: Modifiers, cx: &App) -> bool {
    modifiers.secondary(cx) && modifiers.number_of_modifiers() == 1
}

/// Whether `modifiers` show the buttons that add a split beside another
/// (`SHOW_ADD_SPLIT_REGIONS`: Ctrl+Alt, Cmd+Option on macOS).
pub(super) fn shows_add_buttons(modifiers: Modifiers, cx: &App) -> bool {
    modifiers.secondary(cx) && modifiers.alt && modifiers.number_of_modifiers() == 2
}

fn along(point: Point<Pixels>, vertical: bool) -> Pixels {
    if vertical { point.y } else { point.x }
}

fn cursor(vertical: bool) -> CursorStyle {
    if vertical {
        CursorStyle::ResizeRow
    } else {
        CursorStyle::ResizeColumn
    }
}

impl ChatWindow {
    /// Notes where the cell at `path` is drawn, for a drag to measure against.
    pub(super) fn measure_cell(&self, path: Vec<usize>) -> impl IntoElement + use<> {
        let cells = self.cells.clone();
        canvas(
            move |bounds, _, _| {
                cells.borrow_mut().insert(path, bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Half of the handle of the divider before cell `at` of the row or column at `path`: the
    /// half in the cell before it if `trailing`, else the half in the cell after it.
    pub(super) fn resize_handle(
        &self,
        path: &[usize],
        at: usize,
        vertical: bool,
        trailing: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let down = path.to_vec();
        let right = path.to_vec();
        let line = div()
            .absolute()
            .bg(self.color("splits.resizeHandle"))
            .map(|line| match (vertical, trailing) {
                (true, true) => line.bottom_0().left_0().w_full().h(px(1.0)),
                (true, false) => line.top_0().left_0().w_full().h(px(1.0)),
                (false, true) => line.right_0().top_0().h_full().w(px(1.0)),
                (false, false) => line.left_0().top_0().h_full().w(px(1.0)),
            });
        div()
            .absolute()
            .map(|handle| match (vertical, trailing) {
                (true, true) => handle.bottom_0().left_0().w_full().h(px(4.0)),
                (true, false) => handle.top_0().left_0().w_full().h(px(4.0)),
                (false, true) => handle.right_0().top_0().h_full().w(px(4.0)),
                (false, false) => handle.left_0().top_0().h_full().w(px(4.0)),
            })
            .bg(self.color("splits.resizeHandleBackground"))
            // nothing under the handle is hovered or clicked
            .occlude()
            .when(vertical, |handle| handle.cursor_row_resize())
            .when(!vertical, |handle| handle.cursor_col_resize())
            .child(line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.reset_sizes(&down, cx);
                    } else {
                        this.start_resize(&down, at, vertical, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.reset_sizes(&right, cx);
                }),
            )
    }

    fn start_resize(&mut self, path: &[usize], at: usize, vertical: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let cells = self.cells.borrow();
        let cell = |index: usize| {
            let mut wanted = path.to_vec();
            wanted.push(index);
            cells.get(&wanted).copied()
        };
        let (Some(before), Some(after)) = (at.checked_sub(1).and_then(&cell), cell(at)) else {
            return;
        };
        let end = Point {
            x: after.right(),
            y: after.bottom(),
        };
        let drag = Drag {
            tab,
            path: path.to_vec(),
            at,
            vertical,
            start: along(before.origin, vertical),
            end: along(end, vertical),
        };
        drop(cells);
        self.resizing = Some(drag);
        cx.notify();
    }

    /// Moves the dragged divider to the pointer, between the far edges of its two cells.
    fn drag_divider(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.resizing else {
            return;
        };
        let length = drag.end - drag.start;
        if length <= px(0.0) {
            return;
        }
        let fraction = f64::from((along(position, drag.vertical) - drag.start) / length);
        if let Some(root) = self
            .tabs
            .content_mut(drag.tab)
            .and_then(|tab| tab.root.as_mut())
        {
            root.move_divider(&drag.path, drag.at, fraction);
            cx.notify();
        }
    }

    /// Ends a drag, saving the sizes.
    pub(super) fn finish_resize(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            self.change_tabs(cx, |_| {});
        }
    }

    /// Gives every cell of the row or column at `path` the same room (`resetFlex`).
    fn reset_sizes(&mut self, path: &[usize], cx: &mut Context<Self>) {
        self.change_tabs(cx, |tabs| {
            let root = tabs
                .selected()
                .and_then(|id| tabs.content_mut(id))
                .and_then(|tab| tab.root.as_mut());
            if let Some(root) = root {
                root.reset_sizes(path);
            }
        });
    }

    /// Follows the pointer anywhere in the window while a divider is dragged.
    pub(super) fn resize_tracker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let style = cursor(self.resizing.as_ref()?.vertical);
        let window_view = cx.entity();
        let tracker = canvas(
            |_, _, _| {},
            move |_, (), window: &mut Window, _| {
                window.set_window_cursor_style(style);
                let moved = window_view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    moved.update(cx, |this, cx| {
                        // the release can be missed outside the window
                        if event.pressed_button == Some(MouseButton::Left) {
                            this.drag_divider(event.position, cx);
                        } else {
                            this.finish_resize(cx);
                        }
                    });
                });
                let released = window_view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        released.update(cx, |this, cx| this.finish_resize(cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();
        Some(tracker.into_any_element())
    }
}
