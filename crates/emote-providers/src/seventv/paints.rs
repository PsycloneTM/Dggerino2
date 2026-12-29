// SPDX-License-Identifier: MIT
//! Colourful names of 7TV users. Ported from `src/providers/seventv/SeventvPaints.cpp` and
//! `src/providers/seventv/paints/`. The application draws them.

use std::collections::HashMap;
use std::sync::Arc;

use chat_model::color::Rgba;
use serde_json::Value;

use super::SeventvUser;
use crate::images::{int, list, text};

/// A colour of a gradient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintStop {
    /// Where it is, from 0 to 1. Later stops are always further.
    pub position: f64,
    /// The colour. Where it is see-through, the user's own colour shows.
    pub color: Rgba,
}

/// A shadow behind the name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintShadow {
    /// How far it is moved to the right and down.
    pub offset: (f64, f64),
    /// How much it is blurred. Shadows without a blur aren't drawn.
    pub radius: f64,
    /// Its colour.
    pub color: Rgba,
}

/// What a name is filled with.
#[derive(Debug, Clone, PartialEq)]
pub enum PaintKind {
    /// Colours along a line.
    Linear {
        /// The direction of the line in degrees, clockwise from up.
        angle: f64,
        /// Whether the colours start again where they end.
        repeat: bool,
        /// The colours.
        stops: Vec<PaintStop>,
    },
    /// Colours from the middle to the edge.
    Radial {
        /// Whether the colours start again where they end.
        repeat: bool,
        /// The colours.
        stops: Vec<PaintStop>,
    },
    /// An image with this address.
    Image(String),
}

/// How a name is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    /// Its ID.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What the name is filled with.
    pub kind: PaintKind,
    /// The shadows behind it.
    pub shadows: Vec<PaintShadow>,
}

/// 7TV puts red, green, blue and alpha in a number, which may be negative.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn color(value: &Value) -> Rgba {
    let [r, g, b, a] = (int(value) as i32 as u32).to_be_bytes();
    Rgba::new(r, g, b, a)
}

impl Paint {
    /// Reads a paint. None if it is of an unknown kind.
    pub fn parse(paint: &Value) -> Option<Self> {
        let number = |value: &Value| value.as_f64().unwrap_or_default();
        let repeat = paint["repeat"] == true;
        let mut last = -1.0;
        let stops = list(&paint["stops"]).iter().map(|stop| {
            let mut position = number(&stop["at"]);
            // Two colours at one place make a hard edge, which painters only do if the second is
            // a little further.
            if position <= last {
                position = last + 0.000_000_1;
            }
            last = position;
            let color = color(&stop["color"]);
            PaintStop { position, color }
        });
        let stops: Vec<_> = stops.collect();
        let kind = match text(&paint["function"]) {
            "LINEAR_GRADIENT" | "linear-gradient" => PaintKind::Linear {
                angle: number(&paint["angle"]),
                repeat,
                stops,
            },
            "RADIAL_GRADIENT" | "radial-gradient" => PaintKind::Radial { repeat, stops },
            "URL" | "url" => PaintKind::Image(text(&paint["image_url"]).to_owned()),
            _ => return None,
        };
        let shadows = list(&paint["shadows"]).iter().map(|shadow| PaintShadow {
            offset: (number(&shadow["x_offset"]), number(&shadow["y_offset"])),
            radius: number(&shadow["radius"]),
            color: color(&shadow["color"]),
        });
        Some(Self {
            id: text(&paint["id"]).to_owned(),
            name: text(&paint["name"]).to_owned(),
            kind,
            shadows: shadows.collect(),
        })
    }
}

/// The known paints, and who uses them.
#[derive(Debug, Default)]
pub(crate) struct Paints {
    known: HashMap<String, Arc<Paint>>,
    /// By login name.
    twitch: HashMap<String, Arc<Paint>>,
    /// By name in lower case.
    kick: HashMap<String, Arc<Paint>>,
}

impl Paints {
    pub(crate) fn add(&mut self, paint: &Value) {
        let id = text(&paint["id"]);
        if !self.known.contains_key(id)
            && let Some(paint) = Paint::parse(paint)
        {
            self.known.insert(id.to_owned(), Arc::new(paint));
        }
    }

    pub(crate) fn of_twitch_user(&self, name: &str) -> Option<Arc<Paint>> {
        self.twitch.get(name).cloned()
    }

    pub(crate) fn of_kick_user(&self, name: &str) -> Option<Arc<Paint>> {
        self.kick.get(name).cloned()
    }

    fn users(&mut self, user: &SeventvUser) -> (&mut HashMap<String, Arc<Paint>>, String) {
        match user {
            SeventvUser::Twitch { name, .. } => (&mut self.twitch, name.clone()),
            SeventvUser::Kick { name, .. } => (&mut self.kick, name.clone()),
        }
    }

    /// Returns whether any name looks different now.
    pub(crate) fn assign(&mut self, paint_id: &str, users: &[SeventvUser]) -> bool {
        let Some(paint) = self.known.get(paint_id).cloned() else {
            return false;
        };
        let mut is_changed = false;
        for user in users {
            let (paints, name) = self.users(user);
            let old = paints.insert(name, paint.clone());
            is_changed |= old.is_none_or(|old| !Arc::ptr_eq(&old, &paint));
        }
        is_changed
    }

    /// Returns whether any name looks different now.
    pub(crate) fn clear(&mut self, paint_id: &str, users: &[SeventvUser]) -> bool {
        let mut is_changed = false;
        for user in users {
            let (paints, name) = self.users(user);
            if paints.get(&name).is_some_and(|paint| paint.id == paint_id) {
                paints.remove(&name);
                is_changed = true;
            }
        }
        is_changed
    }
}
