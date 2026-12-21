// SPDX-License-Identifier: MIT
//! `util/LoadPixmap`: fetch an image by URL and hand over its first frame as a [`Bitmap`].

use std::sync::Arc;

use chat_util::aliases::Url;

use crate::bitmap::Bitmap;
use crate::decode::{DecodeOptions, decode_image};
use crate::runtime::runtime;

/// Loads the image at `url` through the installed [`ImageLoader`](crate::ImageLoader) (which
/// does the caching and may serve `file://` and `:/` URLs) and calls `done` with its first
/// frame. Like the C++ function, `done` runs on whichever thread finishes the work, and is not
/// called at all if there is no runtime or the image cannot be read (a warning is logged).
pub fn load_bitmap_from_url(url: &Url, done: Box<dyn FnOnce(Arc<Bitmap>) + Send>) {
    let Some(runtime) = runtime() else {
        return;
    };
    let name = format!("{url:?}");
    runtime.loader.load(
        url,
        Box::new(move |bytes| {
            let Some(bytes) = bytes else {
                tracing::warn!(url = %name, "can't read image file");
                return;
            };
            match decode_image(&bytes, DecodeOptions::default()) {
                Ok(mut decoded) if !decoded.frames.is_empty() => {
                    done(decoded.frames.swap_remove(0).bitmap);
                }
                Ok(_) => tracing::warn!(url = %name, "failed reading image"),
                Err(error) => tracing::warn!(url = %name, %error, "can't read image file"),
            }
        }),
    );
}
