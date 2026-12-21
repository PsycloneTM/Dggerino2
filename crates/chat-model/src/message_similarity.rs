// SPDX-License-Identifier: MIT
//! Similar-message detection (port of `messages/MessageSimilarity`).
//!
//! The C++ reads `Settings` and the current Twitch account directly. Here both are passed in
//! ([`SimilarityConfig`], `current_user`), and messages are viewed through [`SimilarityMessage`]
//! so this module does not depend on the final `Message` type.

use crate::flags::MessageFlags;

/// The slice of a message that similarity detection needs.
pub trait SimilarityMessage {
    /// Login name of the sender.
    fn login_name(&self) -> &str;
    /// Plain text of the message.
    fn message_text(&self) -> &str;
    /// Timestamp in milliseconds since the Unix epoch.
    fn timestamp_ms(&self) -> i64;
}

/// The settings that drive similarity detection.
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarityConfig {
    /// `similarityEnabled`
    pub enabled: bool,
    /// `hideSimilarMyself`: also check the current user's own messages.
    pub hide_myself: bool,
    /// `hideSimilarBySameUser`: only compare against the same sender.
    pub by_same_user: bool,
    /// `hideSimilarMaxMessagesToCheck`
    pub max_messages_to_check: usize,
    /// `hideSimilarMaxDelay` in seconds: older messages stop the search.
    pub max_delay_secs: i64,
    /// `similarityPercentage`: a fraction in `0.0..=1.0` (default 0.9).
    pub percentage: f32,
    /// `colorSimilarDisabled`: also set the `DISABLED` flag.
    pub color_disabled: bool,
}

/// Longest-common-substring length divided by the longer length, in `0.0..=1.0`.
///
/// Compared in UTF-16 code units like `QStringView`, so non-BMP characters count twice.
pub fn relative_similarity(a: &str, b: &str) -> f32 {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    // One row of the classic DP table is enough; the result is the same as the full table.
    let mut prev = vec![0usize; b.len()];
    let mut cur = vec![0usize; b.len()];
    let mut best = 0usize;
    for (i, ca) in a.iter().enumerate() {
        for (j, cb) in b.iter().enumerate() {
            cur[j] = if ca == cb {
                if i == 0 || j == 0 { 1 } else { prev[j - 1] + 1 }
            } else {
                0
            };
            best = best.max(cur[j]);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    if best == 0 {
        return 0.0;
    }
    let div = a.len().max(b.len()).max(1);
    best as f32 / div as f32
}

/// Highest similarity of `msg` against the newest `max_messages_to_check` entries of `history`
/// (oldest first), stopping at the first one that is too old.
pub fn similarity_in_messages<M: SimilarityMessage>(
    msg: &M,
    history: &[M],
    cfg: &SimilarityConfig,
) -> f32 {
    let mut best = 0.0f32;
    for prev in history.iter().rev().take(cfg.max_messages_to_check) {
        // Whole seconds, truncated toward zero like `QDateTime::secsTo`.
        if (msg.timestamp_ms() - prev.timestamp_ms()) / 1000 >= cfg.max_delay_secs {
            break;
        }
        if cfg.by_same_user && msg.login_name() != prev.login_name() {
            continue;
        }
        best = best.max(relative_similarity(msg.message_text(), prev.message_text()));
    }
    best
}

/// Sets `SIMILAR` (and optionally `DISABLED`) on `flags` if `message` resembles a recent one.
///
/// `current_user` is the logged-in user's login name; their own messages are skipped unless
/// `cfg.hide_myself` is set.
pub fn set_similarity_flags<M: SimilarityMessage>(
    flags: &mut MessageFlags,
    message: &M,
    history: &[M],
    cfg: &SimilarityConfig,
    current_user: &str,
) {
    if !cfg.enabled {
        return;
    }
    let is_myself = message.login_name() == current_user;
    if is_myself && !cfg.hide_myself {
        return;
    }
    if similarity_in_messages(message, history, cfg) > cfg.percentage {
        flags.insert(MessageFlags::SIMILAR);
        if cfg.color_disabled {
            flags.insert(MessageFlags::DISABLED);
        }
    }
}
