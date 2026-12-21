// SPDX-License-Identifier: MIT
//! Canned messages for the debug hotkeys and `/fakemsg`. Ported from `src/util/SampleData.*`.
//!
//! The text lives in `data/sample/` (one item per line) and is generated verbatim from the C++
//! source by `rust/tools/gen_sample_data.py`, never retyped. Do not edit those files by hand;
//! re-run the script instead.
//!
//! Callers: the C++ `Window` debug hotkeys (`addCheerMessage`, `addSubMessage`, `addMiscMessage`,
//! `addEmoteMessage`, `addLinkMessage`, `addRewardMessage`), owned by WP-301.
//!
//! The two `reward_pubsub_*` blobs are Twitch PubSub payloads. They are kept so the
//! `addRewardMessage` hotkey can be ported, but whether they stay depends on ADR-007 (PubSub).

use std::sync::LazyLock;

/// Splits an embedded data file into its non-terminator lines.
fn lines(data: &'static str) -> Vec<&'static str> {
    data.lines().collect()
}

/// An embedded data file that holds exactly one item.
fn single(data: &'static str) -> &'static str {
    data.trim_end_matches(['\n', '\r'])
}

static CHEER: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| lines(include_str!("../data/sample/cheer.txt")));
static SUB: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| lines(include_str!("../data/sample/sub.txt")));
static MISC: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| lines(include_str!("../data/sample/misc.txt")));
static EMOTE_TEST: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| lines(include_str!("../data/sample/emote_test.txt")));

static LINK_MESSAGES: LazyLock<Vec<String>> = LazyLock::new(|| {
    // C++: `prefix + links.join(' ')` for each of the three groups, in this order.
    // The prefixes end in a space, so the join needs no extra separator.
    let prefixes = lines(include_str!("../data/sample/links_irc_prefixes.txt"));
    let groups = [
        lines(include_str!("../data/sample/links_valid.txt")),
        lines(include_str!("../data/sample/links_valid_but_ignored.txt")),
        lines(include_str!("../data/sample/links_invalid.txt")),
    ];
    prefixes
        .iter()
        .zip(groups.iter())
        .map(|(prefix, links)| format!("{prefix}{}", links.join(" ")))
        .collect()
});

// ---- sample messages coming from IRC ----------------------------------------------------

/// Raw IRC lines with `bits=` tags. C++ `getSampleCheerMessages`.
pub fn sample_cheer_messages() -> &'static [&'static str] {
    &CHEER
}

/// Raw IRC lines (USERNOTICE etc.) for subscriptions. C++ `getSampleSubMessages`.
pub fn sample_sub_messages() -> &'static [&'static str] {
    &SUB
}

/// Raw IRC lines covering assorted message kinds. C++ `getSampleMiscMessages`.
pub fn sample_misc_messages() -> &'static [&'static str] {
    &MISC
}

/// Raw IRC lines with `emotes=` tags. C++ `getSampleEmoteTestMessages`.
pub fn sample_emote_test_messages() -> &'static [&'static str] {
    &EMOTE_TEST
}

// ---- channel point reward tests ---------------------------------------------------------

/// PubSub `reward-redeemed` frame, JSON text. C++ `getSampleChannelRewardMessage`
/// (a `QByteArray` there; use `.as_bytes()` if bytes are needed).
pub fn sample_channel_reward_message() -> &'static str {
    single(include_str!("../data/sample/reward_pubsub_1.json"))
}

/// A second PubSub `reward-redeemed` frame. C++ `getSampleChannelRewardMessage2`.
pub fn sample_channel_reward_message_2() -> &'static str {
    single(include_str!("../data/sample/reward_pubsub_2.json"))
}

/// Raw IRC line for a channel point reward redemption. C++ `getSampleChannelRewardIRCMessage`.
pub fn sample_channel_reward_irc_message() -> &'static str {
    single(include_str!("../data/sample/reward_irc.txt"))
}

// ---- links ------------------------------------------------------------------------------

/// Three IRC lines, each a chat message listing links separated by spaces: the links that
/// should be parsed, the ones that are valid but deliberately ignored, and the ones that are
/// not links. C++ `getSampleLinkMessages`.
///
/// Note (faithful to C++): the second line's text says "should NOT pass" and the third says
/// "should technically pass but we choose not to parse them", although the lists behind them
/// are named `validButIgnoredLinks` and `invalidLinks` respectively.
pub fn sample_link_messages() -> &'static [String] {
    &LINK_MESSAGES
}
