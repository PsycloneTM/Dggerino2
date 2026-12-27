// SPDX-License-Identifier: MIT
//! Scrollbar state, without painting. Positions are in messages, not pixels.
//!
//! Ported from `src/widgets/Scrollbar.cpp`.

use std::{collections::VecDeque, time::Duration};

const MIN_THUMB_HEIGHT: i32 = 10;
/// Messages moved by a click on the track.
const SCROLL_DELTA: f64 = 5.0;
const ANIMATION: Duration = Duration::from_millis(150);

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.0001
}

/// Where the pointer is relative to the thumb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseLocation {
    /// Not on the scrollbar.
    #[default]
    Outside,
    /// On the track above the thumb.
    AboveThumb,
    /// On the thumb.
    InsideThumb,
    /// On the track below the thumb.
    BelowThumb,
}

#[derive(Debug, Clone, Copy)]
struct Animation {
    from: f64,
    to: f64,
    elapsed: Duration,
}

/// The scroll position of a view that only lays out its visible messages.
#[derive(Debug)]
pub struct Scrollbar<H> {
    highlights: VecDeque<H>,
    limit: usize,
    minimum: f64,
    maximum: f64,
    page_size: f64,
    desired: f64,
    current: f64,
    at_bottom: bool,
    animation: Option<Animation>,
    pressed: MouseLocation,
    last_y: i32,
    /// `/appearance/smoothScrolling`; the owner sets it.
    pub smooth_scrolling: bool,
}

impl<H: Clone> Scrollbar<H> {
    /// A scrollbar keeping at most `limit` highlights.
    pub fn new(limit: usize) -> Self {
        Self {
            highlights: VecDeque::with_capacity(limit),
            limit,
            minimum: 0.0,
            maximum: 0.0,
            page_size: 0.0,
            desired: 0.0,
            current: 0.0,
            at_bottom: true,
            animation: None,
            pressed: MouseLocation::Outside,
            last_y: 0,
            smooth_scrolling: true,
        }
    }

    /// The highlights, oldest first.
    pub fn highlights(&self) -> &VecDeque<H> {
        &self.highlights
    }

    /// Appends one, dropping the oldest when full.
    pub fn add_highlight(&mut self, highlight: H) {
        if self.limit == 0 {
            return;
        }
        if self.highlights.len() == self.limit {
            self.highlights.pop_front();
        }
        self.highlights.push_back(highlight);
    }

    /// Prepends as many of the newest `items` as there is room for.
    pub fn add_highlights_at_start(&mut self, items: &[H]) {
        let room = self.limit.saturating_sub(self.highlights.len());
        for item in items.iter().rev().take(room) {
            self.highlights.push_front(item.clone());
        }
    }

    /// Replaces the highlight at `index`, if there is one.
    pub fn replace_highlight(&mut self, index: usize, highlight: H) {
        if let Some(slot) = self.highlights.get_mut(index) {
            *slot = highlight;
        }
    }

    /// Removes all highlights.
    pub fn clear_highlights(&mut self) {
        self.highlights.clear();
    }

    /// Lowest position.
    pub fn minimum(&self) -> f64 {
        self.minimum
    }

    /// End of the content.
    pub fn maximum(&self) -> f64 {
        self.maximum
    }

    /// Messages that fit in the view.
    pub fn page_size(&self) -> f64 {
        self.page_size
    }

    /// The bottom-most position.
    pub fn bottom(&self) -> f64 {
        self.maximum - self.page_size
    }

    /// Where the view is heading.
    pub fn desired_value(&self) -> f64 {
        self.desired
    }

    /// Where the view is now.
    pub fn current_value(&self) -> f64 {
        self.current
    }

    /// Index into the message buffer, unaffected by shifts of both bounds.
    pub fn relative_current_value(&self) -> f64 {
        (self.current - self.minimum).min(self.current).max(0.0)
    }

