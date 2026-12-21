// SPDX-License-Identifier: MIT
//! Baking: evaluating animations at a series of points in time.

use crate::anim::{Animation, compute_at};
use crate::values::{BoxSize, Computed};

/// One baked frame.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedFrame {
    /// What the emote looks like.
    pub state: Computed,
    /// How long the frame is shown.
    pub duration_ms: i32,
}

/// How to bake.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeOptions {
    /// How finely time is cut up. 40 ms (25 fps) is plenty for CSS motion and keeps the memory of a
    /// message's frames small.
    pub step_ms: f64,
    /// The longest stretch of time that is baked. What would come after it is dropped (and
    /// `Baked::truncated` set).
    pub max_ms: f64,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            step_ms: 40.0,
            max_ms: 10_000.0,
        }
    }
}

/// The result of [`bake`].
#[derive(Debug, Clone, PartialEq)]
pub struct Baked {
    /// The frames.
    pub frames: Vec<BakedFrame>,
    /// What the emote shows after the last play. Unused if `plays` is 0.
    pub rest: Computed,
    /// How often `frames` are played: 0 forever, otherwise a count. Then `rest` is shown for good.
    pub plays: i32,
    /// Whether the baked part was cut off at `max_ms`.
    pub truncated: bool,
}

/// How many frames `total` ms need (at least one: a tiny total would round down to none) and the
/// frame's start and duration.
fn frame_count(total: f64, step_ms: f64) -> i32 {
    1.max((total / step_ms - 1e-9).ceil() as i32)
}

fn frame_duration(k: i32, step_ms: f64, total: f64) -> (f64, i32) {
    let t = f64::from(k) * step_ms;
    let span = step_ms.min(total - t);
    (t, 1.max(span.round() as i32))
}

/// Bakes the animations of an element.
///
/// # Errors
///
/// Returns the problem if they can't be baked: nothing in them moves, an infinite animation that
/// doesn't repeat on its own, ...
pub fn bake(
    animations: &[Animation],
    base: &Computed,
    bx: &BoxSize,
    options: &BakeOptions,
) -> Result<Baked, String> {
    let Some(first_animation) = animations.first() else {
        return Err("no animation".to_owned());
    };
    if options.step_ms <= 0.0 {
        return Err("bad step".to_owned());
    }

    let first = first_animation.spec();
    let any_infinite = animations.iter().any(|a| a.spec().infinite());
    let all_infinite = animations.iter().all(|a| a.spec().infinite());

    // Animations that all repeat the same cycle are baked as one cycle that is played that often.
    // That keeps `0.3s 50` (15 s) or `5s 20` (100 s) small and exact. Everything else is baked as
    // one long timeline.
    let same_cycle = animations.iter().all(|a| {
        let s = a.spec();
        s.duration_ms == first.duration_ms
            && s.delay_ms == 0.0
            && s.direction == crate::timing::Direction::Normal
            && s.iterations == first.iterations
    });
    // (`plays` is an int: a count too big for it is baked as a timeline)
    let whole_count = first.infinite()
        || (first.iterations == first.iterations.floor() && first.iterations <= 1e6);
    let periodic = same_cycle && whole_count && first.iterations > 1.0;

    if any_infinite && !(all_infinite && periodic) {
        return Err("infinite animation that doesn't repeat one cycle".to_owned());
    }

    let mut plays = 1;
    let mut truncated = false;
    let total; // how much time is baked
    let mut finished_at = 0.0f64; // when the CSS is done
    if periodic {
        if first.duration_ms > options.max_ms {
            return Err("cycle too long".to_owned());
        }
        total = first.duration_ms;
        plays = if first.infinite() {
            0
        } else {
            first.iterations as i32
        };
        finished_at = if first.infinite() {
            0.0
        } else {
            first.duration_ms * first.iterations
        };
    } else {
        for animation in animations {
            let s = animation.spec();
            if s.duration_ms <= 0.0 || s.iterations <= 0.0 {
                continue;
            }
            // a negative delay starts the animation part way through, so it ends earlier
            // (bake_layers() counts it the same way)
            finished_at = finished_at.max(s.delay_ms + s.duration_ms * s.iterations);
        }
        if finished_at > options.max_ms {
            total = options.max_ms;
            truncated = true;
        } else {
            total = finished_at;
        }
    }
    if total <= 0.0 {
        return Err("no duration".to_owned());
    }

    let count = frame_count(total, options.step_ms);
    let mut frames: Vec<BakedFrame> = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for k in 0..count {
        let (t, duration) = frame_duration(k, options.step_ms, total);
        let state = compute_at(animations, base, t, bx);
        match frames.last_mut() {
            Some(last) if last.state == state => last.duration_ms += duration,
            _ => frames.push(BakedFrame {
                state,
                duration_ms: duration,
            }),
        }
    }

    let rest = match (plays, frames.last()) {
        (0, Some(last)) => last.state.clone(),
        _ => compute_at(animations, base, finished_at, bx),
    };

    // does anything show?
    if frames.len() == 1 && frames.first().is_some_and(|f| f.state == rest) {
        return Err("nothing changes".to_owned());
    }
    Ok(Baked {
        frames,
        rest,
        plays,
        truncated,
    })
}

