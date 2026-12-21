// SPDX-License-Identifier: MIT
//! Global debug counters shown in the debug popup. Ported from `src/util/DebugCount.*`.
//!
//! Counters are lock-free atomics rather than C++'s mutex-guarded array (`UniqueAccess`). That
//! is enough here: each counter is independent and the text is only for humans.
//!
//! Plugin counters (`LuaHTTPResponse`, `LuaHTTPRequest`) are not ported; the Lua plugin system
//! is out of scope (see `docs/rust-port/DEVIATIONS.md`).

use std::sync::atomic::{AtomicI64, Ordering};

/// Something that can be counted. Declaration order is the display order (C++ `DebugObject`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebugObject {
    // windowing
    /// Number of attached windows.
    AttachedWindow,
    /// Number of base windows.
    BaseWindow,

    // live updates
    /// Active live-update subscriptions.
    LiveUpdatesSubscription,
    /// Pending live-update subscription backlog entries.
    LiveUpdatesSubscriptionBacklog,
    /// Active live-update connections.
    LiveUpdatesConnection,

    // http/other networking
    /// HTTP requests started.
    HttpRequestStarted,
    /// HTTP requests completed successfully.
    HttpRequestSuccess,
    /// Network data objects currently tracked.
    NetworkData,

    // images
    /// Image objects currently tracked.
    Image,
    /// Images that have finished loading.
    LoadedImage,
    /// Animated image objects currently tracked.
    AnimatedImage,
    /// Current bytes held by image data.
    BytesImageCurrent,
    /// Bytes held by loaded images.
    BytesImageLoaded,
    /// Bytes released by unloaded images.
    BytesImageUnloaded,

    /// Image garbage-collection entries that have expired.
    LastImageGcExpired,
    /// Image garbage-collection entries eligible for collection.
    LastImageGcEligible,
    /// Image garbage-collection entries remaining after collection.
    LastImageGcLeft,

    // messages
    /// Message drawing buffers currently tracked.
    MessageDrawingBuffer,
    /// Message elements currently tracked.
    MessageElement,
    /// Message layouts currently tracked.
    MessageLayout,
    /// Message layout elements currently tracked.
    MessageLayoutElement,
    /// Message threads currently tracked.
    MessageThread,
    /// Messages currently tracked.
    Message,

    // Dggerino
    /// Personal emote sets received from 7TV.
    SeventvPersonalEmoteSets,
    /// Personal emote assignments received from 7TV.
    SeventvPersonalEmoteAssignments,
    /// 7TV paints currently tracked.
    SeventvPaints,
    /// 7TV paint assignments currently tracked.
    SeventvPaintAssignments,

    // window layout
    /// Window-layout saves started.
    WindowLayoutSave,
    /// Window-layout saves queued.
    WindowLayoutSaveQueued,
    /// Window-layout saves that failed.
    WindowLayoutSaveError,

    // settings
    /// Settings saves started.
    SettingsSave,
    /// Settings saves skipped.
    SettingsSaveSkipped,
    /// Settings saves that failed.
    SettingsSaveError,
}

impl DebugObject {
    /// Every counter, in display order.
    pub const ALL: [DebugObject; 33] = [
        Self::AttachedWindow,
        Self::BaseWindow,
        Self::LiveUpdatesSubscription,
        Self::LiveUpdatesSubscriptionBacklog,
        Self::LiveUpdatesConnection,
        Self::HttpRequestStarted,
        Self::HttpRequestSuccess,
        Self::NetworkData,
        Self::Image,
        Self::LoadedImage,
        Self::AnimatedImage,
        Self::BytesImageCurrent,
        Self::BytesImageLoaded,
        Self::BytesImageUnloaded,
        Self::LastImageGcExpired,
        Self::LastImageGcEligible,
        Self::LastImageGcLeft,
        Self::MessageDrawingBuffer,
        Self::MessageElement,
        Self::MessageLayout,
        Self::MessageLayoutElement,
        Self::MessageThread,
        Self::Message,
        Self::SeventvPersonalEmoteSets,
        Self::SeventvPersonalEmoteAssignments,
        Self::SeventvPaints,
        Self::SeventvPaintAssignments,
        Self::WindowLayoutSave,
        Self::WindowLayoutSaveQueued,
        Self::WindowLayoutSaveError,
        Self::SettingsSave,
        Self::SettingsSaveSkipped,
        Self::SettingsSaveError,
    ];

    /// Label shown in the debug text (C++ `magic_enum::customize::enum_name<DebugObject>`).
    ///
    /// Class-name counters keep their identifier (`"Message"`, `"BaseWindow"`, ...); the rest
    /// have human-readable labels.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            // class names: the C++ `default_tag` (the enumerator's own name)
            Self::AttachedWindow => "AttachedWindow",
            Self::BaseWindow => "BaseWindow",
            Self::NetworkData => "NetworkData",
            Self::MessageElement => "MessageElement",
            Self::MessageLayout => "MessageLayout",
            Self::MessageLayoutElement => "MessageLayoutElement",
            Self::MessageThread => "MessageThread",
            Self::Message => "Message",

