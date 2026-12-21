// SPDX-License-Identifier: MIT
//! Integration and regression tests for `DggEmoteCss`:
//! - `:where()` zero specificity
//! - nested `:hover` inside `:not()`, `:is()`, `:where()`, `:has()`
//! - universal selector `*` matching all DOM node types
//! - string-aware comment removal in `strip_comments`
//! - `DggEmoteCss::parse()` and `resolve()` edge cases, stats, and unsupported notes
//! - CSS cascade, `!important`, custom properties, context selectors (`msg-me`, `msg-historical`,
//!   `greentext`, `data-combo`, `data-combo-group`, attribute operators)
//! - pseudo-element overlays (`::before`, `::after`) and sprite image layers (`image_layers`,
//!   `mask-image: radial-gradient()`, `sheet_overhang` canvas)

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::float_cmp)]

use emote_css::{DggEmoteContext, DggEmoteCss, Point, Size};

fn ctx(username: &str) -> DggEmoteContext {
    DggEmoteContext {
        username: username.to_owned(),
        ..DggEmoteContext::default()
    }
}

// ---------------------------------------------------------------------------
// 1. :where() specificity vs :is()
// ---------------------------------------------------------------------------

#[test]
fn where_contributes_zero_specificity_and_matches_like_is() {
    // `.emote.Test` has specificity 2.
    // `:where(.msg-chat.msg-user[data-username="alice"]) .emote.Test` still has specificity 2
    // because `:where(...)` contributes 0, so a later `.emote.Test` rule with specificity 2 wins!
    // Conversely, `:is(.msg-chat.msg-user[data-username="alice"]) .emote.Test` has specificity
    // 3 + 2 = 5 and beats a later `.emote.Test`.
    let css = DggEmoteCss::parse(
        r#"
.emote.WhereTest {
    width: 32px;
    height: 32px;
}
:where(.msg-chat.msg-user[data-username="alice"]) .emote.WhereTest {
    background-position: -64px;
}
.emote.WhereTest {
    background-position: -32px;
}

.emote.IsTest {
    width: 32px;
    height: 32px;
}
:is(.msg-chat.msg-user[data-username="alice"]) .emote.IsTest {
    background-position: -64px;
}
.emote.IsTest {
    background-position: -32px;
}
"#,
    );

    let where_alice = css.resolve("WhereTest", &ctx("alice"), Size::new(128, 32));
    assert!(where_alice.valid);
    assert_eq!(where_alice.sprite.offsets[0], Point::new(32, 0));

    let is_alice = css.resolve("IsTest", &ctx("alice"), Size::new(128, 32));
    assert!(is_alice.valid);
    assert_eq!(is_alice.sprite.offsets[0], Point::new(64, 0));
}

