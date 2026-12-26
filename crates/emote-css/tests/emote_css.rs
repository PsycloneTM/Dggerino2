// SPDX-License-Identifier: MIT
//! Port of the 44 `DggEmoteCss` tests from `tests/src/DggEmoteCss.cpp` (the 7 `DggCssAnimation`
//! tests of that file live in `tests/animation.rs`).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::float_cmp)]

use std::sync::LazyLock;

use emote_css::{
    DGG_CHAT_USER_ELEMENT, DggEmoteContext, DggEmoteCss, DggEmoteStyle, Point, Size,
    SpriteColorFilter, SpriteFilterKind, SpritePose,
};

/// The rules of DGG's real `emotes.css` (as of 2026-11-08) for the emotes the tests below look at,
/// with comments left out. The real file is 250 kB.
const FIXTURE_CSS: &str = r#"
.emote.Askers {
    background-image: url("66596cb5db931.png");
    height: 34px;
    width: 5544px;
}
.msg-chat .emote.Askers {
    margin-top: -34px;
    top: 8.5px;
}
.emote.Aware {
    background-image: url("66596d4136715.png");
    height: 32px;
    width: 1152px;
}
.msg-chat .emote.Aware {
    margin-top: -32px;
    top: 8px;
}
.emote.BINGQILIN {
    background-image: url("691926a52c4e6.avif");
    height: 32px;
    width: 6390px;
}
.msg-chat .emote.BINGQILIN {
    margin-top: -32px;
    top: 8px;
}
.emote.dggL {
    background-image: url("6a4e93d269835.png");
    height: 35px;
    width: 825px;
}
.msg-chat .emote.dggL {
    margin-top: -35px;
    top: 8.75px;
}
.emote.glorp {
    background-image: url("691a4c80becd1.png");
    height: 28px;
    width: 308px;
}
.msg-chat .emote.glorp {
    margin-top: -28px;
    top: 7px;
}
.emote.WWWWaiting {
    background-image: url("6918d770809b0.png");
    height: 32px;
    width: 77px;
}
.msg-chat .emote.WWWWaiting {
    margin-top: -32px;
    top: 8px;
}

