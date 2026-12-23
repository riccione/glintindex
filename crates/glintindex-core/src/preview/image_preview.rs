//! Bounded raster-image preview decoding.
//!
//! Images are decoded off the UI thread and reduced to a size suitable
//! for display before being sent to the GUI. Input byte size, source
//! pixel count, decoder allocations, and output edge length are bounded.

use std::path::Path;
use std::sync::Arc;

use image::{DynamicImage, ImageDecoder, ImageReader, Limits, metadata::Orientation};

/// Default maximum encoded image file size accepted for preview.
pub const DEFAULT_MAX_IMAGE_FILE_SIZE: u64 = 64 * 1024 * 1024;
/// Default maximum source pixel count accepted for preview.
pub const DEFAULT_MAX_IMAGE_PIXELS: u64 = 24_000_000;
/// Default maximum edge length of the displayed RGBA preview.
pub const DEFAULT_MAX_PREVIEW_IMAGE_EDGE: u32 = 2048;
/// Maximum single decoder dimension; larger images are rejected early.
const MAX_IMAGE_DIMENSION: u32 = 32_768;
/// Maximum decoder allocation budget.
const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

const SUPPORTED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"];
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif", "svg",
];

/// Whether the path has a supported raster-image preview extension.
pub fn is_supported_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SUPPORTED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// Whether the path looks like an image that should route to image preview.
///
/// This includes formats the decoder does not support so the UI can show
/// a clear unavailable message instead of a text/binary fallback.
pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// Decoded, display-ready image preview data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePreview {
    /// Displayed image dimensions after orientation and downscaling.
    pub width: u32,
    pub height: u32,
    /// Source dimensions after EXIF orientation, before downscaling.
    pub original_width: u32,
    pub original_height: u32,
    /// Tightly packed RGBA8 pixels.
    pub rgba: Arc<[u8]>,
    /// Uppercase source format label.
    pub format: String,
    /// Encoded file size in bytes.
    pub file_size: u64,
    /// Whether the decoded image was downscaled for preview.
    pub downscaled: bool,
}

/// Typed errors returned by image preview decoding.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImagePreviewError {
    #[error("Image preview is not supported for this format.")]
    UnsupportedFormat,
    #[error("Cannot read image: {0}")]
    Io(String),
    #[error("Image is too large to preview ({0} bytes).")]
    FileTooLarge(u64),
    #[error("Image dimensions are too large to preview ({width} x {height}).")]
    TooManyPixels { width: u32, height: u32 },
    #[error("Could not decode image: {0}")]
    Decode(String),
}

/// Decodes an image from disk under the supplied limits.
pub fn load_image_preview(
    path: &Path,
    max_file_size: u64,
    max_pixels: u64,
    max_edge: u32,
) -> Result<ImagePreview, ImagePreviewError> {
    if !is_supported_path(path) {
        return Err(ImagePreviewError::UnsupportedFormat);
    }

    let metadata =
        std::fs::metadata(path).map_err(|error| ImagePreviewError::Io(error.to_string()))?;
    let file_size = metadata.len();
    if file_size > max_file_size {
        return Err(ImagePreviewError::FileTooLarge(file_size));
    }

    let mut reader = ImageReader::open(path)
        .map_err(|error| ImagePreviewError::Io(error.to_string()))?
        .with_guessed_format()
        .map_err(|error| ImagePreviewError::Io(error.to_string()))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);

    let mut decoder = reader
        .into_decoder()
        .map_err(|error| map_decode_error(error, None))?;
    let (source_width, source_height) = decoder.dimensions();
    if source_width == 0 || source_height == 0 {
        return Err(ImagePreviewError::Decode(
            "image has zero dimensions".to_string(),
        ));
    }
    let source_pixels = u64::from(source_width)
        .checked_mul(u64::from(source_height))
        .ok_or(ImagePreviewError::TooManyPixels {
            width: source_width,
            height: source_height,
        })?;
    if source_pixels > max_pixels {
        return Err(ImagePreviewError::TooManyPixels {
            width: source_width,
            height: source_height,
        });
    }

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| map_decode_error(error, Some((source_width, source_height))))?;
    image.apply_orientation(orientation);

    let original_width = image.width();
    let original_height = image.height();
    let longest_edge = original_width.max(original_height);
    let downscaled = longest_edge > max_edge && max_edge > 0;
    let image = if downscaled {
        let scale = max_edge as f64 / longest_edge as f64;
        let width = ((original_width as f64 * scale).round() as u32).max(1);
        let height = ((original_height as f64 * scale).round() as u32).max(1);
        image.resize_exact(width, height, image::imageops::FilterType::Triangle)
    } else {
        image
    };

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let format = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_uppercase())
        .unwrap_or_else(|| "IMAGE".to_string());

    Ok(ImagePreview {
        width,
        height,
        original_width,
        original_height,
        rgba: Arc::from(rgba.into_raw()),
        format,
        file_size,
        downscaled,
    })
}

