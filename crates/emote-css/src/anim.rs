// SPDX-License-Identifier: MIT
//! Declarations, keyframes, [`Animation`] and [`compute_at`].

use crate::interp::interpolate;
use crate::parse::{
    is_ignorable_keyframe_property, is_invalid_not_unsupported, parse_clip, parse_content,
    parse_filter_list, parse_individual, parse_len_or_auto, parse_length, parse_line_height,
    parse_origin, parse_shadow_list, parse_transform_list,
};
use crate::props::contains_var_function;
use crate::text::{clamp, lower, parse_number, trim};
use crate::timing::{
    AnimationSpec, Direction, Fill, TimingFunction, apply_timing, parse_timing_function,
};
use crate::values::{BoxSize, Computed, Prop, Value};

/// One `name: value` pair of a keyframe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyframeDecl {
    /// The property name.
    pub name: String,
    /// The value text.
    pub value: String,
}

/// One stop of an `@keyframes` rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Keyframe {
    /// The offset, 0..1.
    pub offset: f64,
    /// The declarations.
    pub decls: Vec<KeyframeDecl>,
}

/// Parses one declaration. Returns nothing if the property isn't one of the supported ones or its
/// value isn't understood.
#[must_use]
pub fn parse_declaration(name: &str, value: &str) -> Option<(Prop, Value)> {
    let n = lower(trim(name));
    let value = trim(value);
    if value.is_empty() || contains_var_function(value) {
        return None;
    }

    match n.as_str() {
        "transform" => parse_transform_list(value).map(|v| (Prop::Transform, Value::Transform(v))),
        "translate" | "rotate" | "scale" => {
            let prop = match n.as_str() {
                "translate" => Prop::Translate,
                "rotate" => Prop::Rotate,
                _ => Prop::Scale,
            };
            parse_individual(prop, value).map(|v| (prop, Value::Transform(v)))
        }
        "opacity" => {
            let v = match value.strip_suffix('%') {
                Some(p) => parse_number(p).map(|p| p / 100.0),
                None => parse_number(value),
            }?;
            Some((Prop::Opacity, Value::Number(clamp(v, 0.0, 1.0))))
        }
        "filter" => parse_filter_list(value).map(|v| (Prop::Filter, Value::Filter(v))),
        "transform-origin" => parse_origin(value).map(|v| (Prop::Origin, Value::Origin(v))),
        "clip-path" => parse_clip(value).map(|v| (Prop::Clip, Value::Clip(v))),
        "left" | "right" | "top" | "bottom" | "width" | "height" => {
            let prop = match n.as_str() {
                "left" => Prop::Left,
                "right" => Prop::Right,
                "top" => Prop::Top,
                "bottom" => Prop::Bottom,
                "width" => Prop::Width,
                _ => Prop::Height,
            };
            parse_len_or_auto(value).map(|v| (prop, Value::LenOrAuto(v)))
        }
        "font-size" | "letter-spacing" => {
            if n == "letter-spacing" && lower(value) == "normal" {
                return Some((Prop::LetterSpacing, Value::Number(0.0)));
            }
            let v = parse_length(value).filter(|v| !v.percent)?;
            if n == "font-size" {
                (v.value > 0.0).then_some((Prop::FontSize, Value::Number(v.value)))
            } else {
                Some((Prop::LetterSpacing, Value::Number(v.value)))
            }
        }
        "line-height" => parse_line_height(value).map(|v| (Prop::LineHeight, Value::LenOrAuto(v))),
        "content" => parse_content(value).map(|v| (Prop::ContentText, Value::Content(v))),
        "box-shadow" => parse_shadow_list(value).map(|v| (Prop::BoxShadow, Value::Shadows(v))),
        _ => None,
    }
}

/// Reads one property of a state.
#[must_use]
pub fn get_prop(state: &Computed, prop: Prop) -> Value {
    match prop {
        Prop::Transform => Value::Transform(state.transform.clone()),
        Prop::Translate => Value::Transform(state.translate.clone()),
        Prop::Rotate => Value::Transform(state.rotate.clone()),
        Prop::Scale => Value::Transform(state.scale.clone()),
        Prop::Opacity => Value::Number(state.opacity),
        Prop::Filter => Value::Filter(state.filter.clone()),
        Prop::Origin => Value::Origin(state.origin),
        Prop::Clip => Value::Clip(state.clip.clone()),
        Prop::Left => Value::LenOrAuto(state.left),
        Prop::Right => Value::LenOrAuto(state.right),
        Prop::Top => Value::LenOrAuto(state.top),
        Prop::Bottom => Value::LenOrAuto(state.bottom),
        Prop::Width => Value::LenOrAuto(state.width),
        Prop::Height => Value::LenOrAuto(state.height),
        Prop::FontSize => Value::Number(state.font_size),
        Prop::LineHeight => Value::LenOrAuto(state.line_height),
        Prop::LetterSpacing => Value::Number(state.letter_spacing),
        Prop::ContentText => Value::Content(state.content.clone()),
        Prop::BoxShadow => Value::Shadows(state.box_shadow.clone()),
    }
}