.emote.mhm {
    background-image: url("690f52d51011d.gif");
    height: 36px;
    width: 44px;
}
.emote.NativeSquare {
    background-image: url("native-square.png");
    height: 34px;
    width: 34px;
}
.emote.NativeWide {
    background-image: url("native-wide.png");
    height: 30px;
    width: 36px;
}
.emote.NativeAnimatedImage {
    background-image: url("native-animated.png");
    height: 28px;
    width: 28px;
}
.emote.mhm {
  transform-origin: bottom;
  transform: scale(calc(28/36));
  filter: hue-rotate(-30deg);
  margin-left: -5px;
  margin-right: -5px;
}
@keyframes Askers-anim {
  100% { background-position: -5544px; }
}
@keyframes Askers-hover {
  100% { background-position: -5544px; }
}
.emote.Askers {
  width: 56px;
  margin-left: -4px;
  margin-right: -4px;
  background-position: 0px;
  background-size: 5544px 34px;
  animation: Askers-anim calc(3.5s / var(--animation-speed, 1)) steps(99) 4;
}
.emote.Askers:hover {
  animation: Askers-hover calc(3.5s / var(--animation-speed, 1)) steps(99) infinite;
}
.emote.Aware {
  height: 32px;
  width: 36px;
  animation: Aware-anim 1.3s steps(31) forwards;
}
.emote.Aware:hover {
  height: 32px;
  width: 36px;
  animation: Aware-hover 1.3s steps(31) forwards 1;
}
@keyframes Aware-anim {
  to { background-position: -1116px; }
}
@keyframes Aware-hover {
  to { background-position: -1116px; }
}
@keyframes BINGQILIN {
  0% { background-position: var(--start); }
  100% { background-position: var(--end); }
}
@keyframes BINGQILIN-hover {
  0% { background-position: var(--start); }
  100% { background-position: var(--end); }
}
.emote.BINGQILIN {
  --start: 0px;
  --end: -2880px;
  width: 32px;
  background-position: -2848px; 
  animation: BINGQILIN steps(90) 3s 1;
}
.emote.BINGQILIN:hover {
  animation: BINGQILIN-hover steps(90) 3s infinite;
}
.msg-chat.msg-user[data-username="igor"] .emote.BINGQILIN {
  --start: -2880px;
  --end: -6390px;
  width: 39px;
  background-position: -6351px;
}
.emote.dggL {
  height: 35px;
  width: 33px;
  background-position: 0px;
  transition: all 0.5s;
}
.msg-chat.msg-user[data-username="peachachoo"] .emote.dggL {
  background-position: -693px;
  transition: all 0.5s;
}
.msg-chat.msg-user .user.flair13 ~ .text .emote.dggL {
  
  background-position: -33px;
  transition: all 0.5s;
}
.msg-chat.msg-user .user.flair1 ~ .text .emote.dggL {
  
  background-position: -66px;
  transition: all 0.5s;
}
.msg-chat.msg-user .user.flair3 ~ .text .emote.dggL {
  
  background-position: -99px;
  transition: all 0.5s;
}
.msg-chat.msg-user .user.flair8 ~ .text .emote.dggL {
  
  background-position: -132px;
  transition: all 0.5s;
}
.msg-chat.msg-user .user.flair42 ~ .text .emote.dggL {
  
  background-position: -165px;
  animation: dggL-T5 3s steps(19) infinite;
  transition: all 0.5s;
}
@keyframes dggL-T5 {
  0% {
    background-position: -165px;
  }
  100% {
    background-position: -792px;
  }
}
.emote.dggL:hover {
  
  background-position: 0px;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 3px #ffffff);
}
.msg-chat.msg-user .user.flair13 ~ .text .emote.dggL:hover {
  
  background-position: -33px;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 1px #ffffff)
    drop-shadow(0px 0px 3px #00a6ff);
}
.msg-chat.msg-user .user.flair1 ~ .text .emote.dggL:hover {
  
  background-position: -66px;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 1px #ffffff)
    drop-shadow(0px 0px 3px #00ffe2);
}
.msg-chat.msg-user .user.flair3 ~ .text .emote.dggL:hover {
  
  background-position: -99px;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 1px #ffffff)
    drop-shadow(0px 0px 3px #49ff00);
}
.msg-chat.msg-user .user.flair8 ~ .text .emote.dggL:hover {
  
  background-position: -132px;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 1px #ffffff)
    drop-shadow(0px 0px 3px #ff00ef);
}
.msg-chat.msg-user .user.flair42 ~ .text .emote.dggL:hover {
  
  background-position: -165px;
  animation: dggL-T5 1.9s steps(19) infinite;
  transition: all 0.5s;
  filter: brightness(1.25) drop-shadow(0px 0px 1px #ffffff)
    drop-shadow(0px 0px 1px #ff0000) drop-shadow(0px 0px 1px #ff7f00)
    drop-shadow(0px 0px 1px #ffff00) drop-shadow(0px 0px 1px #00ff00)
    drop-shadow(0px 0px 1px #8b00ff) drop-shadow(0px 0px 2px #0000ff);
}
.emote.glorp {
    height: 28px;
    width: 28px;
    background-position: 0px;
    background-repeat: no-repeat;
}
[data-username="prsek"] .emote.glorp {
    height: 28px;
    width: 28px;
    background-position: -110px;
    background-repeat: no-repeat;
    filter: hue-rotate(10deg) brightness(0.9) saturate(1.1);
}
[data-username="destiny"] .emote.glorp {
    height: 28px;
    width: 28px;
    background-position: -110px;
    background-repeat: no-repeat;
    filter: hue-rotate(10deg) brightness(0.9) saturate(1.1);
}
.emote.glorp:hover {
    filter: brightness(1.1) drop-shadow(0px 0px 3px #f7f7d7);
    transition: ease-out .4s;
}
.emote.WWWWaiting {
  width: 36px;
}
.msg-chat.msg-user[data-username="mrmouton"] .emote.WWWWaiting {
  width: 41px;
  background-position: -36px;
}
.msg-chat.msg-user[data-username="jaydrvernanda"] .emote.WWWWaiting {
  width: 36px;
  background-position: -0px;
}
"#;

static CSS: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(FIXTURE_CSS));

fn user_context(nick: &str) -> DggEmoteContext {
    DggEmoteContext {
        username: nick.to_owned(),
        ..DggEmoteContext::default()
    }
}

fn total_ms(style: &DggEmoteStyle) -> i32 {
    style.sprite.durations_ms.iter().sum()
}

fn assert_near(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} (+/- {eps}), got {actual}"
    );
}

#[test]
fn parses_the_fixture() {
    assert!(!CSS.is_empty());
    assert_eq!(CSS.stats().emotes, 10);
    assert_eq!(CSS.stats().unsupported_rules, 0);
}

#[test]
fn mhm_keeps_full_gif_frame_and_its_css_transform_and_filter() {
    let style = CSS.resolve("mhm", &user_context("someone"), Size::new(44, 36));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(44, 36));
    assert_eq!(style.sprite.offsets.len(), 1);
    assert_eq!(style.sprite.offsets[0], Point::new(0, 0));
    assert!(!style.animated());
    // `transform: scale(calc(28/36))` with `transform-origin: bottom` is a pose of the one frame
    // (the calc() used to make the whole transform be ignored); the pose carries the hue-rotate
    // filter, too
    assert!(style.sprite.has_poses());
    assert_eq!(style.sprite.poses.len(), 1);
    let pose = &style.sprite.poses[0];
    assert_near(pose.matrix[0], 28.0 / 36.0, 1e-9);
    assert_near(pose.matrix[3], 28.0 / 36.0, 1e-9);
    assert_near(pose.matrix[4], 22.0 * (1.0 - 28.0 / 36.0), 1e-9);
    assert_near(pose.matrix[5], 36.0 * (1.0 - 28.0 / 36.0), 1e-9);
    assert_eq!(pose.filters.len(), 1);
    assert_eq!(pose.filters[0].kind, SpriteFilterKind::HueRotate);
    assert_eq!(pose.filters[0].amount, -30.0);
    // Not the plain image any more.
    assert!(!style.is_whole_image(Size::new(44, 36)));
}

#[test]
fn full_image_assets_remain_on_native_image_path() {
    // Full-image assets are not sprite sheets. Their file decoder determines whether they contain
    // multiple frames; playback is handled generically by the native image path, without
    // emote-name or neighboring-emote rules.
    let square = CSS.resolve("NativeSquare", &user_context("someone"), Size::new(34, 34));
    assert!(square.valid);
    assert_eq!(square.frame_size, Size::new(34, 34));
    assert!(square.sprite.filters.is_empty());
    assert!(square.is_whole_image(Size::new(34, 34)));

    let wide = CSS.resolve("NativeWide", &user_context("someone"), Size::new(36, 30));
    assert!(wide.valid);
    assert_eq!(wide.frame_size, Size::new(36, 30));
    assert!(wide.sprite.filters.is_empty());
    assert!(wide.is_whole_image(Size::new(36, 30)));

    let animated = CSS.resolve(
        "NativeAnimatedImage",
        &user_context("someone"),
        Size::new(28, 28),
    );
    assert!(animated.valid);
    assert_eq!(animated.frame_size, Size::new(28, 28));
    assert!(animated.sprite.filters.is_empty());
    assert!(animated.is_whole_image(Size::new(28, 28)));
}

#[test]
fn unknown_emote_has_no_style() {
    assert!(!CSS.has_emote("NotAnEmote"));
    assert!(
        !CSS.resolve("NotAnEmote", &user_context("x"), Size::new(10, 10))
            .valid
    );
}

#[test]
fn empty_stylesheet_resolves_nothing() {
    let empty = DggEmoteCss::parse("");
    assert!(empty.is_empty());
    assert!(
        !empty
            .resolve("Askers", &user_context("x"), Size::new(5544, 34))
            .valid
    );
}

#[test]
fn askers_shows_one_frame_of_ninety_nine() {
    // The manifest says 5544x34. That's the whole sheet, not the emote.
    let style = CSS.resolve("Askers", &user_context("someone"), Size::new(5544, 34));
    assert!(style.valid);
    assert_eq!(style.frame_size.w, 56);
    assert_eq!(style.frame_size.h, 34);
    assert_eq!(style.sprite.offsets.len(), 99);
    assert_eq!(style.sprite.offsets.first().unwrap().x, 0);
    assert_eq!(style.sprite.offsets.last().unwrap().x, 98 * 56);
    assert_eq!(style.sprite.durations_ms.len(), 99);
    assert_eq!(total_ms(&style), 3500);
    assert!(style.animated());
    assert!(!style.is_whole_image(Size::new(5544, 34)));
    assert!(!CSS.depends_on_context("Askers"));
}

#[test]
fn aware_has_thirty_one_frames() {
    let style = CSS.resolve("Aware", &user_context("someone"), Size::new(1152, 32));
    assert!(style.valid);
    assert_eq!(style.frame_size.w, 36);
    assert_eq!(style.frame_size.h, 32);
    assert_eq!(style.sprite.offsets.len(), 31);
    assert_eq!(style.sprite.offsets.last().unwrap().x, 30 * 36);
    assert_eq!(total_ms(&style), 1300);
}

#[test]
fn keyframe_position_reads_x_when_a_vertical_keyword_comes_first() {
    // `top right` is x = right, `bottom left` is x = left: the first token is only x if it is
    // not top or bottom
    let sheet = DggEmoteCss::parse(
        r#"
@keyframes Corner-anim {
  0% { background-position: top right; }
  100% { background-position: bottom left; }
}
.emote.Corner {
  width: 100px;
  height: 10px;
  animation: Corner-anim 1s steps(10) forwards;
}
"#,
    );
    let style = sheet.resolve("Corner", &user_context("someone"), Size::new(1000, 10));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets.len(), 10);
    // right edge of a 1000 px sheet for a 100 px frame, then 9/10 of the way to the left edge
    assert_eq!(style.sprite.offsets.first().unwrap().x, 900);
    assert_eq!(style.sprite.offsets.last().unwrap().x, 90);
}

#[test]
fn bingqilin_uses_igors_range_for_igor() {
    let normal = CSS.resolve("BINGQILIN", &user_context("someone"), Size::new(6390, 32));
    assert!(normal.valid);
    assert_eq!(normal.frame_size.w, 32);
    assert_eq!(normal.sprite.offsets.len(), 90);
    assert_eq!(normal.sprite.offsets.first().unwrap().x, 0);
    assert_eq!(normal.sprite.offsets.last().unwrap().x, 2848);
    assert_eq!(total_ms(&normal), 3000);

    let igor = CSS.resolve("BINGQILIN", &user_context("igor"), Size::new(6390, 32));
    assert!(igor.valid);
    assert_eq!(igor.frame_size.w, 39);
    assert_eq!(igor.frame_size.h, 32);
    assert_eq!(igor.sprite.offsets.len(), 90);
    assert_eq!(igor.sprite.offsets.first().unwrap().x, 2880);
    assert_eq!(igor.sprite.offsets.last().unwrap().x, 6351);

    assert!(CSS.depends_on_context("BINGQILIN"));
}

#[test]
fn dgg_l_picks_the_variant_of_the_user_and_the_tier() {
    let sheet = Size::new(825, 35);

    let normal = CSS.resolve("dggL", &user_context("someone"), sheet);
    assert!(normal.valid);
    assert_eq!(normal.frame_size.w, 33);
    assert_eq!(normal.frame_size.h, 35);
    assert_eq!(normal.sprite.offsets.len(), 1);
    assert_eq!(normal.sprite.offsets[0].x, 0);
    assert!(!normal.animated());

    // a username selector
    let peach = CSS.resolve("dggL", &user_context("peachachoo"), sheet);
    assert_eq!(peach.sprite.offsets.len(), 1);
    assert_eq!(peach.sprite.offsets[0].x, 693);

    // `.user.flair13 ~ .text`: the flair that colours the nick
    let mut tier = user_context("someone");
    tier.message_classes.push("flair13".to_owned());
    tier.nick_color_flair = "flair13".to_owned();
    let t1 = CSS.resolve("dggL", &tier, sheet);
    assert_eq!(t1.sprite.offsets.len(), 1);
    assert_eq!(t1.sprite.offsets[0].x, 33);

    // a flair the user has but that doesn't colour the nick doesn't count
    let mut other = user_context("someone");
    other.message_classes.push("flair13".to_owned());
    let none = CSS.resolve("dggL", &other, sheet);
    assert_eq!(none.sprite.offsets.len(), 1);
    assert_eq!(none.sprite.offsets[0].x, 0);

    assert!(CSS.depends_on_context("dggL"));
}

#[test]
fn glorp_is_tinted_for_some_users() {
    let sheet = Size::new(308, 28);

    let normal = CSS.resolve("glorp", &user_context("someone"), sheet);
    assert!(normal.valid);
    assert_eq!(normal.frame_size.w, 28);
    assert_eq!(normal.sprite.offsets[0].x, 0);
    assert!(normal.sprite.filters.is_empty());

    for nick in ["prsek", "destiny"] {
        let tinted = CSS.resolve("glorp", &user_context(nick), sheet);
        assert!(tinted.valid);
        assert_eq!(tinted.sprite.offsets[0].x, 110);
        assert_eq!(tinted.sprite.filters.len(), 3);
        assert_eq!(tinted.sprite.filters[0].kind, SpriteFilterKind::HueRotate);
        assert_near(tinted.sprite.filters[0].amount, 10.0, 1e-9);
        assert_eq!(tinted.sprite.filters[1].kind, SpriteFilterKind::Brightness);
        assert_near(tinted.sprite.filters[1].amount, 0.9, 1e-9);
        assert_eq!(tinted.sprite.filters[2].kind, SpriteFilterKind::Saturate);
        assert_near(tinted.sprite.filters[2].amount, 1.1, 1e-9);
    }
}

#[test]
fn www_waiting_is_wider_for_mrmouton() {
    let sheet = Size::new(77, 32);

    let normal = CSS.resolve("WWWWaiting", &user_context("someone"), sheet);
    assert!(normal.valid);
    assert_eq!(normal.frame_size.w, 36);
    assert_eq!(normal.frame_size.h, 32);
    assert_eq!(normal.sprite.offsets[0].x, 0);

    let mouton = CSS.resolve("WWWWaiting", &user_context("mrmouton"), sheet);
    assert!(mouton.valid);
    assert_eq!(mouton.frame_size.w, 41);
    assert_eq!(mouton.frame_size.h, 32);
    assert_eq!(mouton.sprite.offsets[0].x, 36);
}

#[test]
fn whole_image_is_recognised() {
    let mut style = DggEmoteStyle {
        valid: true,
        frame_size: Size::new(32, 32),
        ..DggEmoteStyle::default()
    };
    style.sprite.frame_size = Size::new(32, 32);
    style.sprite.offsets = vec![Point::new(0, 0)];
    style.sprite.durations_ms = vec![0];

    assert!(style.is_whole_image(Size::new(32, 32)));
    assert!(!style.is_whole_image(Size::new(64, 32)));
    assert!(!style.is_whole_image(Size::default()));

    style.sprite.filters.push(SpriteColorFilter {
        kind: SpriteFilterKind::Invert,
        amount: 1.0,
        ..SpriteColorFilter::default()
    });
    assert!(!style.is_whole_image(Size::new(32, 32)));
}

#[test]
fn styles_that_draw_the_same_share_a_key() {
    let sheet = Size::new(825, 35);
    let a = CSS.resolve("dggL", &user_context("someone"), sheet);
    let b = CSS.resolve("dggL", &user_context("somebody"), sheet);
    let c = CSS.resolve("dggL", &user_context("peachachoo"), sheet);
    assert_eq!(a.cache_key(), b.cache_key());
    assert_ne!(a.cache_key(), c.cache_key());
}

#[test]
fn askers_plays_four_times_and_rests_on_the_first_frame() {
    let style = CSS.resolve("Askers", &user_context("someone"), Size::new(5544, 34));
    assert!(style.valid);
    assert_eq!(style.sprite.loop_count, 4);
    assert!(style.sprite.plays_once());
    // no `forwards`: it goes back to the element's own position
    assert_eq!(style.sprite.rest_offset, Point::new(0, 0));
}

#[test]
fn aware_plays_once_and_stays_on_the_last_frame() {
    let style = CSS.resolve("Aware", &user_context("someone"), Size::new(1152, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.loop_count, 1);
    // `forwards` keeps the end of the keyframes: the 32nd frame of the sheet, which is one past
    // the 31 that steps(31) shows
    assert_eq!(style.sprite.rest_offset, Point::new(31 * 36, 0));
}

#[test]
fn bingqilin_plays_once_and_goes_back_to_its_own_frame() {
    let style = CSS.resolve("BINGQILIN", &user_context("someone"), Size::new(6390, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.loop_count, 1);
    assert_eq!(style.sprite.rest_offset, Point::new(2848, 0));
}

#[test]
fn infinite_animations_keep_looping() {
    let style = CSS.resolve("dggL", &user_context("someone"), Size::new(825, 35));
    assert!(style.valid);
    if style.animated() {
        assert_eq!(style.sprite.loop_count, 0);
        assert!(!style.sprite.plays_once());
    }
}

const GLOW_CSS: &str = r#"
.emote.Glowy {
  width: 30px;
  height: 30px;
  filter: brightness(1.1) drop-shadow(0px 0px 3px #001eff);
}
.emote.Star {
  width: 30px;
  height: 30px;
  animation: Star-anim 100ms 4;
}
@keyframes Star-anim {
  0%, 100% { filter: contrast(1.2); }
  50% { filter: contrast(1); }
}
.emote.Star::before {
  content: "*";
  font-size: 10px;
  color: white;
  position: absolute;
  top: 5px;
  left: 12px;
  opacity: 0;
  animation: Star-before 300ms 1 linear;
}
@keyframes Star-before {
  0% { opacity: 1; filter: drop-shadow(0 0 3px white); }
  100% { opacity: 0; }
}
"#;

static GLOW_PARSED: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(GLOW_CSS));

#[test]
fn drop_shadow_of_the_emote_becomes_a_filter_with_room_around_it() {
    let style = GLOW_PARSED.resolve("Glowy", &user_context("someone"), Size::new(30, 30));
    assert!(style.valid);
    assert_eq!(style.sprite.filters.len(), 2);
    let shadow = style.sprite.filters.last().unwrap();
    assert_eq!(shadow.kind, SpriteFilterKind::DropShadow);
    assert_eq!(shadow.shadow_blur, 3.0);
    assert_eq!(shadow.shadow_rgba[2], 255.0);
    // 1.5 * blur, rounded up
    assert_eq!(style.sprite.glow_margin, 5);
}

#[test]
fn pseudo_element_is_played_with_the_emotes_own_pose_animation() {
    let style = GLOW_PARSED.resolve("Star", &user_context("someone"), Size::new(30, 30));
    assert!(style.valid);
    assert!(style.sprite.has_overlays());
    assert!(style.sprite.is_valid());
    assert!(style.sprite.offsets.len() > 1);
    assert_eq!(style.sprite.overlays.len(), style.sprite.offsets.len());
    assert_eq!(style.sprite.poses.len(), style.sprite.offsets.len());
    assert!(style.sprite.plays_once());
    // the star fades out after 300 ms and the shake runs 4 * 100 ms
    assert_eq!(total_ms(&style), 400);
}

// COGGERS as on the site: the spin is a transform animation, and a second rule reverses it for
// every even emote of a message.
const COGGERS_CSS: &str = r#"
.emote.COGGERS {
    background-image: url("65f6c4a6484eb.png");
    height: 32px;
    width: 32px;
}
.msg-chat .emote.COGGERS {
    margin-top: -32px;
    top: 8px;
}
@keyframes COGGERS-anim {
    0% { transform: rotate(0deg); }
    100% { transform: rotate(1080deg); }
}
@keyframes COGGERS-anim-hover {
    0% { transform: rotate(0deg); }
    100% { transform: rotate(360deg); }
}
.emote.COGGERS {
    animation: COGGERS-anim 2.4s 1 cubic-bezier(0.15, 0, 0.85, 1);
}
.emote.COGGERS:hover {
    animation: COGGERS-anim-hover 0.8s infinite linear;
}
.emote.COGGERS:nth-child(even) {
    animation-direction: reverse;
}
"#;

static COGGERS_PARSED: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(COGGERS_CSS));

#[test]
fn coggers_spins_in_every_position_of_a_message() {
    // first of the message: odd, spins forwards
    let mut first = user_context("someone");
    first.elements = vec!["COGGERS".to_owned(), "COGGERS".to_owned()];
    first.element_index = 0;
    let odd = COGGERS_PARSED.resolve("COGGERS", &first, Size::new(32, 32));
    assert!(odd.valid);
    assert!(odd.animated());
    assert_eq!(odd.sprite.loop_count, 1);

    // second: even, `animation-direction: reverse` used to throw the whole animation away
    let mut second = first;
    second.element_index = 1;
    let even = COGGERS_PARSED.resolve("COGGERS", &second, Size::new(32, 32));
    assert!(even.valid);
    assert!(even.animated());
    assert_eq!(even.sprite.loop_count, 1);
    assert_eq!(even.sprite.poses.len(), odd.sprite.poses.len());
    // reversed: a quarter of the way in, the two aren't turned the same way (frame 0 of both is
    // upright, as 1080 degrees is three whole turns)
    assert!(even.sprite.poses.len() > 8);
    let quarter = even.sprite.poses.len() / 4;
    assert_ne!(
        even.sprite.poses[quarter].matrix,
        odd.sprite.poses[quarter].matrix
    );
}

// OverRustle as on the site: it shakes by moving itself 3 px with `left`.
// Slider comes in from the left like GIGASIP: a box that moves, not a shake.
const NUDGE_CSS: &str = r#"
.emote.OverRustle {
    background-image: url("653c2e9e780ae.png");
    height: 30px;
    width: 33px;
}
.msg-chat .emote.OverRustle {
    margin-top: -30px;
    top: 7.5px;
}
.emote.Slider {
    background-image: url("65f6c4a6484ee.png");
    height: 30px;
    width: 29px;
}
.msg-chat .emote.Slider {
    margin-top: -30px;
    top: 7.5px;
}
@keyframes OverRustle-anim {
    from { left: 0; }
    to { left: 3px; }
}
.emote.OverRustle {
    animation: OverRustle-anim 100ms 7;
}
@keyframes Slider-anim {
  0% { left: -29px; }
  100% { left: 0px; }
}
.emote.Slider {
  animation: Slider-anim 1.5s 1 ease-out;
}
"#;

static NUDGE_PARSED: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(NUDGE_CSS));

#[test]
fn left_nudge_of_the_emote_is_played_as_a_shift() {
    let style = NUDGE_PARSED.resolve("OverRustle", &user_context("someone"), Size::new(33, 30));
    assert!(style.valid);
    assert!(style.animated());
    assert_eq!(style.sprite.loop_count, 7);
    assert!(style.sprite.poses.len() > 2);
    assert_eq!(style.sprite.poses.len(), style.sprite.offsets.len());

    // the picture moves right by up to 3 px and is back where it was at the end
    let mut most = 0.0f64;
    for pose in &style.sprite.poses {
        assert!(pose.matrix[4] >= -0.01);
        assert!(pose.matrix[4] <= 3.01);
        most = most.max(pose.matrix[4]);
    }
    assert!(most > 1.0);
}

#[test]
fn slide_in_of_the_emote_reaches_outside_its_box() {
    let style = NUDGE_PARSED.resolve("Slider", &user_context("someone"), Size::new(29, 30));
    assert!(style.valid);
    assert!(style.animated());
    assert!(style.sprite.glow_margin > 0);
}

// NoTears exactly as on the site (copied from emotes.css, lines 1801-1809 and 6409-6544, including
// the mirrored rules): it throws a banana, its `::before`, unless it is alone, last after an
// emote, or a name (`.chat-user`) sits right in front of it.
const CHAT_USER_CSS: &str = r#"
.emote.NoTears {
    background-image: url("5c2bbd3411c78.png");
    height: 30px;
    width: 31px;
}
.msg-chat .emote.NoTears {
    margin-top: -30px;
    top: 7.5px;
}
@keyframes NoTears-z {
  0%, 100% { z-index: 2; }
}
@keyframes NoTears-z-hover {  
  0%, 100% { z-index: 2; }
}
@keyframes NoTears-size {
  0%, 100% { 
  width: 69px;
  background-position: 6px;
  margin-left: -6px;
  margin-right: -20px; }
}

@keyframes NoTears-size-hover {
  0%, 100% {
  width: 69px;
  background-position: 6px;
  margin-left: -6px;
  margin-right: -20px; }
}

.emote.NoTears {
  --t-NoTears: 0.8s;
  margin-right: 12px;
  background-repeat: no-repeat;
  animation: NoTears-z var(--t-NoTears) 1 -.15s, NoTears-size var(--t-NoTears) 3 -.15s;
}

.emote.NoTears:hover {
  animation: NoTears-z-hover var(--t-NoTears) 1, NoTears-size-hover var(--t-NoTears) 3;
}

@keyframes NoTears-anim {
  0% { transform: rotate(-60deg) scaleX(.4); right: 47px; top: 12px; }
  15% { transform: rotate(-120deg) scaleX(.4); right: 57px; top: 12px; animation-timing-function: linear; }
  48% { transform: rotate(150deg) scaleX(.4); right: 17px; top: 1px; animation-timing-function: linear; }
  80% {transform: rotate(500deg) scaleX(.4); right: -21px; top: 9px; animation-timing-function: linear; }
}
@keyframes NoTears-anim-hover {
  0% { transform: rotate(-60deg) scaleX(.4); right: 47px; top: 12px; }
  20% { transform: rotate(-120deg) scaleX(.4); right: 57px; top: 12px; animation-timing-function: linear; }
  48% { transform: rotate(150deg) scaleX(.4); right: 17px; top: 1px; animation-timing-function: linear; }
  80% {transform: rotate(500deg) scaleX(.4); right: -21px; top: 9px; animation-timing-function: linear; }
}
.emote.NoTears::before{
    content: "🍌";
    text-indent: 0;
    color: white;
    font-size: 17px;
    line-height: initial;
    position: absolute;
    opacity: 1;
    top: -34px;
    text-shadow: none;
    width: 17px;
    transform: scaleX(.4) rotate(90deg);
    transform-origin: 55% 55%;
    animation: NoTears-anim var(--t-NoTears) 3 ease -.15s;
}
.emote.NoTears:hover::before {
    animation: NoTears-anim-hover var(--t-NoTears) infinite ease;
}

.emote.NoTears:only-child,
.emote + .emote.NoTears:last-child,
.chat-user + .emote.NoTears,
.emote.NoTears:has(+ .emote.Clap),
.emote.NoTears:has(+ .emote.RapThis),
.emote.NoTears:has(+ .emote.Sippy),
.emote.NoTears:has(+ .emote.ZoomerSippy),
.emote.NoTears:has(+ .emote.BoomerSippy),
.emote.NoTears:has(+ .emote.NoTears) {
  width: 31px;
  margin-right: 0 !important;
  animation: none;
}
.emote.NoTears:only-child::before,
.emote + .emote.NoTears:last-child::before,
.chat-user + .emote.NoTears::before,
.emote.NoTears:has(+ .emote.Clap)::before,
.emote.NoTears:has(+ .emote.RapThis)::before,
.emote.NoTears:has(+ .emote.Sippy)::before,
.emote.NoTears:has(+ .emote.ZoomerSippy)::before,
.emote.NoTears:has(+ .emote.BoomerSippy)::before,
.emote.NoTears:has(+ .emote.NoTears)::before {
  animation: none;
}

.emote.NoTears + .chat-user + .emote.NoTears,
.emote.NoTears + .emote:not(.NoTears) + .emote.NoTears {
  transform: scale(-1, 1);
  margin-left: 12px;
  margin-right: 0px;
  animation: NoTears-z var(--t-NoTears) 1 -.15s, NoTears-size-flipped var(--t-NoTears) 3 -.15s;
}

.emote.NoTears + .chat-user + .emote.NoTears:hover,
.emote.NoTears + .emote:not(.NoTears) + .emote.NoTears:hover {
  margin-left: 0px;
  animation: NoTears-z-hover var(--t-NoTears) 1, NoTears-size-flipped-hover var(--t-NoTears) 3;
}

.emote.NoTears + .chat-user + .emote.NoTears::before,
.emote.NoTears + .emote:not(.NoTears) + .emote.NoTears::before {
    content: "🍌";
    text-indent: 0;
    color: white;
    font-size: 17px;
    line-height: initial;
    position: absolute;
    opacity: 1;
    top: -34px;
    text-shadow: none;
    width: 17px;
    transform: scaleX(.4) rotate(90deg);
    transform-origin: 55% 55%;
    animation: NoTears-anim var(--t-NoTears) 3 ease -.15s;
}

.emote.NoTears + .chat-user + .emote.NoTears:hover::before,
.emote.NoTears + .emote:not(.NoTears) + .emote.NoTears:hover::before {
    animation: NoTears-anim-hover var(--t-NoTears) infinite ease;
}

@keyframes NoTears-size-flipped {
  0%, 100% { 
  width: 69px;
  margin-left: -26px; }
}

@keyframes NoTears-size-flipped-hover {
  0%, 100% {
  width: 69px;
  margin-left: -26px; }
}
"#;

static CHAT_USER_PARSED: LazyLock<DggEmoteCss> =
    LazyLock::new(|| DggEmoteCss::parse(CHAT_USER_CSS));

#[test]
fn chat_user_in_front_of_the_emote_counts_as_a_chat_user() {
    let name = "NoTears";

    // `Destiny NoTears text`: a name, then the emote: no animation
    let mut after_name = user_context("someone");
    after_name.elements = vec![
        DGG_CHAT_USER_ELEMENT.to_owned(),
        name.to_owned(),
        String::new(),
    ];
    after_name.element_index = 1;
    let still = CHAT_USER_PARSED.resolve(name, &after_name, Size::new(31, 30));
    assert!(still.valid);
    assert!(!still.sprite.has_overlays());
    assert!(!still.animated());

    // a link in front of it is not a name: the rule doesn't apply
    let mut after_link = after_name;
    after_link.elements = vec![String::new(), name.to_owned(), String::new()];
    let moving = CHAT_USER_PARSED.resolve(name, &after_link, Size::new(31, 30));
    assert!(moving.valid);
    // the banana
    assert!(moving.sprite.has_overlays());
}

#[derive(Clone, Copy)]
enum NoTearsLook {
    Still,   // 31 px, no banana
    Wide,    // 69 px, throws the banana
    Flipped, // mirrored, throws the banana
}

/// `seq` is the elements of the text, in order (plain words are not elements):
/// N NoTears, L another emote, C Clap, R RapThis, S Sippy, U a name (`.chat-user`), K a link.
fn no_tears_context(seq: &str, index: i32) -> DggEmoteContext {
    let mut context = user_context("someone");
    for c in seq.bytes() {
        let item = match c {
            b'N' => "NoTears",
            b'L' => "LUL",
            b'C' => "Clap",
            b'R' => "RapThis",
            b'S' => "Sippy",
            b'U' => DGG_CHAT_USER_ELEMENT,
            _ => "",
        };
        context.elements.push(item.to_owned());
    }
    context.element_index = index;
    context
}

fn expect_no_tears(seq: &str, index: i32, want: NoTearsLook) {
    let style =
        CHAT_USER_PARSED.resolve("NoTears", &no_tears_context(seq, index), Size::new(31, 30));
    assert!(style.valid, "{seq} #{index}");
    match want {
        NoTearsLook::Still => {
            assert!(!style.sprite.has_overlays(), "{seq} #{index}");
            assert!(!style.animated(), "{seq} #{index}");
        }
        NoTearsLook::Wide => {
            assert!(style.sprite.has_overlays(), "{seq} #{index}");
            assert!(!style.sprite.canvas_mirror, "{seq} #{index}");
        }
        NoTearsLook::Flipped => {
            assert!(style.sprite.has_overlays(), "{seq} #{index}");
            assert!(style.sprite.canvas_mirror, "{seq} #{index}");
        }
    }
}

// Every expectation below was produced by running the site's own selectors (emotes.css) through a
// CSS engine on the DOM chat-gui builds, and the selector matching of this file was checked
// against that engine over 10 000 element sequences.
#[test]
fn no_tears_follows_the_sites_selectors() {
    use NoTearsLook as L;
    // alone, or the only element (`words NoTears words`)
    expect_no_tears("N", 0, L::Still);
    // last after any emote (`LUL NoTears`, `NoTears words NoTears`)
    expect_no_tears("LN", 1, L::Still);
    expect_no_tears("NN", 0, L::Still);
    expect_no_tears("NN", 1, L::Still);
    expect_no_tears("NNN", 1, L::Still);
    // after a name, whatever follows
    expect_no_tears("UN", 1, L::Still);
    expect_no_tears("UNL", 1, L::Still);
    // followed by Clap, RapThis or Sippy
    expect_no_tears("NC", 0, L::Still);
    expect_no_tears("NR", 0, L::Still);
    expect_no_tears("NS", 0, L::Still);
    // followed by something else (a name after it doesn't matter)
    expect_no_tears("NL", 0, L::Wide);
    expect_no_tears("NU", 0, L::Wide);
    expect_no_tears("NK", 0, L::Wide);
    expect_no_tears("KN", 1, L::Wide);
    expect_no_tears("LNL", 1, L::Wide);
    // `NoTears <other emote or name> NoTears`: the last one is mirrored
    expect_no_tears("NLN", 0, L::Wide);
    expect_no_tears("NLN", 2, L::Flipped);
    expect_no_tears("NUN", 2, L::Flipped);
    expect_no_tears("NLNN", 2, L::Flipped);
    expect_no_tears("NLNN", 3, L::Still);
    // a link in between is neither an emote nor a name
    expect_no_tears("NKN", 2, L::Wide);
    // two names in a row: the second is not right behind a NoTears
    expect_no_tears("NUUN", 3, L::Still);
    expect_no_tears("NLUN", 3, L::Still);
}

// BONK hits (`BONK-anim` steps through the two frames of its sheet) and shakes (`YUMP-anim`
// animates `transform`) at the same time. Only the hit used to be played: an emote with a sprite
// animation got no poses.
#[test]
fn bonk_shakes_while_it_steps_through_its_sheet() {
    let css = r#"
.emote.BONK {
    background-image: url("66828047c48cd.png");
    height: 32px;
    width: 110px;
}
@keyframes BONK-anim {
  100% { background-position: -110px; }
}
.emote.BONK {
  width: 55px;
  height: 32px;
  animation: BONK-anim .15s steps(2) 9 alternate-reverse , YUMP-anim .3s 5 .1s reverse;
}
@keyframes YUMP-anim {
    0% { transform: translate(0px, 0px); }
    25% { transform: translate(0px, -7.5px) rotate(-3deg); animation-timing-function: ease }
    37% { transform: translate(0px, 0px) rotate(-3deg); animation-timing-function: ease-in }
    55% { transform: translate(0px, -3px) rotate(4deg); animation-timing-function: ease}
    60% { transform: translate(0px, 0px) rotate(4deg); animation-timing-function: ease-in}
    75% { transform: translate(0px, -1.5px); animation-timing-function: ease }
    100% { transform: translate(0px, 0px); animation-timing-function: ease-in}
}
"#;
    let parsed = DggEmoteCss::parse(css);
    let style = parsed.resolve("BONK", &user_context("someone"), Size::new(110, 32));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(55, 32));

    // one pose for every frame, over the 0.1 s delay and five 0.3 s shakes
    assert!(style.sprite.has_poses());
    assert_eq!(style.sprite.poses.len(), style.sprite.offsets.len());
    assert_eq!(style.sprite.durations_ms.len(), style.sprite.offsets.len());
    assert_eq!(total_ms(&style), 1600);
    assert_eq!(style.sprite.loop_count, 1);

    // both frames of the sheet are still shown, and the shake lifts it up
    let first = style.sprite.offsets.contains(&Point::new(0, 0));
    let second = style.sprite.offsets.contains(&Point::new(55, 0));
    assert!(first);
    assert!(second);
    let lifted = style.sprite.poses.iter().any(|pose| pose.matrix[5] < -2.0);
    assert!(lifted);

    // and it comes to rest on the first frame, not moved
    assert_eq!(style.sprite.rest_offset, Point::new(0, 0));
    assert!(style.sprite.rest_pose.is_identity());
}

#[test]
fn a_broken_string_does_not_swallow_the_rest_of_the_stylesheet() {
    let sheet = DggEmoteCss::parse(
        ".emote.Broken::after {\n\
             content: 'oops;\n\
         }\n\
         .emote.Fine {\n\
             background-image: url(\"fine.png\");\n\
             height: 32px;\n\
             width: 64px;\n\
         }\n",
    );
    assert!(sheet.has_emote("Fine"));
}

// ---------------------------------------------------------------------------
// calc() and boxes that move, in the shapes DGG's emotes.css uses them
// ---------------------------------------------------------------------------

const CALC_CSS: &str = r#"
.emote.DANKMEMES {
    background-image: url("5fcef037bdbf6.png");
    height: 30px;
    width: 4332px;
}
@keyframes DANKMEMES-anim {
  0% { background-position: calc(76px * -15); }
  100% { background-position: calc(76px * -72); }
}
.emote.DANKMEMES {
  width: 76px;
  background-position: calc(76px * -15);
  animation: DANKMEMES-anim calc(.035s * 57) steps(57) 1;
}
.emote.YEEHAW {
    background-image: url("5fceaf53e3d55.png");
    height: 32px;
    width: 3800px;
}
@keyframes YEEHAW-anim {
  0% { width: 100px; z-index: 3; background-position: -500px; margin-left: -50px; }
  100% { width: 100px; z-index: 3; background-position: -4300px; margin-left: -50px; }
}
@keyframes YEEHAW-duck {
  25%, 100% { background-repeat: no-repeat;  background-position: -554px 0px; }
  55%, 75% { background-position: -554px 25px; }
}
.emote.YEEHAW {
  width: 46px;
  margin-left: 4px;
  background-position: -554px 0px;
  animation: YEEHAW-anim 1.267s steps(38) 1;
}
.emote.PARDNER + .emote.YEEHAW {
  animation: YEEHAW-duck .9s 1, YEEHAW-anim 1.267s steps(38) 1 .9s;
}
.emote.YEEHAW:hover {
  animation: none;
}
.emote.RapThis {
    background-image: url("66937d4109172.png");
    height: 28px;
    width: 28px;
}
@keyframes GIGARAP-anim {
  0% { transform: translate(-28px, 0); }
  100% { transform: translate(0, 0); }
}
.emote.GIGACHAD + .emote.RapThis {
  animation: GIGARAP-anim 1.5s ease-out 1;
}
.emote.Wide {
    background-image: url("wide.png");
    height: 20px;
    width: 400px;
}
.emote.Wide {
  width: 40px;
  background-position: calc(40px * -2);
  animation: Wide-anim calc(2s / 4) steps(4) infinite;
}
@keyframes Wide-anim {
  from { background-position: calc(40px * -2); }
  to { background-position: calc(40px * -6); }
}
.emote.Nappa {
    background-image: url("n.png");
    height: 30px;
    width: 27px;
}
.emote.Nappa {
    animation: Nappa-anim 750ms 1;
}
@keyframes Nappa-anim {
    0% { transform: translate(0px 0px) scale(0.5); }
    50% { transform: translate(3px,0px); }
    100% { transform: translate(0px,0px) scale(1.0); opacity: 1; }
}
.emote.Missing {
    background-image: url("m.png");
    height: 20px;
    width: 20px;
}
.emote.Missing {
    animation: NoSuchKeyframes 1s steps(4) 1;
}
"#;

static CALC_PARSED: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(CALC_CSS));

#[test]
fn calc_in_background_position_and_duration() {
    // 57 frames of 76px from frame 15 on; the sheet (4332px) has 57 frames, so the animation goes
    // round it once, which `background-repeat` allows
    let style = CALC_PARSED.resolve("DANKMEMES", &user_context("someone"), Size::new(4332, 30));
    assert!(style.valid);
    // the later `width: 76px` wins over the first rule's `4332px`
    assert_eq!(style.frame_size, Size::new(76, 30));
    assert_eq!(style.sprite.offsets.len(), 57);
    assert_eq!(
        *style.sprite.offsets.first().unwrap(),
        Point::new(76 * 15, 0)
    );
    assert_eq!(style.sprite.offsets[1], Point::new(76 * 16, 0));
    assert_eq!(
        *style.sprite.offsets.last().unwrap(),
        Point::new(76 * 71, 0)
    );
    assert_eq!(total_ms(&style), 1995); // calc(.035s * 57)
    assert_eq!(style.sprite.loop_count, 1);
    assert_eq!(style.sprite.rest_offset, Point::new(76 * 15, 0));
    assert!(style.sprite.tile_x);
    assert!(style.notes.is_empty(), "{}", style.notes.join("; "));
}

#[test]
fn calc_works_for_any_emote_not_just_one() {
    // the same CSS shape under another name: calc() for the duration (a division), for both
    // keyframe positions and for the resting position
    let style = CALC_PARSED.resolve("Wide", &user_context("someone"), Size::new(400, 20));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets.len(), 4);
    assert_eq!(*style.sprite.offsets.first().unwrap(), Point::new(80, 0));
    assert_eq!(
        *style.sprite.offsets.last().unwrap(),
        Point::new(80 + 3 * 40, 0)
    );
    assert_eq!(total_ms(&style), 500);
    assert_eq!(style.sprite.loop_count, 0); // infinite
    assert!(style.notes.is_empty(), "{}", style.notes.join("; "));
}

#[test]
fn keyframe_box_wider_than_the_emote_starts_at_the_resting_picture() {
    // The box of the frames is 100px wide and 54px further left than the emote's own 46px box
    // (`margin-left: -50px` against 4px): the 46px that are inside the emote are the right ones
    // of every 100px frame, which is where the resting `background-position: -554px` is. The first
    // frame is the resting picture.
    let style = CALC_PARSED.resolve("YEEHAW", &user_context("someone"), Size::new(3800, 32));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(46, 32));
    assert_eq!(style.sprite.offsets.len(), 38);
    assert_eq!(*style.sprite.offsets.first().unwrap(), Point::new(554, 0));
    assert_eq!(style.sprite.offsets[1], Point::new(654, 0));
    assert_eq!(
        *style.sprite.offsets.last().unwrap(),
        Point::new(554 + 37 * 100, 0)
    );
    assert_eq!(style.sprite.rest_offset, Point::new(554, 0));
    assert_eq!(total_ms(&style), 1267);
    assert_eq!(style.sprite.loop_count, 1);
}

