// SPDX-License-Identifier: MIT
//! `computeStyle()` of `DggEmoteCss.cpp`: the final property values of one emote.

use crate::bakeanim::{apply_static_transform, bake_animations};
use crate::lex::{
    parse_length_px, parse_number, split_top_level, split_whitespace, to_lower, trim,
};
use crate::props::{
    Keyframes, MAX_DURATION_MS, MAX_OVERHANG_PX, MAX_PIXELS, MAX_STEPS, Props, eval_duration_ms,
    keyframe_box_shift, keyframe_box_width, keyframe_position_x, parse_filters, parse_steps,
    position_px, resolve_vars, round_to_int, sheet_size_ok, touches_background,
};
use crate::sprite::{Margins, Point, Size};
use crate::style::DggEmoteStyle;

/// Evaluates the final property values of one emote.
#[allow(clippy::too_many_lines, clippy::cast_possible_truncation)]
pub(crate) fn compute_style(
    props: &Props,
    keyframes: &Keyframes,
    sheet_size: Size,
) -> DggEmoteStyle {
    let mut style = DggEmoteStyle::default();
    let mut notes: Vec<String> = Vec::new();

    let get = |name: &str| props.get(name);
    let length = |name: &str| -> Option<f64> {
        let raw = get(name)?;
        let resolved = resolve_vars(raw, props)?;
        parse_length_px(&resolved)
    };

    let width = length("width");
    let height = length("height");
    let (Some(width), Some(height)) = (width, height) else {
        return style; // not valid: no size
    };
    if width < 1.0 || height < 1.0 || width > MAX_PIXELS || height > MAX_PIXELS {
        return style; // not valid: no size (or one we won't draw)
    }

    // `background-size: 32px 32px` (or one value for both) shrinks or stretches the whole image.
    if let Some(raw) = get("background-size")
        && let Some(resolved) = resolve_vars(raw, props)
    {
        let text = trim(&resolved);
        let parts = split_whitespace(text);
        let first = parts.first().and_then(|part| parse_length_px(part));
        // `auto` is the proportions of the image
        let auto_height = || -> Option<f64> {
            if let Some(first) = first
                && !sheet_size.is_empty()
            {
                return Some(first * f64::from(sheet_size.h) / f64::from(sheet_size.w));
            }
            first
        };
        let second = match parts.as_slice() {
            [_] => auto_height(),
            [_, rest] if rest.eq_ignore_ascii_case("auto") => auto_height(),
            [_, rest] => parse_length_px(rest),
            _ => None,
        };
        match (first, second) {
            (Some(f), Some(s)) if sheet_size_ok(f, s) => {
                style.background_size = Size::new(round_to_int(f), round_to_int(s));
            }
            _ => {
                if !text.eq_ignore_ascii_case("auto") && !text.eq_ignore_ascii_case("initial") {
                    notes.push(format!("background-size {text}"));
                }
            }
        }
    }
    // `background-position` is measured against the image as it is drawn.
    let drawn_sheet = if style.background_size.is_empty() {
        sheet_size
    } else {
        style.background_size
    };
    let sheet_w = f64::from(drawn_sheet.w);
    let sheet_h = f64::from(drawn_sheet.h);

    // where the static image sits
    let mut x0 = 0.0;
    let mut y0 = 0.0;
    if let Some(raw_x) = get("background-position-x") {
        match position_px(raw_x, props, width, sheet_w) {
            Some(x) => x0 = x,
            None => notes.push("background-position".to_owned()),
        }
    }
    if let Some(raw_y) = get("background-position-y") {
        match position_px(raw_y, props, height, sheet_h) {
            Some(y) => y0 = y,
            None => notes.push("background-position".to_owned()),
        }
    }

    // The sprite animation, if any
    let mut xs: Vec<f64> = Vec::new();
    let mut durations: Vec<i32> = Vec::new();
    // where the last keyframe leaves the background
    let mut end_x = x0;
    // how far the frames reach beyond the emote's box to the left and right
    let mut overhang_left = 0.0f64;
    let mut overhang_right = 0.0f64;

    if let Some(name) = get("animation-name").filter(|n| !n.eq_ignore_ascii_case("none")) {
        'anim: {
            let found = keyframes.get(name);
            let duration = get("animation-duration").and_then(|raw| eval_duration_ms(raw, props));
            let timing = get("animation-timing-function").and_then(|raw| resolve_vars(raw, props));
            let steps = timing.as_deref().and_then(parse_steps);

            let Some(found) = found else {
                notes.push(format!("animation {name}: no @keyframes"));
                break 'anim;
            };
            let Some(steps) = steps else {
                notes.push(format!(
                    "animation {name}: timing {}",
                    timing.as_deref().unwrap_or("?")
                ));
                break 'anim;
            };
            let duration = match duration {
                Some(d) if (1.0..=MAX_DURATION_MS).contains(&d) => d,
                _ => {
                    notes.push(format!("animation {name}: duration"));
                    break 'anim;
                }
            };
            if steps.count > MAX_STEPS {
                notes.push(format!("animation {name}: too many steps"));
                break 'anim;
            }
            // (`steps()` cut every property's own stops into steps, so only the stops of
            // `background-position` matter here; a shake in between is for the poses)
            if found
                .iter()
                .any(|stop| stop.percent > 0.0 && stop.percent < 100.0 && touches_background(stop))
            {
                notes.push(format!("animation {name}: keyframes in between"));
                break 'anim;
            }

            let (from, has_from) = keyframe_position_x(found, 0.0, props, width, sheet_w);
            let (to, has_to) = keyframe_position_x(found, 100.0, props, width, sheet_w);

            // a missing stop is the element's own value
            let a = if has_from { from.unwrap_or(x0) } else { x0 };
            let b = if has_to { to.unwrap_or(x0) } else { x0 };
            if (has_from && from.is_none()) || (has_to && to.is_none()) {
                notes.push(format!("animation {name}: keyframe position"));
                break 'anim;
            }
            if a == b {
                notes.push(format!("animation {name}: doesn't move"));
                break 'anim;
            }

            let n = steps.count;
            let step = (b - a) / f64::from(n);
            // a keyframe that moves the box (`margin-left`) shows the frame from further right
            let rest_margin = length("margin-left").unwrap_or(0.0);
            let shift_a = keyframe_box_shift(found, 0.0, props, rest_margin);
            let shift_b = keyframe_box_shift(found, 100.0, props, rest_margin);
            for i in 0..n {
                let k = if steps.jump_start { i + 1 } else { i };
                let shift = shift_a + (shift_b - shift_a) * f64::from(k) / f64::from(n);
                xs.push(a + step * f64::from(k) - shift);
            }
            // The box of a frame can be wider than the emote's own: it reaches `shift` px to the
            // left and, with its `width`, as far to the right as it is wide.
            overhang_left = 0.0f64.max(shift_a).max(shift_b);
            for percent in [0.0, 100.0] {
                if let Some(box_w) = keyframe_box_width(found, percent, props) {
                    let shift = if percent == 0.0 { shift_a } else { shift_b };
                    overhang_right = overhang_right.max(box_w - width - 0.0f64.max(shift));
                }
            }

            let direction = get("animation-direction")
                .and_then(|raw| resolve_vars(raw, props))
                .map(|value| to_lower(trim(&value)));
            end_x = b - shift_b;
            if direction.as_deref() == Some("reverse") {
                xs.reverse();
                end_x = a - shift_a;
            } else if let Some(d) = direction.filter(|d| d != "normal") {
                notes.push(format!("animation-direction {d}"));
            }

            // spread the milliseconds over the frames without losing any
            let total = duration.round() as i32;
            let base = total / n;
            let extra = total % n;
            for i in 0..n {
                durations.push(base + i32::from(i < extra));
            }
        }
    }

    if xs.is_empty() {
        xs.push(x0);
        durations.push(0);
    }

    style.valid = true;
    style.frame_size = Size::new(round_to_int(width), round_to_int(height));
    style.sprite.frame_size = style.frame_size;
    for &x in &xs {
        // a background moved left shows a part of the image further right
        style
            .sprite
            .offsets
            .push(Point::new(round_to_int(-x), round_to_int(-y0)));
    }
    style.sprite.durations_ms = durations;

    // How often it plays, and what it shows afterwards. The CSS default is one play; `infinite`
    // is the only way to loop.
    if style.sprite.offsets.len() > 1 {
        let first = |name: &str| -> Option<String> {
            let raw = get(name)?;
            let resolved = resolve_vars(raw, props)?;
            let parts = split_top_level(&resolved, b',');
            let head = parts.first()?;
            Some(to_lower(trim(head)))
        };

        let mut loops: i32 = 1;
        if let Some(count) = first("animation-iteration-count") {
            if count == "infinite" {
                loops = 0;
            } else if let Some(n) = parse_number(&count).filter(|n| *n > 0.0) {
                // a part of a play (2.5) is rounded up
                loops = n.ceil().min(1e6) as i32;
            }
        }

        if loops > 0 {
            let fill = first("animation-fill-mode");
            let keep_end = fill.is_some_and(|f| f == "forwards" || f == "both");
            let rest_x = if keep_end { end_x } else { x0 };

            style.sprite.loop_count = loops;
            style.sprite.rest_offset = Point::new(round_to_int(-rest_x), round_to_int(-y0));
        }
        if let Some(delay) = first("animation-delay")
            && delay != "0s"
            && delay != "0ms"
            && delay != "0"
        {
            notes.push(format!("animation-delay {delay}"));
        }
    }

    if let Some(filter) = get("filter") {
        parse_filters(filter, props, &mut style.sprite.filters, &mut notes);
    }

    // `background-repeat` is `repeat` unless the stylesheet says otherwise (chat-gui's `.emote`
    // doesn't), so a frame that starts or ends beyond the sheet shows the sheet's other end.
    {
        let mut tile_x = true;
        let mut tile_y = true;
        let mut tokens: Vec<String> = Vec::new();
        if let Some(raw) = get("background-repeat") {
            if let Some(resolved) = resolve_vars(raw, props) {
                tokens = split_whitespace(&to_lower(&resolved));
            }
        } else if let Some(shorthand) = get("background")
            && let Some(resolved) = resolve_vars(shorthand, props)
        {
            for token in split_whitespace(&to_lower(&resolved)) {
                if matches!(
                    token.as_str(),
                    "no-repeat" | "repeat" | "repeat-x" | "repeat-y" | "space" | "round"
                ) {
                    tokens.push(token);
                }
            }
        }
        let tiles = |token: &str, horizontal: bool| match token {
            "repeat" => true,
            "repeat-x" => horizontal,
            "repeat-y" => !horizontal,
            _ => false, // no-repeat, space, round
        };
        if tokens.len() == 1 {
            tile_x = tiles(&tokens[0], true);
            tile_y = tiles(&tokens[0], false);
        } else if tokens.len() >= 2 {
            // two values: horizontal, then vertical
            tile_x = tokens[0] == "repeat";
            tile_y = tokens[1] == "repeat";
        }
        style.sprite.tile_x = tile_x;
        style.sprite.tile_y = tile_y;
    }

    if xs.len() > 1 {
        let reach = |px: f64| round_to_int(px.clamp(0.0, MAX_OVERHANG_PX));
        style.sheet_overhang = Margins {
            left: reach(overhang_left),
            top: 0,
            right: reach(overhang_right),
            bottom: 0,
        };
    }

    bake_animations(props, keyframes, &mut style, sheet_size, &mut notes);
    apply_static_transform(props, &mut style, &mut notes);

    // A `transform` is only reproduced where an animation moves it or, for a sprite animation,
    // where it stays the same (without its translation)
    let mut ignored_props = vec!["mask-image", "mix-blend-mode"];
    if !style.sprite.has_poses() {
        ignored_props.push("transform");
    }
    for ignored in ignored_props {
        let value = get(ignored).and_then(|raw| resolve_vars(raw, props));
        let is_default = value.as_deref().is_some_and(|value| {
            let value = trim(value);
            match ignored {
                "mix-blend-mode" => value.eq_ignore_ascii_case("normal"),
                _ => value.eq_ignore_ascii_case("none") || value.eq_ignore_ascii_case("initial"),
            }
        });
        if value.is_some() && !is_default {
            notes.push(ignored.to_owned());
        }
    }

    style.notes = notes;
    style
}
