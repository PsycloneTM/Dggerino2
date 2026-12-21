// SPDX-License-Identifier: MIT
//! `parseBackgroundSizeAuto()` and `applyImageLayers()` of `DggEmoteCss.cpp`: emotes whose box is
//! made of several copies of the image (ARRIVE), and `mask-image: radial-gradient()`.

use crate::lex::{parse_length_px, parse_number, split_whitespace, to_lower, trim};
use crate::props::{
    MAX_OFFSET_PX, MAX_PIXELS, MAX_SHEET_SIDE, Props, clamp_px, parse_filters, position_px,
    resolve_vars, sheet_size_ok,
};
use crate::sprite::{Point, RectF, Size, SizeF, SpriteImageLayer, SpriteRadialMask};
use crate::style::DggEmoteStyle;

/// `background-size` as pixels. A single value is the width; the height is `auto`, i.e. keeps the
/// proportions of the image.
pub(crate) fn parse_background_size_auto(raw: &str, props: &Props, sheet: Size) -> Option<SizeF> {
    let resolved = resolve_vars(raw, props)?;
    if sheet.is_empty() {
        return None;
    }
    let text = trim(&resolved);
    let parts = split_whitespace(text);
    if !(1..=2).contains(&parts.len()) {
        return None;
    }
    let first = parse_length_px(&parts[0])?;
    if !(1.0..=MAX_SHEET_SIDE).contains(&first) {
        return None;
    }
    let mut height = first * f64::from(sheet.h) / f64::from(sheet.w);
    if let Some(second) = parts
        .get(1)
        .filter(|value| !value.as_str().eq_ignore_ascii_case("auto"))
    {
        let second = parse_length_px(second)?;
        if second < 1.0 {
            return None;
        }
        height = second;
    }
    // `auto` keeps the proportions of the image, which can make it less than a pixel tall or
    // enormous
    if !sheet_size_ok(first, height) {
        return None;
    }
    Some(SizeF {
        w: first,
        h: height,
    })
}

/// `radial-gradient(black A%, transparent B%)` anywhere in `value` (lower case), the regex
/// `radial-gradient\(\s*black\s+([0-9.]+)%\s*,\s*transparent\s+([0-9.]+)%\s*\)` by hand.
fn find_radial_mask(value: &str) -> Option<(String, String)> {
    const HEAD: &str = "radial-gradient(";
    let b = value.as_bytes();
    let skip_ws = |mut i: usize| {
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            i += 1;
        }
        i
    };
    let word = |i: usize, w: &str| -> Option<usize> {
        b.get(i..i + w.len())
            .filter(|s| *s == w.as_bytes())
            .map(|_| i + w.len())
    };
    let number = |i: usize| -> Option<(String, usize)> {
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        (j > i).then(|| (value[i..j].to_owned(), j))
    };

    let mut from = 0;
    while let Some(pos) = value
        .get(from..)
        .and_then(|s| s.find(HEAD))
        .map(|p| p + from)
    {
        from = pos + 1;
        let attempt = || -> Option<(String, String)> {
            let mut i = skip_ws(pos + HEAD.len());
            i = word(i, "black")?;
            let j = skip_ws(i);
            if j == i {
                return None; // `\s+`
            }
            let (inner, mut i) = number(j)?;
            i = word(i, "%")?;
            i = skip_ws(i);
            i = word(i, ",")?;
            i = skip_ws(i);
            i = word(i, "transparent")?;
            let j = skip_ws(i);
            if j == i {
                return None;
            }
            let (outer, mut i) = number(j)?;
            i = word(i, "%")?;
            i = skip_ws(i);
            word(i, ")")?;
            Some((inner, outer))
        };
        if let Some(found) = attempt() {
            return Some(found);
        }
    }
    None
}

/// `background-repeat` of one element: its own tokens, else (for a pseudo-element with
/// `background: inherit`) the emote's, else `repeat`.
fn repeat_of(emote: &Props, p: &Props, inherit: bool) -> (bool, bool) {
    let from = if p.contains_key("background-repeat") {
        p
    } else if inherit {
        emote
    } else {
        return (true, true);
    };
    let Some(raw) = from
        .get("background-repeat")
        .and_then(|raw| resolve_vars(raw, from))
    else {
        return (true, true);
    };
    let tokens = split_whitespace(&to_lower(&raw));
    if tokens.len() == 1 {
        (
            tokens[0] == "repeat" || tokens[0] == "repeat-x",
            tokens[0] == "repeat" || tokens[0] == "repeat-y",
        )
    } else if tokens.len() >= 2 {
        (tokens[0] == "repeat", tokens[1] == "repeat")
    } else {
        (true, true)
    }
}

fn make_layer(
    emote: &Props,
    p: &Props,
    inherit: bool,
    box_: RectF,
    sheet: Size,
    notes: &mut Vec<String>,
) -> SpriteImageLayer {
    let mut layer = SpriteImageLayer {
        box_,
        ..SpriteImageLayer::default()
    };
    let pick = |name: &str| -> Option<&String> {
        p.get(name)
            .or_else(|| if inherit { emote.get(name) } else { None })
    };
    if let Some(size) = pick("background-size")
        && let Some(parsed) = parse_background_size_auto(size, p, sheet)
    {
        layer.image_size = parsed;
    }
    let drawn = if layer.image_size.is_empty() {
        SizeF {
            w: f64::from(sheet.w),
            h: f64::from(sheet.h),
        }
    } else {
        layer.image_size
    };
    if let Some(x) = pick("background-position-x")
        && let Some(v) = position_px(x, p, box_.w, drawn.w)
    {
        layer.image_pos.x = v;
    }
    if let Some(y) = pick("background-position-y")
        && let Some(v) = position_px(y, p, box_.h, drawn.h)
    {
        layer.image_pos.y = v;
    }
    let (tile_x, tile_y) = repeat_of(emote, p, inherit);
    layer.tile_x = tile_x;
    layer.tile_y = tile_y;
    if let Some(filter) = p.get("filter") {
        parse_filters(filter, p, &mut layer.filters, notes);
    }
    if let Some(opacity) = p.get("opacity").and_then(|raw| resolve_vars(raw, p))
        && let Some(v) = parse_number(trim(&opacity))
    {
        layer.opacity = v;
    }
    layer
}