#[test]
fn keyframe_box_shift_needs_a_margin_in_the_keyframes() {
    // without a `margin-left` in the keyframes the box starts where the emote does, and nothing is
    // shifted
    let css = DggEmoteCss::parse(
        r#"
.emote.Grow { background-image: url("g.png"); height: 32px; width: 3200px; }
.emote.Grow { width: 32px; animation: Grow-anim 1s steps(4) 1; }
@keyframes Grow-anim {
  0% { width: 64px; background-position: 0px; }
  100% { width: 64px; background-position: -256px; }
}
"#,
    );
    let style = css.resolve("Grow", &user_context("someone"), Size::new(3200, 32));
    assert!(style.valid);
    assert_eq!(style.sprite.offsets.len(), 4);
    assert_eq!(*style.sprite.offsets.first().unwrap(), Point::new(0, 0));
    assert_eq!(*style.sprite.offsets.last().unwrap(), Point::new(192, 0));
}

#[test]
fn contextual_animation_still_follows_the_stylesheet() {
    // RapThis only moves where the stylesheet says it does: behind GIGACHAD. Nothing in the code
    // decides that.
    let mut after = user_context("someone");
    after.elements = vec!["GIGACHAD".to_owned(), "RapThis".to_owned()];
    after.element_index = 1;
    let moving = CALC_PARSED.resolve("RapThis", &after, Size::new(28, 28));
    assert!(moving.valid);
    assert!(moving.animated());
    assert!(moving.sprite.has_poses());
    assert_eq!(total_ms(&moving), 1500);
    // it starts 28px to the left, on top of GIGACHAD: the canvas has to reach that far
    assert_eq!(moving.sprite.glow_margin, 28);

    let mut alone = user_context("someone");
    alone.elements = vec!["RapThis".to_owned()];
    alone.element_index = 0;
    let still = CALC_PARSED.resolve("RapThis", &alone, Size::new(28, 28));
    assert!(still.valid);
    assert!(!still.animated());
    assert_eq!(still.sprite.glow_margin, 0);
    assert!(CALC_PARSED.depends_on_context("RapThis"));
}

