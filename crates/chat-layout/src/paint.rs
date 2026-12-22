// SPDX-License-Identifier: MIT
//! What the renderer draws for each layout element. Colours stay unresolved; the UI resolves and
//! normalises them for its theme.

use chat_model::color::{MessageColor, Rgba};
use chat_model::font_style::FontStyle;

/// Paint data of a layout element.
#[derive(Debug, Clone)]
pub enum Paint<Img> {
    /// A run of text.
    Text {
        /// Font style.
        style: FontStyle,
        /// Colour.
        color: MessageColor,
    },
    /// The `...` of a collapsed message (colour `#00D80A`, bold).
    Ellipsis,
    /// An image.
    Image(Img),
    /// An image on a filled rectangle (moderator and FFZ badges).
    BackedImage {
        /// The image.
        image: Img,
        /// Fill colour.
        background: Rgba,
    },
    /// An image on a circle.
    CircularImage {
        /// The image.
        image: Img,
        /// Size of the image itself.
        image_size: (f64, f64),
        /// Padding around it.
        padding: i32,
        /// Circle colour.
        background: Rgba,
    },
    /// Stacked images, bottom first, each with its own size, centred in the element.
    Layered(Vec<(Img, (f64, f64))>),
    /// Two short lines of tiny text (a moderation button without an image).
    TextIcon {
        /// Upper line.
        line1: String,
        /// Lower line, possibly empty.
        line2: String,
    },
    /// The curve from a reply to its parent.
    ReplyCurve {
        /// Pen width.
        thickness: f64,
        /// Corner radius.
        radius: f64,
        /// Margin at the top, left and bottom.
        margin: f64,
    },
}