fn map_decode_error(error: image::ImageError, dimensions: Option<(u32, u32)>) -> ImagePreviewError {
    match error {
        image::ImageError::Unsupported(_) => ImagePreviewError::UnsupportedFormat,
        image::ImageError::Limits(_) => match dimensions {
            Some((width, height)) => ImagePreviewError::TooManyPixels { width, height },
            None => ImagePreviewError::Decode(error.to_string()),
        },
        other => ImagePreviewError::Decode(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, width: u32, height: u32) {
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])
        });
        image.save(path).unwrap();
    }

    #[test]
    fn decodes_png_and_preserves_alpha() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sample.png");
        let mut image = image::RgbaImage::new(2, 2);
        image.put_pixel(0, 0, image::Rgba([255, 0, 0, 128]));
        image.save(&path).unwrap();

        let preview = load_image_preview(
            &path,
            DEFAULT_MAX_IMAGE_FILE_SIZE,
            DEFAULT_MAX_IMAGE_PIXELS,
            DEFAULT_MAX_PREVIEW_IMAGE_EDGE,
        )
        .unwrap();

        assert_eq!((preview.width, preview.height), (2, 2));
        assert_eq!((preview.original_width, preview.original_height), (2, 2));
        assert_eq!(preview.format, "PNG");
        assert!(!preview.downscaled);
        assert_eq!(&preview.rgba[3], &128);
    }

    #[test]
    fn decodes_jpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sample.jpg");
        let image = image::RgbImage::from_fn(8, 4, |x, y| {
            image::Rgb([(x * 20) as u8, (y * 40) as u8, 90])
        });
        image.save(&path).unwrap();

        let preview = load_image_preview(&path, DEFAULT_MAX_IMAGE_FILE_SIZE, 1000, 2048).unwrap();

        assert_eq!((preview.width, preview.height), (8, 4));
        assert_eq!(preview.format, "JPG");
        assert_eq!(preview.rgba.len(), 8 * 4 * 4);
    }

    #[test]
    fn downscales_large_image_preserving_aspect_ratio() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("wide.png");
        write_png(&path, 40, 20);

        let preview = load_image_preview(&path, DEFAULT_MAX_IMAGE_FILE_SIZE, 10_000, 10).unwrap();

        assert_eq!((preview.width, preview.height), (10, 5));
        assert_eq!((preview.original_width, preview.original_height), (40, 20));
        assert!(preview.downscaled);
        assert_eq!(preview.rgba.len(), 10 * 5 * 4);
    }

    #[test]
    fn rejects_oversized_pixel_counts_before_decoding() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("many-pixels.png");
        write_png(&path, 20, 20);

        let error = load_image_preview(&path, DEFAULT_MAX_IMAGE_FILE_SIZE, 100, 2048).unwrap_err();

        assert!(matches!(
            error,
            ImagePreviewError::TooManyPixels {
                width: 20,
                height: 20
            }
        ));
    }

    #[test]
    fn rejects_oversized_files() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("large.png");
        write_png(&path, 2, 2);

        let error = load_image_preview(&path, 8, DEFAULT_MAX_IMAGE_PIXELS, 2048).unwrap_err();

        assert!(matches!(error, ImagePreviewError::FileTooLarge(_)));
    }

    #[test]
    fn rejects_unsupported_and_corrupt_images() {
        let tmp = tempfile::tempdir().unwrap();
        let unsupported = tmp.path().join("photo.heic");
        std::fs::write(&unsupported, b"not decoded").unwrap();
        assert_eq!(
            load_image_preview(&unsupported, 1024, 1000, 100).unwrap_err(),
            ImagePreviewError::UnsupportedFormat
        );

        let corrupt = tmp.path().join("broken.png");
        std::fs::write(&corrupt, b"not a png").unwrap();
        let error = load_image_preview(&corrupt, 1024, 1000, 100).unwrap_err();
        assert!(
            matches!(
                error,
                ImagePreviewError::Decode(_) | ImagePreviewError::UnsupportedFormat
            ),
            "corrupt data returns a typed decode error"
        );
    }

    #[test]
    fn image_paths_include_known_unsupported_formats() {
        assert!(is_supported_path(Path::new("photo.JPG")));
        assert!(is_image_path(Path::new("photo.heic")));
        assert!(!is_supported_path(Path::new("photo.heic")));
        assert!(!is_image_path(Path::new("notes.txt")));
    }
}
