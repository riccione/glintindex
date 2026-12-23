//! Optional, privacy-conscious image metadata extraction.
//!
//! Only descriptive EXIF fields are exposed as searchable text. GPS,
//! owner/artist names, copyright, serial numbers, thumbnails, and raw
//! maker-note blobs are never read for indexing.

use std::path::Path;

/// Maximum characters retained from any single metadata value.
#[cfg(feature = "image-metadata")]
const MAX_FIELD_CHARS: usize = 256;
/// Maximum characters retained across all extracted metadata text.
#[cfg(feature = "image-metadata")]
const MAX_TOTAL_CHARS: usize = 2048;

/// Extensions whose EXIF metadata can be extracted when enabled.
const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "tif", "tiff", "png", "webp", "heic", "heif", "avif",
];

/// Returns whether image metadata extraction is compiled in.
pub fn is_available() -> bool {
    cfg!(feature = "image-metadata")
}

/// Returns whether a path has an extension handled by the metadata extractor.
pub fn is_supported_path(path: &Path) -> bool {
    is_available()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                SUPPORTED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
            })
}

/// Extracts bounded, human-readable metadata text from image bytes.
///
/// Returns `None` when extraction is disabled at compile time, the image
/// has no EXIF data, parsing fails, or no safe fields were found.
pub fn extract_text(bytes: &[u8], path: &Path) -> Option<String> {
    #[cfg(feature = "image-metadata")]
    {
        extract_text_enabled(bytes, path)
    }
    #[cfg(not(feature = "image-metadata"))]
    {
        let _ = (bytes, path);
        None
    }
}

#[cfg(feature = "image-metadata")]
fn extract_text_enabled(bytes: &[u8], path: &Path) -> Option<String> {
    use std::io::Cursor;

    use exif::{Reader, Tag, Value};

    let exif = Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()?;

    let text = |tag: Tag| -> Option<String> {
        exif.fields()
            .find(|field| field.tag == tag)
            .and_then(field_text)
            .map(|value| sanitize_value(&value))
            .filter(|value| !value.is_empty())
    };
    let numeric = |tag: Tag| -> Option<String> {
        let field = exif.fields().find(|field| field.tag == tag)?;
        match field.value {
            Value::Short(ref values) if !values.is_empty() => Some(
                values
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Value::Long(ref values) if !values.is_empty() => Some(
                values
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Value::Rational(ref values) if !values.is_empty() => Some(
                values
                    .iter()
                    .map(|value| format!("{:.0}", value.to_f64()))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            _ => field_text(field).map(|value| sanitize_value(&value)),
        }
    };

    let mut lines = Vec::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        lines.push(format!("Image format: {}", extension.to_ascii_uppercase()));
    }

    let width = numeric(Tag::PixelXDimension).or_else(|| numeric(Tag::ImageWidth));
    let height = numeric(Tag::PixelYDimension).or_else(|| numeric(Tag::ImageLength));
    if let (Some(width), Some(height)) = (width, height) {
        lines.push(format!("Dimensions: {width} x {height}"));
    }

    if let Some(make) = text(Tag::Make) {
        match text(Tag::Model) {
            Some(model) if !model.eq_ignore_ascii_case(&make) => {
                lines.push(format!("Camera: {make} {model}"));
            }
            _ => lines.push(format!("Camera: {make}")),
        }
    } else if let Some(model) = text(Tag::Model) {
        lines.push(format!("Camera: {model}"));
    }
    if let Some(lens) = text(Tag::LensModel) {
        lines.push(format!("Lens: {lens}"));
    }
    if let Some(date) = text(Tag::DateTimeOriginal)
        .or_else(|| text(Tag::DateTimeDigitized))
        .or_else(|| text(Tag::DateTime))
    {
        lines.push(format!("Captured: {date}"));
    }
    if let Some(description) = text(Tag::ImageDescription).or_else(|| text(Tag::UserComment)) {
        lines.push(format!("Description: {description}"));
    }
    if let Some(software) = text(Tag::Software) {
        lines.push(format!("Software: {software}"));
    }

    // Only the format line means no descriptive EXIF fields were found.
    if lines.len() <= 1 {
        return None;
    }

    let mut output = String::new();
    for line in lines {
        if output.chars().count() + line.chars().count() + 1 > MAX_TOTAL_CHARS {
            break;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&line);
    }
    Some(output)
}

#[cfg(feature = "image-metadata")]
fn field_text(field: &exif::Field) -> Option<String> {
    match field.value {
        exif::Value::Ascii(ref values) => {
            let joined = values
                .iter()
                .map(|value| String::from_utf8_lossy(value).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            let joined = joined.trim_matches('\0').trim();
            (!joined.is_empty()).then(|| joined.to_string())
        }
        _ => Some(field.display_value().to_string()),
    }
}

#[cfg(feature = "image-metadata")]
fn sanitize_value(raw: &str) -> String {
    let normalized = raw
        .trim_matches('"')
        .chars()
        .map(|character| {
            if character.is_control() || character.is_whitespace() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let collapsed = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(MAX_FIELD_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "image-metadata")]
    #[test]
    fn supported_image_extensions() {
        assert!(is_supported_path(Path::new("photo.JPG")));
        assert!(is_supported_path(Path::new("scan.tiff")));
        assert!(!is_supported_path(Path::new("archive.zip")));
        assert!(!is_supported_path(Path::new("notes.txt")));
    }

    #[cfg(feature = "image-metadata")]
    #[test]
    fn extracts_safe_exif_fields_only() {
        let bytes = include_bytes!("../tests/fixtures/sample_exif.jpg");
        let text = extract_text(bytes, Path::new("photo.jpg")).expect("fixture has EXIF");

        assert!(text.contains("Image format: JPG"));
        assert!(text.contains("Dimensions: 640 x 480"));
        assert!(text.contains("Camera: GlintCam GC-7"));
        assert!(text.contains("Lens: 18-55mm Lens"), "{text}");
        assert!(text.contains("Captured: 2024:05:05 06:07:08"));
        assert!(text.contains("Description: Field photo of a red fox"));
        assert!(text.contains("Software: FixtureSoft 1.0"));

        // Privacy-sensitive tags and GPS must never leak into indexed text.
        assert!(!text.contains("Private Person"));
        assert!(!text.contains("Secret Copyright"));
        assert!(!text.contains("52"));
        assert!(!text.contains("13, 24"));
    }

    #[cfg(feature = "image-metadata")]
    #[test]
    fn corrupt_and_metadata_free_images_return_none() {
        assert!(extract_text(b"not an image", Path::new("broken.jpg")).is_none());
        // Valid tiny PNG without EXIF.
        let png = [
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE,
        ];
        assert!(extract_text(&png, Path::new("plain.png")).is_none());
    }
}
