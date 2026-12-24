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
    let Rect {
        x,
        y,
        width,
        height,
    } = window.geometry;
    // -1 is unknown
    (x != -1 && y != -1 && width > 0 && height > 0).then_some(Placement {
        state: window.state,
        geometry: window.geometry,
    })
}

/// The bounds and display to open the main window with. A saved place that is on no display
/// keeps its size and is centered.
pub(super) fn opening(saved: Option<Placement>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(Placement { state, geometry }) = saved else {
        let bounds = Bounds::centered(None, size(px(500.0), px(700.0)), cx);
        return (WindowBounds::Windowed(bounds), None);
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
    if display.is_none() {
        bounds = Bounds::centered(None, bounds.size, cx);
    }
    let bounds = match state {
        WindowState::Maximized => WindowBounds::Maximized(bounds),
        // GPUI can't open a window minimized
        WindowState::Normal | WindowState::Minimized => WindowBounds::Windowed(bounds),
    };
    (bounds, display)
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
        // replacing the task cancels the wait before
        self.placement_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // fails only once the window is gone
            let _ = this.update(cx, |this: &mut Self, _| this.save_layout());
        }));
    }

    /// Writes the tabs and the window's place, unless this run must not save.
    pub(super) fn save_layout(&self) {
        if let Some(file) = &self.settings_file {
            tabs::save(file, &self.tabs, self.placement);
        }
    }
}