#[test]
fn where_still_matches_and_beats_earlier_equal_specificity_rule() {
    let css = DggEmoteCss::parse(
        r#"
.emote.WhereWin {
    width: 32px;
    height: 32px;
    background-position: -32px;
}
:where(.msg-chat[data-username="bob"]) .emote.WhereWin {
    background-position: -96px;
}
"#,
    );

    // Same specificity (2), later `:where()` wins for bob and does not match alice.
    let bob = css.resolve("WhereWin", &ctx("bob"), Size::new(128, 32));
    assert!(bob.valid);
    assert_eq!(bob.sprite.offsets[0], Point::new(96, 0));

    let alice = css.resolve("WhereWin", &ctx("alice"), Size::new(128, 32));
    assert!(alice.valid);
    assert_eq!(alice.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn nested_where_inside_is_and_not_contributes_zero_specificity() {
    let css = DggEmoteCss::parse(
        r#"
.emote.NestedWhere {
    width: 32px;
    height: 32px;
}
.msg-chat:is(:where(.msg-user[data-username="alice"])) .emote.NestedWhere {
    background-position: -64px;
}
.msg-chat .emote.NestedWhere {
    background-position: -32px;
}
"#,
    );
    // `.msg-chat:is(:where(...)) .emote.NestedWhere` has specificity 1 (msg-chat) + 0 + 2 = 3.
    // `.msg-chat .emote.NestedWhere` also has specificity 1 + 2 = 3, and comes later, so it wins!
    let alice = css.resolve("NestedWhere", &ctx("alice"), Size::new(128, 32));
    assert!(alice.valid);
    assert_eq!(alice.sprite.offsets[0], Point::new(32, 0));
}

// ---------------------------------------------------------------------------
// 2. Nested :hover behaviour
// ---------------------------------------------------------------------------

#[test]
fn nested_hover_evaluates_false_in_static_evaluation() {
    let css = DggEmoteCss::parse(
        r#"
.emote.HoverNot {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.emote.HoverNot:not(:hover) {
    background-position: -32px;
}

.emote.HoverIs {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.emote.HoverIs:is(:hover) {
    background-position: -32px;
}
.emote.HoverIs:where(:hover) {
    background-position: -64px;
}

.emote.HoverIsAlt {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.emote.HoverIsAlt:is(:hover, .HoverIsAlt) {
    background-position: -32px;
}

.emote.HoverHas {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.emote.HoverHas:has(+ .emote:hover) {
    background-position: -32px;
}

/* Top-level :hover still goes to hover_rules and is not drawn statically. */
.emote.HoverNot:hover {
    background-position: -96px;
}
"#,
    );

    assert_eq!(css.stats().hover_rules, 1);

    let not_hover = css.resolve("HoverNot", &ctx("someone"), Size::new(128, 32));
    assert!(not_hover.valid);
    assert_eq!(not_hover.sprite.offsets[0], Point::new(32, 0));

    let is_hover = css.resolve("HoverIs", &ctx("someone"), Size::new(128, 32));
    assert!(is_hover.valid);
    assert_eq!(is_hover.sprite.offsets[0], Point::new(0, 0));

    let is_alt = css.resolve("HoverIsAlt", &ctx("someone"), Size::new(128, 32));
    assert!(is_alt.valid);
    assert_eq!(is_alt.sprite.offsets[0], Point::new(32, 0));

    let mut has_ctx = ctx("someone");
    has_ctx.elements = vec!["HoverHas".to_owned(), "Other".to_owned()];
    has_ctx.element_index = 0;
    let has_hover = css.resolve("HoverHas", &has_ctx, Size::new(128, 32));
    assert!(has_hover.valid);
    assert_eq!(has_hover.sprite.offsets[0], Point::new(0, 0));
}

// ---------------------------------------------------------------------------
// 3. Universal selector * matching
// ---------------------------------------------------------------------------

#[test]
fn universal_selector_matches_all_dom_node_kinds() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Uni {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
* .emote.Uni {
    background-position: -32px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 0);

    let style = css.resolve("Uni", &ctx("someone"), Size::new(128, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));

    // Also works with child combinator (`* > .emote.Uni` matches parent `.text` or `.greentext`)
    let child_css = DggEmoteCss::parse(
        r#"
.emote.UniChild {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
* > .emote.UniChild {
    background-position: -64px;
}
"#,
    );
    let mut green = ctx("someone");
    green.greentext = true;
    let normal = child_css.resolve("UniChild", &ctx("someone"), Size::new(128, 32));
    let in_green = child_css.resolve("UniChild", &green, Size::new(128, 32));
    assert_eq!(normal.sprite.offsets[0], Point::new(64, 0));
    assert_eq!(in_green.sprite.offsets[0], Point::new(64, 0));
}

#[test]
fn universal_selector_works_with_sibling_combinators_and_structural_pseudos() {
    let css = DggEmoteCss::parse(
        r#"
.emote.UniSib {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
* + .emote.UniSib {
    background-position: -32px;
}
.msg-chat > *:first-child ~ .text .emote.UniFirst {
    width: 32px;
    height: 32px;
    background-position: -64px;
}
.msg-chat > *:last-child > .emote.UniText {
    width: 32px;
    height: 32px;
    background-position: -96px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 0);
    assert!(css.depends_on_context("UniSib"));

    // Alone in message: `* + .emote.UniSib` does not match.
    let alone = css.resolve("UniSib", &ctx("someone"), Size::new(128, 32));
    assert_eq!(alone.sprite.offsets[0], Point::new(0, 0));

    // Preceded by a link (`""`), a user mention, or another emote: `* + .emote.UniSib` matches.
    let mut after_link = ctx("someone");
    after_link.elements = vec![String::new(), "UniSib".to_owned()];
    after_link.element_index = 1;
    let with_link = css.resolve("UniSib", &after_link, Size::new(128, 32));
    assert_eq!(with_link.sprite.offsets[0], Point::new(32, 0));

    // `*:first-child` matches `.user` (node kind U), `*:last-child` matches `.text` (node kind T).
    let first_child = css.resolve("UniFirst", &ctx("someone"), Size::new(128, 32));
    assert!(first_child.valid);
    assert_eq!(first_child.sprite.offsets[0], Point::new(64, 0));

    let last_child = css.resolve("UniText", &ctx("someone"), Size::new(128, 32));
    assert!(last_child.valid);
    assert_eq!(last_child.sprite.offsets[0], Point::new(96, 0));
}

// ---------------------------------------------------------------------------
// 4. String-aware CSS comment removal
// ---------------------------------------------------------------------------

#[test]
fn comments_inside_quoted_strings_are_preserved() {
    let css = DggEmoteCss::parse(
        r#"
.emote.CommentStr {
    width: 30px;
    height: 30px;
}
/* real comment before */
.emote.CommentStr::before {
    position: absolute;
    content: "/* keep */"; /* strip after */
}
.emote.CommentStr::after {
    position: absolute;
    content: 'a/* "b" */\'c';
}
"#,
    );
    let style = css.resolve("CommentStr", &ctx("someone"), Size::new(30, 30));
    assert!(style.valid);
    assert!(style.sprite.has_overlays());
    assert_eq!(style.sprite.overlays.len(), 1);
    assert_eq!(style.sprite.overlays[0].len(), 2);
    assert_eq!(style.sprite.overlays[0][0].text, "/* keep */");
    assert_eq!(style.sprite.overlays[0][1].text, "a/* \"b\" */'c");
}

#[test]
fn escaped_backslash_before_quote_still_strips_following_comment() {
    let css = DggEmoteCss::parse(
        r#"
.emote.EscQuote {
    width: 30px;
    height: 30px;
}
.emote.EscQuote::before {
    position: absolute;
    content: "\\"; /* comment after escaped backslash */
}
"#,
    );
    let style = css.resolve("EscQuote", &ctx("someone"), Size::new(30, 30));
    assert!(style.valid);
    assert_eq!(style.sprite.overlays.len(), 1);
    assert_eq!(style.sprite.overlays[0][0].text, "\\");
}

// ---------------------------------------------------------------------------
// 5 & 6. DggEmoteCss parse/resolve integration, selector & cascade tests
// ---------------------------------------------------------------------------

#[test]
fn parse_tracks_unsupported_rules_and_at_rules() {
    let css = DggEmoteCss::parse(
        r#"
@media screen {
  .emote.Skipped { width: 10px; height: 10px; }
}
.emote.BadPseudo:focus { width: 10px; height: 10px; }
.plain-class { width: 10px; }
.emote.Ok { width: 20px; height: 20px; }
.emote.Ok:hover { opacity: 0.5; }
"#,
    );
    assert_eq!(css.stats().emotes, 1);
    assert_eq!(css.stats().rules, 1);
    assert_eq!(css.stats().hover_rules, 1);
    assert_eq!(css.stats().unsupported_rules, 3);
    assert!(!css.has_emote("Skipped"));
    assert!(css.has_emote("Ok"));

    let notes = css.describe_unsupported();
    assert!(notes.iter().any(|n| n.starts_with("at-rule: 1")));
    assert!(notes.iter().any(|n| n.starts_with("pseudo-class focus: 1")));
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("selector isn't for a single emote: 1"))
    );
}

#[test]
fn cascade_respects_specificity_source_order_important_and_vars() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Cascade {
    --shift: -32px;
    width: 32px;
    height: 32px;
    background-position: var(--shift) !important;
}
.msg-chat.msg-me[data-username="alice"] .emote.Cascade {
    --shift: -64px;
    background-position: -96px;
    width: 40px;
}
.msg-chat .emote.Cascade {
    width: 36px;
}
"#,
    );

    let mut alice_me = ctx("alice");
    alice_me.message_classes.push("msg-me".to_owned());
    let styled = css.resolve("Cascade", &alice_me, Size::new(128, 32));
    assert!(styled.valid);
    // Specificity 5 wins for width (40px beats 36px and 32px), and `--shift` is -64px;
    // `!important` wins for `background-position: var(--shift)` -> resolved with winning `--shift` (-64px)!
    assert_eq!(styled.frame_size, Size::new(40, 32));
    assert_eq!(styled.sprite.offsets[0], Point::new(64, 0));
}

#[test]
fn message_context_classes_greentext_and_combo_attributes_match() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Ctx {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.msg-chat.msg-historical .emote.Ctx {
    background-position: -32px;
}
.greentext .emote.Ctx {
    background-position: -64px;
}
.msg-emote[data-combo-group="x10"][data-combo^="1"] .emote.Ctx {
    background-position: -96px;
}
"#,
    );

    let mut hist = ctx("someone");
    hist.message_classes.push("msg-historical".to_owned());
    assert_eq!(
        css.resolve("Ctx", &hist, Size::new(128, 32)).sprite.offsets[0],
        Point::new(32, 0)
    );

    let mut green = ctx("someone");
    green.greentext = true;
    assert_eq!(
        css.resolve("Ctx", &green, Size::new(128, 32))
            .sprite
            .offsets[0],
        Point::new(64, 0)
    );

    let combo = DggEmoteContext {
        combo_message: true,
        combo_count: 12,
        ..DggEmoteContext::default()
    };
    assert_eq!(
        css.resolve("Ctx", &combo, Size::new(128, 32))
            .sprite
            .offsets[0],
        Point::new(96, 0)
    );
}

// ---------------------------------------------------------------------------
// 7. Pseudo-element and sprite-layer regression tests
// ---------------------------------------------------------------------------

#[test]
fn pseudo_element_inherits_custom_properties_and_builds_before_after_overlays() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Badged {
    --badge-color: #ff0000;
    width: 32px;
    height: 32px;
}
.emote.Badged::before {
    content: "!";
    color: var(--badge-color);
    font-size: 12px;
    position: absolute;
    left: 2px;
    top: 1px;
    box-shadow: 0 0 2px #000000;
}
.emote.Badged::after {
    content: "?";
    color: #00ff00;
    font-size: 10px;
    position: absolute;
    right: 2px;
    bottom: 1px;
}
"#,
    );

    let style = css.resolve("Badged", &ctx("someone"), Size::new(32, 32));
    assert!(style.valid);
    assert!(style.sprite.has_overlays());
    assert!(!style.animated());
    assert_eq!(style.sprite.overlays.len(), 1);
    assert_eq!(style.sprite.overlays[0].len(), 2);

    let before = &style.sprite.overlays[0][0];
    assert_eq!(before.text, "!");
    assert_eq!(before.color, [255.0, 0.0, 0.0, 1.0]);
    assert_eq!(before.left, Some(2.0));
    assert_eq!(before.top, Some(1.0));
    assert_eq!(before.shadows.len(), 1);

    let after = &style.sprite.overlays[0][1];
    assert_eq!(after.text, "?");
    assert_eq!(after.color, [0.0, 255.0, 0.0, 1.0]);
    assert_eq!(after.right, Some(2.0));
    assert_eq!(after.bottom, Some(1.0));
}

#[test]
fn combo_image_layers_and_radial_mask_are_built_for_combo_messages() {
    let css = DggEmoteCss::parse(
        r#"
.emote.ARRIVE {
    background-image: url("arrive.png");
    width: 112px;
    height: 32px;
    background-size: 28px 32px;
    background-repeat: repeat-x;
    mask-image: radial-gradient(black 65%, transparent 80%);
}
.emote.ARRIVE::before {
    content: "";
    display: block;
    background: inherit;
    width: 84px;
    height: 16px;
    margin-top: 4px;
    margin-left: 14px;
    filter: brightness(1.5);
    opacity: 0.75;
}
.emote.ARRIVE::after {
    content: "";
    display: block;
    background: inherit;
    width: 56px;
    height: 12px;
    margin-top: 2px;
}
"#,
    );

    // Non-combo message: image layers only activate for combo messages.
    let normal = css.resolve("ARRIVE", &ctx("someone"), Size::new(28, 32));
    assert!(normal.valid);
    assert!(!normal.sprite.has_image_layers());
    assert!(normal.sprite.mask.is_none());

    // Combo message: 1 base layer + ::before + ::after + radial mask.
    let combo_ctx = DggEmoteContext {
        combo_message: true,
        combo_count: 5,
        ..DggEmoteContext::default()
    };
    let combo = css.resolve("ARRIVE", &combo_ctx, Size::new(28, 32));
    assert!(combo.valid);
    assert!(combo.sprite.has_image_layers());
    assert_eq!(combo.sprite.image_layers.len(), 3);

    let base = &combo.sprite.image_layers[0];
    assert_eq!(base.box_.w, 112.0);
    assert_eq!(base.box_.h, 32.0);
    assert!(base.tile_x);
    assert!(!base.tile_y);

    let before = &combo.sprite.image_layers[1];
    assert_eq!(before.box_.x, 14.0);
    assert_eq!(before.box_.y, 4.0);
    assert_eq!(before.box_.w, 84.0);
    assert_eq!(before.box_.h, 16.0);
    assert_eq!(before.opacity, 0.75);
    assert_eq!(before.filters.len(), 1);
    assert!(before.tile_x); // inherited `background-repeat: repeat-x`

    let after = &combo.sprite.image_layers[2];
    assert_eq!(after.box_.y, 22.0); // 4 + 16 + 2
    assert_eq!(after.box_.w, 56.0);
    assert_eq!(after.box_.h, 12.0);

    let mask = combo.sprite.mask.expect("radial mask");
    assert_eq!(mask.inner_pct, 65.0);
    assert_eq!(mask.outer_pct, 80.0);
}

#[test]
fn sheet_overhang_sets_canvas_from_sheet_when_frames_exceed_emote_box() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Ride {
    background-image: url("ride.png");
    width: 46px;
    height: 32px;
    margin-left: 4px;
    background-position: -554px 0px;
    animation: Ride-anim 1s steps(4) 1;
}
@keyframes Ride-anim {
    0% { width: 100px; background-position: -500px; margin-left: -50px; }
    100% { width: 100px; background-position: -900px; margin-left: -50px; }
}
"#,
    );
    let style = css.resolve("Ride", &ctx("someone"), Size::new(1000, 32));
    assert!(style.valid);
    assert!(style.sprite.canvas_from_sheet);
    assert_eq!(style.frame_size, Size::new(46, 32));
    assert_eq!(style.sprite.canvas_size, Size::new(100, 32));
    assert_eq!(style.sprite.canvas_image_pos, Point::new(54, 0));
}

