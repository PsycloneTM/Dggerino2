// SPDX-License-Identifier: MIT
//! DGG `emotes.css` engine and animation baking. Qt-free; independent of networking and the UI.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-104.
//!
//! Step (a) of WP-104 is the port of `providers/dgg/DggCssAnimation.*`: a small CSS animation
//! engine. Qt can't run CSS animations, so the animations are *baked*: the keyframes are evaluated
//! at a series of points in time and every point becomes one frame of an ordinary multi-frame image
//! (see [`bake`]).
//!
//! Step (b) is the port of `providers/dgg/DggEmoteCss.*` ([`DggEmoteCss`]): it parses DGG's
//! `emotes.css`, matches the rules against a chat-gui message ([`DggEmoteContext`]) and evaluates
//! them for one emote to a [`DggEmoteStyle`] (frame size, sprite sheet spec, poses, overlays). The
//! data side of `messages/SpriteSheet.hpp` ([`SpriteSheetSpec`] and friends) lives here; slicing
//! images by it belongs to `chat-images` (WP-105).
//!
//! Supported, as in the CSS specs:
//!
//! - properties: `transform` (+ the individual `translate`, `rotate`, `scale`), `transform-origin`,
//!   `opacity`, `filter` (colour functions), `clip-path: polygon()`;
//! - `@keyframes` with any number of stops, per-stop `animation-timing-function`, implicit 0% /
//!   100% stops;
//! - timing functions: `linear`, `ease*`, `cubic-bezier()`, `steps()`;
//! - several animations on one element (a later one wins), `delay`, iteration counts, `direction`,
//!   `fill-mode`.
//!
//! Not supported (the emote is then left alone, and the reason is reported): anything that moves
//! other layout (`margin`, ...), `mask-image`, `blur()` filters, 3D transforms,
//! `background-position`. The box properties (`left`, `top`, `width`, ...), `box-shadow` and
//! `drop-shadow()` are only understood for `::before` / `::after` boxes and filters, see
//! [`bake_layers`].

mod anim;
mod bake;
mod bakeanim;
mod calc;
mod combine;
mod compute;
mod emote_css;
mod geometry;
mod interp;
mod layers;
mod lex;
mod matching;
mod parse;
mod props;
mod pseudo;
mod selector;
mod sprite;
mod style;
mod text;
mod timing;
mod values;

pub use anim::{
    Animation, Keyframe, KeyframeDecl, compute_at, get_prop, parse_declaration, set_prop,
};
pub use bake::{
    BakeOptions, Baked, BakedFrame, BakedLayerFrame, BakedLayers, LayerInput, bake, bake_layers,
};
pub use calc::{CalcKind, CalcValue, eval_calc, is_calc_expression};
pub use emote_css::{DggEmoteCss, Stats};
pub use geometry::{clip_px, matrix_of, matrix_without_origin, origin_px};
pub use matching::{DGG_CHAT_USER_ELEMENT, DggEmoteContext, dgg_combo_group, dgg_combo_step};
pub use parse::parse_color_value;
pub use selector::{
    Attr, ComplexSelector, Compound, KeyframeStop, PseudoClass, PseudoKind, Rule, SelectorPart,
};
pub use sprite::{
    Margins, Point, PointF, RectF, Size, SizeF, SpriteColorFilter, SpriteFilterKind,
    SpriteImageLayer, SpriteOverlay, SpritePose, SpriteRadialMask, SpriteShadow, SpriteSheetSpec,
    drop_shadow_reach,
};
pub use style::DggEmoteStyle;
pub use text::parse_number_prefix;
pub use timing::{
    AnimationSpec, Direction, Fill, Jump, TimingFunction, TimingKind, apply_timing,
    parse_animation_list, parse_timing_function,
};
pub use values::{
    BoxSize, Clip, Computed, Content, FilterFn, FilterKind, FilterList, LenOrAuto, Length, Matrix,
    Origin, Prop, Shadow, ShadowList, TransformFn, TransformKind, TransformList, Value,
};