fn length_of(p: &Props, name: &str) -> f64 {
    let Some(raw) = p.get(name) else {
        return 0.0;
    };
    match resolve_vars(raw, p) {
        Some(resolved) => clamp_px(parse_length_px(&resolved).unwrap_or(0.0), MAX_OFFSET_PX),
        None => 0.0,
    }
}

/// An emote of a combo line whose box is made of several copies of its image (ARRIVE): the emote
/// itself is wider than the image and repeats it, and its `::before` / `::after` are blocks in its
/// flow that inherit its background and draw more copies, brighter, on top. Fills
/// `style.sprite.image_layers` (and the mask) and returns true if it applies. Pseudo-elements with
/// `position: absolute` are left to `apply_pseudo_elements()`.
#[allow(clippy::too_many_lines)]
pub(crate) fn apply_image_layers(
    emote: &Props,
    before_props: Option<&Props>,
    after_props: Option<&Props>,
    sheet_size: Size,
    style: &mut DggEmoteStyle,
) -> bool {
    if !style.valid || sheet_size.is_empty() {
        return false;
    }
    let is_static_box = |p: Option<&Props>| -> bool {
        let Some(p) = p else {
            return false;
        };
        let content = p.get("content").and_then(|raw| resolve_vars(raw, p));
        let display = p.get("display").and_then(|raw| resolve_vars(raw, p));
        let position = p.get("position").and_then(|raw| resolve_vars(raw, p));
        content
            .as_deref()
            .is_some_and(|value| !trim(value).eq_ignore_ascii_case("none"))
            && display
                .as_deref()
                .is_none_or(|value| !trim(value).eq_ignore_ascii_case("none"))
            && position
                .as_deref()
                .is_none_or(|value| !trim(value).eq_ignore_ascii_case("absolute"))
    };
    let before = is_static_box(before_props);
    let after = is_static_box(after_props);
    let mut mask: Option<SpriteRadialMask> = None;
    if let Some(value) = emote
        .get("mask-image")
        .and_then(|raw| resolve_vars(raw, emote))
    {
        // radial-gradient(black 65%, transparent 80%)
        let value = to_lower(&value);
        // the real value is about 50 characters
        const MAX_MASK_VALUE_LENGTH: usize = 512;
        if value.len() <= MAX_MASK_VALUE_LENGTH
            && let Some((inner, outer)) = find_radial_mask(&value)
        {
            // `[0-9.]+` also matches "." and "1.2.3"
            if let (Some(inner), Some(outer)) = (parse_number(&inner), parse_number(&outer)) {
                mask = Some(SpriteRadialMask {
                    inner_pct: inner,
                    outer_pct: outer,
                });
            }
        }
    }
    if !before && !after && mask.is_none() {
        return false;
    }

    let mut notes: Vec<String> = Vec::new();
    let box_w = f64::from(style.frame_size.w);
    let box_h = f64::from(style.frame_size.h);

    let mut layers: Vec<SpriteImageLayer> = vec![make_layer(
        emote,
        emote,
        false,
        RectF {
            x: 0.0,
            y: 0.0,
            w: box_w,
            h: box_h,
        },
        sheet_size,
        &mut notes,
    )];

    // the pseudo-elements are blocks one below the other in the emote
    let mut flow_y = 0.0f64;
    let mut previous_bottom_margin = 0.0f64;
    let mut first = true;
    let picked = [
        if before { before_props } else { None },
        if after { after_props } else { None },
    ];
    for p in picked.into_iter().flatten() {
        let margin_top = length_of(p, "margin-top");
        let margin_left = length_of(p, "margin-left");
        let w = length_of(p, "width");
        let h = length_of(p, "height");
        if w < 1.0 || h < 1.0 {
            notes.push("pseudo-element without a size".to_owned());
            continue;
        }
        if w > MAX_PIXELS || h > MAX_PIXELS {
            notes.push("pseudo-element too big".to_owned());
            continue;
        }
        // the margins of neighbouring blocks collapse; the first one is inside a box that clips,
        // so its margin stays
        let mut gap = margin_top;
        if !first {
            let a = previous_bottom_margin;
            let b = margin_top;
            gap = if a >= 0.0 && b >= 0.0 {
                a.max(b)
            } else if a < 0.0 && b < 0.0 {
                a.min(b)
            } else {
                a + b
            };
        }
        let top = flow_y + gap;
        let inherit = p
            .get("background")
            .and_then(|raw| resolve_vars(raw, p))
            .is_some_and(|background| trim(&background).eq_ignore_ascii_case("inherit"));
        layers.push(make_layer(
            emote,
            p,
            inherit,
            RectF {
                x: margin_left,
                y: top,
                w,
                h,
            },
            sheet_size,
            &mut notes,
        ));
        flow_y = top + h;
        previous_bottom_margin = length_of(p, "margin-bottom");
        first = false;
    }

    style.sprite.image_layers = layers;
    style.sprite.mask = mask;
    style.sprite.filters.clear();
    style.sprite.offsets = vec![Point::new(0, 0)];
    style.sprite.durations_ms = vec![0];
    style.background_size = Size::default();
    style.notes.retain(|note| note != "mask-image");
    style.notes.extend(notes);
    true
}
