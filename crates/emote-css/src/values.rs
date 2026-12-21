// SPDX-License-Identifier: MIT
//! The value types of the animation engine (port of the types in `DggCssAnimation.hpp`).

/// A length in px or % (of the emote's box).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Length {
    /// The number.
    pub value: f64,
    /// True for `%`, false for `px`.
    pub percent: bool,
}

impl Length {
    /// A length in px.
    #[must_use]
    pub const fn px(value: f64) -> Self {
        Self {
            value,
            percent: false,
        }
    }

    /// A percentage.
    #[must_use]
    pub const fn pct(value: f64) -> Self {
        Self {
            value,
            percent: true,
        }
    }
}

/// A 2D affine transform, as CSS `matrix(a, b, c, d, e, f)`:
/// `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    /// `a`
    pub a: f64,
    /// `b`
    pub b: f64,
    /// `c`
    pub c: f64,
    /// `d`
    pub d: f64,
    /// `e`
    pub e: f64,
    /// `f`
    pub f: f64,
}

impl Default for Matrix {
    fn default() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }
}

impl Matrix {
    /// `translate(x, y)`
    #[must_use]
    pub fn translate(x: f64, y: f64) -> Self {
        Self {
            e: x,
            f: y,
            ..Self::default()
        }
    }

    /// `rotate(degrees)`
    #[must_use]
    pub fn rotate(degrees: f64) -> Self {
        let rad = degrees * std::f64::consts::PI / 180.0;
        let (s, c) = (rad.sin(), rad.cos());
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `scale(x, y)`
    #[must_use]
    pub fn scale(x: f64, y: f64) -> Self {
        Self {
            a: x,
            d: y,
            ..Self::default()
        }
    }

    /// `skew(x, y)` with angles in degrees.
    #[must_use]
    pub fn skew(x_degrees: f64, y_degrees: f64) -> Self {
        Self {
            c: (x_degrees * std::f64::consts::PI / 180.0).tan(),
            b: (y_degrees * std::f64::consts::PI / 180.0).tan(),
            ..Self::default()
        }
    }
}

/// Which function a [`TransformFn`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransformKind {
    /// `x`, `y`
    #[default]
    Translate,
    /// `n[0]` degrees
    Rotate,
    /// `n[0]`, `n[1]`
    Scale,
    /// `n[0]`, `n[1]` degrees
    Skew,
    /// `n[0..6]`
    Matrix,
}

/// One function of a `transform` list.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransformFn {
    /// The function.
    pub kind: TransformKind,
    /// Translate x.
    pub x: Length,
    /// Translate y.
    pub y: Length,
    /// The numbers of the other functions.
    pub n: [f64; 6],
}

/// An empty list is `none`.
pub type TransformList = Vec<TransformFn>;

/// Same numbering as `SpriteColorFilter::Kind` in the C++ code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterKind {
    /// `brightness()`
    #[default]
    Brightness = 0,
    /// `contrast()`
    Contrast,
    /// `saturate()`
    Saturate,
    /// `hue-rotate()`
    HueRotate,
    /// `grayscale()`
    Grayscale,
    /// `sepia()`
    Sepia,
    /// `invert()`
    Invert,
    /// `opacity()`
    Opacity,
    /// `drop-shadow()`
    DropShadow,
}

/// One filter function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterFn {
    /// The function.
    pub kind: FilterKind,
    /// A factor, or degrees for `hue-rotate`.
    pub amount: f64,
    /// Drop-shadow offset x in px.
    pub x: f64,
    /// Drop-shadow offset y in px.
    pub y: f64,
    /// Drop-shadow blur in px.
    pub blur: f64,
    /// Drop-shadow colour: r, g, b in 0..255 and alpha in 0..1.
    pub rgba: [f64; 4],
}

impl Default for FilterFn {
    fn default() -> Self {
        Self {
            kind: FilterKind::Brightness,
            amount: 1.0,
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            rgba: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// An empty list is `none`.
pub type FilterList = Vec<FilterFn>;

/// `transform-origin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Origin {
    /// x
    pub x: Length,
    /// y
    pub y: Length,
}

impl Default for Origin {
    fn default() -> Self {
        Self {
            x: Length::pct(50.0),
            y: Length::pct(50.0),
        }
    }
}

/// `clip-path`: `none`, or a polygon.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// True for `none`.
    pub none: bool,
    /// The polygon's points.
    pub points: Vec<(Length, Length)>,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            none: true,
            points: Vec::new(),
        }
    }
}

/// A length that can also be `auto` (where `auto` stands for `normal` for `line-height`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LenOrAuto {
    /// True for `auto`.
    pub is_auto: bool,
    /// The length if not `auto`.
    pub len: Length,
}

