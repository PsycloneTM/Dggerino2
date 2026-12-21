// SPDX-License-Identifier: MIT
//! Tests of the animation engine: the seven `DggCssAnimation` tests of the C++ suite, plus tests for
//! the parts that suite only reaches through `DggEmoteCss` (timing, progress, declarations,
//! interpolation, baking).

#![allow(clippy::expect_used, clippy::unwrap_used)]

use emote_css::{
    Animation, AnimationSpec, BakeOptions, BoxSize, CalcKind, Computed, FilterKind, Jump, Keyframe,
    KeyframeDecl, LayerInput, Length, Prop, TimingKind, TransformFn, TransformKind, Value,
    apply_timing, bake, bake_layers, compute_at, eval_calc, matrix_of, parse_animation_list,
    parse_color_value, parse_declaration, parse_number_prefix, parse_timing_function,
};

const BOX: BoxSize = BoxSize {
    width: 32.0,
    height: 32.0,
};

fn keyframe(offset: f64, decls: &[(&str, &str)]) -> Keyframe {
    Keyframe {
        offset,
        decls: decls
            .iter()
            .map(|(n, v)| KeyframeDecl {
                name: (*n).to_owned(),
                value: (*v).to_owned(),
            })
            .collect(),
    }
}

fn spec(css: &str) -> AnimationSpec {
    parse_animation_list(css)
        .expect("a valid animation")
        .remove(0)
}

fn opacity_fade(css: &str) -> Animation {
    let frames = [
        keyframe(0.0, &[("opacity", "0")]),
        keyframe(1.0, &[("opacity", "1")]),
    ];
    Animation::build(&spec(css), &frames).expect("buildable")
}

fn opacity_of(state: &Computed) -> f64 {
    state.opacity
}

// ---------------------------------------------------------------------------
// The C++ tests
// ---------------------------------------------------------------------------

#[test]
fn number_prefix() {
    let number = |text: &str, expected: f64, used: usize| {
        let (value, consumed) = parse_number_prefix(text).expect(text);
        assert_eq!(value, expected, "{text}");
        assert_eq!(consumed, used, "{text}");
    };
    number("12", 12.0, 2);
    number("-.5", -0.5, 3);
    number("+1.25px", 1.25, 5);
    number("5.", 5.0, 2);
    number("1e3", 1000.0, 3);
    number("1.5E-1s", 0.15, 6);
    // an exponent needs digits: this is a 1 and the unit `em`
    number("1em", 1.0, 1);
    number("1e+", 1.0, 1);
    number("0x10", 0.0, 1);

    for text in ["", ".", "+", "-", "e3", "inf", "nan", "--1", "1e999"] {
        assert!(parse_number_prefix(text).is_none(), "{text}");
    }
}

#[test]
fn numbers_do_not_follow_a_locale() {
    // The Rust port has no locale to follow: "1.5s" always has its decimal point.
    let specs = parse_animation_list("pulse 1.5s 0.25s").expect("valid");
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].duration_ms, 1500.0);
    assert_eq!(specs[0].delay_ms, 250.0);
}

#[test]
fn content_escapes_that_are_not_code_points_become_the_replacement() {
    let text = |css: &str| match parse_declaration("content", css) {
        Some((_, Value::Content(c))) => c.text,
        other => unreachable!("{css}: {other:?}"),
    };
    assert_eq!(text("'\\110000'"), "\u{FFFD}");
    assert_eq!(text("'\\D800'"), "\u{FFFD}");
    assert_eq!(text("'\\0'"), "\u{FFFD}");
    assert_eq!(text("'\\41 B'"), "AB");
}

