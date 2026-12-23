// SPDX-License-Identifier: MIT
//! The built-in sounds, port of `src/controllers/highlights/Sounds.cpp` (WP-306).

/// A sound shipped with the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultSound {
    /// The stable id kept in the settings.
    pub id: &'static str,
    /// The name shown to the user.
    pub display_name: &'static str,
    /// The resource URL (`qrc:/sounds/…`).
    pub resource_path: &'static str,
}

/// All built-in sounds, ordered by id.
pub const DEFAULT_SOUNDS: [DefaultSound; 4] = [
    DefaultSound {
        id: "001-ping2",
        display_name: "Chatterino default",
        resource_path: "qrc:/sounds/ping2.wav",
    },
    DefaultSound {
        id: "002-sadiquecat-c4-harmonic",
        display_name: "Sadiquecat C4 Harmonic",
        resource_path: "qrc:/sounds/sadiquecat-c4-harmonic.wav",
    },
    DefaultSound {
        id: "003-cat-fox_alex-fx-jump-3",
        display_name: "CAT-FOX_Alex FX-Jump 3",
        resource_path: "qrc:/sounds/cat-fox_alex-8bit-fx-jump-3.wav",
    },
    DefaultSound {
        id: "004-yfjesse-notification",
        display_name: "yfjesse Notification",
        resource_path: "qrc:/sounds/yfjesse-notification.wav",
    },
];

/// `resolveDefaultSound`.
#[must_use]
pub fn resolve_default_sound(id: &str) -> Option<DefaultSound> {
    DEFAULT_SOUNDS.into_iter().find(|sound| sound.id == id)
}