impl Default for LenOrAuto {
    fn default() -> Self {
        Self {
            is_auto: true,
            len: Length::default(),
        }
    }
}

impl LenOrAuto {
    /// A concrete length.
    #[must_use]
    pub const fn of(len: Length) -> Self {
        Self {
            is_auto: false,
            len,
        }
    }
}

/// `content`. `none` and `normal` make no box at all.
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// True for `none` / `normal`.
    pub none: bool,
    /// The string.
    pub text: String,
}

impl Default for Content {
    fn default() -> Self {
        Self {
            none: true,
            text: String::new(),
        }
    }
}

/// One `box-shadow`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// `inset`
    pub inset: bool,
    /// Offset x.
    pub x: f64,
    /// Offset y.
    pub y: f64,
    /// Blur.
    pub blur: f64,
    /// Spread.
    pub spread: f64,
    /// r, g, b in 0..255, alpha in 0..1.
    pub rgba: [f64; 4],
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            inset: false,
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 0.0,
            rgba: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// A list of `box-shadow`s.
pub type ShadowList = Vec<Shadow>;

/// An animatable property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prop {
    /// `transform`
    Transform,
    /// `translate`
    Translate,
    /// `rotate`
    Rotate,
    /// `scale`
    Scale,
    /// `opacity`
    Opacity,
    /// `filter`
    Filter,
    /// `transform-origin`
    Origin,
    /// `clip-path`
    Clip,
    /// `left` (`::before` / `::after` only)
    Left,
    /// `right`
    Right,
    /// `top`
    Top,
    /// `bottom`
    Bottom,
    /// `width`
    Width,
    /// `height`
    Height,
    /// `font-size`
    FontSize,
    /// `line-height`
    LineHeight,
    /// `letter-spacing`
    LetterSpacing,
    /// `content`
    ContentText,
    /// `box-shadow`
    BoxShadow,
}

/// The value of one property.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `transform`, `translate`, `rotate`, `scale`
    Transform(TransformList),
    /// A number: `opacity`, `font-size`, `letter-spacing`
    Number(f64),
    /// `filter`
    Filter(FilterList),
    /// `transform-origin`
    Origin(Origin),
    /// `clip-path`
    Clip(Clip),
    /// Boxes and `line-height`
    LenOrAuto(LenOrAuto),
    /// `content`
    Content(Content),
    /// `box-shadow`
    Shadows(ShadowList),
}

/// What the emote looks like at one moment, apart from its image.
#[derive(Debug, Clone, PartialEq)]
pub struct Computed {
    /// `transform`
    pub transform: TransformList,
    /// `translate`
    pub translate: TransformList,
    /// `rotate`
    pub rotate: TransformList,
    /// `scale`
    pub scale: TransformList,
    /// `opacity`
    pub opacity: f64,
    /// `filter`
    pub filter: FilterList,
    /// `transform-origin`
    pub origin: Origin,
    /// `clip-path`
    pub clip: Clip,
    /// `left` (`::before` / `::after` boxes only)
    pub left: LenOrAuto,
    /// `right`
    pub right: LenOrAuto,
    /// `top`
    pub top: LenOrAuto,
    /// `bottom`
    pub bottom: LenOrAuto,
    /// `width`
    pub width: LenOrAuto,
    /// `height`
    pub height: LenOrAuto,
    /// `font-size`
    pub font_size: f64,
    /// `line-height`; `auto` is `normal`
    pub line_height: LenOrAuto,
    /// `letter-spacing`
    pub letter_spacing: f64,
    /// `content`
    pub content: Content,
    /// `box-shadow`
    pub box_shadow: ShadowList,
}

impl Default for Computed {
    fn default() -> Self {
        Self {
            transform: Vec::new(),
            translate: Vec::new(),
            rotate: Vec::new(),
            scale: Vec::new(),
            opacity: 1.0,
            filter: Vec::new(),
            origin: Origin::default(),
            clip: Clip::default(),
            left: LenOrAuto::default(),
            right: LenOrAuto::default(),
            top: LenOrAuto::default(),
            bottom: LenOrAuto::default(),
            width: LenOrAuto::default(),
            height: LenOrAuto::default(),
            font_size: 16.0,
            line_height: LenOrAuto::default(),
            letter_spacing: 0.0,
            content: Content::default(),
            box_shadow: Vec::new(),
        }
    }
}

/// The size of the element the percentages refer to.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoxSize {
    /// Width in px.
    pub width: f64,
    /// Height in px.
    pub height: f64,
}
