// SPDX-License-Identifier: MIT
//! Timing functions and `animation` shorthand parsing.

use crate::text::{
    call_args, clamp, lower, parse_number, parse_time_ms, split_space, split_top, trim,
};

/// Which kind of curve a [`TimingFunction`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingKind {
    /// `cubic-bezier()` and the keywords built on it.
    Bezier,
    /// `steps()`
    Steps,
}

/// Where the jumps of `steps()` happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// `jump-end`
    End,
    /// `jump-start`
    Start,
    /// `jump-none`
    None,
    /// `jump-both`
    Both,
}

/// An `animation-timing-function`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingFunction {
    /// The kind.
    pub kind: TimingKind,
    /// Bezier x1 (default: `ease`).
    pub x1: f64,
    /// Bezier y1.
    pub y1: f64,
    /// Bezier x2.
    pub x2: f64,
    /// Bezier y2.
    pub y2: f64,
    /// The number of steps.
    pub steps: i32,
    /// Where the steps jump.
    pub jump: Jump,
}

impl Default for TimingFunction {
    fn default() -> Self {
        Self {
            kind: TimingKind::Bezier,
            x1: 0.25,
            y1: 0.1,
            x2: 0.25,
            y2: 1.0,
            steps: 1,
            jump: Jump::End,
        }
    }
}

/// `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`, `step-start`, `step-end`,
/// `cubic-bezier(...)`, `steps(...)`.
#[must_use]
pub fn parse_timing_function(text: &str) -> Option<TimingFunction> {
    let text = trim(text);
    let t = lower(text);
    let bezier = |x1, y1, x2, y2| TimingFunction {
        kind: TimingKind::Bezier,
        x1,
        y1,
        x2,
        y2,
        ..TimingFunction::default()
    };

    match t.as_str() {
        "ease" => return Some(bezier(0.25, 0.1, 0.25, 1.0)),
        "linear" => return Some(bezier(0.0, 0.0, 1.0, 1.0)),
        "ease-in" => return Some(bezier(0.42, 0.0, 1.0, 1.0)),
        "ease-out" => return Some(bezier(0.0, 0.0, 0.58, 1.0)),
        "ease-in-out" => return Some(bezier(0.42, 0.0, 0.58, 1.0)),
        "step-start" | "step-end" => {
            return Some(TimingFunction {
                kind: TimingKind::Steps,
                steps: 1,
                jump: if t == "step-start" {
                    Jump::Start
                } else {
                    Jump::End
                },
                ..TimingFunction::default()
            });
        }
        _ => {}
    }
    if let Some(args) = call_args(text, "cubic-bezier") {
        let parts = split_top(args, b',');
        if parts.len() != 4 {
            return None;
        }
        let mut v = [0.0; 4];
        for i in 0..4 {
            v[i] = parse_number(parts[i])?;
        }
        if v[0] < 0.0 || v[0] > 1.0 || v[2] < 0.0 || v[2] > 1.0 {
            return None; // x must be in 0..1
        }
        return Some(bezier(v[0], v[1], v[2], v[3]));
    }
    if let Some(args) = call_args(text, "steps") {
        let parts = split_top(args, b',');
        if parts.is_empty() || parts.len() > 2 {
            return None;
        }
        let count = parse_number(parts[0])?;
        if count < 1.0 || count != count.floor() || count > 100_000.0 {
            return None;
        }
        let mut out = TimingFunction {
            kind: TimingKind::Steps,
            steps: count as i32,
            jump: Jump::End,
            ..TimingFunction::default()
        };
        if parts.len() == 2 {
            match lower(parts[1]).as_str() {
                "jump-start" | "start" => out.jump = Jump::Start,
                "jump-end" | "end" => out.jump = Jump::End,
                "jump-none" => {
                    out.jump = Jump::None;
                    if out.steps < 2 {
                        return None;
                    }
                }
                "jump-both" => out.jump = Jump::Both,
                _ => return None,
            }
        }
        return Some(out);
    }
    None
}

