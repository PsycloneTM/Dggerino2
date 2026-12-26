// SPDX-License-Identifier: MIT
//! The "`::before` and `::after`" section of `DggEmoteCss.cpp`: the boxes that sit on top of an
//! emote (GSN's dolphins, NoTears' banana, HACKERMAN's scan line and digits).

use std::collections::BTreeMap;

use crate::anim::{Animation, Keyframe, KeyframeDecl, compute_at, parse_declaration, set_prop};
use crate::bake::{BakeOptions, LayerInput, bake_layers};
use crate::bakeanim::without_translations;
use crate::combine::parse_animations_of;
use crate::geometry::matrix_without_origin;
use crate::lex::{parse_length_px, split_whitespace, to_lower, trim};
use crate::parse::parse_color_value;
use crate::props::{
    Keyframes, MAX_FONT_PX, MAX_PIXELS, MAX_POSE_MARGIN, Props, clamp_px, resolve_vars,
    round_to_int, sane_matrix, to_sprite_filter,
};
use crate::sprite::{Point, Size, SpriteOverlay, SpritePose, SpriteShadow};
use crate::style::DggEmoteStyle;
use crate::values::{BoxSize, Computed, LenOrAuto};

/// A `left` / `top` / ... as pixels, `None` for `auto`.
pub(crate) fn length_px(value: &LenOrAuto, reference: f64) -> Option<f64> {
    if value.is_auto {
        return None;
    }
    // `left: 1e300px` parses; positions reach the painter as they are
    Some(clamp_px(
        if value.len.percent {
            value.len.value * reference / 100.0
        } else {
            value.len.value
        },
        MAX_PIXELS,
    ))
}

