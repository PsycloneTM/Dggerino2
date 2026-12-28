// SPDX-License-Identifier: MIT
//! The picture of a Vestaboard, like chat-gui's digital board (`vestaboardPixmap` of
//! `DggMessageBuilder.cpp`): a dark bezel, tiles, letters and the spot colours. The C++ draws
//! the letters with the system's bold font; here they come from a 5x7 bitmap font.

/// The picture is drawn at twice the size and shown at half, so it stays sharp.
pub const BOARD_SCALE: u32 = 2;

const TILE_WIDTH: u32 = 11;
const TILE_HEIGHT: u32 = 14;
const GAP: u32 = 1;

const BEZEL: [u8; 3] = [0x0a, 0x0b, 0x0d];
const TILE: [u8; 3] = [0x1a, 0x1b, 0x1f];
const INK: [u8; 3] = [0xed, 0xee, 0xf0];

/// The pixels of a board: RGBA, row after row, fully opaque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardPicture {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Four bytes a pixel.
    pub rgba: Vec<u8>,
}

impl BoardPicture {
    fn put(&mut self, x: u32, y: u32, color: [u8; 3], coverage: f32) {
        let at = ((y * self.width + x) * 4) as usize;
        if let Some(pixel) = self.rgba.get_mut(at..at + 3) {
            for (channel, new) in pixel.iter_mut().zip(color) {
                let old = f32::from(*channel);
                // between the two colours, so within a byte
                *channel = (old + (f32::from(new) - old) * coverage).round() as u8;
            }
        }
    }

    /// A rectangle with rounded corners, in picture pixels.
    fn rounded(&mut self, left: u32, top: u32, width: u32, height: u32, color: [u8; 3]) {
        const RADIUS: f32 = 1.5 * BOARD_SCALE as f32;
        /// Samples along each side of a pixel.
        const SAMPLES: u16 = 4;
        for y in 0..height {
            for x in 0..width {
                let mut inside = 0u16;
                for (row, column) in (0..SAMPLES).flat_map(|r| (0..SAMPLES).map(move |c| (r, c))) {
                    let sample = |pixel: u32, step: u16| {
                        pixel as f32 + (f32::from(step) + 0.5) / f32::from(SAMPLES)
                    };
                    let (sx, sy) = (sample(x, column), sample(y, row));
                    let dx = (RADIUS - sx).max(sx - (width as f32 - RADIUS)).max(0.0);
                    let dy = (RADIUS - sy).max(sy - (height as f32 - RADIUS)).max(0.0);
                    inside += u16::from(dx * dx + dy * dy <= RADIUS * RADIUS);
                }
                let coverage = f32::from(inside) / f32::from(SAMPLES * SAMPLES);
                self.put(left + x, top + y, color, coverage);
            }
        }
    }
}

/// The colour of a spot tile (`_vestaboard.scss`).
fn spot(code: i32) -> Option<[u8; 3]> {
    Some(match code {
        63 => [0xe5, 0x48, 0x4d],
        64 => [0xf2, 0x85, 0x1f],
        65 => [0xf5, 0xc5, 0x18],
        66 => [0x1f, 0xbf, 0x75],
        67 => [0x00, 0x90, 0xff],
        68 => [0x6e, 0x6a, 0xde],
        69 => INK,
        70 => BEZEL,
        71 => [0x77, 0x7b, 0x84],
        _ => return None,
    })
}

/// The character a tile code prints; `None` for a blank tile.
fn character(code: i32) -> Option<char> {
    let index = |first: i32| usize::try_from(code - first).ok();
    match code {
        1..=26 => ('A'..='Z').nth(index(1)?),
        27..=35 => ('1'..='9').nth(index(27)?),
        36 => Some('0'),
        37 => Some('!'),
        38 => Some('@'),
        39 => Some('#'),
        40 => Some('$'),
        41 => Some('('),
        42 => Some(')'),
        44 => Some('-'),
        46 => Some('+'),
        47 => Some('&'),
        48 => Some('='),
        49 => Some(';'),
        50 => Some(':'),
        52 => Some('\''),
        53 => Some('"'),
        54 => Some('%'),
        55 => Some(','),
        56 => Some('.'),
        59 => Some('/'),
        60 => Some('?'),
        _ => None,
    }
}

