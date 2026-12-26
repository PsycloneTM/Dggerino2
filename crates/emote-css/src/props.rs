// SPDX-License-Identifier: MIT
//! The first part of the "Values" section of `DggEmoteCss.cpp`: limits, `var()` expansion,
//! `steps()`, the `animation` shorthand, property setting, `background-position`, filter
//! parsing and the helpers that read keyframe stops.

use std::collections::HashMap;

use crate::anim::parse_declaration;
use crate::geometry::{clip_px, matrix_of};
use crate::lex::{
    Decl, parse_length_px, parse_number, parse_number_at, parse_time_ms, part, split_top_level,
    split_whitespace, tail, to_lower, trim,
};
use crate::selector::KeyframeStop;
use crate::sprite::{SpriteColorFilter, SpriteFilterKind, SpritePose};
use crate::text::split_space;
use crate::values::{BoxSize, Computed, FilterFn, Matrix, Value};

/// An animation with more steps than this isn't a sprite animation we want to cut up.
pub(crate) const MAX_STEPS: i32 = 1000;

/// The biggest frame, canvas or image layer box (px) we draw.
pub(crate) const MAX_PIXELS: f64 = 2048.0;

/// The biggest side `background-size` may scale the sheet to.
pub(crate) const MAX_SHEET_SIDE: f64 = 16384.0;
/// The biggest area `background-size` may scale the sheet to.
pub(crate) const MAX_SHEET_AREA: f64 = 16.0 * 1024.0 * 1024.0;

/// Whether a sheet of this size is one we scale to.
pub(crate) fn sheet_size_ok(width: f64, height: f64) -> bool {
    width >= 1.0
        && height >= 1.0
        && width <= MAX_SHEET_SIDE
        && height <= MAX_SHEET_SIDE
        && width * height <= MAX_SHEET_AREA
}

/// The longest animation duration (ms) that is taken as it is.
pub(crate) const MAX_DURATION_MS: f64 = 3_600_000.0;

/// Positions, offsets and margins are limited to +-this (px) before they are rounded.
pub(crate) const MAX_OFFSET_PX: f64 = 1e6;

/// The biggest font size (px) an overlay is drawn with.
pub(crate) const MAX_FONT_PX: f64 = 1024.0;

/// A transform with an entry bigger than this is not drawn.
pub(crate) const MAX_MATRIX_ENTRY: f64 = 1e6;

/// A glow reaches this far out of an emote at most (px).
pub(crate) const MAX_GLOW_MARGIN: i32 = 12;

/// How far a moved, turned or scaled pose may reach beyond the emote.
pub(crate) const MAX_POSE_MARGIN: i32 = 64;

/// How far the frames of a sprite animation may reach beyond the emote.
pub(crate) const MAX_OVERHANG_PX: f64 = 200.0;

/// `v` limited to +-`limit`. NaN gives 0.
pub(crate) fn clamp_px(v: f64, limit: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-limit, limit)
    }
}

/// `std::lround()` of the clamped value.
pub(crate) fn round_to_int(v: f64) -> i32 {
    // lround rounds half away from zero, like `f64::round`
    #[allow(clippy::cast_possible_truncation)]
    {
        clamp_px(v, MAX_OFFSET_PX).round() as i32
    }
}

/// The matrix as Qt gets it. A huge `scale()` or a bezier that runs away gives inf or NaN, which
/// isn't drawn at all: such a pose is the identity.
pub(crate) fn sane_matrix(m: &Matrix) -> [f64; 6] {
    let out = [m.a, m.b, m.c, m.d, m.e, m.f];
    if out
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_MATRIX_ENTRY)
    {
        out
    } else {
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    }
}

/// The properties of one rule, as the cascade left them (and the custom properties).
pub(crate) type Props = HashMap<String, String>;

/// The keyframes of a stylesheet by name.
pub(crate) type Keyframes = HashMap<String, Vec<KeyframeStop>>;

const MAX_VAR_EXPANSIONS: i32 = 2000;
const MAX_VAR_BYTES: usize = 64 * 1024;

/// A stylesheet can make `var()` expand exponentially, so the work is bounded.
#[derive(Default)]
struct VarBudget {
    expansions: i32,
    bytes: usize,
}