/// One element (a `::before` or `::after` box) with its animations.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerInput {
    /// The animations.
    pub animations: Vec<Animation>,
    /// The element's own state.
    pub base: Computed,
}

/// One frame of [`bake_layers`].
#[derive(Debug, Clone, PartialEq)]
pub struct BakedLayerFrame {
    /// One state per layer, in the order of the input.
    pub layers: Vec<Computed>,
    /// How long the frame is shown.
    pub duration_ms: i32,
}

/// The result of [`bake_layers`].
#[derive(Debug, Clone, PartialEq)]
pub struct BakedLayers {
    /// The frames.
    pub frames: Vec<BakedLayerFrame>,
    /// What every layer looks like once all the animations are over (also when `truncated`: the
    /// baked part is cut off, `rest` is not).
    pub rest: Vec<Computed>,
    /// Whether the baked part was cut off at `max_ms`.
    pub truncated: bool,
}

/// Bakes several elements that run on one clock (the `::before` and the `::after` of an emote).
/// Every animation must have a finite end; the baked part ends when the last of them does (a
/// negative delay counts). `bx` is the containing block that percentages refer to.
///
/// # Errors
///
/// Returns the problem if nothing moves or an animation never ends.
pub fn bake_layers(
    layers: &[LayerInput],
    bx: &BoxSize,
    options: &BakeOptions,
) -> Result<BakedLayers, String> {
    if layers.is_empty() {
        return Err("no layers".to_owned());
    }
    if options.step_ms <= 0.0 {
        return Err("bad step".to_owned());
    }

    let mut finished_at = 0.0f64; // when the last animation ends
    let mut any = false;
    for layer in layers {
        for animation in &layer.animations {
            let spec = animation.spec();
            if spec.infinite() {
                return Err("infinite animation".to_owned());
            }
            if spec.duration_ms <= 0.0 || spec.iterations <= 0.0 {
                continue;
            }
            any = true;
            // a negative delay starts the animation part way through
            finished_at = finished_at.max(spec.delay_ms + spec.duration_ms * spec.iterations);
        }
    }
    if !any || finished_at <= 0.0 {
        return Err("no duration".to_owned());
    }

    let mut truncated = false;
    let mut total = finished_at; // how much time is baked
    if total > options.max_ms {
        total = options.max_ms;
        truncated = true;
    }

    let count = frame_count(total, options.step_ms);
    let mut frames: Vec<BakedLayerFrame> = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for k in 0..count {
        let (t, duration) = frame_duration(k, options.step_ms, total);
        let states: Vec<Computed> = layers
            .iter()
            .map(|l| compute_at(&l.animations, &l.base, t, bx))
            .collect();
        match frames.last_mut() {
            Some(last) if last.layers == states => last.duration_ms += duration,
            _ => frames.push(BakedLayerFrame {
                layers: states,
                duration_ms: duration,
            }),
        }
    }

    // Where the animations really end, also when the baking was cut off (the same as bake() does)
    let rest: Vec<Computed> = layers
        .iter()
        .map(|l| compute_at(&l.animations, &l.base, finished_at, bx))
        .collect();

    if frames.len() == 1 && frames.first().is_some_and(|f| f.layers == rest) {
        return Err("nothing changes".to_owned());
    }
    Ok(BakedLayers {
        frames,
        rest,
        truncated,
    })
}
