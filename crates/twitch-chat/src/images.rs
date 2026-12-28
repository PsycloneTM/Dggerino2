// SPDX-License-Identifier: MIT
//! Images by address. The application makes its image sets from these, since the crates of the
//! core don't load images.

/// One size of an image.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageUrl {
    /// Where the image is.
    pub url: String,
    /// The factor it is shown at.
    pub scale: f64,
    /// Its width and height, if they can be told before it is loaded.
    pub expected_size: Option<(u32, u32)>,
}

/// The images for 1x, 2x and 4x, whose size at 1x is `size` by `size`.
pub(crate) fn image_urls(urls: [&str; 3], size: u32) -> [ImageUrl; 3] {
    let [x1, x2, x4] = urls;
    [(x1, 1.0, size), (x2, 0.5, size * 2), (x4, 0.25, size * 4)].map(|(url, scale, size)| {
        ImageUrl {
            url: url.to_owned(),
            scale,
            expected_size: Some((size, size)),
        }
    })
}