fn find_var_function(value: &str, from: usize) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut i = from;
    let mut quote = 0u8;
    let mut escaped = false;

    while i < bytes.len() {
        let byte = bytes[i];
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == quote || byte == b'\n' || byte == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }

        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if byte == b'\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if byte == b'\'' || byte == b'"' {
            quote = byte;
            i += 1;
            continue;
        }

        let is_var = bytes.get(i..i.saturating_add(4)).is_some_and(|candidate| {
            candidate[..3].eq_ignore_ascii_case(b"var") && candidate[3] == b'('
        });
        let has_identifier_before =
            i > 0 && (crate::lex::is_ident_char(bytes[i - 1]) || bytes[i - 1] == b'\\');
        if is_var && !has_identifier_before {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Whether `value` contains an actual CSS `var()` function (not the same text inside a string).
pub(crate) fn contains_var_function(value: &str) -> bool {
    find_var_function(value, 0).is_some()
}

fn matching_paren(value: &str, open: usize) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut i = open;
    let mut depth = 0usize;
    let mut quote = 0u8;
    let mut escaped = false;

    while i < bytes.len() {
        let byte = bytes[i];
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == quote || byte == b'\n' || byte == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if byte == b'\\' {
            escaped = true;
        } else if byte == b'\'' || byte == b'"' {
            quote = byte;
        } else if byte == b'(' {
            depth += 1;
        } else if byte == b')' {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn top_level_comma(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut depth = 0usize;
    let mut quote = 0u8;
    let mut escaped = false;
    for (i, &byte) in bytes.iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == quote || byte == b'\n' || byte == b'\r' {
                quote = 0;
            }
            continue;
        }
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'\'' || byte == b'"' {
            quote = byte;
        } else if byte == b'(' || byte == b'[' {
            depth += 1;
        } else if byte == b')' || byte == b']' {
            depth = depth.saturating_sub(1);
        } else if byte == b',' && depth == 0 {
            return Some(i);
        }
    }
    None
}

fn resolve_vars_budgeted(
    value: &str,
    props: &Props,
    depth: i32,
    budget: &mut VarBudget,
) -> Option<String> {
    // A bounded depth prevents cyclic variables from exhausting the stack. The expansion and
    // output budgets below also cap pathological but acyclic input.
    if depth > 64 || value.len() > MAX_VAR_BYTES {
        return None;
    }
    let mut out = String::with_capacity(value.len());
    let mut cursor = 0;

    while let Some(at) = find_var_function(value, cursor) {
        out.push_str(part(value, cursor, at));
        let close = matching_paren(value, at + 3)?;
        budget.expansions += 1;
        if budget.expansions > MAX_VAR_EXPANSIONS {
            return None;
        }

        let inner = part(value, at + 4, close);
        let comma = top_level_comma(inner);
        let name = trim(part(inner, 0, comma.unwrap_or(inner.len())));
        if !name.starts_with("--") || name.len() <= 2 {
            return None;
        }
        // A defined custom property can still be invalid (for example, a dependency cycle). In
        // that case CSS uses the var() fallback just as it does for an undefined property.
        let replacement = props
            .get(name)
            .and_then(|found| resolve_vars_budgeted(found, props, depth + 1, budget))
            .or_else(|| {
                comma.and_then(|comma| {
                    resolve_vars_budgeted(trim(tail(inner, comma + 1)), props, depth + 1, budget)
                })
            })?;
        budget.bytes = budget.bytes.saturating_add(replacement.len());
        if budget.bytes > MAX_VAR_BYTES {
            return None;
        }
        out.push_str(&replacement);
        if out.len() > MAX_VAR_BYTES {
            return None;
        }
        cursor = close + 1;
    }
    out.push_str(tail(value, cursor));
    (out.len() <= MAX_VAR_BYTES).then_some(out)
}

/// Replaces `var(--x, fallback)`. `None` if a variable is neither defined nor has a fallback, or
/// if the expansion is absurdly large.
pub(crate) fn resolve_vars(value: &str, props: &Props) -> Option<String> {
    resolve_vars_budgeted(value, props, 0, &mut VarBudget::default())
}

/// A time or a `calc()` of times and numbers, in ms (`calc(.035s * 57)`).
pub(crate) fn eval_duration_ms(value: &str, props: &Props) -> Option<f64> {
    let resolved = resolve_vars(value, props)?;
    parse_time_ms(trim(&resolved))
}

/// `steps()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Steps {
    pub count: i32,
    /// `jump-end` (the default) or `jump-start`.
    pub jump_start: bool,
}