#[test]
fn huge_iteration_count_is_not_a_play_count() {
    let animation = opacity_fade("pulse 1s 10000000000");
    let baked = bake(
        &[animation],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    assert!(baked.plays >= 0);
    assert!(baked.truncated);
}

#[test]
fn negative_delay_ends_the_bake_earlier() {
    let animation = opacity_fade("pulse 2s -1s forwards");
    let baked = bake(
        &[animation],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    assert!(!baked.truncated);
    let total: i32 = baked.frames.iter().map(|f| f.duration_ms).sum();
    // 2 s long, started 1 s in: one second is left
    assert_eq!(total, 1000);
}

#[test]
fn truncated_layers_rest_where_the_animations_end() {
    let animation = opacity_fade("pulse 20s forwards");
    let layers = [LayerInput {
        animations: vec![animation.clone()],
        base: Computed::default(),
    }];
    let baked = bake_layers(&layers, &BOX, &BakeOptions::default()).expect("bakes");
    assert!(baked.truncated);
    assert_eq!(baked.rest.len(), 1);

    // cut off at 10 s, but at rest the animation is over (20 s)
    let animations = [animation];
    assert_eq!(
        baked.rest[0],
        compute_at(&animations, &Computed::default(), 20_000.0, &BOX)
    );
    assert_ne!(
        baked.rest[0],
        compute_at(&animations, &Computed::default(), 10_000.0, &BOX)
    );
}

#[test]
fn evaluates_calc() {
    let length = eval_calc("calc(76px * -15)").expect("length");
    assert_eq!(length.kind, CalcKind::Length);
    assert_eq!(length.value, -1140.0);

    let time = eval_calc("calc(.035s * 57)").expect("time");
    assert_eq!(time.kind, CalcKind::Time);
    assert!((time.value - 1995.0).abs() < 1e-6);

    let nested = eval_calc("calc((100px - 4px) / 2 + min(1px, 2px))").expect("nested");
    assert_eq!(nested.value, 49.0);

    let ratio = eval_calc("calc(10px / 4px)").expect("ratio");
    assert_eq!(ratio.kind, CalcKind::Number);
    assert_eq!(ratio.value, 2.5);

    assert!(eval_calc("calc(1px * 2px)").is_none()); // not a length
    assert!(eval_calc("calc(1px + 2s)").is_none()); // different types
    assert!(eval_calc("calc(1px / 0)").is_none()); // division by zero
    assert!(eval_calc("calc(1e300px * 1e300)").is_none()); // not finite
    assert!(eval_calc("calc(50% - 4px)").is_none()); // needs a reference
    assert!(eval_calc("calc(1px").is_none()); // not closed
    assert!(eval_calc("calc(var(--x))").is_none()); // variables come first
    assert!(eval_calc("76px").is_none()); // not a calc
}

// ---------------------------------------------------------------------------
// New tests
// ---------------------------------------------------------------------------

#[test]
fn calc_min_max_clamp() {
    assert_eq!(eval_calc("min(3px, 2px, 5px)").expect("min").value, 2.0);
    assert_eq!(eval_calc("max(3px, 2px)").expect("max").value, 3.0);
    assert_eq!(eval_calc("clamp(1px, 9px, 5px)").expect("clamp").value, 5.0);
    assert!(eval_calc("min(1px, 2s)").is_none());
    assert!(eval_calc("clamp(1px, 2px)").is_none());
}

#[test]
fn timing_function_keywords_and_functions() {
    let ease = parse_timing_function("ease").expect("ease");
    assert_eq!(ease.kind, TimingKind::Bezier);
    let linear = parse_timing_function("linear").expect("linear");
    assert_eq!(apply_timing(&linear, 0.3), 0.3);
    assert!((apply_timing(&ease, 0.5) - 0.8024).abs() < 1e-3);
    assert_eq!(apply_timing(&ease, 0.0), 0.0);
    assert_eq!(apply_timing(&ease, 1.0), 1.0);

    assert!(parse_timing_function("cubic-bezier(1.5, 0, 1, 1)").is_none()); // x out of range
    assert!(parse_timing_function("cubic-bezier(0, 0, 1)").is_none());
    assert!(parse_timing_function("steps(0)").is_none());
    assert!(parse_timing_function("steps(1.5)").is_none());
    assert!(parse_timing_function("steps(1, jump-none)").is_none());
    assert!(parse_timing_function("wobble").is_none());
}

#[test]
fn steps_jump_modes() {
    let end = parse_timing_function("steps(4)").expect("steps");
    assert_eq!(apply_timing(&end, 0.49), 0.25);
    assert_eq!(apply_timing(&end, 0.5), 0.5);
    assert_eq!(apply_timing(&end, 1.0), 1.0);

    let start = parse_timing_function("step-start").expect("step-start");
    assert_eq!(start.jump, Jump::Start);
    assert_eq!(apply_timing(&start, 0.01), 1.0);

    let none = parse_timing_function("steps(4, jump-none)").expect("jump-none");
    assert_eq!(apply_timing(&none, 0.0), 0.0);
    assert_eq!(apply_timing(&none, 1.0), 1.0);

    let both = parse_timing_function("steps(2, jump-both)").expect("jump-both");
    assert!((apply_timing(&both, 0.0) - 1.0 / 3.0).abs() < 1e-12);
    assert_eq!(apply_timing(&both, 1.0), 1.0);
}

#[test]
fn animation_list_parsing() {
    let list = parse_animation_list("a 1s ease-in 0.5s 3 alternate both, b 200ms infinite")
        .expect("valid");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "a");
    assert_eq!(list[0].duration_ms, 1000.0);
    assert_eq!(list[0].delay_ms, 500.0);
    assert_eq!(list[0].iterations, 3.0);
    assert!(list[1].infinite());
    assert_eq!(list[1].duration_ms, 200.0);

    assert_eq!(parse_animation_list("none").expect("none").len(), 0);
    assert!(parse_animation_list("1s").is_none()); // no name
    assert!(parse_animation_list("a 1s var(--n)").is_none());
    assert!(parse_animation_list("a 1s -2").is_none()); // negative count
}

#[test]
fn progress_honours_delay_fill_and_direction() {
    let animation = opacity_fade("x 1s 0.5s 2 alternate forwards");
    // before the delay, without `backwards`: no say
    assert_eq!(animation.progress_at(200.0), None);
    assert_eq!(animation.progress_at(1000.0), Some(0.5));
    // second iteration runs backwards
    let back = animation.progress_at(1750.0).expect("running");
    assert!((back - 0.75).abs() < 1e-12);
    // after the end, `forwards` keeps the last frame: the 2nd iteration, reversed, ends at 0
    assert_eq!(animation.progress_at(5000.0), Some(0.0));

    let no_fill = opacity_fade("x 1s 2");
    assert_eq!(no_fill.progress_at(2500.0), None);

    let backwards = opacity_fade("x 1s 0.5s backwards");
    assert_eq!(backwards.progress_at(0.0), Some(0.0));

    let reverse = opacity_fade("x 1s reverse");
    assert_eq!(reverse.progress_at(250.0), Some(0.75));

    let zero = opacity_fade("x 0s");
    assert_eq!(zero.progress_at(0.0), None);
}

#[test]
fn declarations() {
    assert_eq!(
        parse_declaration("opacity", "50%"),
        Some((Prop::Opacity, Value::Number(0.5)))
    );
    assert_eq!(
        parse_declaration("opacity", "3"),
        Some((Prop::Opacity, Value::Number(1.0)))
    );
    assert_eq!(
        parse_declaration("OPACITY", " 0.25 "),
        Some((Prop::Opacity, Value::Number(0.25)))
    );
    assert!(parse_declaration("opacity", "var(--o)").is_none());
    assert!(parse_declaration("opacity", "").is_none());
    assert!(parse_declaration("color", "red").is_none());
    assert!(parse_declaration("font-size", "0px").is_none());
    assert_eq!(
        parse_declaration("letter-spacing", "normal"),
        Some((Prop::LetterSpacing, Value::Number(0.0)))
    );

    let Some((Prop::Transform, Value::Transform(list))) = parse_declaration(
        "transform",
        "translate(10px, 50%) rotate(0.25turn) scale(2)",
    ) else {
        unreachable!("a transform");
    };
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].kind, TransformKind::Translate);
    assert_eq!(list[0].x, Length::px(10.0));
    assert_eq!(list[0].y, Length::pct(50.0));
    assert_eq!(list[1].n[0], 90.0);
    assert_eq!(list[2].n[..2], [2.0, 2.0]);

    // 3D is not a flat transform; `translate(0px 0px)` is not CSS
    assert!(parse_declaration("transform", "translate3d(0, 0, 1px)").is_none());
    assert!(parse_declaration("transform", "translate(0px 0px)").is_none());
    assert!(parse_declaration("transform", "rotate(45)").is_none());
    assert!(parse_declaration("rotate", "45deg").is_some());
}

