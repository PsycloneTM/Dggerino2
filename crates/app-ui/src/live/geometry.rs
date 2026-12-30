// SPDX-License-Identifier: MIT
//! Where the main window is: restored from `window-layout.json` at start, and saved there a
//! while after it was moved or resized, and when the application quits
//! (`WindowManager::save`, `queueSave`). The selected tab is saved along with it.

use std::time::Duration;

use app_core::window_layout::{Rect, WindowLayout, WindowState, WindowType};
use gpui::{
    App, Bounds, Context, DisplayId, Pixels, Point, Size, Window, WindowBounds, point, px, size,
};

use super::{ChatWindow, popup::PopupKind, tabs};
use crate::appearance::Saved;

/// How long the window has to stay put before it is saved, as in C++.
const SAVE_DELAY: Duration = Duration::from_secs(10);

/// Where a window is and how it is shown.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placement {
    pub(super) state: WindowState,
    pub(super) geometry: Rect,
}

/// The saved place of the main window, if there is one.
pub(super) fn saved(saved: Option<&Saved>) -> Option<Placement> {
    let file = saved?.settings.file().with_file_name(tabs::LAYOUT_FILE);
    // `tabs::load` reports a file that can't be read
    let window = WindowLayout::load(&file)
        .ok()?
        .windows
        .into_iter()
        .find(|window| window.kind == WindowType::Main)?;
    placement_of(window.state, window.geometry)
}

/// The saved state and place of a window, unless the place is unknown.
pub(super) fn placement_of(state: WindowState, geometry: Rect) -> Option<Placement> {
    let Rect {
        x,
        y,
        width,
        height,
    } = geometry;
    // -1 is unknown
    (x != -1 && y != -1 && width > 0 && height > 0).then_some(Placement { state, geometry })
}

/// The bounds and display to open the main window with, plus the saved placement if it was
/// out of bounds (on no connected display). A saved place that is on no display keeps its size
/// and is centered, and the caller can ask the user whether to keep it or reset to the saved
/// position (`WindowManager.cpp` shows the same question).
pub(super) fn opening(
    saved: Option<Placement>,
    scale: f32,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>, Option<Placement>) {
    let Some(Placement { state, geometry }) = saved else {
        // Window.cpp sizes a new main window to 600 by 500, scaled before rounding.
        let bounds = Bounds::centered(
            None,
            size(px((600.0 * scale).trunc()), px((500.0 * scale).trunc())),
            cx,
        );
        return (WindowBounds::Windowed(bounds), None, None);
    };
    #[allow(clippy::cast_precision_loss)]
    let pixels = |value: i64| px(value as f32);
    let mut bounds = Bounds {
        origin: point(pixels(geometry.x), pixels(geometry.y)),
        size: size(pixels(geometry.width), pixels(geometry.height)),
    };
    let center = bounds.center();
    // The primary display first: on macOS positions are relative to a display, and the file
    // does not say which.
    let displays: Vec<_> = cx
        .primary_display()
        .into_iter()
        .chain(cx.displays())
        .collect();
    // A window partly off screen stays where it was, as in C++, which only counts one that
    // touches no screen as out of bounds.
    let display = displays
        .iter()
        .find(|display| display.bounds().contains(&center))
        .or_else(|| {
            displays
                .iter()
                .find(|display| display.bounds().intersects(&bounds))
        })
        .map(|display| display.id());
    // As in C++, i3 is left to place the window itself.
    let out_of_bounds = display.is_none() && std::env::var_os("I3SOCK").is_none();
    if out_of_bounds {
        bounds = Bounds::centered(None, bounds.size, cx);
    }
    let bounds = match state {
        WindowState::Maximized => WindowBounds::Maximized(bounds),
        // GPUI can't open a window minimized
        WindowState::Normal | WindowState::Minimized => WindowBounds::Windowed(bounds),
    };
    let saved_if_out_of_bounds = out_of_bounds.then_some(Placement { state, geometry });
    (bounds, display, saved_if_out_of_bounds)
}

/// The display that `bounds` are on. GPUI takes the display of the active window if it isn't told,
/// and gives a window that isn't on that one another place and size.
pub(super) fn display_of(bounds: Bounds<Pixels>, cx: &App) -> Option<DisplayId> {
    let displays = cx.displays();
    let on = |test: &dyn Fn(Bounds<Pixels>) -> bool| {
        let found = displays.iter().find(|display| test(display.bounds()));
        found.map(|display| display.id())
    };
    on(&|display| display.contains(&bounds.center()))
        .or_else(|| on(&|display| display.intersects(&bounds)))
}

