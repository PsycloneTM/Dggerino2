// SPDX-License-Identifier: MIT
//! The same image at up to three scales (C++ `messages/ImageSet`).

use std::sync::Arc;

use chat_util::aliases::Url;

use crate::image::{Image, ImagePtr};
use crate::runtime::emote_scale;

/// Images at 1x, 2x and 3x. Missing scales are the empty image.
#[derive(Debug, Clone)]
pub struct ImageSet {
    image_x1: ImagePtr,
    image_x2: ImagePtr,
    image_x3: ImagePtr,
}

impl Default for ImageSet {
    fn default() -> Self {
        Self::new(Image::empty(), Image::empty(), Image::empty())
    }
}

/// Images are compared by identity, like the `shared_ptr`s of C++.
impl PartialEq for ImageSet {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image_x1, &other.image_x1)
            && Arc::ptr_eq(&self.image_x2, &other.image_x2)
            && Arc::ptr_eq(&self.image_x3, &other.image_x3)
    }
}

impl Eq for ImageSet {}

impl ImageSet {
    /// From images.
    pub fn new(image1: ImagePtr, image2: ImagePtr, image3: ImagePtr) -> Self {
        Self {
            image_x1: image1,
            image_x2: image2,
            image_x3: image3,
        }
    }

    /// A set with only the 1x image.
    pub fn from_image(image1: ImagePtr) -> Self {
        Self::new(image1, Image::empty(), Image::empty())
    }

    /// From URLs: 1x has scale 1, 2x scale 0.5 and 3x scale 0.25. Empty URLs give the empty
    /// image.
    pub fn from_urls(image1: &Url, image2: &Url, image3: &Url) -> Self {
        let make = |url: &Url, scale: f64| {
            if url.as_str().is_empty() {
                Image::empty()
            } else {
                Image::from_url(url, scale, None)
            }
        };
        Self::new(make(image1, 1.0), make(image2, 0.5), make(image3, 0.25))
    }

    /// Replaces the 1x image.
    pub fn set_image1(&mut self, image: ImagePtr) {
        self.image_x1 = image;
    }

    /// Replaces the 2x image.
    pub fn set_image2(&mut self, image: ImagePtr) {
        self.image_x2 = image;
    }

    /// Replaces the 3x image.
    pub fn set_image3(&mut self, image: ImagePtr) {
        self.image_x3 = image;
    }

    /// The 1x image.
    pub fn image1(&self) -> &ImagePtr {
        &self.image_x1
    }

    /// The 2x image.
    pub fn image2(&self) -> &ImagePtr {
        &self.image_x2
    }

    /// The 3x image.
    pub fn image3(&self) -> &ImagePtr {
        &self.image_x3
    }

    /// The best image for `scale` (times the emote scale setting) that exists.
    pub fn get_image(&self, scale: f32) -> &ImagePtr {
        let scale = scale * emote_scale();
        let quality = if scale > 2.001 {
            3
        } else if scale > 1.001 {
            2
        } else {
            1
        };
        if !self.image_x3.is_empty() && quality == 3 {
            return &self.image_x3;
        }
        if !self.image_x2.is_empty() && quality >= 2 {
            return &self.image_x2;
        }
        &self.image_x1
    }

    /// Like [`ImageSet::get_image`], but prefers an image that is already loaded, even if it is
    /// smaller or bigger. It still starts loading the proper one.
    pub fn get_image_or_loaded(&self, scale: f32) -> &ImagePtr {
        let result = self.get_image(scale);
        result.load();
        // prefer another image if the selected one is not loaded yet
        if result.loaded() {
            result
        } else if !self.image_x3.is_empty() && self.image_x3.loaded() {
            &self.image_x3
        } else if !self.image_x2.is_empty() && self.image_x2.loaded() {
            &self.image_x2
        } else if self.image_x1.loaded() {
            &self.image_x1
        } else {
            result
        }
    }

    /// `{"1x": url, "2x": url, "3x": url}` with the empty images left out.
    pub fn to_json(&self) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        for (key, image) in [
            ("1x", &self.image_x1),
            ("2x", &self.image_x2),
            ("3x", &self.image_x3),
        ] {
            if !image.is_empty() {
                object.insert(
                    key.to_owned(),
                    serde_json::Value::String(image.url().as_str().to_owned()),
                );
            }
        }
        serde_json::Value::Object(object)
    }
}