#[test]
fn colours() {
    assert_eq!(parse_color_value("#fff"), Some([255.0, 255.0, 255.0, 1.0]));
    assert_eq!(parse_color_value("#00ff0080").map(|c| c[1]), Some(255.0));
    assert_eq!(
        parse_color_value("rgba(1, 2, 3, 0.5)"),
        Some([1.0, 2.0, 3.0, 0.5])
    );
    assert_eq!(
        parse_color_value("rgb(300, 2, 3)"),
        Some([255.0, 2.0, 3.0, 1.0])
    );
    assert_eq!(parse_color_value("transparent"), Some([0.0; 4]));
    assert!(parse_color_value("#12345").is_none());
    assert!(parse_color_value("rebeccapurple").is_none());
}

#[test]
fn filters_and_origin_and_clip() {
    let Some((_, Value::Filter(f))) = parse_declaration(
        "filter",
        "grayscale(50%) hue-rotate(0.5turn) drop-shadow(1px 2px 3px #000)",
    ) else {
        unreachable!("a filter");
    };
    assert_eq!(f.len(), 3);
    assert_eq!(f[0].kind, FilterKind::Grayscale);
    assert_eq!(f[0].amount, 0.5);
    assert_eq!(f[1].amount, 180.0);
    assert_eq!((f[2].x, f[2].y, f[2].blur), (1.0, 2.0, 3.0));
    assert!(parse_declaration("filter", "blur(2px)").is_none());

    let Some((_, Value::Origin(o))) = parse_declaration("transform-origin", "bottom left") else {
        unreachable!("an origin");
    };
    assert_eq!((o.x, o.y), (Length::pct(0.0), Length::pct(100.0)));
    assert!(parse_declaration("transform-origin", "left right").is_none());

    let Some((_, Value::Clip(c))) =
        parse_declaration("clip-path", "polygon(0 0, 100% 0, 50% 100%)")
    else {
        unreachable!("a clip");
    };
    assert!(!c.none);
    assert_eq!(c.points.len(), 3);
    assert!(parse_declaration("clip-path", "polygon(0 0, 1px 1px)").is_none());
}

