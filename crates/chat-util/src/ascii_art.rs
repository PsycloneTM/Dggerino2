// SPDX-License-Identifier: MIT
//! ASCII-art detection. Ported from `src/messages/AsciiArt.*`.

use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_segmentation::UnicodeSegmentation;

/// C++ `MIN_ART_GRAPHEMES`.
const MIN_ART_GRAPHEMES: usize = 40;

fn is_art_code_point(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::OtherSymbol | GeneralCategory::ModifierSymbol
    )
}

/// Number of grapheme clusters containing at least one "other symbol" / "modifier symbol".
fn count_art_graphemes(text: &str) -> usize {
    text.graphemes(true)
        .filter(|cluster| cluster.chars().any(is_art_code_point))
        .count()
}

/// Whether `content` looks like ASCII art (at least 40 symbol-bearing graphemes).
pub fn is_ascii_art(content: &str) -> bool {
    count_art_graphemes(content) >= MIN_ART_GRAPHEMES
}
