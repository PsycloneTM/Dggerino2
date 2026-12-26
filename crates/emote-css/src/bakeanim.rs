// SPDX-License-Identifier: MIT
//! `bakeAnimations()`, `withoutTranslations()` and `applyStaticTransform()` of `DggEmoteCss.cpp`.

use crate::anim::{Animation, Keyframe, KeyframeDecl, parse_declaration, set_prop};
use crate::bake::{BakeOptions, bake};
use crate::combine::{
    BOX_PROPS, background_position_as_translate, combine_with_sprite, format_g,
    parse_animations_of, scan_two_px, slide_stays_in_frame,
};
use crate::lex::{from_bytes, parse_length_px, to_lower, trim};
use crate::props::{
    Keyframes, MAX_POSE_MARGIN, Props, is_pose_property, pose_of, resolve_vars, to_anim_filter,
};
use crate::sprite::Size;
use crate::style::DggEmoteStyle;
use crate::values::{BoxSize, Computed};

/// Animations of `transform`, `opacity`, `filter` and `clip-path` can't run in Chatterino, so
/// they are baked: the keyframes are evaluated at a series of moments, and every moment becomes
/// one frame of the emote (a "pose" on top of the frame the sheet shows).
///
/// Leaves `style` alone (adding a note) if the animations can't be baked.
#[allow(clippy::too_many_lines)]
pub(crate) fn bake_animations(
    props: &Props,
    keyframes: &Keyframes,
    style: &mut DggEmoteStyle,
    sheet_size: Size,
    out_notes: &mut Vec<String>,
) {
    let Some(raw_it) = props.get("animation-raw") else {
        return;
    };
    if style.sprite.offsets.is_empty() {
        return;
    }

    // An emote that steps through a sheet (BONK) is only given the poses of its other animations
    // (see `combine_with_sprite()`). What it has to say about the animations it can't use is
    // left out, as it was before.
    let sprite_animated = style.sprite.offsets.len() > 1;
    let mut local_notes: Vec<String> = Vec::new();
    macro_rules! note {
        ($e:expr) => {
            if sprite_animated {
                local_notes.push($e);
            } else {
                out_notes.push($e);
            }
        };
    }
    let sprite_name = if sprite_animated {
        props.get("animation-name").cloned().unwrap_or_default()
    } else {
        String::new()
    };
    let Some(raw_list) = resolve_vars(raw_it, props) else {
        return;
    };
    if trim(&raw_list).eq_ignore_ascii_case("none") {
        return;
    }
    let Some(specs) = parse_animations_of(props, &raw_list) else {
        note!(format!("animation (not understood): {raw_list}"));
        return;
    };

    // `style.sprite.offsets[0]` is the negated `background-position`
    let offset = style.sprite.offsets[0];
    let mut approximations: Vec<String> = Vec::new();

    let mut animations: Vec<Animation> = Vec::new();
    let mut slid = false;
    for spec in &specs {
        if spec.name.is_empty() || spec.name.eq_ignore_ascii_case("none") {
            continue;
        }
        // The animation that steps through the sheet is played by the sprite path, but its
        // keyframes can move, turn or tint the emote as well: what is a pose's business is baked
        // from the same keyframes.
        let owns_sprite = sprite_animated && spec.name == sprite_name;
        let Some(found) = keyframes.get(&spec.name) else {
            note!(format!("animation {}: no @keyframes", spec.name));
            continue;
        };

        // whether `background-position` stops are played as a shift
        let can_shift = !owns_sprite
            && (sheet_size == style.frame_size
                || slide_stays_in_frame(found, spec, props, offset, style, sheet_size));

        let mut frames: Vec<Keyframe> = Vec::new();
        // `left` / `top` of the stops, and whether all of them can be played as a shift
        let mut nudges: Vec<(Option<f64>, Option<f64>)> = Vec::new();
        let mut nudgeable = true;
        let mut nudged = false;
        for stop in found {
            let mut frame = Keyframe {
                offset: stop.percent / 100.0,
                decls: Vec::new(),
            };
            let mut nudge: (Option<f64>, Option<f64>) = (None, None);
            for decl in &stop.decls {
                if owns_sprite && !is_pose_property(&decl.name) {
                    continue; // the sprite path's (or nobody's) business
                }
                let value = resolve_vars(&decl.value, props);
                let mut text = value.unwrap_or_else(|| decl.value.clone());
                let mut name = decl.name.clone();
                if !can_shift && to_lower(&name) == "background-position" {
                    // A stop that puts the picture where the emote has it already changes
                    // nothing, so it is no reason to give the animation up.
                    if let Some(same) = background_position_as_translate(
                        &text,
                        props,
                        offset,
                        style.frame_size,
                        sheet_size,
                    ) && let Some((dx, dy)) = scan_two_px(&same)
                        && dx.abs() < 0.01
                        && dy.abs() < 0.01
                    {
                        continue;
                    }
                }
                let lower = to_lower(&name);
                if lower == "left" || lower == "top" {
                    // the element's own `left` / `top` is where the nudge starts from
                    let base_text = props.get(&lower).and_then(|v| resolve_vars(v, props));
                    let base = base_text.and_then(|t| parse_length_px(&t));
                    let px = parse_length_px(&text);
                    match px {
                        Some(px)
                            if (px - base.unwrap_or(0.0)).abs() <= f64::from(MAX_POSE_MARGIN) =>
                        {
                            let shift = px - base.unwrap_or(0.0);
                            if lower == "left" {
                                nudge.0 = Some(shift);
                            } else {
                                nudge.1 = Some(shift);
                            }
                            nudged = true;
                        }
                        _ => {
                            // farther than a pose can reach outside the emote
                            nudgeable = false;
                        }
                    }
                }
                if name == "translate" || name == "background-position" {
                    // already a shift of its own
                    nudgeable = false;
                }
                if name == "background-position"
                    && can_shift
                    && let Some(shifted) = background_position_as_translate(
                        &text,
                        props,
                        offset,
                        style.frame_size,
                        sheet_size,
                    )
                {
                    name = "translate".to_owned();
                    text = shifted;
                    slid = true;
                    approximations.push(format!(
                        "animation {}: background-position played as a shift of the picture",
                        spec.name
                    ));
                }
                frame.decls.push(KeyframeDecl { name, value: text });
            }
            if owns_sprite && frame.decls.is_empty() {
                continue; // a stop that only said where on the sheet to be
            }
            frames.push(frame);
            nudges.push(nudge);
        }
        if owns_sprite && frames.is_empty() {
            continue; // nothing but the sheet is animated: all done already
        }

        if nudged && nudgeable {
            // `left` / `top` of a positioned emote shift the whole picture, which a pose can do
            // as a `translate`
            for (i, frame) in frames.iter_mut().enumerate() {
                frame.decls.retain(|d| {
                    let lower = to_lower(&d.name);
                    lower != "left" && lower != "top"
                });
                let (nx, ny) = nudges[i];
                if nx.is_some() || ny.is_some() {
                    frame.decls.push(KeyframeDecl {
                        name: "translate".to_owned(),
                        value: format!(
                            "{}px {}px",
                            format_g(nx.unwrap_or(0.0), 4),
                            format_g(ny.unwrap_or(0.0), 4)
                        ),
                    });
                }
            }
            approximations.push(format!(
                "animation {}: left / top played as a shift of the picture",
                spec.name
            ));
        }

        let built = match Animation::build(spec, &frames) {
            Ok(built) => built,
            Err(problem) => {
                // e.g. the `background-position` animation of a sprite sheet: not this path's
                // business
                if !problem.starts_with("keyframe property background-position") {
                    note!(format!("animation {}: {problem}", spec.name));
                }
                continue;
            }
        };
        if BOX_PROPS.iter().any(|&prop| built.animates(prop)) {
            note!(format!(
                "animation {}: keyframe property of the box (left, width, ...)",
                spec.name
            ));
            continue;
        }
        animations.push(built);
    }
    if animations.is_empty() {
        return;
    }

    // What the element looks like when nothing is animated
    let mut base = Computed::default();
    for name in [
        "transform",
        "translate",
        "rotate",
        "scale",
        "opacity",
        "transform-origin",
        "clip-path",
    ] {
        let Some(raw) = props.get(name) else {
            continue;
        };
        let Some(resolved) = resolve_vars(raw, props) else {
            continue;
        };
        if let Some((prop, value)) = parse_declaration(name, &resolved) {
            set_prop(&mut base, prop, value);
        }
    }
    for filter in &style.sprite.filters {
        base.filter.push(to_anim_filter(filter));
    }

    let bx = BoxSize {
        width: f64::from(style.frame_size.w),
        height: f64::from(style.frame_size.h),
    };
    let baked = match bake(&animations, &base, &bx, &BakeOptions::default()) {
        Ok(baked) => baked,
        Err(problem) => {
            note!(format!("animation baking: {problem}"));
            return;
        }
    };
    if sprite_animated && !combine_with_sprite(style, &baked, &bx, out_notes) {
        return;
    }
    if !sprite_animated {
        // what the sprite path had to say about these animations is moot now
        out_notes.retain(|note| !note.starts_with("animation "));
    }
    approximations.sort();
    approximations.dedup();
    out_notes.extend(approximations);
    if baked.truncated {
        out_notes.push("animation baking: cut off after 10 s".to_owned());
    }
    if sprite_animated {
        return;
    }

    // a moving background never leaves its box, unlike a `transform`
    style.sprite.clip_to_frame = slid;

    let mut frames = baked.frames.clone();
    if frames.len() == 1 {
        // a limited animation that only has one distinct moment before it rests: the second
        // frame is what makes it count as an animation
        let first = frames[0].clone();
        frames.push(first);
    }

    style.sprite.offsets = vec![offset; frames.len()];
    style.sprite.durations_ms.clear();
    style.sprite.poses.clear();
    for frame in &frames {
        style.sprite.durations_ms.push(frame.duration_ms);
        style.sprite.poses.push(pose_of(&frame.state, &bx));
    }
    // the poses carry the element's filters
    style.sprite.filters.clear();

    style.sprite.loop_count = baked.plays;
    style.sprite.rest_offset = offset;
    style.sprite.rest_pose = pose_of(&baked.rest, &bx);
}

