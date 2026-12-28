// SPDX-License-Identifier: MIT
//! Images by address. The application makes its image sets from these, since the crates of the
//! core don't load images.

/// One size of an image.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImageUrl {
    /// Where the image is. Empty if there is none of this size.
    pub url: String,
    /// The factor it is shown at.
    pub scale: f64,
    /// Its width and height, if they can be told before it is loaded.
    pub expected_size: Option<(u32, u32)>,
}

/// The images for 1x, 2x and 4x of something whose width and height at 1x is `size`. Empty
/// addresses stand for sizes that don't exist.
pub fn image_urls(urls: [&str; 3], size: (u32, u32)) -> [ImageUrl; 3] {
    let [x1, x2, x4] = urls;
    [(x1, 1.0, 1), (x2, 0.5, 2), (x4, 0.25, 4)].map(|(url, scale, factor)| ImageUrl {
        url: url.to_owned(),
        scale,
        expected_size: Some((
            size.0.saturating_mul(factor),
            size.1.saturating_mul(factor),
        )),
    })
}