/// Seven rows of five pixels; the highest of the five bits is the left one.
#[rustfmt::skip]
fn glyph(character: char) -> Option<[u8; 7]> {
    Some(match character {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0a, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '@' => [0x0e, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0e],
        '#' => [0x0a, 0x0a, 0x1f, 0x0a, 0x1f, 0x0a, 0x0a],
        '$' => [0x04, 0x0f, 0x14, 0x0e, 0x05, 0x1e, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
        '&' => [0x0c, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0d],
        '=' => [0x00, 0x00, 0x1f, 0x00, 0x1f, 0x00, 0x00],
        ';' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x04, 0x08],
        ':' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '"' => [0x0a, 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0c, 0x04, 0x08],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        '/' => [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00],
        '?' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        _ => return None,
    })
}

/// The picture of a board with these rows of tile codes; `None` for an empty board.
#[must_use]
pub fn board_picture(rows: &[Vec<i32>]) -> Option<BoardPicture> {
    let columns = u32::try_from(rows.iter().map(Vec::len).max()?).ok()?;
    let count = u32::try_from(rows.len()).ok()?;
    if columns == 0 {
        return None;
    }
    let width = (GAP + columns * (TILE_WIDTH + GAP)) * BOARD_SCALE;
    let height = (GAP + count * (TILE_HEIGHT + GAP)) * BOARD_SCALE;
    let pixel = [BEZEL[0], BEZEL[1], BEZEL[2], 0xff];
    let mut picture = BoardPicture {
        width,
        height,
        rgba: pixel.repeat((width * height) as usize),
    };
    for (row, codes) in (0u32..).zip(rows) {
        for (column, &code) in (0u32..).zip(codes) {
            let left = (GAP + column * (TILE_WIDTH + GAP)) * BOARD_SCALE;
            let top = (GAP + row * (TILE_HEIGHT + GAP)) * BOARD_SCALE;
            let (tile_width, tile_height) = (TILE_WIDTH * BOARD_SCALE, TILE_HEIGHT * BOARD_SCALE);
            picture.rounded(left, top, tile_width, tile_height, TILE);
            if let Some(color) = spot(code) {
                let inset = BOARD_SCALE;
                picture.rounded(
                    left + inset,
                    top + inset,
                    tile_width - 2 * inset,
                    tile_height - 2 * inset,
                    color,
                );
            } else if let Some(lines) = character(code).and_then(glyph) {
                draw_glyph(&mut picture, left, top, lines);
            }
        }
    }
    Some(picture)
}

/// Draws a glyph in the middle of the tile at `left`, `top`.
fn draw_glyph(picture: &mut BoardPicture, left: u32, top: u32, lines: [u8; 7]) {
    // a font pixel is as large as a board pixel, so the letters are 10x14 in the picture
    let left = left + (TILE_WIDTH - 5) * BOARD_SCALE / 2;
    let top = top + (TILE_HEIGHT - 7) * BOARD_SCALE / 2;
    for (y, bits) in (0u32..).zip(lines) {
        for x in (0..5u32).filter(|x| bits & (0x10 >> x) != 0) {
            for (dx, dy) in (0..BOARD_SCALE).flat_map(|dx| (0..BOARD_SCALE).map(move |dy| (dx, dy)))
            {
                let at_x = left + x * BOARD_SCALE + dx;
                picture.put(at_x, top + y * BOARD_SCALE + dy, INK, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(picture: &BoardPicture, x: u32, y: u32) -> [u8; 3] {
        let at = ((y * picture.width + x) * 4) as usize;
        [picture.rgba[at], picture.rgba[at + 1], picture.rgba[at + 2]]
    }

    #[test]
    fn a_full_board_has_the_cpp_size() {
        let picture = board_picture(&vec![vec![0; 22]; 6]).expect("a board");
        assert_eq!((picture.width, picture.height), (530, 182));
        assert_eq!(picture.rgba.len(), 530 * 182 * 4);
    }

    #[test]
    fn letters_and_spot_colours_are_drawn_on_tiles() {
        // the letter T and a red tile
        let picture = board_picture(&[vec![20, 63]]).expect("a board");
        assert_eq!(pixel(&picture, 0, 0), BEZEL);
        // the middle of the T's stem, and the tile beside it
        assert_eq!(pixel(&picture, 12, 15), INK);
        assert_eq!(pixel(&picture, 5, 15), TILE);
        assert_eq!(pixel(&picture, 37, 16), [0xe5, 0x48, 0x4d]);
    }

    #[test]
    fn every_printed_code_has_a_glyph() {
        for code in 0..=80 {
            if let Some(character) = character(code) {
                assert!(glyph(character).is_some(), "{character}");
            }
        }
    }

    #[test]
    fn an_empty_board_has_no_picture() {
        assert!(board_picture(&[]).is_none());
        assert!(board_picture(&[Vec::new()]).is_none());
    }
}