/// Where the pointer is on the screen (`QCursor::pos`), from the window in use. Not to be called
/// while that window handles an event.
pub(super) fn pointer(cx: &mut App) -> Option<Point<Pixels>> {
    let active = cx.active_window()?;
    let at = |_, window: &mut Window, _: &mut App| window.bounds().origin + window.mouse_position();
    active.update(cx, at).ok()
}

/// The part of a display that windows can use, of the one that `point` is on or else of the
/// primary one (`QScreen::availableGeometry`).
fn area_at(point: Option<Point<Pixels>>, cx: &App) -> Option<Bounds<Pixels>> {
    let displays = cx.displays();
    let under = |point| displays.iter().find(|on| on.bounds().contains(&point));
    let display = point.and_then(under).cloned();
    let display = display.or_else(|| cx.primary_display())?;
    Some(display.visible_bounds())
}

/// The top of what windows can use of the display that `bounds` are on.
pub(super) fn top_of_display(bounds: Bounds<Pixels>, cx: &App) -> Pixels {
    area_at(Some(bounds.center()), cx).map_or(px(0.0), |area| area.top())
}

/// `bounds` moved into the display that `point` is on, by the rules of `applyBounds` in
/// `util/WidgetHelpers.cpp`. `pointer` is where the pointer is.
pub(super) fn moved_into_display(
    bounds: Bounds<Pixels>,
    point: Option<Point<Pixels>>,
    pointer: Option<Point<Pixels>>,
    cx: &App,
) -> Bounds<Pixels> {
    area_at(point, cx).map_or(bounds, |area| moved_into(bounds, area, pointer))
}

fn moved_into(
    mut bounds: Bounds<Pixels>,
    area: Bounds<Pixels>,
    pointer: Option<Point<Pixels>>,
) -> Bounds<Pixels> {
    // `QRect::right` and `bottom` are the last pixel inside
    let (right, bottom) = (area.right() - px(1.0), area.bottom() - px(1.0));
    let size = bounds.size;
    bounds.origin.x = bounds.origin.x.max(area.left());
    bounds.origin.y = bounds.origin.y.max(area.top());
    let past_right = bounds.right() > right;
    let past_bottom = bounds.bottom() > bottom;
    if past_right {
        bounds.origin.x = right - size.width;
    }
    if past_bottom {
        bounds.origin.y = bottom - size.height;
    }
    // in the corner it would be under the pointer, so it goes above it
    if let Some(pointer) = pointer.filter(|_| past_right && past_bottom) {
        bounds.origin.y = pointer.y - size.height - px(16.0);
    }
    bounds
}

/// A window of `size` in the middle of the display that the pointer is on, where Qt opens one
/// without a parent.
pub(super) fn centered_at_pointer(size: Size<Pixels>, cx: &mut App) -> Bounds<Pixels> {
    let pointer = pointer(cx);
    area_at(pointer, cx).map_or_else(
        || Bounds::centered(None, size, cx),
        |area| Bounds::centered_at(area.center(), size),
    )
}

/// The saved place as the bounds to open the window with, for the answer that keeps it.
/// `WindowManager.cpp` applies the saved geometry unless the out-of-bounds question is
/// answered with Yes.
pub(super) fn kept_bounds(saved: Placement) -> WindowBounds {
    #[allow(clippy::cast_precision_loss)]
    let pixels = |value: i64| px(value as f32);
    let bounds = Bounds {
        origin: point(pixels(saved.geometry.x), pixels(saved.geometry.y)),
        size: size(pixels(saved.geometry.width), pixels(saved.geometry.height)),
    };
    match saved.state {
        WindowState::Maximized => WindowBounds::Maximized(bounds),
        // GPUI can't open a window minimized
        WindowState::Normal | WindowState::Minimized => WindowBounds::Windowed(bounds),
    }
}

