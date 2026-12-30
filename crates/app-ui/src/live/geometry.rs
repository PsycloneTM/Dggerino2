// SPDX-License-Identifier: MIT
//! Where the main window is: restored from `window-layout.json` at start, and saved there a
//! while after it was moved or resized, and when the application quits
//! (`WindowManager::save`, `queueSave`). The selected tab is saved along with it.

use std::time::Duration;

use app_core::window_layout::{Rect, WindowLayout, WindowState, WindowType};
use gpui::{App, Bounds, Context, DisplayId, Pixels, Window, WindowBounds, point, px, size};

use super::{ChatWindow, tabs};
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

    /// Where the emote menu was last, unless that is on no display.
    pub(super) fn emote_popup_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let place = self.emote_place.or_else(|| {
            let file = self.settings_file.as_ref()?;
            let layout = WindowLayout::load(&file.with_file_name(tabs::LAYOUT_FILE)).ok()?;
            Some(layout.emote_popup)
        })?;
        let state = WindowState::Normal;
        let bounds = kept_bounds(placement_of(state, place)?).get_bounds();
        let shown =
            |display: &std::rc::Rc<dyn gpui::PlatformDisplay>| display.bounds().intersects(&bounds);
        cx.displays().iter().any(shown).then_some(bounds)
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
}