#[test]
fn invalid_keyframe_value_is_dropped_not_the_animation() {
    // `translate(0px 0px)` (no comma) is invalid in a `transform`: a browser ignores that one
    // declaration and plays the rest
    let style = CALC_PARSED.resolve("Nappa", &user_context("someone"), Size::new(27, 30));
    assert!(style.valid);
    assert!(style.animated());
    assert!(style.sprite.has_poses());
    assert_eq!(total_ms(&style), 750);
}

#[test]
fn missing_keyframes_leave_the_resting_emote() {
    // a name that no @keyframes has: the emote is still there, as a picture
    let style = CALC_PARSED.resolve("Missing", &user_context("someone"), Size::new(20, 20));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(20, 20));
    assert!(!style.animated());
    assert!(!style.notes.is_empty());
}

// ---------------------------------------------------------------------------
// An animation that steps through the sheet and moves the emote as well
// ---------------------------------------------------------------------------

const SHAKING_SHEET_CSS: &str = r#"
.emote.SICKO {
    background-image: url("s.png");
    height: 32px;
    width: 56px;
}
.emote.SICKO {
    width: 28px;
    height: 32px;
    animation: SICKO-anim 20 steps(2) 100ms, SICKO-color 2.3s 1;
    transition: filter 0.2s;
}
@keyframes SICKO-anim {
    0%, 25%, 50%, 75%, 100% {transform: translate(0px, 0px);}
    12.5% {transform: translate(1.5px, -.5px) rotate(-2deg) scale(1.1);}
    62.5% {transform: translate(-1.5px, .5px) rotate(2deg) scale(1.1);}
    37.5% {transform: translate(-.5px, 1.5px) rotate(-2deg) scale(1.1);}
    87.5% {transform: translate(.5px, -1.5px) rotate(2deg) scale(1.1);}
    100% {
        background-position: -56px;
    }
}
@keyframes SICKO-color{
    0%, 100% {filter: grayscale(0) sepia(0) hue-rotate(0deg);}
    7%, 85% {filter: grayscale(1) sepia(1) hue-rotate(130deg);}
}
"#;