    /// True when the desired position is the bottom.
    pub fn is_at_bottom(&self) -> bool {
        self.at_bottom
    }

    /// True while `advance` has work to do, so the view must keep repainting.
    pub fn is_animating(&self) -> bool {
        self.animation.is_some()
    }

    /// Sets the end of the content.
    pub fn set_maximum(&mut self, value: f64) {
        self.maximum = value;
    }

    /// Moves the end of the content.
    pub fn offset_maximum(&mut self, value: f64) {
        self.maximum += value;
    }

    /// Sets the lowest position.
    pub fn set_minimum(&mut self, value: f64) {
        self.minimum = value;
    }

    /// Moves the lowest position, keeping the view inside it.
    pub fn offset_minimum(&mut self, value: f64) {
        self.minimum += value;
        if self.minimum > self.desired {
            self.scroll_to_top(false);
        }
    }

    /// Sets how many messages fit.
    pub fn set_page_size(&mut self, value: f64) {
        self.page_size = value;
    }

    /// Shifts everything so that the minimum is zero again.
    pub fn reset_bounds(&mut self) {
        if self.minimum > 0.0 {
            self.maximum -= self.minimum;
            self.desired -= self.minimum;
            self.current -= self.minimum;
            // A running animation moves with the content.
            if let Some(animation) = &mut self.animation {
                animation.from -= self.minimum;
                animation.to -= self.minimum;
            }
            self.minimum = 0.0;
        }
    }

    // Not `f64::clamp`: the minimum can be above the bottom.
    fn bounded(&self, value: f64) -> f64 {
        self.bottom().min(value).max(self.minimum)
    }

    /// Scrolls to `value`.
    pub fn set_desired_value(&mut self, value: f64, animated: bool) {
        let value = self.bounded(value);
        if close(self.current, value) {
            return;
        }
        self.desired = value;
        self.at_bottom = close(self.bottom(), value);

        if animated && self.smooth_scrolling {
            self.animation = Some(Animation {
                from: self.current,
                to: value,
                elapsed: Duration::ZERO,
            });
        } else if let Some(animation) = &mut self.animation {
            animation.to = value;
        } else {
            self.set_current_value(value);
            self.reset_bounds();
        }
    }

    fn set_current_value(&mut self, value: f64) {
        let value = self.bounded(value);
        if !close(self.current, value) {
            self.current = value;
        }
    }

    /// Steps the 150 ms out-cubic animation. Returns true if the position moved.
    pub fn advance(&mut self, delta: Duration) -> bool {
        let Some(mut animation) = self.animation else {
            return false;
        };
        animation.elapsed = (animation.elapsed + delta).min(ANIMATION);
        let t = animation.elapsed.as_secs_f64() / ANIMATION.as_secs_f64();
        let eased = 1.0 - (1.0 - t).powi(3);
        let before = self.current;
        self.set_current_value(animation.from + (animation.to - animation.from) * eased);
        if animation.elapsed == ANIMATION {
            self.animation = None;
            self.reset_bounds();
        } else {
            self.animation = Some(animation);
        }
        !close(before, self.current)
    }

    /// Scrolls by `value` messages.
    pub fn offset(&mut self, value: f64) {
        self.set_desired_value(self.desired + value, false);
    }

    /// Scrolls to the bottom.
    pub fn scroll_to_bottom(&mut self, animate: bool) {
        self.set_desired_value(self.bottom(), animate);
    }

    /// To the newest message at once, also ending a scroll that is under way.
    pub fn jump_to_bottom(&mut self) {
        self.animation = None;
        self.set_desired_value(self.bottom(), false);
    }

    /// Scrolls to the top.
    pub fn scroll_to_top(&mut self, animate: bool) {
        self.set_desired_value(self.minimum, animate);
    }

    /// Stays at the first message instead of following new ones, if there is more than a page.
    pub fn hold_top(&mut self) {
        self.desired = self.minimum;
        self.current = self.minimum;
        self.animation = None;
        self.at_bottom = self.bottom() <= self.minimum;
    }

