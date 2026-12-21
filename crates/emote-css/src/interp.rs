// SPDX-License-Identifier: MIT
//! Interpolation of property values.

use crate::geometry::{lerp_matrices, matrix_of_list, to_px};
use crate::text::lerp;
use crate::values::{
    BoxSize, Clip, FilterFn, FilterKind, FilterList, LenOrAuto, Length, Matrix, Origin, Prop,
    Shadow, ShadowList, TransformFn, TransformKind, TransformList, Value,
};

fn identity_like(f: &TransformFn) -> TransformFn {
    let mut out = TransformFn {
        kind: f.kind,
        ..TransformFn::default()
    };
    match f.kind {
        TransformKind::Translate | TransformKind::Rotate | TransformKind::Skew => {}
        TransformKind::Scale => {
            out.n[0] = 1.0;
            out.n[1] = 1.0;
        }
        TransformKind::Matrix => out.n = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
    out
}

fn lerp_transforms(
    from: &TransformList,
    to: &TransformList,
    t: f64,
    bx: &BoxSize,
) -> TransformList {
    // The lists can be mixed if the shorter one is a prefix of the longer one, function for
    // function: it's padded with identities.
    let common = from.len().min(to.len());
    let mut compatible = true;
    for i in 0..common {
        if from[i].kind != to[i].kind || from[i].kind == TransformKind::Matrix {
            compatible = false;
            break;
        }
    }
    for list in [from, to] {
        if list
            .iter()
            .skip(common)
            .any(|f| f.kind == TransformKind::Matrix)
        {
            compatible = false;
        }
    }

    if !compatible {
        let m = lerp_matrices(&matrix_of_list(from, bx), &matrix_of_list(to, bx), t);
        let Matrix { a, b, c, d, e, f } = m;
        return vec![TransformFn {
            kind: TransformKind::Matrix,
            n: [a, b, c, d, e, f],
            ..TransformFn::default()
        }];
    }

    let count = from.len().max(to.len());
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let a = from
            .get(i)
            .copied()
            .unwrap_or_else(|| identity_like(&to[i]));
        let b = to
            .get(i)
            .copied()
            .unwrap_or_else(|| identity_like(&from[i]));
        let mut f = TransformFn {
            kind: a.kind,
            ..TransformFn::default()
        };
        if a.kind == TransformKind::Translate {
            f.x = Length::px(lerp(to_px(a.x, bx.width), to_px(b.x, bx.width), t));
            f.y = Length::px(lerp(to_px(a.y, bx.height), to_px(b.y, bx.height), t));
        } else {
            for k in 0..f.n.len() {
                f.n[k] = lerp(a.n[k], b.n[k], t);
            }
        }
        out.push(f);
    }
    out
}

fn filter_identity(kind: FilterKind) -> f64 {
    match kind {
        FilterKind::Brightness
        | FilterKind::Contrast
        | FilterKind::Saturate
        | FilterKind::Opacity => 1.0,
        FilterKind::HueRotate
        | FilterKind::Grayscale
        | FilterKind::Sepia
        | FilterKind::Invert
        | FilterKind::DropShadow => 0.0,
    }
}

/// Two drop-shadows halfway (the colour of a missing one is taken from the other).
fn lerp_shadow(from: &FilterFn, to: &FilterFn, t: f64) -> FilterFn {
    let mut out = FilterFn {
        kind: FilterKind::DropShadow,
        x: lerp(from.x, to.x, t),
        y: lerp(from.y, to.y, t),
        blur: lerp(from.blur, to.blur, t),
        ..FilterFn::default()
    };
    // premultiplied, as the spec does
    let a0 = from.rgba[3];
    let a1 = to.rgba[3];
    let a = lerp(a0, a1, t);
    for c in 0..3 {
        let p = lerp(from.rgba[c] * a0, to.rgba[c] * a1, t);
        out.rgba[c] = if a > 1e-6 { p / a } else { to.rgba[c] };
    }
    out.rgba[3] = a;
    out
}

fn lerp_filters(from: &FilterList, to: &FilterList, t: f64) -> FilterList {
    let common = from.len().min(to.len());
    for i in 0..common {
        if from[i].kind != to[i].kind {
            return if t < 0.5 { from.clone() } else { to.clone() }; // can't be interpolated
        }
    }
    let count = from.len().max(to.len());
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let kind = from
            .get(i)
            .or_else(|| to.get(i))
            .map_or(FilterKind::Brightness, |f| f.kind);
        if kind == FilterKind::DropShadow {
            let none = FilterFn {
                kind,
                rgba: [0.0; 4],
                ..FilterFn::default()
            };
            let mut a = from.get(i).copied().unwrap_or(none);
            let mut b = to.get(i).copied().unwrap_or(none);
            // a missing side takes the colour of the other one
            if i >= from.len() {
                a.rgba = [b.rgba[0], b.rgba[1], b.rgba[2], 0.0];
            }
            if i >= to.len() {
                b.rgba = [a.rgba[0], a.rgba[1], a.rgba[2], 0.0];
            }
            out.push(lerp_shadow(&a, &b, t));
            continue;
        }
        let a = from
            .get(i)
            .map_or_else(|| filter_identity(kind), |f| f.amount);
        let b = to
            .get(i)
            .map_or_else(|| filter_identity(kind), |f| f.amount);
        out.push(FilterFn {
            kind,
            amount: lerp(a, b, t),
            ..FilterFn::default()
        });
    }
    out
}

/// The value that wins halfway when two values can't be mixed.
fn flip(from: &Value, to: &Value, t: f64) -> Value {
    if t < 0.5 { from.clone() } else { to.clone() }
}