/// Where `window` is. A maximized or full screen one gives the bounds it goes back to.
fn current(window: &Window) -> Placement {
    let (state, bounds) = match window.window_bounds() {
        WindowBounds::Maximized(bounds) => (WindowState::Maximized, bounds),
        WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => {
            (WindowState::Normal, bounds)
        }
    };
    #[allow(clippy::cast_possible_truncation)]
    let whole = |value: Pixels| f32::from(value).round() as i64;
    Placement {
        state,
        geometry: Rect {
            x: whole(bounds.origin.x),
            y: whole(bounds.origin.y),
            width: whole(bounds.size.width),
            height: whole(bounds.size.height),
        },
    }
}

impl ChatWindow {
    /// Notes where the window now is, and saves that once it stays there.
    pub(super) fn placement_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.placement = Some(current(window));
        if self.current == super::surfaces::MAIN {
            self.main_bounds = Some(window.bounds());
        }
        self.save_layout_later(cx);
    }

    /// Notes where the emote menu is, and saves that later (`EmotePopup::saveBounds`).
    pub(super) fn emote_popup_moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !crate::owned::is_shown(window) {
            return;
        }
        let place = current(window).geometry;
        if self.emote_place != Some(place) {
            self.emote_place = Some(place);
            self.save_layout_later(cx);
        }
    }

    /// Where the emote menu was last, moved onto a display if it is on none. One that was never
    /// moved starts in the corner of the screen (`EmotePopup::EmotePopup`).
    pub(super) fn emote_popup_bounds(&self, new: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
        let place = self.emote_place.or_else(|| {
            let file = self.settings_file.as_ref()?;
            let layout = WindowLayout::load(&file.with_file_name(tabs::LAYOUT_FILE)).ok()?;
            Some(layout.emote_popup)
        });
        let place = place.and_then(|place| placement_of(WindowState::Normal, place));
        let bounds = place.map_or_else(
            || Bounds::new(Point::default(), new),
            |place| kept_bounds(place).get_bounds(),
        );
        moved_into_display(bounds, Some(bounds.origin), None, cx)
    }

    /// The bounds and the system's handle of the window `id`, which can be a popup.
    pub(super) fn window_of(
        &self,
        id: u64,
        cx: &mut App,
    ) -> (Option<Bounds<Pixels>>, Option<isize>) {
        let popup = self.popups.iter().find_map(|(kind, handle)| {
            let handle = handle.filter(|_| *kind == PopupKind::Window(id))?;
            // fails if it was closed
            handle
                .update(cx, |_, window, _| {
                    (Some(window.bounds()), crate::owned::owner_handle(window))
                })
                .ok()
        });
        popup.unwrap_or((self.main_bounds, self.native_window))
    }

    fn save_layout_later(&mut self, cx: &mut Context<Self>) {
        // replacing the task cancels the wait before
        self.placement_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // fails only once the window is gone
            let _ = this.update(cx, |this: &mut Self, _| this.save_layout());
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_new_window_matches_cpp_and_a_saved_window_keeps_its_size(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            for scale in [1.0, 1.25] {
                let (bounds, _, _) = opening(None, scale, cx);
                assert_eq!(
                    bounds.get_bounds().size,
                    size(px(600.0 * scale), px(500.0 * scale))
                );
                let saved = Placement {
                    state: WindowState::Normal,
                    geometry: Rect {
                        x: 10,
                        y: 10,
                        width: 420,
                        height: 680,
                    },
                };
                let (bounds, _, _) = opening(Some(saved), scale, cx);
                assert_eq!(bounds.get_bounds().size, size(px(420.0), px(680.0)));
            }
        });
    }

    /// `applyBounds`
    #[test]
    fn a_window_past_an_edge_is_moved_into_the_display() {
        let area = Bounds::new(point(px(100.0), px(50.0)), size(px(1000.0), px(800.0)));
        let moved = |x: f32, y: f32| {
            let bounds = Bounds::new(point(px(x), px(y)), size(px(300.0), px(200.0)));
            let origin = moved_into(bounds, area, Some(point(px(1090.0), px(840.0)))).origin;
            (f32::from(origin.x), f32::from(origin.y))
        };
        assert_eq!(moved(400.0, 300.0), (400.0, 300.0));
        assert_eq!(moved(0.0, 0.0), (100.0, 50.0));
        assert_eq!(moved(1000.0, 300.0), (799.0, 300.0));
        assert_eq!(moved(400.0, 800.0), (400.0, 649.0));
        // in the corner it goes above the pointer
        assert_eq!(moved(1000.0, 800.0), (799.0, 624.0));
    }
}
