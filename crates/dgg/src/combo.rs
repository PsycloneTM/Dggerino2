// SPDX-License-Identifier: MIT
//! Emote combos, like chat-gui's `ChatEmoteMessage`: consecutive lines that are the same single
//! emote collapse into one line that counts them. Port of `DggCombo`.

/// chat-gui's `removeSlashCommand()`: drops a leading `/command ` (any word after a slash) and
/// trims. Two lines combine if this is the same for both.
#[must_use]
pub fn strip_slash_command(text: &str) -> &str {
    let Some(rest) = text.strip_prefix('/') else {
        return text.trim();
    };
    let word_len = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    if word_len == 0 {
        return text.trim();
    }
    rest[word_len..].trim()
}

/// The size step of a combo of `count` lines: 2, 5, 10, 20, 30 or 50.
#[must_use]
pub const fn combo_step(count: i32) -> i32 {
    match count {
        50.. => 50,
        30.. => 30,
        20.. => 20,
        10.. => 10,
        5.. => 5,
        _ => 2,
    }
}

/// The step class chat-gui gives a combo (`x2`, `x5`, ...).
#[must_use]
pub fn combo_group(count: i32) -> String {
    format!("x{}", combo_step(count))
}

/// How far the splatter behind a completed x10+ combo has faded to grey (0 to 100), `elapsed_ms`
/// after it completed. The colour stays for the first 75 % of 3500 ms, then fades linearly.
#[must_use]
pub fn combo_grey_percent(elapsed_ms: i64) -> i32 {
    const DURATION_MS: i64 = 3500;
    const COLOUR_UNTIL_MS: i64 = DURATION_MS * 75 / 100;
    if elapsed_ms <= COLOUR_UNTIL_MS {
        return 0;
    }
    if elapsed_ms >= DURATION_MS {
        return 100;
    }
    let percent = (elapsed_ms - COLOUR_UNTIL_MS) * 100 / (DURATION_MS - COLOUR_UNTIL_MS);
    i32::try_from(percent).unwrap_or(100)
}