#[test]
fn build_gives_up_or_skips_as_a_browser_would() {
    let s = spec("a 1s");

    // 3D transforms are valid but not supported: the animation is given up
    let frames = [keyframe(0.0, &[("transform", "translate3d(0, 0, 1px)")])];
    assert!(Animation::build(&s, &frames).is_err());

    // an invalid value is dropped on its own; the rest still plays
    let frames = [
        keyframe(
            0.0,
            &[("transform", "translate(0px 0px)"), ("opacity", "0")],
        ),
        keyframe(1.0, &[("opacity", "1")]),
    ];
    let animation = Animation::build(&s, &frames).expect("opacity still plays");
    assert!(animation.animates(Prop::Opacity));
    assert!(!animation.animates(Prop::Transform));

    // `x` is no length unit, so the origin is invalid CSS and dropped
    let frames = [keyframe(
        0.0,
        &[("transform-origin", "-36x 32px"), ("opacity", "0")],
    )];
    assert!(Animation::build(&s, &frames).is_ok());
    // a z offset is CSS we can't play
    let frames = [keyframe(
        0.0,
        &[("transform-origin", "0 0 5px"), ("opacity", "0")],
    )];
    assert!(Animation::build(&s, &frames).is_err());

    // nothing it can do
    let frames = [keyframe(0.0, &[("z-index", "3"), ("-webkit-foo", "1")])];
    let error = Animation::build(&s, &frames).expect_err("nothing to animate");
    assert_eq!(error, "no property it can animate");

    // unknown properties give the animation up, with the reason
    let frames = [keyframe(0.0, &[("margin-left", "3px")])];
    let error = Animation::build(&s, &frames).expect_err("unsupported");
    assert_eq!(error, "keyframe property margin-left: 3px");
}