/// Writes one property of a state. A value of the wrong type for `prop` is ignored (the C++ code
/// would throw `std::bad_variant_access`; values made by this crate always match).
pub fn set_prop(state: &mut Computed, prop: Prop, value: Value) {
    match (prop, value) {
        (Prop::Transform, Value::Transform(v)) => state.transform = v,
        (Prop::Translate, Value::Transform(v)) => state.translate = v,
        (Prop::Rotate, Value::Transform(v)) => state.rotate = v,
        (Prop::Scale, Value::Transform(v)) => state.scale = v,
        (Prop::Opacity, Value::Number(v)) => state.opacity = v,
        (Prop::Filter, Value::Filter(v)) => state.filter = v,
        (Prop::Origin, Value::Origin(v)) => state.origin = v,
        (Prop::Clip, Value::Clip(v)) => state.clip = v,
        (Prop::Left, Value::LenOrAuto(v)) => state.left = v,
        (Prop::Right, Value::LenOrAuto(v)) => state.right = v,
        (Prop::Top, Value::LenOrAuto(v)) => state.top = v,
        (Prop::Bottom, Value::LenOrAuto(v)) => state.bottom = v,
        (Prop::Width, Value::LenOrAuto(v)) => state.width = v,
        (Prop::Height, Value::LenOrAuto(v)) => state.height = v,
        (Prop::FontSize, Value::Number(v)) => state.font_size = v,
        (Prop::LineHeight, Value::LenOrAuto(v)) => state.line_height = v,
        (Prop::LetterSpacing, Value::Number(v)) => state.letter_spacing = v,
        (Prop::ContentText, Value::Content(v)) => state.content = v,
        (Prop::BoxShadow, Value::Shadows(v)) => state.box_shadow = v,
        _ => {}
    }
}

const ALL_PROPS: [Prop; 19] = [
    Prop::Transform,
    Prop::Translate,
    Prop::Rotate,
    Prop::Scale,
    Prop::Opacity,
    Prop::Filter,
    Prop::Origin,
    Prop::Clip,
    Prop::Left,
    Prop::Right,
    Prop::Top,
    Prop::Bottom,
    Prop::Width,
    Prop::Height,
    Prop::FontSize,
    Prop::LineHeight,
    Prop::LetterSpacing,
    Prop::ContentText,
    Prop::BoxShadow,
];

#[derive(Debug, Clone, PartialEq)]
struct Stop {
    offset: f64,
    value: Value,
    timing: Option<TimingFunction>,
}

/// An animation with its keyframes digested.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    spec: AnimationSpec,
    tracks: Vec<(Prop, Vec<Stop>)>,
}

