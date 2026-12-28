// SPDX-License-Identifier: MIT
//! The circle that spreads from where a button was pressed (`Button::fancyPaint` and
//! `Button::onMouseEffectTimeout`).

use std::cell::RefCell;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Bounds, ContentMask, DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, WindowId, canvas, fill, point, px, rgba, size,
};

/// The C++ advances every effect on a timer of this period.
const TICK: Duration = Duration::from_millis(20);

/// The button it is on: its window and its corner.
type Key = (WindowId, Point<Pixels>);

struct Ripple {
    key: Key,
    /// Where it started, from the button's corner.
    at: Point<Pixels>,
    progress: f32,
    /// While the mouse button is down it spreads slowly.
    held: bool,
    updated: Instant,
}

thread_local! {
    static RIPPLES: RefCell<Vec<Ripple>> = const { RefCell::new(Vec::new()) };
}

/// How far along a ripple is after `elapsed` more.
fn advanced(progress: f32, held: bool, elapsed: Duration) -> f32 {
    let step = if held { 0.02 } else { 0.07 };
    progress + step * elapsed.as_secs_f32() / TICK.as_secs_f32()
}

/// Laid over a button, which must be `relative`. `light` is whether the theme is a light one.
pub(super) fn ripple(light: bool) -> impl IntoElement {
    let ink: u32 = if light { 0 } else { 0x00ff_ffff };
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let key = (window.window_handle().window_id(), bounds.origin);
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    // not when a menu lies over the button
                    && hitbox.is_hovered(window)
                {
                    let now = Instant::now();
                    RIPPLES.with_borrow_mut(|ripples| {
                        // one on a button that has since gone is never painted again
                        ripples.retain(|old| now - old.updated < Duration::from_secs(2));
                        ripples.push(Ripple {
                            key,
                            at: event.position - bounds.origin,
                            progress: 0.0,
                            held: true,
                            updated: now,
                        });
                    });
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let now = Instant::now();
                    RIPPLES.with_borrow_mut(|ripples| {
                        for ripple in ripples.iter_mut().filter(|ripple| ripple.key == key) {
                            ripple.progress =
                                advanced(ripple.progress, ripple.held, now - ripple.updated);
                            ripple.held = false;
                            ripple.updated = now;
                        }
                    });
                    window.refresh();
                }
            });

            let now = Instant::now();
            let circles: Vec<(Point<Pixels>, f32)> = RIPPLES.with_borrow_mut(|ripples| {
                ripples.retain_mut(|ripple| {
                    if ripple.key != key {
                        return true;
                    }
                    ripple.progress = advanced(ripple.progress, ripple.held, now - ripple.updated);
                    ripple.updated = now;
                    ripple.progress < 1.0
                });
                ripples
                    .iter()
                    .filter(|ripple| ripple.key == key)
                    .map(|ripple| (ripple.at, ripple.progress))
                    .collect()
            });
            if circles.is_empty() {
                return;
            }
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (at, progress) in circles {
                    let radius = bounds.size.width * (progress * 2.0);
                    let corner = bounds.origin + at - point(radius, radius);
                    let area = Bounds::new(corner, size(radius * 2.0, radius * 2.0));
                    // 95 of 255 at the start, nothing at the end
                    let alpha = ((1.0 - progress) * 95.0).clamp(0.0, 255.0) as u32;
                    let color = rgba((ink << 8) | alpha);
                    window.paint_quad(fill(area, color).corner_radii(radius.max(px(0.0))));
                }
            });
            window.request_animation_frame();
        },
    )
    .absolute()
    .inset_0()
}

/// How many ripples are spreading, for the tests.
#[cfg(test)]
pub(super) fn spreading() -> usize {
    RIPPLES.with_borrow(Vec::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ripple_spreads_faster_once_let_go() {
        assert!((advanced(0.0, true, TICK) - 0.02).abs() < 1e-6);
        assert!((advanced(0.0, false, TICK) - 0.07).abs() < 1e-6);
        assert!(advanced(0.0, false, TICK * 15) > 1.0);
    }
}