            Self::AnimatedImage => "animated images",
            Self::LiveUpdatesSubscription => "LiveUpdates subscriptions",
            Self::LiveUpdatesSubscriptionBacklog => "LiveUpdates subscription backlog",
            Self::LiveUpdatesConnection => "LiveUpdates connections",
            Self::HttpRequestStarted => "http requests started",
            Self::HttpRequestSuccess => "http requests succeeded",
            Self::Image => "images",
            Self::LoadedImage => "loaded images",
            Self::BytesImageCurrent => "image bytes",
            Self::BytesImageLoaded => "image bytes (ever loaded)",
            Self::BytesImageUnloaded => "image bytes (ever unloaded)",
            Self::LastImageGcExpired => "last image gc: expired",
            Self::LastImageGcEligible => "last image gc: eligible",
            Self::LastImageGcLeft => "last image gc: left after gc",
            Self::MessageDrawingBuffer => "message drawing buffers",

            Self::SeventvPersonalEmoteSets => "7TV Personal Emote Sets",
            Self::SeventvPersonalEmoteAssignments => "7TV Personal Emote Assignments",
            Self::SeventvPaints => "7TV Paints",
            Self::SeventvPaintAssignments => "7TV Paint Assignments",

            Self::WindowLayoutSave => "window layout save",
            Self::WindowLayoutSaveQueued => "window layout save queued",
            Self::WindowLayoutSaveError => "window layout save error",

            Self::SettingsSave => "settings save",
            Self::SettingsSaveSkipped => "settings save skipped",
            Self::SettingsSaveError => "settings save error",
        }
    }

    /// Counters that hold byte sizes and are shown as such (C++ `isBytes`).
    const fn is_bytes(self) -> bool {
        matches!(
            self,
            Self::BytesImageCurrent | Self::BytesImageLoaded | Self::BytesImageUnloaded
        )
    }
}

const COUNT: usize = DebugObject::ALL.len();

// `ALL` must list every variant exactly once, in declaration order, because a variant's
// discriminant is its index into `COUNTS`. Checked at compile time.
const _: () = {
    let mut i = 0;
    while i < COUNT {
        assert!(DebugObject::ALL[i] as usize == i);
        i += 1;
    }
    assert!(DebugObject::SettingsSaveError as usize == COUNT - 1);
};

static COUNTS: [AtomicI64; COUNT] = [const { AtomicI64::new(0) }; COUNT];

fn slot(target: DebugObject) -> &'static AtomicI64 {
    &COUNTS[target as usize]
}

/// Sets a counter. C++ `DebugCount::set`.
pub fn set(target: DebugObject, amount: i64) {
    slot(target).store(amount, Ordering::Relaxed);
}

/// Adds 1 to a counter. C++ `DebugCount::increase(target)`.
pub fn increase(target: DebugObject) {
    increase_by(target, 1);
}

/// Adds `amount` to a counter. C++ `DebugCount::increase(target, amount)`.
pub fn increase_by(target: DebugObject, amount: i64) {
    slot(target).fetch_add(amount, Ordering::Relaxed);
}

/// Subtracts 1 from a counter. C++ `DebugCount::decrease(target)`.
pub fn decrease(target: DebugObject) {
    decrease_by(target, 1);
}

/// Subtracts `amount` from a counter. C++ `DebugCount::decrease(target, amount)`.
pub fn decrease_by(target: DebugObject, amount: i64) {
    slot(target).fetch_sub(amount, Ordering::Relaxed);
}

/// One `"<name>: <value>\n"` line per counter, in declaration order. C++ `getDebugText`.
///
/// Numbers use English digit grouping (`1,234,567`); byte counters use IEC units
/// (`1.50 MiB`), like `QLocale(English).formattedDataSize`.
#[must_use]
pub fn get_debug_text() -> String {
    let mut text = String::new();
    for target in DebugObject::ALL {
        let value = slot(target).load(Ordering::Relaxed);
        let formatted = if target.is_bytes() {
            format_data_size(value)
        } else {
            group_thousands(&value.to_string())
        };
        text.push_str(target.name());
        text.push_str(": ");
        text.push_str(&formatted);
        text.push('\n');
    }
    text
}

/// Inserts `,` between groups of three digits in the integer part of a plain decimal string
/// (optional leading `-`, optional `.fraction`).
fn group_thousands(number: &str) -> String {
    let (sign, unsigned) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", number),
    };
    let (int_part, frac_part) = match unsigned.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (unsigned, None),
    };

    let mut out = String::from(sign);
    for (i, digit) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// `QLocale(English).formattedDataSize(bytes)` with its defaults (2 digits of precision, IEC).
///
/// Below 1 KiB the plain count is shown with `bytes`; otherwise the value is divided by the
/// largest power of 1024 that is `<=` its magnitude and printed with two decimals.
fn format_data_size(bytes: i64) -> String {
    const UNITS: [&str; 7] = ["bytes", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];

    let magnitude = bytes.unsigned_abs();
    // floor(log2(magnitude)) / 10, as in Qt.
    let power = if magnitude == 0 {
        0
    } else {
        ((63 - magnitude.leading_zeros()) / 10) as usize
    };

    let number = if power == 0 {
        group_thousands(&bytes.to_string())
    } else {
        let scaled = bytes as f64 / 1024f64.powi(power as i32);
        group_thousands(&format!("{scaled:.2}"))
    };
    // `power` is at most 6 (`magnitude < 2^64`), always within `UNITS`.
    format!("{number} {}", UNITS[power])
}