const SHAKING_SINGLE_CSS: &str = r#"
.emote.SICKO {
    background-image: url("s.png");
    height: 32px;
    width: 28px;
}
.emote.SICKO {
    animation: SICKO-anim 0.1s 20, SICKO-color 2.3s 1;
    transition: filter 0.2s;
}
@keyframes SICKO-anim {
  0%, 25%, 50%, 75%, 100% {transform: translate(0px, 0px);}
  12.5% {transform: translate(1.5px, -.5px) rotate(-2deg) scale(1.1);}
  62.5% {transform: translate(-1.5px, .5px) rotate(2deg) scale(1.1);}
  37.5% {transform: translate(-.5px, 1.5px) rotate(-2deg) scale(1.1);}
  87.5% {transform: translate(.5px, -1.5px) rotate(2deg) scale(1.1);}
}
@keyframes SICKO-color{
  0%, 100% {filter: grayscale(0) sepia(0) hue-rotate(0deg);}
  7%, 85% {filter: grayscale(1) sepia(1) hue-rotate(-45deg);}
}
"#;

const SHEET_STOP_IN_BETWEEN_CSS: &str = r#"
.emote.Hop {
    background-image: url("h.png");
    height: 20px;
    width: 80px;
}
.emote.Hop {
    width: 20px;
    animation: Hop-anim 1s steps(4) 1;
}
@keyframes Hop-anim {
  0% { background-position: 0px; }
  50% { background-position: -40px; }
  100% { background-position: -80px; }
}
"#;

