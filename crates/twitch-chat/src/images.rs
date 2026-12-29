// SPDX-License-Identifier: MIT
//! Images by address, which the application makes image sets from.

pub use chat_model::image_url::ImageUrl;

/// The images for 1x, 2x and 4x, whose size at 1x is `size` by `size`.
pub(crate) fn image_urls(urls: [&str; 3], size: u32) -> [ImageUrl; 3] {
    chat_model::image_url::image_urls(urls, (size, size))
}