/// `transform` without its `translate*()` functions: a shift would push part of the frame out of
/// its box, where it is cut off (chat-gui lets it overflow instead).
pub(crate) fn without_translations(transform: &str) -> String {
    let b = transform.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b.get(i..i + 9) == Some(b"translate")
            && let Some(open) = b[i..].iter().position(|&c| c == b'(').map(|p| p + i)
        {
            let mut depth = 0i32;
            let mut j = open;
            while j < b.len() {
                if b[j] == b'(' {
                    depth += 1;
                } else if b[j] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    from_bytes(out)
}

/// An emote that steps through the frames of a sprite sheet can't have its `transform` animated
/// as well, but a plain `transform` that stays the same, such as the `scale(-1, 1)` that makes
/// one of two neighbouring Chatting emotes face the other, can be drawn on every frame.
pub(crate) fn apply_static_transform(
    props: &Props,
    style: &mut DggEmoteStyle,
    notes: &mut Vec<String>,
) {
    // (also for a single frame: RapThis next to another emote is a still or looping image that
    // has to face the other way)
    if style.sprite.has_poses() {
        return;
    }
    let Some(raw) = props.get("transform") else {
        return;
    };
    let Some(resolved) = resolve_vars(raw, props) else {
        return;
    };
    let text = without_translations(&resolved);
    if trim(&text).is_empty() || trim(&text).eq_ignore_ascii_case("none") {
        return;
    }

    let mut base = Computed::default();
    if let Some((prop, value)) = parse_declaration("transform", &text) {
        set_prop(&mut base, prop, value);
    } else {
        notes.push(format!("transform (not understood): {resolved}"));
        return;
    }
    if let Some(origin) = props.get("transform-origin")
        && let Some(value) = resolve_vars(origin, props)
        && let Some((prop, value)) = parse_declaration("transform-origin", &value)
    {
        set_prop(&mut base, prop, value);
    }
    for filter in &style.sprite.filters {
        base.filter.push(to_anim_filter(filter));
    }

    let bx = BoxSize {
        width: f64::from(style.frame_size.w),
        height: f64::from(style.frame_size.h),
    };
    let pose = pose_of(&base, &bx);
    if pose.is_identity() {
        return;
    }

    style.sprite.poses = vec![pose.clone(); style.sprite.offsets.len()];
    style.sprite.rest_pose = pose;
    // the pose carries the element's filters
    style.sprite.filters.clear();
}