#[test]
fn sheet_animation_also_plays_the_shake_of_its_own_keyframes() {
    // `steps(2)` flips the emote between the two pictures of the sheet (`background-position` of
    // the last stop), and the stops in between only say how it moves: they must not make the
    // sheet animation give up, and they are played on top of it, with the tint of the other
    // animation
    let css = DggEmoteCss::parse(SHAKING_SHEET_CSS);
    let style = css.resolve("SICKO", &user_context("someone"), Size::new(56, 32));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(28, 32));
    assert!(style.animated());
    assert!(style.sprite.has_poses());
    assert_eq!(style.sprite.poses.len(), style.sprite.offsets.len());
    assert_eq!(style.sprite.durations_ms.len(), style.sprite.offsets.len());
    assert_eq!(total_ms(&style), 2300); // the tint is the longer one
    assert_eq!(style.sprite.loop_count, 1);
    assert_eq!(style.sprite.rest_offset, Point::new(0, 0));

    let mut first_picture = false;
    let mut second_picture = false;
    for &offset in &style.sprite.offsets {
        first_picture = first_picture || offset == Point::new(0, 0);
        second_picture = second_picture || offset == Point::new(28, 0);
        assert!(
            offset == Point::new(0, 0) || offset == Point::new(28, 0),
            "{},{}",
            offset.x,
            offset.y
        );
    }
    assert!(first_picture);
    assert!(second_picture);

    // and the poses really do move (a still pose all through would be the tint alone)
    let moves = style.sprite.poses.iter().any(|pose| !pose.is_identity());
    assert!(moves);
}

