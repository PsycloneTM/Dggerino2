// SPDX-License-Identifier: MIT
//! Message layout engine behind a [`TextMeasurer`] trait (f64 geometry, no toolkit types).
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-201.

pub mod build;
pub mod container;
pub mod element;
pub mod geometry;
pub mod measure;
pub mod message_layout;
pub mod paint;
mod select;
pub mod source;
pub mod time_format;

pub use container::{LayoutConfig, LayoutParams, MessageLayoutContainer, TextDirection};
pub use element::{ElementShape, LayoutElement};
pub use geometry::{Point, Rect};
pub use measure::TextMeasurer;
pub use message_layout::{LayoutContext, MessageLayout, MessageLayoutFlags};
pub use paint::Paint;
pub use source::{ElementSettings, ImageSource, ModerationButton};
