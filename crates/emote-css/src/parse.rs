// SPDX-License-Identifier: MIT
//! Parsing of property values (port of the "Parsing the property values" section of
//! `DggCssAnimation.cpp`).

use crate::text::{
    call_args, clamp, lower, parse_angle_deg, parse_dimension, parse_number, split_space,
    split_top, trim,
};
use crate::values::{
    Clip, Content, FilterFn, FilterKind, FilterList, LenOrAuto, Length, Origin, Prop, Shadow,
    ShadowList, TransformFn, TransformKind, TransformList,
};

/// A length in px or % (a bare 0 too).
pub(crate) fn parse_length(s: &str) -> Option<Length> {
    let (v, unit) = parse_dimension(s)?;
    match unit.as_str() {
        "px" => Some(Length::px(v)),
        "%" => Some(Length::pct(v)),
        "" if v == 0.0 => Some(Length::px(0.0)),
        _ => None,
    }
}

/// `auto`, or a length in px or % (a bare 0 too).
pub(crate) fn parse_len_or_auto(text: &str) -> Option<LenOrAuto> {
    let text = trim(text);
    if lower(text) == "auto" {
        return Some(LenOrAuto::default());
    }
    parse_length(text).map(LenOrAuto::of)
}

/// `normal`/`initial`, a length, a percentage or a bare number (a multiple of the font size, kept
/// as a percentage).
pub(crate) fn parse_line_height(text: &str) -> Option<LenOrAuto> {
    let text = trim(text);
    let l = lower(text);
    if l == "normal" || l == "initial" {
        return Some(LenOrAuto::default());
    }
    if let Some(length) = parse_length(text) {
        return Some(LenOrAuto::of(length));
    }
    match parse_number(text) {
        Some(n) if n >= 0.0 => Some(LenOrAuto::of(Length::pct(n * 100.0))),
        _ => None,
    }
}

fn hex_digit(c: u8) -> Option<u32> {
    char::from(c).to_digit(16)
}

/// A CSS colour (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (comma separated),
/// `transparent`, `black`, `white`) as r, g, b in 0..255 and alpha in 0..1.
#[must_use]
pub fn parse_color_value(text: &str) -> Option<[f64; 4]> {
    let text = trim(text);
    let l = lower(text);
    match l.as_str() {
        "transparent" => return Some([0.0, 0.0, 0.0, 0.0]),
        "black" => return Some([0.0, 0.0, 0.0, 1.0]),
        "white" => return Some([255.0, 255.0, 255.0, 1.0]),
        _ => {}
    }
    if let Some(digits) = text.strip_prefix('#') {
        let d = digits.as_bytes();
        let mut v = [0u32; 8];
        for (i, &c) in d.iter().enumerate() {
            if i >= v.len() {
                return None;
            }
            v[i] = hex_digit(c)?;
        }
        let f = |x: u32| f64::from(x);
        return match d.len() {
            3 | 4 => Some([
                f(v[0] * 17),
                f(v[1] * 17),
                f(v[2] * 17),
                if d.len() == 4 {
                    f(v[3] * 17) / 255.0
                } else {
                    1.0
                },
            ]),
            6 | 8 => Some([
                f(v[0] * 16 + v[1]),
                f(v[2] * 16 + v[3]),
                f(v[4] * 16 + v[5]),
                if d.len() == 8 {
                    f(v[6] * 16 + v[7]) / 255.0
                } else {
                    1.0
                },
            ]),
            _ => None,
        };
    }
    for name in ["rgba", "rgb"] {
        if let Some(args) = call_args(text, name) {
            let parts = split_top(args, b',');
            if parts.len() != 3 && parts.len() != 4 {
                return None;
            }
            let mut out = [0.0, 0.0, 0.0, 1.0];
            for i in 0..3 {
                out[i] = clamp(parse_number(parts[i])?, 0.0, 255.0);
            }
            if parts.len() == 4 {
                out[3] = clamp(parse_number(parts[3])?, 0.0, 1.0);
            }
            return Some(out);
        }
    }
    None
}