#[test]
fn shake_and_tint_still_work_with_one_picture() {
    // The same emote with the stylesheet it had before: the sheet has one picture and nothing
    // steps through it, so the whole of both animations is the poses'. Whatever the seasonal
    // sheet does, this has to stay.
    let css = DggEmoteCss::parse(SHAKING_SINGLE_CSS);
    let style = css.resolve("SICKO", &user_context("someone"), Size::new(28, 32));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(28, 32));
    assert!(style.animated());
    assert!(style.sprite.has_poses());
    assert_eq!(total_ms(&style), 2300);
    for &offset in &style.sprite.offsets {
        assert_eq!(offset, Point::new(0, 0));
    }
}

#[test]
fn sheet_only_keyframes_get_no_poses() {
    // What a sheet animation says besides `background-position` (the width and margin of a box
    // that is made wider, `z-index`) isn't a pose, so an animation that has nothing else to say
    // is the sprite path's alone, as it always was
    for (name, size) in [
        ("DANKMEMES", Size::new(4332, 30)),
        ("YEEHAW", Size::new(3800, 32)),
        ("Wide", Size::new(400, 20)),
    ] {
        let style = CALC_PARSED.resolve(name, &user_context("someone"), size);
        assert!(style.valid, "{name}");
        assert!(style.animated(), "{name}");
        assert!(!style.sprite.has_poses(), "{name}");
    }
}

