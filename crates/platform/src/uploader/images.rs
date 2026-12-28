// SPDX-License-Identifier: MIT
//! Prepare a batch before confirming any upload (src/singletons/ImageUploader.cpp).
use image::{DynamicImage, ImageFormat};
use resvg::{tiny_skia, usvg};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

/// Encoded image or files from one clipboard/drop event.
#[derive(Default)]
pub struct Source {
    /// File manager paths in selection order.
    pub paths: Vec<PathBuf>,
    /// Other clipboard representations, with MIME type.
    pub images: Vec<(String, Vec<u8>)>,
}

/// Encoded bytes plus the original path for the local log.
pub struct Image {
    pub(super) bytes: Vec<u8>,
    pub(super) format: &'static str,
    /// Absent for images copied directly.
    pub path: Option<PathBuf>,
}

const FORMATS: [&str; 5] = ["apng", "png", "jpeg", "gif", "webp"];

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_image(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "apng"
            | "png"
            | "jpeg"
            | "jpg"
            | "jpe"
            | "jfif"
            | "gif"
            | "webp"
            | "bmp"
            | "dib"
            | "tiff"
            | "tif"
            | "pnm"
            | "ppm"
            | "pgm"
            | "pbm"
            | "pam"
            | "ico"
            | "avif"
            | "tga"
            | "svg"
            | "svgz"
            | "xbm"
            | "xpm"
            | "heic"
            | "heif"
    )
}

impl Source {
    /// Intercept image pastes only. Plain text and unrelated files use the standard input handler.
    pub fn has_image(&self) -> bool {
        !self.images.is_empty() || self.paths.iter().any(|p| is_image(p))
    }

    /// File URLs take priority over a preview from the clipboard. Decode only formats
    /// that cannot be uploaded as-is. A broken conversion fails the entire batch.
    pub fn prepare(self) -> Result<Vec<Image>, String> {
        let mut files = Vec::new();
        let mut error = "";
        for path in self.paths.into_iter().filter(|p| is_image(p)) {
            let Ok(data) = fs::read(&path) else {
                error = "Failed to open file :(";
                files.clear();
                break;
            };
            files.push((path, data));
        }
        if !files.is_empty() {
            return files
                .into_iter()
                .map(|(path, data)| {
                    let ext = extension(&path);
                    let kind = match ext.as_str() {
                        "jpg" | "jpe" | "jfif" => "jpeg",
                        "svgz" => "svg",
                        other => other,
                    };
                    prepare(data, kind, Some(path))
                })
                .collect();
        }
        if let Some((mime, data)) = self.images.into_iter().min_by_key(|(mime, _)| {
            FORMATS
                .iter()
                .position(|kind| mime.strip_prefix("image/") == Some(kind))
                .unwrap_or(FORMATS.len())
        }) {
            let kind = match mime.as_str() {
                "image/svg+xml" => "svg",
                mime => mime.strip_prefix("image/").unwrap_or(mime),
            };
            return Ok(vec![prepare(data, kind, None)?]);
        }
        Err(format!(
            "no valid files to upload: {error} - No image found in clipboard."
        ))
    }
}

fn prepare(bytes: Vec<u8>, kind: &str, path: Option<PathBuf>) -> Result<Image, String> {
    if let Some(&format) = FORMATS.iter().find(|&&name| name == kind) {
        let format = if format == "png" && chat_images::apng::is_apng(&bytes) {
            "apng"
        } else {
            format
        };
        return Ok(Image {
            bytes,
            format,
            path,
        });
    }
    let image = decode(&bytes, kind).ok_or(if path.is_some() {
        "Couldn't load image :("
    } else {
        "Clipboard reported an image, but it couldn't be loaded."
    })?;
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| match &path {
            Some(path) => format!(
                "Cannot upload file: {}. Couldn't convert image to png.",
                path.display()
            ),
            None => "Cannot upload file, failed to convert to png.".to_owned(),
        })?;
    Ok(Image {
        bytes: png.into_inner(),
        format: "png",
        path,
    })
}

fn decode(bytes: &[u8], kind: &str) -> Option<DynamicImage> {
    let pixmap = match kind {
        "svg" => {
            let mut options = usvg::Options::default();
            // A pasted SVG must never read and upload local files referenced by the document.
            options.image_href_resolver.resolve_string = Box::new(|_, _| None);
            let tree = usvg::Tree::from_data(bytes, &options).ok()?;
            let size = tree.size().to_int_size();
            if u64::from(size.width()) * u64::from(size.height()) > 64 * 1024 * 1024 {
                return None;
            }
            let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())?;
            resvg::render(
                &tree,
                tiny_skia::Transform::identity(),
                &mut pixmap.as_mut(),
            );
            pixmap
        }
        "avif" => {
            let decoded = chat_images::decode::decode_image(bytes, Default::default()).ok()?;
            let bitmap = &decoded.frames.first()?.bitmap;
            tiny_skia::Pixmap::from_vec(
                bitmap.data().to_vec(),
                tiny_skia::IntSize::from_wh(bitmap.width(), bitmap.height())?,
            )?
        }
        "tga" => return image::load_from_memory_with_format(bytes, ImageFormat::Tga).ok(),
        _ => return image::load_from_memory(bytes).ok(),
    };
    let rgba = image::RgbaImage::from_fn(pixmap.width(), pixmap.height(), |x, y| {
        let c = pixmap.pixels()[(y * pixmap.width() + x) as usize].demultiply();
        image::Rgba([c.red(), c.green(), c.blue(), c.alpha()])
    });
    Some(rgba.into())
}