/// What a pseudo-element looks like when nothing animates.
pub(crate) fn pseudo_base(props: &Props) -> Computed {
    let mut base = Computed::default();
    for name in [
        "left",
        "right",
        "top",
        "bottom",
        "width",
        "height",
        "font-size",
        "line-height",
        "letter-spacing",
        "content",
        "box-shadow",
        "opacity",
        "transform",
        "translate",
        "rotate",
        "scale",
        "transform-origin",
        "filter",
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
    base
}

/// The animations of `animation` (the whole list) that can be built.
pub(crate) fn pseudo_animations(
    props: &Props,
    keyframes: &Keyframes,
    notes: &mut Vec<String>,
) -> Vec<Animation> {
    let mut out = Vec::new();
    let Some(raw_it) = props.get("animation-raw") else {
        return out;
    };
    let Some(raw_list) = resolve_vars(raw_it, props) else {
        return out;
    };
    if trim(&raw_list).eq_ignore_ascii_case("none") {
        return out;
    }
    let Some(specs) = parse_animations_of(props, &raw_list) else {
        notes.push(format!(
            "pseudo-element animation (not understood): {raw_list}"
        ));
        return out;
    };
    for spec in &specs {
        if spec.name.is_empty() || spec.name.eq_ignore_ascii_case("none") {
            continue;
        }
        let Some(found) = keyframes.get(&spec.name) else {
            notes.push(format!(
                "pseudo-element animation {}: no @keyframes",
                spec.name
            ));
            continue;
        };
        let frames: Vec<Keyframe> = found
            .iter()
            .map(|stop| Keyframe {
                offset: stop.percent / 100.0,
                decls: stop
                    .decls
                    .iter()
                    .map(|decl| KeyframeDecl {
                        name: decl.name.clone(),
                        value: resolve_vars(&decl.value, props)
                            .unwrap_or_else(|| decl.value.clone()),
                    })
                    .collect(),
            })
            .collect();
        match Animation::build(spec, &frames) {
            Ok(built) => out.push(built),
            Err(problem) => {
                notes.push(format!("pseudo-element animation {}: {problem}", spec.name));
            }
        }
    }
    out
}

/// What chat-gui does to the box of an emote while keyframes that never change set its `width`,
/// `margin-*` and `background-position`: NoTears makes its box 69px wide to have room for the
/// banana that flies around next to it, and moves the picture inside so that it stays where it was.
#[derive(Debug, Default)]
pub(crate) struct BoxAnimation {
    /// 0 if not set
    pub width: f64,
    /// `background-position` (x)
    pub image_x: f64,
    /// Every animation that is only about the box (or `z-index`), so that the notes about them
    /// can go.
    pub names: Vec<String>,
    /// Whether there is one at all.
    pub any: bool,
}

pub(crate) fn box_animation_of(emote: &Props, keyframes: &Keyframes) -> BoxAnimation {
    let mut out = BoxAnimation::default();
    let Some(raw_it) = emote.get("animation-raw") else {
        return out;
    };
    let Some(raw_list) = resolve_vars(raw_it, emote) else {
        return out;
    };
    let Some(specs) = parse_animations_of(emote, &raw_list) else {
        return out;
    };

    for spec in &specs {
        let Some(found) = keyframes.get(&spec.name).filter(|f| !f.is_empty()) else {
            continue;
        };

        let mut values: BTreeMap<String, String> = BTreeMap::new();
        let mut constant = true;
        let mut only_box = true;
        for stop in found {
            for decl in &stop.decls {
                let name = to_lower(&decl.name);
                if name == "z-index" || name == "animation-timing-function" {
                    continue;
                }
                if name != "width"
                    && name != "margin-left"
                    && name != "margin-right"
                    && name != "background-position"
                {
                    only_box = false;
                    continue;
                }
                let text = resolve_vars(&decl.value, emote).unwrap_or_else(|| decl.value.clone());
                match values.get(&name) {
                    Some(existing) => {
                        if *existing != text {
                            constant = false;
                        }
                    }
                    None => {
                        values.insert(name, text);
                    }
                }
            }
        }
        // a property that only some stops have moves from / to the value the element has by
        // itself
        for stop in found {
            for name in values.keys() {
                let has = stop.decls.iter().any(|d| to_lower(&d.name) == *name);
                if !has {
                    constant = false;
                }
            }
        }
        if !only_box {
            continue;
        }
        out.names.push(spec.name.clone());
        if values.is_empty() || !constant {
            continue;
        }

        out.any = true;
        if let Some(w) = values.get("width")
            && let Some(px) = parse_length_px(w)
        {
            out.width = px;
        }
        if let Some(bg) = values.get("background-position") {
            let tokens = split_whitespace(bg);
            if let Some(first) = tokens.first()
                && let Some(px) = parse_length_px(first)
            {
                out.image_x = px;
            }
        }
    }
    out
}

pub(crate) fn overlay_of(props: &Props, state: &Computed, bx: &BoxSize) -> SpriteOverlay {
    let mut o = SpriteOverlay {
        text: if state.content.none {
            String::new()
        } else {
            state.content.text.clone()
        },
        font_px: clamp_px(state.font_size, MAX_FONT_PX).clamp(0.0, MAX_FONT_PX),
        ..SpriteOverlay::default()
    };
    if let Some(family) = props
        .get("font-family")
        .and_then(|raw| resolve_vars(raw, props))
    {
        o.font_family = family;
    }
    if let Some(raw) = props.get("color")
        && let Some(resolved) = resolve_vars(raw, props)
        && let Some(color) = parse_color_value(&resolved)
    {
        o.color = color;
    }
    o.behind = props
        .get("z-index")
        .and_then(|raw| resolve_vars(raw, props))
        .and_then(|value| trim(&value).parse::<i32>().ok())
        .is_some_and(|z| z < 0);
    o.letter_spacing_px = clamp_px(state.letter_spacing, MAX_PIXELS);
    if !state.line_height.is_auto {
        o.line_height_px = clamp_px(
            if state.line_height.len.percent {
                state.line_height.len.value * state.font_size / 100.0
            } else {
                state.line_height.len.value
            },
            MAX_PIXELS,
        );
    }
    o.left = length_px(&state.left, bx.width);
    o.top = length_px(&state.top, bx.height);
    o.right = length_px(&state.right, bx.width);
    o.bottom = length_px(&state.bottom, bx.height);
    o.width = length_px(&state.width, bx.width);
    o.height = length_px(&state.height, bx.height);

    o.matrix = sane_matrix(&matrix_without_origin(state, bx));
    o.origin_x = clamp_px(state.origin.x.value, MAX_PIXELS);
    o.origin_x_percent = state.origin.x.percent;
    o.origin_y = clamp_px(state.origin.y.value, MAX_PIXELS);
    o.origin_y_percent = state.origin.y.percent;
    o.opacity = if state.opacity.is_finite() {
        state.opacity
    } else {
        1.0
    };
    o.filters = state.filter.iter().map(to_sprite_filter).collect();
    for shadow in &state.box_shadow {
        o.shadows.push(SpriteShadow {
            inset: shadow.inset,
            x: clamp_px(shadow.x, MAX_PIXELS),
            y: clamp_px(shadow.y, MAX_PIXELS),
            blur: clamp_px(shadow.blur, MAX_PIXELS).clamp(0.0, MAX_PIXELS),
            spread: clamp_px(shadow.spread, MAX_PIXELS),
            rgba: shadow.rgba,
        });
    }
    o
}

/// A box that certainly shows nothing: transparent, empty, or parked above the emote (NoTears'
/// banana waits at `top: -34px`).
///
/// "Parked" is judged on where the box really is: its size is an upper bound (text that has a
/// `width` wraps onto as many lines as it needs) and its `transform` / `translate` moves it.
pub(crate) fn overlay_hidden(o: &SpriteOverlay, bx: &BoxSize, around: f64) -> bool {
    if o.opacity <= 0.0 {
        return true;
    }
    if o.text.is_empty() && o.shadows.is_empty() {
        return true;
    }
    if let (Some(top), None) = (o.top, o.bottom)
        && o.shadows.is_empty()
    {
        let line_h = if o.line_height_px > 0.0 {
            o.line_height_px
        } else {
            o.font_px * 1.3
        };
        let glyph_w = (o.font_px + o.letter_spacing_px).max(1.0);
        let glyphs = o.text.chars().count() as f64;

        // an upper bound of the size of the box
        let mut w = o.width.unwrap_or(glyphs * glyph_w);
        let mut h = line_h;
        if let Some(height) = o.height {
            h = height;
        } else if let Some(width) = o.width.filter(|_| glyphs > 1.0) {
            let per_line = (width / glyph_w).floor().max(1.0);
            // (twice as many lines as the glyphs need, for the room that wrapping at spaces
            // wastes)
            let lines = glyphs.min(2.0 * (glyphs / per_line).ceil());
            h = lines.max(1.0) * line_h;
        }
        w = w.max(0.0);
        h = h.max(0.0);

        // where its corners end up, from the top of the box
        let m = &o.matrix;
        let origin_x = if o.origin_x_percent {
            o.origin_x * w / 100.0
        } else {
            o.origin_x
        };
        let origin_y = if o.origin_y_percent {
            o.origin_y * h / 100.0
        } else {
            o.origin_y
        };
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (cx, cy) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
            let y = top + origin_y + m[1] * (cx - origin_x) + m[3] * (cy - origin_y) + m[5];
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        if max_y <= -around || min_y >= bx.height + around {
            return true;
        }
    }
    false
}

fn overlays_of(
    layers: &[(&Props, Computed)],
    states: &[Computed],
    bx: &BoxSize,
    around: f64,
) -> Vec<SpriteOverlay> {
    let mut list = Vec::new();
    for (i, state) in states.iter().enumerate() {
        if state.content.none {
            continue;
        }
        let Some((props, _)) = layers.get(i) else {
            continue;
        };
        let overlay = overlay_of(props, state, bx);
        if !overlay_hidden(&overlay, bx, around) {
            list.push(overlay);
        }
    }
    list
}

fn index_at(starts: &[i64], t: i64) -> usize {
    let mut k = 0;
    while k + 1 < starts.len() && starts[k + 1] <= t {
        k += 1;
    }
    k
}

/// Draws the `::before` and `::after` of an emote on top of its frames, as
/// `SpriteSheetSpec::overlays`. Both are laid out in the emote's box, run on one clock, and are
/// cut off at its edge. Leaves `style` alone (adding a note) if they can't be drawn.
///
/// Not combined with an emote that has a sprite or pose animation of its own; a plain
/// `scale(-1, 1)` is fine.
#[allow(clippy::too_many_lines)]
pub(crate) fn apply_pseudo_elements(
    emote: &Props,
    before_props: Option<&Props>,
    after_props: Option<&Props>,
    keyframes: &Keyframes,
    style: &mut DggEmoteStyle,
) {
    if !style.valid {
        return;
    }
    let mut notes: Vec<String> = Vec::new();

    let frame_w = f64::from(style.frame_size.w);
    let frame_h = f64::from(style.frame_size.h);

    let box_animation = box_animation_of(emote, keyframes);
    let widened = box_animation.any
        && box_animation.width > frame_w + 0.5
        && box_animation.width <= MAX_PIXELS;
    let box_w = if widened {
        box_animation.width
    } else {
        frame_w
    };
    let bx = BoxSize {
        width: box_w,
        height: frame_h,
    };

    let mut layers: Vec<(&Props, Computed)> = Vec::new();
    let mut inputs: Vec<LayerInput> = Vec::new();
    for props in [before_props, after_props].into_iter().flatten() {
        let position = props
            .get("position")
            .and_then(|raw| resolve_vars(raw, props));
        let display = props
            .get("display")
            .and_then(|raw| resolve_vars(raw, props));
        if display
            .as_deref()
            .is_some_and(|value| trim(value).eq_ignore_ascii_case("none"))
        {
            continue;
        }
        let base = pseudo_base(props);
        if base.content.none {
            continue; // no content, no box
        }
        if position
            .as_deref()
            .is_none_or(|value| !trim(value).eq_ignore_ascii_case("absolute"))
        {
            notes.push("pseudo-element that isn't position: absolute".to_owned());
            continue;
        }
        if props
            .get("mix-blend-mode")
            .and_then(|raw| resolve_vars(raw, props))
            .is_some_and(|value| !trim(&value).eq_ignore_ascii_case("normal"))
        {
            notes.push("pseudo-element mix-blend-mode".to_owned());
        }
        let animations = pseudo_animations(props, keyframes, &mut notes);
        inputs.push(LayerInput {
            animations,
            base: base.clone(),
        });
        layers.push((props, base));
    }

    // the emote's own animations that were only about the box aren't news
    for name in &box_animation.names {
        let prefix = format!("animation {name}:");
        style.notes.retain(|note| !note.starts_with(&prefix));
    }

    if layers.is_empty() {
        style.notes.extend(notes);
        return;
    }

    // An emote that only animates its own pose (a filter flash, a shake) and plays a limited
    // number of times (gachiGASM, SNAP, SOTRIGGERED) is played together with its pseudo-elements:
    // the two timelines are merged. One that steps through its sprite sheet, or loops for ever,
    // isn't.
    let sprite = &mut style.sprite;
    let single = sprite.offsets.len() == 1;
    let same_offsets = sprite.offsets.iter().all(|p| *p == sprite.offsets[0]);
    let poses_differ = sprite.has_poses() && !sprite.poses.iter().all(|p| *p == sprite.poses[0]);
    if !single && !(same_offsets && poses_differ && sprite.loop_count > 0) {
        style
            .notes
            .push("pseudo-elements not drawn: the emote is animated itself".to_owned());
        return;
    }
    let merge_own = !single;

    let offset = sprite.offsets[0];
    let pose = if sprite.has_poses() {
        sprite.poses[0].clone()
    } else {
        SpritePose::default()
    };

    // How far outside of the box a moving piece is still drawn (Slumlord's money bags fall in
    // from above). A widened canvas has no room around it, and a piece at rest stays hidden.
    let around = if widened {
        0.0
    } else {
        f64::from(MAX_POSE_MARGIN)
    };

    let baked = bake_layers(&inputs, &bx, &BakeOptions::default());
    match baked {
        Ok(baked) if merge_own => {
            // the emote's own poses, `loop_count` times over
            const MAX_PLAYS: i32 = 50;
            const MIN_MS: i64 = 20;
            const MAX_SEGMENTS: usize = 600;
            let own_poses = sprite.poses.clone();
            let own_ms = sprite.durations_ms.clone();
            let mut own_start: Vec<i64> = Vec::new(); // start of each frame within one play
            let mut cycle: i64 = 0;
            for &ms in &own_ms {
                own_start.push(cycle);
                cycle += MIN_MS.max(i64::from(ms));
            }
            let plays = i64::from(sprite.loop_count.min(MAX_PLAYS));
            let own_total = cycle * plays;

            let mut overlay_start: Vec<i64> = Vec::new();
            let mut overlay_total: i64 = 0;
            for frame in &baked.frames {
                overlay_start.push(overlay_total);
                overlay_total += MIN_MS.max(i64::from(frame.duration_ms));
            }

            let mut bounds: Vec<i64> = vec![0];
            {
                let mut all: Vec<i64> = Vec::new();
                for play in 0..plays {
                    for &start in &own_start {
                        all.push(play * cycle + start);
                    }
                }
                all.extend(&overlay_start);
                all.push(own_total);
                all.push(overlay_total);
                all.sort_unstable();
                for t in all {
                    // two moments closer than a frame can last are one
                    if t - bounds[bounds.len() - 1] >= MIN_MS {
                        bounds.push(t);
                    }
                }
            }
            let total = own_total.max(overlay_total);
            if bounds.len() < 2 || bounds.len() > MAX_SEGMENTS || total <= 0 {
                style.notes.push(
                    "pseudo-elements not drawn: too many frames to combine with the emote's own animation"
                        .to_owned(),
                );
                return;
            }
            if bounds[bounds.len() - 1] < total {
                bounds.push(total);
            }

            let rest_pose = sprite.rest_pose.clone();
            let mut poses: Vec<SpritePose> = Vec::new();
            let mut overlays: Vec<Vec<SpriteOverlay>> = Vec::new();
            let mut durations: Vec<i32> = Vec::new();
            for w in bounds.windows(2) {
                let t = w[0];
                poses.push(if t >= own_total || cycle <= 0 {
                    rest_pose.clone()
                } else {
                    own_poses
                        .get(index_at(&own_start, t % cycle))
                        .cloned()
                        .unwrap_or_else(|| rest_pose.clone())
                });
                overlays.push(if t >= overlay_total {
                    overlays_of(&layers, &baked.rest, &bx, 0.0)
                } else {
                    let frame = &baked.frames[index_at(&overlay_start, t)];
                    overlays_of(&layers, &frame.layers, &bx, around)
                });
                durations.push(i32::try_from(w[1] - t).unwrap_or(i32::MAX));
            }
            if poses.len() == 1 {
                let p = poses[0].clone();
                let o = overlays[0].clone();
                let d = durations[0];
                poses.push(p);
                overlays.push(o);
                durations.push(d);
            }
            sprite.offsets = vec![offset; poses.len()];
            sprite.durations_ms = durations;
            sprite.poses = poses;
            sprite.overlays = overlays;
            sprite.rest_overlays = overlays_of(&layers, &baked.rest, &bx, 0.0);
            sprite.rest_pose = rest_pose;
            sprite.loop_count = 1;
            sprite.rest_offset = offset;
            if baked.truncated {
                notes.push("pseudo-element animation: cut off after 10 s".to_owned());
            }
        }
        Ok(baked) => {
            let mut frames = baked.frames.clone();
            if frames.len() == 1 {
                // what makes a limited animation one
                let first = frames[0].clone();
                frames.push(first);
            }
            sprite.offsets = vec![offset; frames.len()];
            sprite.durations_ms.clear();
            sprite.overlays.clear();
            for frame in &frames {
                sprite.durations_ms.push(frame.duration_ms);
                sprite
                    .overlays
                    .push(overlays_of(&layers, &frame.layers, &bx, around));
            }
            sprite.rest_overlays = overlays_of(&layers, &baked.rest, &bx, 0.0);
            sprite.loop_count = 1;
            sprite.rest_offset = offset;
            if sprite.has_poses() {
                sprite.poses = vec![pose.clone(); frames.len()];
                sprite.rest_pose = pose;
            }
            if baked.truncated {
                notes.push("pseudo-element animation: cut off after 10 s".to_owned());
            }
        }
        Err(problem) if problem == "no duration" || problem == "nothing changes" => {
            // nothing moves: one picture
            let states: Vec<Computed> = inputs
                .iter()
                .map(|input| compute_at(&input.animations, &input.base, 0.0, &bx))
                .collect();
            if merge_own {
                sprite.overlays =
                    vec![overlays_of(&layers, &states, &bx, 0.0); sprite.offsets.len()];
                sprite.rest_overlays = overlays_of(&layers, &states, &bx, 0.0);
            } else {
                sprite.overlays = vec![overlays_of(&layers, &states, &bx, 0.0)];
            }
        }
        Err(problem) => {
            notes.push(format!("pseudo-element animation: {problem}"));
        }
    }

    if sprite.has_overlays() {
        // `transform: scale(-1, 1)` on the emote flips its pseudo-elements and the box they live
        // in as well
        let mut mirrored = false;
        if let Some(raw) = emote.get("transform")
            && let Some(resolved) = resolve_vars(raw, emote)
            && let Some((prop, value)) =
                parse_declaration("transform", &without_translations(&resolved))
        {
            let mut c = Computed::default();
            set_prop(&mut c, prop, value);
            let m = matrix_without_origin(
                &c,
                &BoxSize {
                    width: frame_w,
                    height: frame_h,
                },
            );
            mirrored = m.a < 0.0 && m.d > 0.0;
        }
        sprite.canvas_mirror = mirrored;
        if widened {
            let canvas_w = round_to_int(box_w);
            let image_x = round_to_int(box_animation.image_x);
            sprite.canvas_size = Size::new(canvas_w, style.frame_size.h);
            sprite.canvas_image_pos = Point::new(
                if mirrored {
                    canvas_w - image_x - style.frame_size.w
                } else {
                    image_x
                },
                0,
            );
        }
    }

    style.notes.extend(notes);
}
