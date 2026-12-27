//! Image container detection and metadata scanning.

pub(crate) mod bmff;
mod jpeg;
mod png;
mod webp;

use crate::metadata::ExifData;
use crate::parse::Collector;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const EXIF_PREFIX: &[u8] = b"Exif\0\0";

pub(crate) fn parse(bytes: &[u8]) -> Option<ExifData<'_>> {
    let mut collector = Collector::default();
    if bytes.starts_with(PNG_SIGNATURE) {
        png::scan(bytes, &mut collector);
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg::scan(bytes, &mut collector);
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp::scan(bytes, &mut collector);
    } else if bmff::is_image_bmff(bytes) {
        bmff::scan(bytes, &mut collector);
    } else if looks_like_tiff(bytes) {
        collector.add_exif(bytes);
    }
    collector.finish()
}

pub(crate) fn looks_like_tiff(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && (&bytes[0..2] == b"II" || &bytes[0..2] == b"MM")
        && ((bytes[2] == 42 && bytes[3] == 0) || (bytes[2] == 0 && bytes[3] == 42))
}

pub(super) fn strip_exif_prefix(data: &[u8]) -> &[u8] {
    data.strip_prefix(EXIF_PREFIX).unwrap_or(data)
}

/// Returns the TIFF payload of an EXIF blob, accepting the `Exif\0\0` prefix.
pub(super) fn exif_tiff(data: &[u8]) -> Option<&[u8]> {
    let data = strip_exif_prefix(data);
    looks_like_tiff(data).then_some(data)
}