pub(crate) fn parse_steps(timing: &str) -> Option<Steps> {
    let timing = to_lower(trim(timing));
    if timing == "step-start" {
        return Some(Steps {
            count: 1,
            jump_start: true,
        });
    }
    if timing == "step-end" {
        return Some(Steps {
            count: 1,
            jump_start: false,
        });
    }
    if !timing.starts_with("steps(") || !timing.ends_with(')') {
        return None;
    }
    let args = split_top_level(part(&timing, 6, timing.len() - 1), b',');
    if args.is_empty() || args.len() > 2 {
        return None;
    }
    let count = parse_number(&args[0])?;
    if count < 1.0 || count != count.floor() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let mut steps = Steps {
        count: count.min(1e6) as i32,
        jump_start: false,
    };
    if args.len() == 2 {
        let jump = to_lower(trim(&args[1]));
        if jump == "jump-start" || jump == "start" {
            steps.jump_start = true;
        } else if jump != "jump-end" && jump != "end" {
            return None; // jump-none and jump-both
        }
    }
    Some(steps)
}

/// `animation` is a shorthand: it sets every longhand, so whatever an earlier rule set for the
/// ones it doesn't mention is reset.
fn expand_animation(props: &mut Props, value: &str) {
    let set = |props: &mut Props, k: &str, v: &str| {
        props.insert(k.to_owned(), v.to_owned());
    };
    set(props, "animation-name", "none");
    set(props, "animation-duration", "0s");
    set(props, "animation-timing-function", "ease");
    set(props, "animation-iteration-count", "1");
    set(props, "animation-fill-mode", "none");
    set(props, "animation-direction", "normal");
    set(props, "animation-delay", "0s");

    // Only one animation of a list is looked at: the first, unless a later one steps through
    // the sprite sheet and the first doesn't (KYSNOW).
    let entries = split_top_level(value, b',');
    let has_steps_timing = |entry: &str| {
        split_space(entry)
            .iter()
            .any(|token| to_lower(token).starts_with("steps("))
    };
    let mut chosen = 0;
    if !has_steps_timing(&entries[0]) {
        for (i, entry) in entries.iter().enumerate().skip(1) {
            if has_steps_timing(entry) {
                chosen = i;
                break;
            }
        }
    }
    let first_raw = &entries[chosen];

    // `var(--t-NoTears)` stands for a time (or anything else), so it is replaced before the
    // entry is split into tokens; a variable that can't be resolved is left out rather than
    // taken for the animation's name
    let first = resolve_vars(first_raw, props).unwrap_or_else(|| first_raw.clone());

    let mut duration_seen = false;
    for token in split_space(&first) {
        let lower = to_lower(token);
        if contains_var_function(token) {
            continue;
        }
        if lower.starts_with("calc(") || parse_time_ms(token).is_some() {
            if duration_seen {
                set(props, "animation-delay", token);
            } else {
                set(props, "animation-duration", token);
                duration_seen = true;
            }
        } else if lower.starts_with("steps(")
            || lower.starts_with("cubic-bezier(")
            || matches!(
                lower.as_str(),
                "ease"
                    | "ease-in"
                    | "ease-out"
                    | "ease-in-out"
                    | "linear"
                    | "step-start"
                    | "step-end"
            )
        {
            set(props, "animation-timing-function", token);
        } else if lower == "infinite" || parse_number(token).is_some() {
            set(props, "animation-iteration-count", token);
        } else if matches!(lower.as_str(), "forwards" | "backwards" | "both") {
            set(props, "animation-fill-mode", &lower);
        } else if matches!(
            lower.as_str(),
            "normal" | "reverse" | "alternate" | "alternate-reverse"
        ) {
            set(props, "animation-direction", &lower);
        } else if lower != "none" {
            set(props, "animation-name", token);
        }
    }
}

