// SPDX-License-Identifier: MIT
//! Tiny geometry helper. Ported from `src/util/DistanceBetweenPoints.hpp`.

/// Euclidean distance between two points given as `(x, y)`.
///
/// Computed as `sqrt(dx*dx + dy*dy)` exactly like C++, not with `f64::hypot`, so results agree
/// bit-for-bit (hypot rounds differently). `f64` matches Qt's `qreal` (see plan section 6.2).
#[must_use]
pub fn distance_between_points(p1: (f64, f64), p2: (f64, f64)) -> f64 {
    let dx = p1.0 - p2.0;
    let dy = p1.1 - p2.1;
    (dx * dx + dy * dy).sqrt()
}