/// The output progress for an input progress in 0..1.
#[must_use]
pub fn apply_timing(timing: &TimingFunction, progress: f64) -> f64 {
    if timing.kind == TimingKind::Steps {
        let p = clamp(progress, 0.0, 1.0);
        let mut current = (p * f64::from(timing.steps)).floor();
        let mut steps = f64::from(timing.steps);
        if matches!(timing.jump, Jump::Start | Jump::Both) {
            current += 1.0;
        }
        if timing.jump == Jump::Both {
            steps += 1.0;
        } else if timing.jump == Jump::None {
            steps -= 1.0;
        }
        current = clamp(current, 0.0, steps);
        return if steps > 0.0 { current / steps } else { 0.0 };
    }

    // cubic Bezier through (0,0), (x1,y1), (x2,y2), (1,1): find the curve parameter whose x is
    // `progress`, return its y
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    if timing.x1 == timing.y1 && timing.x2 == timing.y2 {
        return progress; // linear
    }

    // coordinate of the Bezier at parameter s: 3(1-s)^2 s a + 3(1-s) s^2 b + s^3
    let curve = |a: f64, b: f64, s: f64| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let mut lo = 0.0;
    let mut hi = 1.0;
    let mut s = progress;
    for _ in 0..60 {
        let x = curve(timing.x1, timing.x2, s);
        if (x - progress).abs() < 1e-9 {
            break;
        }
        if x < progress {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    curve(timing.y1, timing.y2, s)
}

/// `animation-direction`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// `normal`
    #[default]
    Normal,
    /// `reverse`
    Reverse,
    /// `alternate`
    Alternate,
    /// `alternate-reverse`
    AlternateReverse,
}

/// `animation-fill-mode`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fill {
    /// `none`
    #[default]
    None,
    /// `forwards`
    Forwards,
    /// `backwards`
    Backwards,
    /// `both`
    Both,
}

/// One animation of an `animation` shorthand.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationSpec {
    /// The `@keyframes` name.
    pub name: String,
    /// Duration in ms.
    pub duration_ms: f64,
    /// Delay in ms.
    pub delay_ms: f64,
    /// `f64::INFINITY` for `infinite`.
    pub iterations: f64,
    /// Direction.
    pub direction: Direction,
    /// Fill mode.
    pub fill: Fill,
    /// Timing function (`ease` by default).
    pub timing: TimingFunction,
}

impl Default for AnimationSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            duration_ms: 0.0,
            delay_ms: 0.0,
            iterations: 1.0,
            direction: Direction::Normal,
            fill: Fill::None,
            timing: TimingFunction::default(),
        }
    }
}

impl AnimationSpec {
    /// Whether the animation repeats forever.
    #[must_use]
    pub fn infinite(&self) -> bool {
        self.iterations == f64::INFINITY
    }
}

/// The value of an `animation` shorthand: a comma separated list. Returns nothing if a part of it
/// can't be understood.
#[must_use]
pub fn parse_animation_list(value: &str) -> Option<Vec<AnimationSpec>> {
    let mut out = Vec::new();
    for entry in split_top(value, b',') {
        let mut spec = AnimationSpec::default();
        let mut have_duration = false;
        let mut have_name = false;
        let mut none = false;

        for token in split_space(entry) {
            let t = lower(token);
            if t.starts_with("calc(") || t.starts_with("var(") {
                return None;
            }
            if let Some(time) = parse_time_ms(token) {
                if have_duration {
                    spec.delay_ms = time;
                } else {
                    spec.duration_ms = time;
                    have_duration = true;
                }
            } else if let Some(timing) = parse_timing_function(token) {
                spec.timing = timing;
            } else if t == "infinite" {
                spec.iterations = f64::INFINITY;
            } else if let Some(n) = parse_number(token) {
                if n < 0.0 {
                    return None;
                }
                spec.iterations = n;
            } else {
                match t.as_str() {
                    "normal" => spec.direction = Direction::Normal,
                    "reverse" => spec.direction = Direction::Reverse,
                    "alternate" => spec.direction = Direction::Alternate,
                    "alternate-reverse" => spec.direction = Direction::AlternateReverse,
                    "forwards" => spec.fill = Fill::Forwards,
                    "backwards" => spec.fill = Fill::Backwards,
                    "both" => spec.fill = Fill::Both,
                    "running" | "paused" => {} // not relevant to a baked animation
                    "none" => none = true,
                    _ => {
                        spec.name = token.to_owned();
                        have_name = true;
                    }
                }
            }
        }

        if none && !have_name {
            continue; // `animation: none`
        }
        if !have_name {
            return None;
        }
        out.push(spec);
    }
    Some(out)
}