/// Sets one property the way the cascade does (shorthands expand).
pub(crate) fn set_property(props: &mut Props, name: &str, value: &str) {
    if name == "animation" {
        expand_animation(props, value);
        // the whole list, for the baking of transform/filter animations (the expanded
        // properties only keep the first animation)
        props.insert("animation-raw".to_owned(), value.to_owned());
        // the shorthand resets the delay a longhand set before it
        props.remove("animation-delay-override");
        props.remove("animation-direction-override");
        return;
    }
    if name == "animation-direction" && props.contains_key("animation-raw") {
        // `animation: ...;` followed by `animation-direction: reverse;` keeps the list and only
        // changes the direction, which is applied to the parsed list
        props.insert("animation-direction-override".to_owned(), value.to_owned());
        props.insert(name.to_owned(), value.to_owned());
        return;
    }
    if name == "animation-delay" && props.contains_key("animation-raw") {
        props.insert("animation-delay-override".to_owned(), value.to_owned());
        props.insert(name.to_owned(), value.to_owned());
        return;
    }
    if name.starts_with("animation-")
        && name != "animation-raw"
        && name != "animation-delay-override"
        && name != "animation-direction-override"
    {
        // a longhand changes what the shorthand said, so the raw list is no longer what applies
        props.remove("animation-raw");
        props.remove("animation-delay-override");
        props.remove("animation-direction-override");
    }

    if name == "background-position" {
        let tokens = split_whitespace(value);
        let is_vertical =
            |t: &str| t.eq_ignore_ascii_case("top") || t.eq_ignore_ascii_case("bottom");
        let is_horizontal =
            |t: &str| t.eq_ignore_ascii_case("left") || t.eq_ignore_ascii_case("right");
        let mut put = |x: &str, y: &str| {
            props.insert("background-position-x".to_owned(), x.to_owned());
            props.insert("background-position-y".to_owned(), y.to_owned());
        };
        match tokens.len() {
            1 => {
                // the missing one defaults to `center`
                if is_vertical(&tokens[0]) {
                    put("50%", &tokens[0]);
                } else {
                    put(&tokens[0], "50%");
                }
            }
            2 => {
                if is_vertical(&tokens[0]) || is_horizontal(&tokens[1]) {
                    put(&tokens[1], &tokens[0]);
                } else {
                    put(&tokens[0], &tokens[1]);
                }
            }
            // edge offsets (`right 4px top 2px`) aren't used by DGG
            _ => put("unsupported", "unsupported"),
        }
        return;
    }

    props.insert(name.to_owned(), value.to_owned());
}

/// Re-expands a shorthand after the complete declaration cascade is known. CSS custom properties
/// are resolved at computed-value time, so their declaration order must not affect `animation`.
pub(crate) fn finalize_animation_shorthand(props: &mut Props) {
    let Some(raw) = props.get("animation-raw").cloned() else {
        return;
    };
    let direction_override = props.get("animation-direction-override").cloned();
    let delay_override = props.get("animation-delay-override").cloned();
    expand_animation(props, &raw);
    if let Some(direction) = direction_override {
        props.insert("animation-direction".to_owned(), direction.clone());
        props.insert("animation-direction-override".to_owned(), direction);
    }
    if let Some(delay) = delay_override {
        props.insert("animation-delay".to_owned(), delay.clone());
        props.insert("animation-delay-override".to_owned(), delay);
    }
    props.insert("animation-raw".to_owned(), raw);
}

/// The value of `background-position` along one axis in pixels, as CSS computes it.
/// Keywords and percentages are relative to the free space, `frame - sheet`.
pub(crate) fn position_px(raw: &str, props: &Props, frame: f64, sheet: f64) -> Option<f64> {
    let resolved = resolve_vars(raw, props)?;
    let value = to_lower(trim(&resolved));

    let mut fraction = -1.0;
    if value == "left" || value == "top" {
        fraction = 0.0;
    } else if value == "center" {
        fraction = 0.5;
    } else if value == "right" || value == "bottom" {
        fraction = 1.0;
    } else if value.ends_with('%') {
        let percent = parse_number(part(&value, 0, value.len() - 1))?;
        fraction = percent / 100.0;
    }

    if fraction >= 0.0 || value.ends_with('%') {
        if sheet <= 0.0 {
            return Some(0.0); // size of the image not known
        }
        return Some((frame - sheet) * fraction);
    }
    parse_length_px(&value)
}

