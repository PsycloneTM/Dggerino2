// SPDX-License-Identifier: MIT
//! Matrices and geometry of a computed state.

use std::f64::consts::PI;
use std::ops::Mul;

use crate::text::lerp;
use crate::values::{
    BoxSize, Clip, Computed, Length, Matrix, Origin, TransformFn, TransformKind, TransformList,
};

/// `l * r` applies `r` first, then `l` (the product of the CSS functions in `transform: l r`).
impl Mul for Matrix {
    type Output = Matrix;

    fn mul(self, r: Matrix) -> Matrix {
        let l = self;
        Matrix {
            a: l.a * r.a + l.c * r.b,
            b: l.b * r.a + l.d * r.b,
            c: l.a * r.c + l.c * r.d,
            d: l.b * r.c + l.d * r.d,
            e: l.a * r.e + l.c * r.f + l.e,
            f: l.b * r.e + l.d * r.f + l.f,
        }
    }
}

pub(crate) fn to_px(l: Length, reference: f64) -> f64 {
    if l.percent {
        l.value * reference / 100.0
    } else {
        l.value
    }
}

fn matrix_of_fn(f: &TransformFn, bx: &BoxSize) -> Matrix {
    match f.kind {
        TransformKind::Translate => Matrix::translate(to_px(f.x, bx.width), to_px(f.y, bx.height)),
        TransformKind::Rotate => Matrix::rotate(f.n[0]),
        TransformKind::Scale => Matrix::scale(f.n[0], f.n[1]),
        TransformKind::Skew => Matrix::skew(f.n[0], f.n[1]),
        TransformKind::Matrix => Matrix {
            a: f.n[0],
            b: f.n[1],
            c: f.n[2],
            d: f.n[3],
            e: f.n[4],
            f: f.n[5],
        },
    }
}

pub(crate) fn matrix_of_list(list: &TransformList, bx: &BoxSize) -> Matrix {
    list.iter()
        .fold(Matrix::default(), |m, f| m * matrix_of_fn(f, bx))
}

/// CSS Transforms 1, "Decomposing a 2D matrix", in the form `translate * rotate * skew * scale`.
#[derive(Clone, Copy)]
struct Decomposed {
    tx: f64,
    ty: f64,
    /// radians
    angle: f64,
    /// the `c` of `matrix(1, 0, skew, 1, 0, 0)`
    skew: f64,
    sx: f64,
    sy: f64,
}

fn decompose(m: &Matrix) -> Option<Decomposed> {
    let sx = m.a.hypot(m.b);
    if sx == 0.0 {
        return None;
    }
    let ux = m.a / sx;
    let uy = m.b / sx;
    let angle = uy.atan2(ux);

    let dot = ux * m.c + uy * m.d;
    let det = m.a * m.d - m.b * m.c;
    let sy = det / sx;
    if sy == 0.0 {
        return None;
    }
    Some(Decomposed {
        tx: m.e,
        ty: m.f,
        angle,
        skew: dot / sy,
        sx,
        sy,
    })
}

fn recompose(d: &Decomposed) -> Matrix {
    Matrix::translate(d.tx, d.ty)
        * Matrix::rotate(d.angle * 180.0 / PI)
        * Matrix {
            a: 1.0,
            b: 0.0,
            c: d.skew,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
        * Matrix::scale(d.sx, d.sy)
}

pub(crate) fn lerp_matrices(a: &Matrix, b: &Matrix, t: f64) -> Matrix {
    let (Some(da), Some(db)) = (decompose(a), decompose(b)) else {
        return if t < 0.5 { *a } else { *b }; // can't be interpolated
    };
    let mut x = da;
    let mut y = db;
    if (x.angle - y.angle).abs() > PI {
        if x.angle > y.angle {
            y.angle += 2.0 * PI;
        } else {
            x.angle += 2.0 * PI;
        }
    }
    recompose(&Decomposed {
        tx: lerp(x.tx, y.tx, t),
        ty: lerp(x.ty, y.ty, t),
        angle: lerp(x.angle, y.angle, t),
        skew: lerp(x.skew, y.skew, t),
        sx: lerp(x.sx, y.sx, t),
        sy: lerp(x.sy, y.sy, t),
    })
}

/// The origin in px.
#[must_use]
pub fn origin_px(origin: &Origin, bx: &BoxSize) -> (f64, f64) {
    (to_px(origin.x, bx.width), to_px(origin.y, bx.height))
}

/// The same as [`matrix_of`] without the transform origin: what `matrix(a, b, c, d, e, f)` would be
/// if the origin were the top-left corner.
#[must_use]
pub fn matrix_without_origin(state: &Computed, bx: &BoxSize) -> Matrix {
    // CSS: translate, rotate and scale apply first (outermost), then `transform`
    matrix_of_list(&state.translate, bx)
        * matrix_of_list(&state.rotate, bx)
        * matrix_of_list(&state.scale, bx)
        * matrix_of_list(&state.transform, bx)
}

/// The matrix of a state for an element of size `bx`, with the transform origin folded in: it maps
/// a point of the element (0,0 is its top-left corner) to where it ends up.
#[must_use]
pub fn matrix_of(state: &Computed, bx: &BoxSize) -> Matrix {
    let m = matrix_without_origin(state, bx);
    let (ox, oy) = origin_px(&state.origin, bx);
    Matrix::translate(ox, oy) * m * Matrix::translate(-ox, -oy)
}

/// A clip polygon in px; empty if there is none.
#[must_use]
pub fn clip_px(clip: &Clip, bx: &BoxSize) -> Vec<(f64, f64)> {
    if clip.none {
        return Vec::new();
    }
    clip.points
        .iter()
        .map(|&(x, y)| (to_px(x, bx.width), to_px(y, bx.height)))
        .collect()
}