// ---------------------------------------------------------------------------
// 8. CSS tokenization and computed-value regressions
// ---------------------------------------------------------------------------

#[test]
fn keyframes_at_keyword_is_case_insensitive_and_requires_a_boundary() {
    let css = DggEmoteCss::parse(
        r#"
.emote.UpperFrames {
    width: 32px;
    height: 32PX;
    animation: UpperFrames-anim 100MS STEPS(2);
}
@KEYFRAMES UpperFrames-anim {
    FROM { background-position: 0px; }
    TO { background-position: -64px; }
}
@keyframesExtra NotAKeyframesBlock {
    from { background-position: 0px; }
    to { background-position: -64px; }
}
"#,
    );

    assert_eq!(css.stats().keyframes, 1);
    assert!(css.stats().unsupported_rules >= 1);
    let style = css.resolve("UpperFrames", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(
        style.sprite.offsets,
        vec![Point::new(0, 0), Point::new(32, 0)]
    );
}

#[test]
fn animation_custom_property_can_be_declared_after_the_shorthand() {
    let css = DggEmoteCss::parse(
        r#"
.emote.LateVar {
    width: 32px;
    height: 32px;
    animation: VAR(--late-animation);
    --late-animation: LateVar-anim 100ms steps(2);
}
@keyframes LateVar-anim {
    from { background-position: 0px; }
    to { background-position: -64px; }
}
"#,
    );

    let style = css.resolve("LateVar", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(
        style.sprite.offsets,
        vec![Point::new(0, 0), Point::new(32, 0)]
    );
    assert_eq!(style.sprite.durations_ms.len(), 2);
}

#[test]
fn var_expansion_ignores_quoted_text_and_handles_nested_case_insensitive_fallbacks() {
    let css = DggEmoteCss::parse(
        r#"
.emote.VarString {
    width: 32px;
    height: 32px;
    background-position: VAR(--missing, vAr(--also-missing, -32px));
    --quoted-content: "var(--this-is-literal)";
}
.emote.VarString::before {
    content: var(--quoted-content);
    position: absolute;
}
"#,
    );

    let style = css.resolve("VarString", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
    assert_eq!(style.sprite.overlays.len(), 1);
    assert_eq!(style.sprite.overlays[0][0].text, "var(--this-is-literal)");
}

#[test]
fn background_size_accepts_css_whitespace_in_both_rendering_paths() {
    let plain = DggEmoteCss::parse(
        ".emote.SizeWhitespace { width: 32px; height: 32px; background-size: 64px\t8px; }",
    );
    let style = plain.resolve("SizeWhitespace", &ctx("someone"), Size::new(128, 32));
    assert!(style.valid);
    assert_eq!(style.background_size, Size::new(64, 8));

    let layers = DggEmoteCss::parse(
        r#"
.emote.LayerWhitespace {
    background-image: url("layer.png");
    width: 56px;
    height: 16px;
    background-size: 56px	
        16px;
    background-repeat: repeat-x;
}
.emote.LayerWhitespace::before {
    content: "";
    display: block;
    background: inherit;
    width: 56px;
    height: 16px;
}
"#,
    );
    let combo = DggEmoteContext {
        combo_message: true,
        combo_count: 2,
        ..DggEmoteContext::default()
    };
    let layered = layers.resolve("LayerWhitespace", &combo, Size::new(56, 16));
    assert!(layered.valid);
    assert!(layered.sprite.has_image_layers());
    assert_eq!(layered.sprite.image_layers[0].image_size.w, 56.0);
    assert_eq!(layered.sprite.image_layers[0].image_size.h, 16.0);
}

#[test]
fn selector_tokenizer_keeps_escaped_combinators_inside_class_names() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Escaped\+Name {
    width: 32px;
    height: 32px;
    background-position: -32px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 0);
    let style = css.resolve("Escaped+Name", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn selector_parser_respects_parentheses_inside_quoted_attribute_values() {
    let css = DggEmoteCss::parse(
        r#"
.emote.AttrParen {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.msg-chat[data-username="bob)"] .emote.AttrParen {
    background-position: -32px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 0);
    let matching = css.resolve("AttrParen", &ctx("bob)"), Size::new(96, 32));
    let not_matching = css.resolve("AttrParen", &ctx("bob"), Size::new(96, 32));
    assert_eq!(matching.sprite.offsets[0], Point::new(32, 0));
    assert_eq!(not_matching.sprite.offsets[0], Point::new(0, 0));
}

#[test]
fn malformed_attribute_tails_and_arguments_on_simple_pseudos_are_rejected() {
    let css = DggEmoteCss::parse(
        r#"
.emote.StrictSelector {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.msg-chat[data-username="alice" extra] .emote.StrictSelector {
    background-position: -32px;
}
.emote.StrictSelector:first-child(unexpected) {
    background-position: -64px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 2);
    let style = css.resolve("StrictSelector", &ctx("alice"), Size::new(96, 32));
    assert_eq!(style.sprite.offsets[0], Point::new(0, 0));
}

#[test]
fn block_scanner_skips_import_strings_and_escaped_braces() {
    let css = DggEmoteCss::parse(
        r#"
@import url("https://example.invalid/a{b};c.css");
.emote.BlockScan {
    --escaped-brace: token\};
    width: 32px;
    height: 32px;
    background-position: -32px;
}
"#,
    );
    assert!(css.has_emote("BlockScan"));
    assert_eq!(css.stats().rules, 1);
    let style = css.resolve("BlockScan", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn cyclic_custom_property_uses_var_fallback() {
    let css = DggEmoteCss::parse(
        r#"
.emote.VarCycle {
    width: 32px;
    height: 32px;
    --loop: var(--loop);
    background-position: var(--loop, -32px);
}
"#,
    );
    let style = css.resolve("VarCycle", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn animation_parser_does_not_treat_var_text_inside_strings_as_a_function() {
    let css = DggEmoteCss::parse(
        r#"
.emote.VarStringAnimation {
    width: 32px;
    height: 32px;
}
.emote.VarStringAnimation::before {
    content: "var(--not-a-variable)";
    position: absolute;
    width: 16px;
    height: 16px;
    background-image: url("overlay.png");
}
"#,
    );
    let style = css.resolve("VarStringAnimation", &ctx("someone"), Size::new(32, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.overlays.len(), 1);
    assert_eq!(style.sprite.overlays[0][0].text, "var(--not-a-variable)");
}

#[test]
fn background_position_keywords_are_case_insensitive() {
    let css = DggEmoteCss::parse(
        r#"
.emote.PositionCase {
    width: 32px;
    height: 32px;
    background-position: TOP LEFT;
}
"#,
    );
    let style = css.resolve("PositionCase", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(0, 0));
}

#[test]
fn non_default_effect_keywords_are_compared_case_insensitively() {
    let css = DggEmoteCss::parse(
        r#"
.emote.KeywordCase {
    width: 32px;
    height: 32px;
    mask-image: NONE;
    mix-blend-mode: NORMAL;
    animation-name: NONE;
}
"#,
    );
    let style = css.resolve("KeywordCase", &ctx("someone"), Size::new(32, 32));
    assert!(style.valid);
    assert!(!style.notes.iter().any(|note| {
        note == "mask-image" || note == "mix-blend-mode" || note.starts_with("animation NONE")
    }));
}

#[test]
fn relative_combinators_are_only_accepted_inside_has() {
    let css = DggEmoteCss::parse(
        r#"
.emote.RelativeSelector {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
> .emote.RelativeSelector {
    background-position: -32px;
}
.emote.RelativeSelector + {
    background-position: -64px;
}
.msg-chat:not(> .text) .emote.RelativeSelector {
    background-position: -96px;
}
.msg-chat:has(> .text) .emote.RelativeSelector {
    background-position: -32px;
}
"#,
    );
    assert_eq!(css.stats().unsupported_rules, 3);
    let style = css.resolve("RelativeSelector", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn css_hex_escapes_decode_inside_emote_classes_and_attribute_values() {
    let css = DggEmoteCss::parse(
        r#"
.emote.Foo\2b Bar {
    width: 32px;
    height: 32px;
    background-position: 0px;
}
.msg-chat[data-username="A\29 B"] .emote.Foo\2b Bar {
    background-position: -32px;
}
"#,
    );
    let style = css.resolve("Foo+Bar", &ctx("A)B"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets[0], Point::new(32, 0));
}

#[test]
fn filter_angle_units_are_case_insensitive() {
    let css = DggEmoteCss::parse(
        r#"
.emote.FilterUnitCase {
    width: 32px;
    height: 32px;
    filter: brightness(50%) hue-rotate(90DEG);
}
"#,
    );
    let style = css.resolve("FilterUnitCase", &ctx("someone"), Size::new(32, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.filters.len(), 2);
    assert!(
        !style
            .notes
            .iter()
            .any(|note| note == "filter" || note == "filter hue-rotate")
    );
}

#[test]
fn quoted_animation_name_containing_steps_does_not_look_like_a_timing_function() {
    let css = DggEmoteCss::parse(
        r#"
@keyframes "steps(4, end)" {
    from { background-position: 0px; }
    to { background-position: -32px; }
}
@keyframes SpriteSheet {
    from { background-position: 0px; }
    to { background-position: -64px; }
}
.emote.QuotedStepsName {
    width: 32px;
    height: 32px;
    animation: "steps(4, end)" 100ms, SpriteSheet 100ms steps(2, end);
}
"#,
    );
    let style = css.resolve("QuotedStepsName", &ctx("someone"), Size::new(96, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets.len(), 2);
    assert_eq!(style.sprite.offsets[1], Point::new(32, 0));
}

#[test]
fn pseudo_element_layout_keywords_resolve_custom_properties() {
    let css = DggEmoteCss::parse(
        r#"
.emote.PseudoVarHidden {
    --pseudo-display: none;
    width: 32px;
    height: 32px;
}
.emote.PseudoVarHidden::before {
    content: "hidden";
    display: var(--pseudo-display);
    position: absolute;
}
.emote.PseudoVarVisible {
    --pseudo-display: block;
    --pseudo-position: absolute;
    --pseudo-blend: multiply;
    --pseudo-family: "Arial";
    width: 32px;
    height: 32px;
}
.emote.PseudoVarVisible::before {
    content: "visible";
    display: var(--pseudo-display);
    position: var(--pseudo-position);
    mix-blend-mode: var(--pseudo-blend);
    font-family: var(--pseudo-family);
    left: 1px;
    top: 2px;
}
"#,
    );

    let hidden = css.resolve("PseudoVarHidden", &ctx("someone"), Size::new(32, 32));
    assert!(hidden.valid);
    assert!(!hidden.sprite.has_overlays());

    let visible = css.resolve("PseudoVarVisible", &ctx("someone"), Size::new(32, 32));
    assert!(visible.valid);
    assert!(visible.sprite.has_overlays());
    assert_eq!(visible.sprite.overlays[0][0].text, "visible");
    assert_eq!(visible.sprite.overlays[0][0].left, Some(1.0));
    assert_eq!(visible.sprite.overlays[0][0].top, Some(2.0));
    assert_eq!(visible.sprite.overlays[0][0].font_family, "\"Arial\"");
    assert!(
        visible
            .notes
            .iter()
            .any(|note| note == "pseudo-element mix-blend-mode")
    );
    assert!(
        !visible
            .notes
            .iter()
            .any(|note| note == "pseudo-element that isn't position: absolute")
    );
}

#[test]
fn image_layers_resolve_custom_properties_for_repeat_and_opacity() {
    let css = DggEmoteCss::parse(
        r#"
.emote.LayerVars {
    --tile-mode: no-repeat;
    --layer-opacity: 0.25;
    --background-inherit: inherit;
    --mask-style: radial-gradient(black 65%, transparent 80%);
    background-image: url("layer.png");
    background-repeat: var(--tile-mode);
    mask-image: var(--mask-style);
    width: 56px;
    height: 16px;
}
.emote.LayerVars::before {
    content: "";
    display: block;
    background: var(--background-inherit);
    width: 56px;
    height: 16px;
    opacity: var(--layer-opacity);
}
"#,
    );
    let combo = DggEmoteContext {
        combo_message: true,
        combo_count: 2,
        ..DggEmoteContext::default()
    };
    let style = css.resolve("LayerVars", &combo, Size::new(56, 16));
    assert!(style.valid);
    assert!(style.sprite.has_image_layers());
    assert_eq!(style.sprite.image_layers.len(), 2);
    assert!(!style.sprite.image_layers[0].tile_x);
    assert!(!style.sprite.image_layers[0].tile_y);
    assert!(!style.sprite.image_layers[1].tile_x);
    assert!(!style.sprite.image_layers[1].tile_y);
    assert_eq!(style.sprite.image_layers[1].opacity, 0.25);
    let mask = style.sprite.mask.expect("variable-backed radial mask");
    assert_eq!(mask.inner_pct, 65.0);
    assert_eq!(mask.outer_pct, 80.0);
}