/// `FilterFn` to `SpriteColorFilter`.
pub(crate) fn to_sprite_filter(f: &FilterFn) -> SpriteColorFilter {
    SpriteColorFilter {
        kind: f.kind,
        amount: f.amount,
        shadow_x: f.x,
        shadow_y: f.y,
        shadow_blur: f.blur,
        shadow_rgba: f.rgba,
    }
}

/// `SpriteColorFilter` to `FilterFn`.
pub(crate) fn to_anim_filter(f: &SpriteColorFilter) -> FilterFn {
    FilterFn {
        kind: f.kind,
        amount: f.amount,
        x: f.shadow_x,
        y: f.shadow_y,
        blur: f.shadow_blur,
        rgba: f.shadow_rgba,
    }
}

/// Parses a `filter` value into `out`; what isn't understood is named in `ignored`.
pub(crate) fn parse_filters(
    raw: &str,
    props: &Props,
    out: &mut Vec<SpriteColorFilter>,
    ignored: &mut Vec<String>,
) {
    use SpriteFilterKind as Kind;

    let Some(resolved) = resolve_vars(raw, props) else {
        ignored.push("filter".to_owned());
        return;
    };
    let value = trim(&resolved);
    if to_lower(value) == "none" {
        return;
    }
    let b = value.as_bytes();

    let mut i = 0;
    while i < b.len() {
        while i < b.len() && crate::lex::is_space(b[i]) {
            i += 1;
        }
        if i >= b.len() {
            break;
        }

        let Some(open_rel) = tail(value, i).find('(') else {
            ignored.push("filter".to_owned());
            return;
        };
        let open = i + open_rel;
        let mut depth = 0;
        let mut close = open;
        while close < b.len() {
            if b[close] == b'(' {
                depth += 1;
            } else if b[close] == b')' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            close += 1;
        }
        if close >= b.len() {
            ignored.push("filter".to_owned());
            return;
        }

        let name = to_lower(trim(part(value, i, open)));
        let args = trim(part(value, open + 1, close));
        i = close + 1;

        let mut filter = SpriteColorFilter::default();
        match name.as_str() {
            "brightness" => filter.kind = Kind::Brightness,
            "contrast" => filter.kind = Kind::Contrast,
            "saturate" => filter.kind = Kind::Saturate,
            "grayscale" => filter.kind = Kind::Grayscale,
            "sepia" => filter.kind = Kind::Sepia,
            "invert" => filter.kind = Kind::Invert,
            "opacity" => filter.kind = Kind::Opacity,
            "hue-rotate" => filter.kind = Kind::HueRotate,
            "drop-shadow" => {
                let parsed = parse_declaration("filter", &format!("drop-shadow({args})"));
                match parsed {
                    Some((_, Value::Filter(list))) if list.len() == 1 => {
                        out.push(to_sprite_filter(&list[0]));
                    }
                    _ => ignored.push("filter drop-shadow".to_owned()),
                }
                continue;
            }
            _ => {
                ignored.push(format!("filter {name}"));
                continue;
            }
        }

        if filter.kind == Kind::HueRotate {
            filter.amount = 0.0;
            if !args.is_empty() {
                let mut pos = 0;
                let Some(number) = parse_number_at(args, &mut pos) else {
                    ignored.push(format!("filter {name}"));
                    continue;
                };
                let unit = to_lower(tail(args, pos));
                if unit == "deg" || (unit.is_empty() && number == 0.0) {
                    filter.amount = number;
                } else if unit == "rad" {
                    filter.amount = number * 180.0 / std::f64::consts::PI;
                } else if unit == "grad" {
                    filter.amount = number * 0.9;
                } else if unit == "turn" {
                    filter.amount = number * 360.0;
                } else {
                    ignored.push(format!("filter {name}"));
                    continue;
                }
            }
        } else if !args.is_empty() {
            let mut pos = 0;
            let number = parse_number_at(args, &mut pos);
            let unit = to_lower(tail(args, pos));
            let Some(number) = number else {
                ignored.push(format!("filter {name}"));
                continue;
            };
            if !unit.is_empty() && unit != "%" {
                ignored.push(format!("filter {name}"));
                continue;
            }
            filter.amount = if unit == "%" { number / 100.0 } else { number };
        }
        out.push(filter);
    }
}