#[test]
fn per_stop_timing_functions_and_implicit_stops() {
    // only a 50% stop: 0% and 100% are the element's own value
    let frames = [keyframe(
        0.5,
        &[("opacity", "0"), ("animation-timing-function", "linear")],
    )];
    let animation = Animation::build(&spec("a 1s"), &frames).expect("builds");
    let base = Computed::default();
    let at = |p: f64| match animation.value_at(Prop::Opacity, p, &base, &BOX) {
        Value::Number(n) => n,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(at(0.0), 1.0);
    // the implicit 0% stop has no timing of its own: the animation's `ease` shapes 0%..50%
    assert!((at(0.25) - (1.0 - 0.8024)).abs() < 1e-3);
    assert_eq!(at(0.5), 0.0);
    // the 50% stop's `linear` shapes 50%..100%
    assert!((at(0.75) - 0.5).abs() < 1e-12);
    assert_eq!(at(1.0), 1.0);
}

#[test]
fn a_later_animation_wins() {
    let a = opacity_fade("a 1s linear forwards");
    let frames = [
        keyframe(0.0, &[("opacity", "0.25")]),
        keyframe(1.0, &[("opacity", "0.25")]),
    ];
    let b = Animation::build(&spec("b 1s linear forwards"), &frames).expect("builds");
    let state = compute_at(&[a.clone(), b], &Computed::default(), 500.0, &BOX);
    assert_eq!(opacity_of(&state), 0.25);
    let state = compute_at(&[a], &Computed::default(), 500.0, &BOX);
    assert_eq!(opacity_of(&state), 0.5);
}

#[test]
fn matrices_fold_in_the_origin() {
    let state = Computed {
        rotate: vec![TransformFn {
            kind: TransformKind::Rotate,
            n: [90.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ..TransformFn::default()
        }],
        ..Computed::default()
    };
    let bx = BoxSize {
        width: 10.0,
        height: 10.0,
    };
    let m = matrix_of(&state, &bx);
    // the middle of the right edge goes to the middle of the bottom edge
    let (x, y) = (10.0, 5.0);
    let (nx, ny) = (m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f);
    assert!(
        (nx - 5.0).abs() < 1e-9 && (ny - 10.0).abs() < 1e-9,
        "{nx} {ny}"
    );
}

#[test]
fn incompatible_transforms_go_through_a_matrix() {
    let frames = [
        keyframe(0.0, &[("transform", "matrix(1, 0, 0, 1, 0, 0)")]),
        keyframe(1.0, &[("transform", "rotate(90deg)")]),
    ];
    let animation = Animation::build(&spec("a 1s linear forwards"), &frames).expect("builds");
    let state = compute_at(&[animation], &Computed::default(), 500.0, &BOX);
    let m = matrix_of(
        &Computed {
            transform: state.transform,
            ..Computed::default()
        },
        &BOX,
    );
    let half = std::f64::consts::FRAC_PI_4;
    assert!((m.a - half.cos()).abs() < 1e-9);
    assert!((m.b - half.sin()).abs() < 1e-9);
}

#[test]
fn drop_shadows_fade_in_and_out() {
    let frames = [
        keyframe(0.0, &[("filter", "none")]),
        keyframe(
            1.0,
            &[("filter", "drop-shadow(2px 2px 4px rgba(255, 0, 0, 1))")],
        ),
    ];
    let animation = Animation::build(&spec("a 1s linear forwards"), &frames).expect("builds");
    let state = compute_at(&[animation], &Computed::default(), 500.0, &BOX);
    assert_eq!(state.filter.len(), 1);
    let shadow = state.filter[0];
    assert_eq!(shadow.kind, FilterKind::DropShadow);
    assert!((shadow.x - 1.0).abs() < 1e-12);
    assert!((shadow.rgba[3] - 0.5).abs() < 1e-12);
    assert_eq!(shadow.rgba[0], 255.0);
}

#[test]
fn bake_periodic_cycles() {
    let animation = opacity_fade("pulse 1s 3");
    let baked = bake(
        &[animation],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    assert_eq!(baked.plays, 3);
    assert_eq!(baked.frames.len(), 25);
    assert!(!baked.truncated);
    assert_eq!(baked.frames[0].duration_ms, 40);
    assert_eq!(baked.rest.opacity, 1.0);

    let forever = opacity_fade("pulse 1s infinite");
    let baked = bake(
        &[forever],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    assert_eq!(baked.plays, 0);
    assert_eq!(Some(&baked.rest), baked.frames.last().map(|f| &f.state));
}

#[test]
fn bake_failures_say_why() {
    let options = BakeOptions::default();
    let base = Computed::default();

    assert_eq!(
        bake(&[], &base, &BOX, &options).expect_err("empty"),
        "no animation"
    );

    let bad_step = BakeOptions {
        step_ms: 0.0,
        ..options
    };
    let a = opacity_fade("a 1s");
    assert_eq!(
        bake(std::slice::from_ref(&a), &base, &BOX, &bad_step).expect_err("step"),
        "bad step"
    );

    // infinite animations that don't repeat one cycle
    let x = opacity_fade("x 1s infinite");
    let y = opacity_fade("y 2s infinite");
    assert_eq!(
        bake(&[x.clone(), y], &base, &BOX, &options).expect_err("mixed"),
        "infinite animation that doesn't repeat one cycle"
    );
    assert_eq!(
        bake(&[opacity_fade("z 1s 0.5s infinite")], &base, &BOX, &options).expect_err("delay"),
        "infinite animation that doesn't repeat one cycle"
    );

    // a cycle longer than we would bake
    let long = opacity_fade("l 20s infinite");
    assert_eq!(
        bake(&[long], &base, &BOX, &options).expect_err("long"),
        "cycle too long"
    );

    // nothing in it changes: both stops equal the element's own value
    let frames = [
        keyframe(0.0, &[("opacity", "1")]),
        keyframe(1.0, &[("opacity", "1")]),
    ];
    let flat = Animation::build(&spec("f 1s"), &frames).expect("builds");
    assert_eq!(
        bake(&[flat], &base, &BOX, &options).expect_err("flat"),
        "nothing changes"
    );

    // zero duration
    assert_eq!(
        bake(&[opacity_fade("n 0s")], &base, &BOX, &options).expect_err("zero"),
        "no duration"
    );

    // layers need a finite end
    let layers = [LayerInput {
        animations: vec![x],
        base,
    }];
    assert_eq!(
        bake_layers(&layers, &BOX, &options).expect_err("infinite layer"),
        "infinite animation"
    );
    assert_eq!(
        bake_layers(&[], &BOX, &options).expect_err("no layers"),
        "no layers"
    );
}

#[test]
fn equal_neighbouring_frames_are_merged() {
    // steps(2): only two distinct states over 1 s (25 samples of 40 ms, 13 and 12 of a kind)
    let animation = opacity_fade("s 1s steps(2) forwards");
    let baked = bake(
        &[animation],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    assert_eq!(baked.frames.len(), 2);
    assert_eq!(baked.frames[0].state.opacity, 0.0);
    assert_eq!(baked.frames[0].duration_ms, 520);
    assert_eq!(baked.frames[1].state.opacity, 0.5);
    assert_eq!(baked.frames[1].duration_ms, 480);
    // `forwards` leaves it at the end value
    assert_eq!(baked.rest.opacity, 1.0);
}

#[test]
fn frame_durations_are_rounded_to_whole_milliseconds() {
    // 50.6 ms: a 40 ms frame and a 10.6 ms one, which rounds up
    let animation = opacity_fade("short 0.0506s forwards");
    let baked = bake(
        &[animation],
        &Computed::default(),
        &BOX,
        &BakeOptions::default(),
    )
    .expect("bakes");
    let durations: Vec<i32> = baked.frames.iter().map(|f| f.duration_ms).collect();
    assert_eq!(durations, [40, 11]);

    // a tiny total still gets one frame of at least 1 ms
    let tiny = opacity_fade("tiny 0.0001s forwards");
    let baked = bake(&[tiny], &Computed::default(), &BOX, &BakeOptions::default()).expect("bakes");
    assert_eq!(baked.frames.len(), 1);
    assert_eq!(baked.frames[0].duration_ms, 1);
}

#[test]
fn box_shadows_blend_premultiplied_and_pad_the_shorter_list() {
    let frames = [
        keyframe(0.0, &[("box-shadow", "0 0 4px 0 rgba(255, 0, 0, 1)")]),
        keyframe(
            1.0,
            &[(
                "box-shadow",
                "2px 4px 8px 2px rgba(255, 0, 0, 0), 1px 1px #00f",
            )],
        ),
    ];
    let animation = Animation::build(&spec("a 1s linear forwards"), &frames).expect("builds");
    let state = compute_at(&[animation], &Computed::default(), 500.0, &BOX);
    assert_eq!(state.box_shadow.len(), 2);
    let first = state.box_shadow[0];
    assert_eq!(
        (first.x, first.y, first.blur, first.spread),
        (1.0, 2.0, 6.0, 1.0)
    );
    // the colour of the fading shadow stays red; only its alpha is halved
    assert_eq!(first.rgba, [255.0, 0.0, 0.0, 0.5]);
    // the padded one is the blue shadow fading in
    let second = state.box_shadow[1];
    assert_eq!(second.rgba[2], 255.0);
    assert!((second.rgba[3] - 0.5).abs() < 1e-12);
}

#[test]
fn calc_division_by_a_number() {
    assert_eq!(eval_calc("calc(4px / 1)").expect("calc").value, 4.0);
    assert_eq!(
        eval_calc("calc(9px / 3)").expect("calc").kind,
        CalcKind::Length
    );
}

#[test]
fn animation_list_split_respects_quoted_names_and_css_escapes() {
    let quoted = parse_animation_list(r#""slow, steady" 1s, pulse 2s"#).expect("valid list");
    assert_eq!(quoted.len(), 2);
    assert_eq!(quoted[0].name, r#""slow, steady""#);
    assert_eq!(quoted[1].name, "pulse");

    let escaped = parse_animation_list(r"slow\ name 1s").expect("escaped space is part of name");
    assert_eq!(escaped.len(), 1);
    assert_eq!(escaped[0].name, r"slow\ name");
}