/// `none`, or a comma separated list of `[inset] <x> <y> [<blur> [<spread>]] [<color>]`.
pub(crate) fn parse_shadow_list(text: &str) -> Option<ShadowList> {
    let text = trim(text);
    if lower(text) == "none" {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for entry in split_top(text, b',') {
        let mut shadow = Shadow::default();
        let mut numbers: Vec<f64> = Vec::new();
        let mut have_color = false;
        for token in split_space(entry) {
            if lower(token) == "inset" {
                shadow.inset = true;
            } else if let Some(length) = parse_length(token) {
                if length.percent {
                    return None;
                }
                numbers.push(length.value);
            } else {
                let color = parse_color_value(token)?;
                if have_color {
                    return None;
                }
                shadow.rgba = color;
                have_color = true;
            }
        }
        if numbers.len() < 2 || numbers.len() > 4 {
            return None;
        }
        shadow.x = numbers[0];
        shadow.y = numbers[1];
        shadow.blur = numbers.get(2).map_or(0.0, |b| b.max(0.0));
        shadow.spread = numbers.get(3).copied().unwrap_or(0.0);
        out.push(shadow);
    }
    Some(out)
}

/// `none`, `normal`, or one quoted string (with CSS escapes).
pub(crate) fn parse_content(text: &str) -> Option<Content> {
    let text = trim(text);
    let l = lower(text);
    if l == "none" || l == "normal" {
        return Some(Content::default());
    }
    let b = text.as_bytes();
    if b.len() < 2 || (b[0] != b'"' && b[0] != b'\'') || b[b.len() - 1] != b[0] {
        return None;
    }
    let quote = char::from(b[0]);
    let inner: Vec<char> = text[1..text.len() - 1].chars().collect();
    let mut out = String::new();
    let hex = |c: char| c.to_digit(16);
    let mut i = 0;
    while i < inner.len() {
        let c = inner[i];
        if c == quote {
            return None; // several strings
        }
        if c != '\\' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= inner.len() {
            return None;
        }
        if hex(inner[i]).is_some() {
            let mut cp: u32 = 0;
            let mut digits = 0;
            while i < inner.len() && digits < 6 {
                let Some(d) = hex(inner[i]) else { break };
                cp = cp * 16 + d;
                i += 1;
                digits += 1;
            }
            if i < inner.len() && inner[i].is_ascii() && crate::text::is_space(inner[i] as u8) {
                i += 1;
            }
            // `cp == 0`, too large or a surrogate: what CSS says for these
            out.push(char::from_u32(cp).filter(|_| cp != 0).unwrap_or('\u{FFFD}'));
        } else {
            // a line continuation drops the newline
            if inner[i] != '\n' {
                out.push(inner[i]);
            }
            i += 1;
        }
    }
    Some(Content {
        none: false,
        text: out,
    })
}

fn parse_transform_fn(name: &str, args: &[&str]) -> Option<TransformFn> {
    let mut fn_ = TransformFn::default();
    let length = |index: usize| -> Option<Length> {
        if index < args.len() {
            parse_length(args[index])
        } else {
            Some(Length::default())
        }
    };
    let number = |index: usize| -> Option<f64> {
        if index < args.len() {
            parse_number(args[index])
        } else {
            None
        }
    };

    match name {
        "translate" | "translatex" | "translatey" | "translate3d" => {
            fn_.kind = TransformKind::Translate;
            if name == "translatey" {
                let y = length(0)?;
                if args.len() != 1 {
                    return None;
                }
                fn_.y = y;
            } else {
                let x = length(0);
                let y = length(1);
                let expected = if name == "translate3d" { 3 } else { 2 };
                if args.is_empty()
                    || args.len() > expected
                    || (name == "translatex" && args.len() != 1)
                    || (name == "translate3d" && args.len() != 3)
                {
                    return None;
                }
                let (x, y) = (x?, y?);
                if name == "translate3d" {
                    let z = length(2)?;
                    if z.value != 0.0 {
                        return None;
                    }
                }
                fn_.x = x;
                fn_.y = y;
            }
        }
        "rotate" | "rotatez" | "rotate3d" => {
            fn_.kind = TransformKind::Rotate;
            let mut sign = 1.0;
            let angle;
            if name == "rotate3d" {
                // only a turn around the z axis is a flat rotation
                let (x, y, z) = (number(0), number(1), number(2));
                if args.len() != 4 {
                    return None;
                }
                let (x, y, z) = (x?, y?, z?);
                if x != 0.0 || y != 0.0 || z == 0.0 {
                    return None;
                }
                sign = if z > 0.0 { 1.0 } else { -1.0 };
                angle = parse_angle_deg(args[3]);
            } else {
                angle = if args.len() == 1 {
                    parse_angle_deg(args[0])
                } else {
                    None
                };
            }
            fn_.n[0] = sign * angle?;
        }
        "scale" | "scalex" | "scaley" | "scale3d" => {
            fn_.kind = TransformKind::Scale;
            fn_.n[0] = 1.0;
            fn_.n[1] = 1.0;
            if name == "scalex" || name == "scaley" {
                let v = if args.len() == 1 { number(0) } else { None }?;
                fn_.n[usize::from(name != "scalex")] = v;
            } else if name == "scale3d" {
                let (x, y, z) = (number(0), number(1), number(2));
                if args.len() != 3 {
                    return None;
                }
                let (x, y, z) = (x?, y?, z?);
                if z != 1.0 {
                    return None;
                }
                fn_.n[0] = x;
                fn_.n[1] = y;
            } else {
                let x = number(0);
                let y = if args.len() > 1 { number(1) } else { x };
                if args.is_empty() || args.len() > 2 {
                    return None;
                }
                fn_.n[0] = x?;
                fn_.n[1] = y?;
            }
        }
        "skew" | "skewx" | "skewy" => {
            fn_.kind = TransformKind::Skew;
            if name == "skew" {
                if args.is_empty() || args.len() > 2 {
                    return None;
                }
                let x = parse_angle_deg(args[0]);
                let y = if args.len() > 1 {
                    parse_angle_deg(args[1])
                } else {
                    Some(0.0)
                };
                fn_.n[0] = x?;
                fn_.n[1] = y?;
            } else {
                let v = if args.len() == 1 {
                    parse_angle_deg(args[0])
                } else {
                    None
                }?;
                fn_.n[usize::from(name != "skewx")] = v;
            }
        }
        "matrix" => {
            fn_.kind = TransformKind::Matrix;
            if args.len() != 6 {
                return None;
            }
            for (slot, arg) in fn_.n.iter_mut().zip(args.iter()) {
                *slot = parse_number(arg)?;
            }
        }
        _ => return None,
    }
    Some(fn_)
}

/// A `transform` value: `none` or a list of 2D functions.
pub(crate) fn parse_transform_list(text: &str) -> Option<TransformList> {
    let text = trim(text);
    if lower(text) == "none" {
        return Some(Vec::new());
    }
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && crate::text::is_space(b[i]) {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let open = i + text[i..].find('(')?;
        let mut depth = 0i32;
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
            return None;
        }
        let name = lower(trim(&text[i..open]));
        let args = split_top(&text[open + 1..close], b',');
        i = close + 1;
        out.push(parse_transform_fn(&name, &args)?);
    }
    Some(out)
}