/// The `background-position` x value of a keyframe stop, if it has one. The second element says
/// whether the stop sets one at all, the first whether it could be evaluated.
pub(crate) fn keyframe_position_x(
    stops: &[KeyframeStop],
    percent: f64,
    props: &Props,
    frame: f64,
    sheet: f64,
) -> (Option<f64>, bool) {
    let mut found = false;
    let mut raw = String::new();
    for stop in stops {
        if stop.percent != percent {
            continue;
        }
        for decl in &stop.decls {
            if decl.name == "background-position" {
                let tokens = split_whitespace(&decl.value);
                if !tokens.is_empty() {
                    // `top left`: with a vertical keyword first, x is the second value
                    let first = to_lower(&tokens[0]);
                    raw = if first == "top" || first == "bottom" {
                        tokens
                            .get(1)
                            .cloned()
                            .unwrap_or_else(|| "center".to_owned())
                    } else {
                        tokens[0].clone()
                    };
                    found = true;
                }
            } else if decl.name == "background-position-x" {
                raw = decl.value.clone();
                found = true;
            }
        }
    }
    if !found {
        return (None, false);
    }
    (position_px(&raw, props, frame, sheet), true)
}

/// Whether a keyframe stop says anything about the sprite sheet.
pub(crate) fn touches_background(stop: &KeyframeStop) -> bool {
    stop.decls
        .iter()
        .any(|d| to_lower(&d.name).starts_with("background"))
}

/// The properties a pose can show.
pub(crate) fn is_pose_property(name: &str) -> bool {
    matches!(
        to_lower(name).as_str(),
        "transform"
            | "translate"
            | "rotate"
            | "scale"
            | "opacity"
            | "filter"
            | "transform-origin"
            | "clip-path"
    )
}

/// The last declaration of `name` (case-insensitive) in the stops at `percent`.
fn last_decl_at<'a>(stops: &'a [KeyframeStop], percent: f64, name: &str) -> Option<&'a Decl> {
    let mut found = None;
    for stop in stops {
        if stop.percent != percent {
            continue;
        }
        for decl in &stop.decls {
            if to_lower(&decl.name) == name {
                found = Some(decl);
            }
        }
    }
    found
}

/// How far the box of an animation's keyframe starts left of the emote's own box: `margin-left`
/// of the stop at `percent`, against the `rest` margin the emote has by itself. 0 if the stop
/// doesn't say.
pub(crate) fn keyframe_box_shift(
    stops: &[KeyframeStop],
    percent: f64,
    props: &Props,
    rest: f64,
) -> f64 {
    let Some(decl) = last_decl_at(stops, percent, "margin-left") else {
        return 0.0;
    };
    let resolved = resolve_vars(&decl.value, props);
    let Some(margin) = parse_length_px(resolved.as_deref().unwrap_or(&decl.value)) else {
        return 0.0;
    };
    let shift = rest - margin;
    if shift.is_finite() {
        shift.clamp(-MAX_OFFSET_PX, MAX_OFFSET_PX)
    } else {
        0.0
    }
}

/// The `width` of the keyframe stop at `percent`, if it has one that is a length.
pub(crate) fn keyframe_box_width(
    stops: &[KeyframeStop],
    percent: f64,
    props: &Props,
) -> Option<f64> {
    let decl = last_decl_at(stops, percent, "width")?;
    let resolved = resolve_vars(&decl.value, props);
    let width = parse_length_px(resolved.as_deref().unwrap_or(&decl.value))?;
    width.is_finite().then_some(width)
}

/// What the animation engine's state is as a pose.
pub(crate) fn pose_of(state: &Computed, bx: &BoxSize) -> SpritePose {
    let mut pose = SpritePose {
        matrix: sane_matrix(&matrix_of(state, bx)),
        opacity: if state.opacity.is_finite() {
            state.opacity
        } else {
            1.0
        },
        filters: state.filter.iter().map(to_sprite_filter).collect(),
        clip: clip_px(&state.clip, bx),
    };
    if !pose
        .clip
        .iter()
        .all(|(x, y)| x.is_finite() && y.is_finite())
    {
        pose.clip.clear(); // no clip at all rather than a broken one
    }
    pose
}