impl Animation {
    /// Digests `keyframes` for `spec`. On failure the error says why the animation can't be used:
    /// a property that isn't supported, ...
    ///
    /// # Errors
    ///
    /// Returns the problem as text.
    pub fn build(spec: &AnimationSpec, keyframes: &[Keyframe]) -> Result<Self, String> {
        let mut out = Self {
            spec: spec.clone(),
            tracks: Vec::new(),
        };

        // stable, by offset
        let mut sorted: Vec<&Keyframe> = keyframes
            .iter()
            .filter(|f| !(f.offset < 0.0 || f.offset > 1.0))
            .collect();
        sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));

        for frame in &sorted {
            // Blocks at the same offset merge (CSS cascade): the last *valid*
            // animation-timing-function among them applies to every property keyframed at that
            // offset, whichever block declared it. An invalid value is dropped and does not reset
            // an earlier one.
            let mut timing: Option<TimingFunction> = None;
            for other in &sorted {
                if other.offset != frame.offset {
                    continue;
                }
                for decl in &other.decls {
                    if lower(trim(&decl.name)) == "animation-timing-function"
                        && let Some(parsed) = parse_timing_function(&decl.value)
                    {
                        timing = Some(parsed);
                    }
                }
            }

            for decl in &frame.decls {
                let name = lower(trim(&decl.name));
                if is_ignorable_keyframe_property(&name) {
                    continue;
                }
                let Some((prop, value)) = parse_declaration(&name, &decl.value) else {
                    if is_invalid_not_unsupported(&name, &decl.value) {
                        // An invalid value is dropped on its own, as a browser does
                        // (`translate(0px 0px)` in a `transform` is invalid, and the rest of the
                        // keyframes still play). What we can't animate at all gives the whole
                        // animation up.
                        continue;
                    }
                    return Err(format!("keyframe property {name}: {}", decl.value));
                };

                let index = match out.tracks.iter().position(|(p, _)| *p == prop) {
                    Some(i) => i,
                    None => {
                        out.tracks.push((prop, Vec::new()));
                        out.tracks.len() - 1
                    }
                };
                let stops = &mut out.tracks[index].1;
                match stops.last_mut() {
                    Some(last) if last.offset == frame.offset => {
                        last.value = value;
                        last.timing = timing;
                    }
                    _ => stops.push(Stop {
                        offset: frame.offset,
                        value,
                        timing,
                    }),
                }
            }
        }

        if out.tracks.is_empty() {
            return Err("no property it can animate".to_owned());
        }
        Ok(out)
    }

    /// The spec the animation was built from.
    #[must_use]
    pub fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    /// Whether the animation has a say about `prop`.
    #[must_use]
    pub fn animates(&self, prop: Prop) -> bool {
        self.tracks.iter().any(|(p, _)| *p == prop)
    }

    /// Whether the animation controls what the element looks like at `time_ms` after the start of
    /// the whole timeline (its delay included), and if so, with what progress (0..1, direction
    /// applied).
    #[must_use]
    pub fn progress_at(&self, time_ms: f64) -> Option<f64> {
        let d = self.spec.duration_ms;
        let iterations = self.spec.iterations;
        if d <= 0.0 || iterations <= 0.0 {
            return None;
        }

        let fill_backwards = matches!(self.spec.fill, Fill::Backwards | Fill::Both);
        let fill_forwards = matches!(self.spec.fill, Fill::Forwards | Fill::Both);

        let t = time_ms - self.spec.delay_ms;
        let mut iteration = 0.0;
        let mut local = 0.0;
        if t < 0.0 {
            if !fill_backwards {
                return None;
            }
        } else if iterations != f64::INFINITY && t >= d * iterations {
            if !fill_forwards {
                return None;
            }
            let whole = iterations.floor();
            let fraction = iterations - whole;
            if fraction == 0.0 {
                iteration = whole - 1.0;
                local = 1.0;
            } else {
                iteration = whole;
                local = fraction;
            }
        } else {
            iteration = (t / d).floor();
            local = (t - iteration * d) / d;
        }

        let odd = iteration % 2.0 == 1.0;
        let reversed = match self.spec.direction {
            Direction::Normal => false,
            Direction::Reverse => true,
            Direction::Alternate => odd,
            Direction::AlternateReverse => !odd,
        };
        Some(if reversed { 1.0 - local } else { local })
    }

    /// The value of `prop` for a progress from [`Animation::progress_at`]. `base` is where the
    /// animation has no stop of its own.
    #[must_use]
    pub fn value_at(&self, prop: Prop, progress: f64, base: &Computed, bx: &BoxSize) -> Value {
        let Some((_, track)) = self.tracks.iter().find(|(p, _)| *p == prop) else {
            return get_prop(base, prop);
        };

        // stops, with the implicit ones (the element's own value) at both ends
        let mut stops: Vec<Stop> = Vec::with_capacity(track.len() + 2);
        if track.first().is_some_and(|s| s.offset > 0.0) {
            stops.push(Stop {
                offset: 0.0,
                value: get_prop(base, prop),
                timing: None,
            });
        }
        stops.extend(track.iter().cloned());
        if stops.last().is_some_and(|s| s.offset < 1.0) {
            stops.push(Stop {
                offset: 1.0,
                value: get_prop(base, prop),
                timing: None,
            });
        }
        let (Some(front), Some(back)) = (stops.first(), stops.last()) else {
            return get_prop(base, prop);
        };

        if progress <= front.offset {
            return front.value.clone();
        }
        if progress >= back.offset {
            return back.value.clone();
        }
        let mut i = 0;
        while i + 2 < stops.len() && progress >= stops[i + 1].offset {
            i += 1;
        }
        let a = &stops[i];
        let b = &stops[i + 1];
        let span = b.offset - a.offset;
        let local = if span > 0.0 {
            (progress - a.offset) / span
        } else {
            1.0
        };
        let eased = apply_timing(&a.timing.unwrap_or(self.spec.timing), local);
        interpolate(prop, &a.value, &b.value, eased, bx)
    }
}

/// The state at `time_ms`: `base` with every animation in `animations` laid on top, in order (a
/// later one wins).
#[must_use]
pub fn compute_at(
    animations: &[Animation],
    base: &Computed,
    time_ms: f64,
    bx: &BoxSize,
) -> Computed {
    let mut out = base.clone();
    for prop in ALL_PROPS {
        for animation in animations {
            if !animation.animates(prop) {
                continue;
            }
            if let Some(progress) = animation.progress_at(time_ms) {
                set_prop(&mut out, prop, animation.value_at(prop, progress, base, bx));
            }
        }
    }
    out
}