/// `translate: 10px 20px`, `rotate: 45deg`, `scale: 1.5 2` (space separated).
pub(crate) fn parse_individual(prop: Prop, text: &str) -> Option<TransformList> {
    let text = trim(text);
    if lower(text) == "none" {
        return Some(Vec::new());
    }
    let parts = split_space(text);
    let mut fn_ = TransformFn::default();
    if prop == Prop::Translate {
        fn_.kind = TransformKind::Translate;
        if parts.is_empty() || parts.len() > 2 {
            return None;
        }
        let x = parse_length(parts[0]);
        let y = if parts.len() > 1 {
            parse_length(parts[1])
        } else {
            Some(Length::default())
        };
        fn_.x = x?;
        fn_.y = y?;
    } else if prop == Prop::Rotate {
        fn_.kind = TransformKind::Rotate;
        let a = if parts.len() == 1 {
            parse_angle_deg(parts[0])
        } else {
            None
        };
        fn_.n[0] = a?;
    } else {
        fn_.kind = TransformKind::Scale;
        if parts.is_empty() || parts.len() > 2 {
            return None;
        }
        let factor = |s: &str| -> Option<f64> {
            if let Some(p) = s.strip_suffix('%') {
                return parse_number(p).map(|v| v / 100.0);
            }
            parse_number(s)
        };
        let x = factor(parts[0]);
        let y = if parts.len() > 1 { factor(parts[1]) } else { x };
        fn_.n[0] = x?;
        fn_.n[1] = y?;
    }
    Some(vec![fn_])
}