    fn track_height(height: i32) -> f64 {
        f64::from(height - MIN_THUMB_HEIGHT - 1)
    }

    /// Top and height of the thumb in a scrollbar `height` pixels tall.
    pub fn thumb(&self, height: i32) -> (i32, i32) {
        let messages = (self.maximum - self.minimum).max(1.0);
        let track = Self::track_height(height);
        let top = (self.relative_current_value() / messages * track) as i32 + 1;
        let size = (self.page_size / messages * track) as i32 + MIN_THUMB_HEIGHT;
        (top, size)
    }

    /// Which part of the scrollbar `y` is on.
    pub fn location(&self, y: i32, height: i32) -> MouseLocation {
        let (top, size) = self.thumb(height);
        if y < top {
            MouseLocation::AboveThumb
        } else if y < top + size {
            MouseLocation::InsideThumb
        } else {
            MouseLocation::BelowThumb
        }
    }

    /// True while the button is held that went down on the thumb.
    pub fn is_thumb_pressed(&self) -> bool {
        self.pressed == MouseLocation::InsideThumb
    }

    /// Mouse button down at `y`.
    pub fn press(&mut self, y: i32, height: i32) {
        self.pressed = self.location(y, height);
        self.last_y = y;
    }

    /// Pointer moved; drags the thumb if it is held.
    pub fn drag(&mut self, y: i32, height: i32) {
        if self.pressed == MouseLocation::InsideThumb {
            let delta = f64::from(y - self.last_y);
            let track = Self::track_height(height).max(0.000_000_02);
            self.set_desired_value(self.desired + delta / track * self.maximum, false);
        }
        self.last_y = y;
    }

    /// Mouse button up. A click that starts and ends on the same side pages the view.
    pub fn release(&mut self, y: i32, height: i32) {
        if self.pressed == self.location(y, height) {
            match self.pressed {
                MouseLocation::AboveThumb => {
                    self.set_desired_value(self.desired - SCROLL_DELTA, true);
                }
                MouseLocation::BelowThumb => {
                    self.set_desired_value(self.desired + SCROLL_DELTA, true);
                }
                MouseLocation::InsideThumb | MouseLocation::Outside => {}
            }
        }
        self.pressed = MouseLocation::Outside;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `Scrollbar.AddHighlight`
    #[test]
    fn add_highlight() {
        let mut bar = Scrollbar::new(10);
        for i in 0..15 {
            bar.add_highlight(i);
        }
        assert!(bar.highlights().iter().copied().eq(5..15));
    }

    // `Scrollbar.AddHighlightsAtStart`
    #[test]
    fn add_highlights_at_start() {
        let mut bar = Scrollbar::new(10);
        bar.add_highlights_at_start(&[1]);
        bar.add_highlights_at_start(&[2]);
        bar.add_highlights_at_start(&[4, 3]);
        assert!(bar.highlights().iter().copied().eq([4, 3, 2, 1]));
        bar.add_highlights_at_start(&[255, 255, 255, 255, 255, 10, 9, 8, 7, 6, 5]);
        let full = [10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
        assert!(bar.highlights().iter().copied().eq(full));
        bar.add_highlights_at_start(&[255; 10]);
        assert!(bar.highlights().iter().copied().eq(full));
    }

    #[test]
    fn animation_ends_at_the_target() {
        let mut bar = Scrollbar::<()>::new(0);
        bar.set_maximum(20.0);
        bar.set_page_size(5.0);
        bar.set_desired_value(10.0, true);
        assert!(bar.advance(Duration::from_millis(75)));
        assert!(close(bar.current_value(), 8.75));
        assert!(bar.advance(Duration::from_millis(100)));
        assert!(close(bar.current_value(), 10.0));
        assert!(!bar.is_animating());
    }
}
