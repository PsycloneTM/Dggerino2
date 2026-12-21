// SPDX-License-Identifier: MIT
//! Slide heuristics and `combineWithSprite()` of `DggEmoteCss.cpp`.

use crate::bake::Baked;
use crate::lex::{parse_time_ms, split_top_level, split_whitespace, to_lower, trim};
use crate::props::{Props, pose_of, position_px, resolve_vars};
use crate::selector::KeyframeStop;
use crate::sprite::{Point, Size, SpritePose};
use crate::style::DggEmoteStyle;
use crate::timing::{
    AnimationSpec, Direction, TimingKind, parse_animation_list, parse_timing_function,
};
use crate::values::{BoxSize, Prop};

/// C's `%.{prec}g`.
pub(crate) fn format_g(v: f64, prec: usize) -> String {
    if v.is_nan() {
        return "nan".to_owned();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let prec = prec.max(1);
    let sci = format!("{:.*e}", prec - 1, v);
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if exp < -4 || exp >= prec as i32 {
        format!(
            "{}e{}{:02}",
            strip(mant),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else {
        let decimals = (prec as i32 - 1 - exp).max(0) as usize;
        strip(&format!("{v:.decimals$}"))
    }
}

/// `background-position: x y` of a keyframe stop as the `translate` of the image, relative to
/// where the element's own `background-position` puts it (`base_px`). Percentages and keywords are
/// measured against the whole sheet, and a missing vertical value is `center`.
pub(crate) fn background_position_as_translate(
    value: &str,
    props: &Props,
    base_px: Point,
    frame: Size,
    sheet: Size,
) -> Option<String> {
    let tokens = split_whitespace(value);
    if tokens.is_empty() || tokens.len() > 2 {
        return None;
    }
    let x = position_px(&tokens[0], props, f64::from(frame.w), f64::from(sheet.w))?;
    let second = tokens.get(1).map_or("center", String::as_str);
    let y = position_px(second, props, f64::from(frame.h), f64::from(sheet.h))?;
    Some(format!(
        "{}px {}px",
        format_g(x + f64::from(base_px.x), 4),
        format_g(y + f64::from(base_px.y), 4)
    ))
}

/// `sscanf("%lfpx %lfpx")` of what [`background_position_as_translate`] wrote.
pub(crate) fn scan_two_px(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace();
    let a = it.next()?.strip_suffix("px")?.parse().ok()?;
    let b = it.next()?.strip_suffix("px")?.parse().ok()?;
    Some((a, b))
}

/// Whether the `background-position` stops of an animation may be played as a shift of the
/// picture when the picture is one frame of a bigger sheet. Every stop has to qualify, or none is
/// converted.
pub(crate) fn slide_stays_in_frame(
    stops: &[KeyframeStop],
    spec: &AnimationSpec,
    props: &Props,
    base_px: Point,
    style: &DggEmoteStyle,
    sheet_size: Size,
) -> bool {
    if !style.background_size.is_empty() || spec.timing.kind == TimingKind::Steps {
        return false;
    }
    let mut any = false;
    for stop in stops {
        for decl in &stop.decls {
            let lower = to_lower(&decl.name);
            if lower == "animation-timing-function" {
                let resolved = resolve_vars(&decl.value, props);
                let timing = parse_timing_function(resolved.as_deref().unwrap_or(&decl.value));
                match timing {
                    Some(t) if t.kind != TimingKind::Steps => {}
                    _ => return false,
                }
            }
            if lower != "background-position" {
                continue;
            }
            let value = resolve_vars(&decl.value, props);
            let Some(shifted) = background_position_as_translate(
                value.as_deref().unwrap_or(&decl.value),
                props,
                base_px,
                style.frame_size,
                sheet_size,
            ) else {
                return false;
            };
            let Some((dx, dy)) = scan_two_px(&shifted) else {
                return false;
            };
            if dx.abs() >= f64::from(style.frame_size.w)
                || dy.abs() >= f64::from(style.frame_size.h)
            {
                return false;
            }
            any = true;
        }
    }
    any
}

/// Properties that only mean something for the box of a `::before` / `::after`. The poses of an
/// emote can't show them.
pub(crate) const BOX_PROPS: [Prop; 11] = [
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

/// `parse_animation_list()` plus the `animation-delay` / `animation-direction` longhands that
/// followed the shorthand in the same rule.
pub(crate) fn parse_animations_of(props: &Props, raw_list: &str) -> Option<Vec<AnimationSpec>> {
    let mut specs = parse_animation_list(raw_list)?;
    if let Some(dir) = props.get("animation-direction-override") {
        let resolved = resolve_vars(dir, props);
        let text = resolved.as_deref().unwrap_or(dir);
        let entries = split_top_level(text, b',');
        if !entries.is_empty() {
            for (i, spec) in specs.iter_mut().enumerate() {
                let entry = to_lower(trim(&entries[i % entries.len()]));
                match entry.as_str() {
                    "normal" => spec.direction = Direction::Normal,
                    "reverse" => spec.direction = Direction::Reverse,
                    "alternate" => spec.direction = Direction::Alternate,
                    "alternate-reverse" => spec.direction = Direction::AlternateReverse,
                    _ => {}
                }
            }
        }
    }
    if let Some(delay) = props.get("animation-delay-override") {
        let resolved = resolve_vars(delay, props);
        let text = resolved.as_deref().unwrap_or(delay);
        let entries = split_top_level(text, b',');
        if !entries.is_empty() {
            for (i, spec) in specs.iter_mut().enumerate() {
                // a short list repeats
                if let Some(ms) = parse_time_ms(trim(&entries[i % entries.len()])) {
                    spec.delay_ms = ms;
                }
            }
        }
    }
    Some(specs)
}

/// The longest stretch that is laid out when a sprite animation and a baked one are combined.
const MAX_COMBINED_MS: i64 = 10_000;

/// Frames shorter than this are dropped by the animation clock.
const MIN_COMBINED_FRAME_MS: i64 = 20;

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Which frame of a list is shown at a moment (`durations.len()` if it is over).
fn locate(durations: &[i64], period: i64, end: i64, at: i64) -> usize {
    let count = durations.len();
    if at >= end {
        return count;
    }
    let mut into = at % period;
    for (i, d) in durations.iter().enumerate() {
        into -= (*d).max(0);
        if into < 0 {
            return i;
        }
    }
    count.saturating_sub(1)
}

/// An emote can step through the frames of its sheet and have its `transform` animated at the
/// same time, each on its own clock. The frames of the sheet and the baked poses are laid on one
/// timeline that is cut at every moment either of them changes.
///
/// Leaves `style` alone (adding a note) if the two can't be combined.
pub(crate) fn combine_with_sprite(
    style: &mut DggEmoteStyle,
    baked: &Baked,
    bx: &BoxSize,
    notes: &mut Vec<String>,
) -> bool {
    let sprite = &mut style.sprite;
    let sprite_count = sprite.offsets.len();
    let pose_count = baked.frames.len();
    if sprite_count < 2 || sprite.durations_ms.len() != sprite_count || pose_count == 0 {
        return false;
    }
    let sprite_durs: Vec<i64> = sprite.durations_ms.iter().map(|&d| i64::from(d)).collect();
    let pose_durs: Vec<i64> = baked
        .frames
        .iter()
        .map(|f| i64::from(f.duration_ms))
        .collect();
    let sprite_ms: i64 = sprite_durs.iter().map(|d| (*d).max(0)).sum();
    let pose_ms: i64 = pose_durs.iter().map(|d| (*d).max(0)).sum();
    if sprite_ms <= 0 || pose_ms <= 0 {
        return false;
    }

    let sprite_forever = sprite.loop_count == 0;
    let pose_forever = baked.plays == 0;
    if sprite_forever != pose_forever {
        notes.push(
            "animation: a sprite animation and a transform animation, only one of which ends, are not combined"
                .to_owned(),
        );
        return false;
    }

    let (sprite_end, pose_end, total) = if sprite_forever {
        let total = sprite_ms / gcd(sprite_ms, pose_ms) * pose_ms;
        (total, total, total)
    } else {
        let se = sprite_ms * i64::from(sprite.loop_count);
        let pe = pose_ms * i64::from(baked.plays);
        (se, pe, se.max(pe))
    };
    if total > MAX_COMBINED_MS {
        notes.push(
            "animation: a sprite animation and a transform animation that take more than 10 s together are not combined"
                .to_owned(),
        );
        return false;
    }

    // every moment one of them changes
    let mut cuts: Vec<i64> = vec![0];
    let mut add_cuts = |durs: &[i64], period: i64, end: i64| {
        let mut start = 0;
        while start < end {
            let mut at = start;
            for d in durs {
                at += (*d).max(0);
                if at < end {
                    cuts.push(at);
                }
            }
            start += period;
        }
        if end < total {
            cuts.push(end);
        }
    };
    add_cuts(&sprite_durs, sprite_ms, sprite_end);
    add_cuts(&pose_durs, pose_ms, pose_end);
    cuts.sort_unstable();
    cuts.dedup();

    let mut kept: Vec<i64> = vec![0];
    for cut in cuts {
        let last = kept.last().copied().unwrap_or(0);
        if cut - last >= MIN_COMBINED_FRAME_MS && total - cut >= MIN_COMBINED_FRAME_MS {
            kept.push(cut);
        }
    }
    kept.push(total);

    let mut offsets: Vec<Point> = Vec::new();
    let mut durations: Vec<i32> = Vec::new();
    let mut poses: Vec<SpritePose> = Vec::new();
    let rest_pose = pose_of(&baked.rest, bx);
    for w in kept.windows(2) {
        let at = w[0];
        let sprite_index = locate(&sprite_durs, sprite_ms, sprite_end, at);
        let pose_index = locate(&pose_durs, pose_ms, pose_end, at);
        let offset = if sprite_index < sprite_count {
            sprite.offsets[sprite_index]
        } else {
            sprite.rest_offset
        };
        let pose = if pose_index < pose_count {
            pose_of(&baked.frames[pose_index].state, bx)
        } else {
            rest_pose.clone()
        };
        let duration = i32::try_from(w[1] - w[0]).unwrap_or(i32::MAX);
        if !poses.is_empty() && offsets.last() == Some(&offset) && poses.last() == Some(&pose) {
            if let Some(last) = durations.last_mut() {
                *last = last.saturating_add(duration);
            }
            continue;
        }
        offsets.push(offset);
        durations.push(duration);
        poses.push(pose);
    }

    sprite.offsets = offsets;
    sprite.durations_ms = durations;
    sprite.poses = poses;
    // the poses carry the element's filters
    sprite.filters.clear();
    sprite.loop_count = if sprite_forever { 0 } else { 1 };
    sprite.rest_pose = rest_pose;
    true
}