/// Lengths that may be `auto`. `auto` can't be interpolated: the value flips halfway. A percentage
/// and a px value are both brought to px (against `reference`) unless `mix_units` is false.
fn interpolate_len_or_auto(
    from: &Value,
    to: &Value,
    t: f64,
    reference: f64,
    mix_units: bool,
) -> Value {
    let (Value::LenOrAuto(a), Value::LenOrAuto(b)) = (from, to) else {
        return flip(from, to, t);
    };
    if a.is_auto || b.is_auto {
        return flip(from, to, t);
    }
    if a.len.percent == b.len.percent {
        return Value::LenOrAuto(LenOrAuto::of(Length {
            value: lerp(a.len.value, b.len.value, t),
            percent: a.len.percent,
        }));
    }
    if !mix_units {
        return flip(from, to, t);
    }
    Value::LenOrAuto(LenOrAuto::of(Length::px(lerp(
        to_px(a.len, reference),
        to_px(b.len, reference),
        t,
    ))))
}

fn blend_shadows(a: &Shadow, b: &Shadow, t: f64) -> Shadow {
    let mut out = Shadow {
        inset: a.inset,
        x: lerp(a.x, b.x, t),
        y: lerp(a.y, b.y, t),
        blur: lerp(a.blur, b.blur, t),
        spread: lerp(a.spread, b.spread, t),
        ..Shadow::default()
    };
    // colours are blended premultiplied, as CSS says
    let alpha = lerp(a.rgba[3], b.rgba[3], t);
    out.rgba[3] = alpha;
    for i in 0..3 {
        let premultiplied = lerp(a.rgba[i] * a.rgba[3], b.rgba[i] * b.rgba[3], t);
        out.rgba[i] = if alpha > 0.0 {
            premultiplied / alpha
        } else {
            0.0
        };
    }
    out
}

/// The shorter list is padded with transparent shadows. Lists whose shadows don't pair up (inset
/// against outer) flip halfway.
fn interpolate_shadows(from: &Value, to: &Value, t: f64) -> Value {
    let (Value::Shadows(a), Value::Shadows(b)) = (from, to) else {
        return flip(from, to, t);
    };
    let mut a: ShadowList = a.clone();
    let mut b: ShadowList = b.clone();
    let invisible_like = |other: &Shadow| Shadow {
        inset: other.inset,
        rgba: [other.rgba[0], other.rgba[1], other.rgba[2], 0.0],
        ..Shadow::default()
    };
    while a.len() < b.len() {
        let pad = invisible_like(&b[a.len()]);
        a.push(pad);
    }
    while b.len() < a.len() {
        let pad = invisible_like(&a[b.len()]);
        b.push(pad);
    }
    let mut out = Vec::with_capacity(a.len());
    for i in 0..a.len() {
        if a[i].inset != b[i].inset {
            return flip(from, to, t);
        }
        out.push(blend_shadows(&a[i], &b[i], t));
    }
    Value::Shadows(out)
}

/// The value of `prop` between `from` and `to` at `t`.
pub(crate) fn interpolate(prop: Prop, from: &Value, to: &Value, t: f64, bx: &BoxSize) -> Value {
    match prop {
        Prop::Transform | Prop::Translate | Prop::Rotate | Prop::Scale => {
            if let (Value::Transform(a), Value::Transform(b)) = (from, to) {
                return Value::Transform(lerp_transforms(a, b, t, bx));
            }
            flip(from, to, t)
        }
        Prop::Opacity | Prop::FontSize | Prop::LetterSpacing => {
            if let (Value::Number(a), Value::Number(b)) = (from, to) {
                return Value::Number(lerp(*a, *b, t));
            }
            flip(from, to, t)
        }
        Prop::Filter => {
            if let (Value::Filter(a), Value::Filter(b)) = (from, to) {
                return Value::Filter(lerp_filters(a, b, t));
            }
            flip(from, to, t)
        }
        Prop::Origin => {
            if let (Value::Origin(a), Value::Origin(b)) = (from, to) {
                return Value::Origin(Origin {
                    x: Length::px(lerp(to_px(a.x, bx.width), to_px(b.x, bx.width), t)),
                    y: Length::px(lerp(to_px(a.y, bx.height), to_px(b.y, bx.height), t)),
                });
            }
            flip(from, to, t)
        }
        Prop::Clip => {
            if let (Value::Clip(a), Value::Clip(b)) = (from, to) {
                if a.none || b.none || a.points.len() != b.points.len() {
                    return flip(from, to, t); // can't be interpolated
                }
                let mut out = Clip {
                    none: false,
                    points: Vec::with_capacity(a.points.len()),
                };
                for (p, q) in a.points.iter().zip(&b.points) {
                    out.points.push((
                        Length::px(lerp(to_px(p.0, bx.width), to_px(q.0, bx.width), t)),
                        Length::px(lerp(to_px(p.1, bx.height), to_px(q.1, bx.height), t)),
                    ));
                }
                return Value::Clip(out);
            }
            flip(from, to, t)
        }
        Prop::Left | Prop::Right | Prop::Width => {
            interpolate_len_or_auto(from, to, t, bx.width, true)
        }
        Prop::Top | Prop::Bottom | Prop::Height => {
            interpolate_len_or_auto(from, to, t, bx.height, true)
        }
        Prop::LineHeight => interpolate_len_or_auto(from, to, t, 0.0, false),
        Prop::ContentText => flip(from, to, t),
        Prop::BoxShadow => interpolate_shadows(from, to, t),
    }
}