#[test]
fn sheet_stop_in_between_still_is_no_sheet_animation() {
    // a stop between `from` and `to` that moves the sheet itself can't be stepped through as one
    // run: the emote stays a picture, as before
    let css = DggEmoteCss::parse(SHEET_STOP_IN_BETWEEN_CSS);
    let style = css.resolve("Hop", &user_context("someone"), Size::new(80, 20));
    assert!(style.valid);
    assert_eq!(style.frame_size, Size::new(20, 20));
    assert_eq!(style.sprite.offsets.len(), 1);
    assert!(!style.animated());
}

const SLIDE_CSS: &str = r#"
@keyframes Slider-anim {
  0% { background-position: -30px 11px; }
  100% { background-position: 0px; }
}
@keyframes Slider-anim1 {
  0% { background-position: -94px 11px; }
  100% { background-position: -64px; }
}
@keyframes Far-anim {
  0% { background-position: -40px 0; }
  100% { background-position: 0px; }
}
@keyframes Flip-anim {
  0% { background-position: 0px; }
  35% { background-position: -32px; }
}
.emote.Slider {
  background-image: url("s.png");
  width: 32px; height: 32px;
  background-position: 0;
  animation: Slider-anim 1.5s ease-out 1;
}
.msg-chat.msg-user .user.flair9 ~ .text .emote.Slider {
  background-position: -64px;
  animation: Slider-anim1 1.5s ease-out 1;
}
.emote.Far {
  background-image: url("f.png");
  width: 32px; height: 32px;
  background-position: 0;
  animation: Far-anim 1.5s ease-out 1;
}
.emote.Flip {
  background-image: url("p.png");
  width: 32px; height: 32px;
  background-position: 0;
  animation: Flip-anim 2s steps(1) 3;
}
.emote.Zoomed {
  background-image: url("z.png");
  width: 32px; height: 32px;
  background-size: 64px 8px;
  background-position: 0;
  animation: Slider-anim 1.5s ease-out 1;
}
"#;

static SLIDE_PARSED: LazyLock<DggEmoteCss> = LazyLock::new(|| DggEmoteCss::parse(SLIDE_CSS));

#[test]
fn smooth_slide_is_played_whether_the_sheet_has_one_picture_or_many() {
    // The same rule on a sheet with a single picture and on a bigger sheet (the seasonal one): a
    // slide in must not depend on the layout of the sheet
    for sheet in [Size::new(32, 32), Size::new(288, 32)] {
        let style = SLIDE_PARSED.resolve("Slider", &user_context("someone"), sheet);
        assert!(style.valid, "{}", sheet.w);
        assert!(style.animated(), "{}", sheet.w);
        assert!(style.sprite.has_poses(), "{}", sheet.w);
        assert_eq!(total_ms(&style), 1500, "{}", sheet.w);
        for &offset in &style.sprite.offsets {
            assert_eq!(offset, Point::new(0, 0), "{}", sheet.w);
        }
    }
}

#[test]
fn smooth_slide_keeps_the_picture_of_the_flair() {
    let mut tier = user_context("someone");
    tier.message_classes.push("flair9".to_owned());
    tier.nick_color_flair = "flair9".to_owned();
    let style = SLIDE_PARSED.resolve("Slider", &tier, Size::new(288, 32));
    assert!(style.valid);
    assert!(style.sprite.has_poses());
    assert_eq!(total_ms(&style), 1500);
    // the slide is relative to the picture the flair picks, not the first
    for &offset in &style.sprite.offsets {
        assert_eq!(offset, Point::new(64, 0));
    }
}

#[test]
fn sheet_that_steps_is_not_played_as_a_slide() {
    // `steps()` flips between pictures of the sheet: a shifted picture can't show the other one,
    // so the emote stays as it was
    let style = SLIDE_PARSED.resolve("Flip", &user_context("someone"), Size::new(64, 32));
    assert!(style.valid);
    assert!(!style.sprite.has_poses());
    assert!(!style.animated());
}

#[test]
fn slide_of_a_whole_frame_or_more_on_a_sheet_is_not_shifted() {
    // 40px is more than the frame: the neighbouring pictures would come into view, which a shift
    // can't show
    let style = SLIDE_PARSED.resolve("Far", &user_context("someone"), Size::new(288, 32));
    assert!(style.valid);
    assert!(!style.sprite.has_poses());
    assert!(!style.animated());
}

#[test]
fn slide_of_a_scaled_sheet_is_not_shifted() {
    // `background-size` stretches the sheet: its pixels aren't the frame's
    let style = SLIDE_PARSED.resolve("Zoomed", &user_context("someone"), Size::new(288, 32));
    assert!(style.valid);
    assert!(!style.sprite.has_poses());
}

const TYPO_IN_KEYFRAME_CSS: &str = r#"
@keyframes Swing-anim {
  0% { transform: rotate(0deg); transform-origin: -36x 32px; }
  30% { transform: rotate(20deg); transform-origin: -36px 32px; }
  80% { transform: rotate(-10deg); transform-origin: -36px 32px; }
  100% { transform: rotate(0deg); transform-origin: -36px 32px; }
}
.emote.Swing {
  background-image: url("w.png");
  width: 30px; height: 30px;
  animation: Swing-anim 0.25s 3;
}
"#;

#[test]
fn invalid_transform_origin_in_a_keyframe_only_drops_that_declaration() {
    let css = DggEmoteCss::parse(TYPO_IN_KEYFRAME_CSS);
    let style = css.resolve("Swing", &user_context("someone"), Size::new(30, 30));
    assert!(style.valid);
    assert!(style.sprite.has_poses());
    // `0.25s 3` repeats one cycle: it is baked as that one cycle (250 ms) and played 3 times,
    // not as a 750 ms timeline
    assert_eq!(total_ms(&style), 250);
    assert_eq!(style.sprite.loop_count, 3);
    let swings = style
        .sprite
        .poses
        .iter()
        .any(|pose| !SpritePose::is_identity(pose));
    assert!(swings);
}

#[test]
fn a_slide_by_left_moves_the_picture_over_the_neighbour() {
    let css = DggEmoteCss::parse(
        ".emote.Sippy { height: 30px; width: 22px; }
         @keyframes GIGASIP { 0% { left: -29px; } 100% { left: 0px; } }
         .emote.GIGACHAD + .emote.Sippy { animation: GIGASIP 1.5s 1 ease-out; }",
    );
    let mut context = user_context("someone");
    context.elements = vec!["GIGACHAD".to_owned(), "Sippy".to_owned()];
    context.element_index = 1;
    let style = css.resolve("Sippy", &context, Size::new(22, 30));
    assert!(style.sprite.has_poses());
    assert_eq!(style.sprite.glow_margin, 29);
}

#[test]
fn a_pseudo_element_falling_in_from_above_gets_room() {
    let css = DggEmoteCss::parse(
        ".emote.Slumlord { height: 32px; width: 32px; overflow: visible; }
         @keyframes Slumlord-anim { 0% { top: -25px; } 100% { top: 30px; } }
         .emote.Slumlord::before { content: \"$\"; position: absolute; font-size: 18px; top: -25px; animation: Slumlord-anim 0.5s 4; }",
    );
    let style = css.resolve("Slumlord", &user_context("someone"), Size::new(32, 32));
    assert!(style.sprite.has_overlays());
    assert!(style.sprite.glow_margin >= 25);
    // at rest it is parked above the emote, and stays unseen
    assert!(style.sprite.rest_overlays.is_empty());
}

#[test]
fn a_pseudo_element_is_clipped_by_default() {
    let css = DggEmoteCss::parse(
        ".emote.Slumlord { height: 32px; width: 32px; }
         @keyframes Slumlord-anim { 0% { top: -25px; } 100% { top: 30px; } }
         .emote.Slumlord::before { content: \"$\"; position: absolute; font-size: 18px; top: -25px; animation: Slumlord-anim 0.5s 4; }",
    );
    let style = css.resolve("Slumlord", &user_context("someone"), Size::new(32, 32));
    // The animated overlay is retained, but its off-frame travel must not enlarge the emote.
    assert!(style.sprite.has_overlays());
    assert_eq!(style.sprite.glow_margin, 0);
    assert!(style.sprite.rest_overlays.is_empty());
}