/// A `filter` value: `none` or colour functions and `drop-shadow()`.
pub(crate) fn parse_filter_list(text: &str) -> Option<FilterList> {
    let text = trim(text);
    if lower(text) == "none" {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in split_space(text) {
        let open = part.find('(')?;
        if !part.ends_with(')') {
            return None;
        }
        let name = lower(trim(&part[..open]));
        let arg = trim(&part[open + 1..part.len() - 1]);

        let mut fn_ = FilterFn::default();
        if name == "drop-shadow" {
            fn_.kind = FilterKind::DropShadow;
            let mut lengths: Vec<f64> = Vec::new();
            let mut have_color = false;
            for token in split_space(arg) {
                let length = parse_length(token).filter(|l| !l.percent);
                if let Some(length) = length {
                    lengths.push(length.value);
                } else {
                    let color = parse_color_value(token).filter(|_| !have_color)?;
                    fn_.rgba = color;
                    have_color = true;
                }
            }
            if lengths.len() < 2 || lengths.len() > 3 {
                return None;
            }
            fn_.x = lengths[0];
            fn_.y = lengths[1];
            fn_.blur = lengths.get(2).map_or(0.0, |b| b.max(0.0));
            out.push(fn_);
            continue;
        }
        if name == "hue-rotate" {
            fn_.kind = FilterKind::HueRotate;
            fn_.amount = if arg.is_empty() {
                0.0
            } else {
                parse_angle_deg(arg)?
            };
            out.push(fn_);
            continue;
        }

        fn_.kind = match name.as_str() {
            "brightness" => FilterKind::Brightness,
            "contrast" => FilterKind::Contrast,
            "saturate" => FilterKind::Saturate,
            "grayscale" => FilterKind::Grayscale,
            "sepia" => FilterKind::Sepia,
            "invert" => FilterKind::Invert,
            "opacity" => FilterKind::Opacity,
            _ => return None, // blur(), url(), ...
        };

        if arg.is_empty() {
            fn_.amount = 1.0;
        } else if let Some(p) = arg.strip_suffix('%') {
            fn_.amount = parse_number(p)? / 100.0;
        } else {
            fn_.amount = parse_number(arg)?;
        }
        out.push(fn_);
    }
    Some(out)
}

/// A `transform-origin` value.
pub(crate) fn parse_origin(text: &str) -> Option<Origin> {
    #[derive(Clone, Copy, PartialEq)]
    enum Axis {
        Any,
        X,
        Y,
    }
    struct Parsed {
        value: Length,
        axis: Axis,
    }

    let parts = split_space(trim(text));
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    if parts.len() == 3 {
        let z = parse_length(parts[2])?;
        if z.value != 0.0 {
            return None;
        }
    }

    let one = |token: &str| -> Option<Parsed> {
        let t = lower(token);
        let (value, axis) = match t.as_str() {
            "left" => (Length::pct(0.0), Axis::X),
            "right" => (Length::pct(100.0), Axis::X),
            "top" => (Length::pct(0.0), Axis::Y),
            "bottom" => (Length::pct(100.0), Axis::Y),
            "center" => (Length::pct(50.0), Axis::Any),
            _ => (parse_length(&t)?, Axis::Any),
        };
        Some(Parsed { value, axis })
    };

    let first = one(parts[0])?;
    let mut out = Origin::default();
    if parts.len() == 1 {
        if first.axis == Axis::Y {
            out.y = first.value;
        } else {
            out.x = first.value;
        }
        return Some(out);
    }

    let second = one(parts[1])?;
    // `bottom left`, `center top`, ... may come in either order
    let swapped = first.axis == Axis::Y || second.axis == Axis::X;
    if (first.axis == Axis::X && second.axis == Axis::X)
        || (first.axis == Axis::Y && second.axis == Axis::Y)
    {
        return None;
    }
    out.x = if swapped { second.value } else { first.value };
    out.y = if swapped { first.value } else { second.value };
    Some(out)
}

/// A `clip-path` value: `none` or `polygon()`.
pub(crate) fn parse_clip(text: &str) -> Option<Clip> {
    let text = trim(text);
    let mut out = Clip::default();
    if lower(text) == "none" {
        return Some(out);
    }
    let args = call_args(text, "polygon")?;
    let mut points = split_top(args, b',');
    if let Some(first) = points.first() {
        let first = lower(first);
        if first == "nonzero" || first == "evenodd" {
            points.remove(0);
        }
    }
    if points.len() < 3 {
        return None;
    }
    for point in points {
        let xy = split_space(point);
        if xy.len() != 2 {
            return None;
        }
        let x = parse_length(xy[0])?;
        let y = parse_length(xy[1])?;
        out.points.push((x, y));
    }
    out.none = false;
    Some(out)
}

/// Declarations that are allowed in keyframes without doing anything.
pub(crate) fn is_ignorable_keyframe_property(name: &str) -> bool {
    matches!(
        name,
        "animation-timing-function"
            | "z-index"
            | "will-change"
            | "pointer-events"
            | "mix-blend-mode"
    ) || name.starts_with('-')
        || name.starts_with("transition")
}

/// A `transform-origin` that isn't CSS at all (`-36x 32px`: `x` is no length unit), as opposed to
/// one that is but that we can't play (a `z` offset). A browser drops the declaration, and the rest
/// of the keyframes still play.
fn is_invalid_origin(value: &str) -> bool {
    const UNITS: [&str; 16] = [
        "px", "%", "em", "rem", "ex", "ch", "vw", "vh", "vmin", "vmax", "pt", "pc", "cm", "mm",
        "q", "in",
    ];
    let parts = split_space(trim(value));
    if parts.is_empty() || parts.len() > 3 {
        return true;
    }
    for token in parts {
        let t = lower(token);
        if matches!(t.as_str(), "left" | "right" | "top" | "bottom" | "center") {
            continue;
        }
        if t.contains('(') {
            return false; // calc(), var(), ...: not for us to judge
        }
        let b = t.as_bytes();
        let mut i = 0;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let mut digits = 0;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            digits += usize::from(b[i] != b'.');
            i += 1;
        }
        let unit = &t[i..];
        if digits == 0 {
            return true; // some other word
        }
        if unit.is_empty() {
            if t.bytes().any(|c| !matches!(c, b'+' | b'-' | b'0' | b'.')) {
                return true; // a number other than 0 needs a unit
            }
            continue;
        }
        if !UNITS.contains(&unit) {
            return true;
        }
    }
    false
}

/// A property whose value was written wrongly, as opposed to one that this engine can't do. A value
/// that doesn't parse is an invalid declaration, which CSS ignores, for the transform properties
/// and `opacity`; the 3D transforms are valid but not supported, and `filter` / `clip-path` may
/// hold functions that aren't (`blur()`), so those still give the animation up.
pub(crate) fn is_invalid_not_unsupported(name: &str, value: &str) -> bool {
    if name == "transform-origin" {
        return is_invalid_origin(value);
    }
    if !matches!(
        name,
        "transform" | "translate" | "rotate" | "scale" | "opacity"
    ) {
        return false;
    }
    let v = lower(value);
    for unsupported in ["perspective", "rotatex", "rotatey", "matrix3d", "3d"] {
        if v.contains(unsupported) {
            return false;
        }
    }
    true
}
