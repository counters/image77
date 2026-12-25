//! File-backed metadata loading for Image77 domain consumers.

use std::io::Read;
use std::path::Path;

pub use image77_exif::{
    Aperture, ExifAiGenData, ExifData, ExifDate, ExifPhotoData, ExposureBias, ExposureProgram,
    ExposureTime, Flash, FocalLength, MeteringMode, Orientation, Rational, SignedRational,
    WhiteBalance,
};

/// Maximum number of leading bytes read from a file for metadata parsing.
const MAX_METADATA_BYTES: u64 = 8 * 1024 * 1024;

/// Reads metadata from the leading bytes of `path`.
///
/// Files without recognized metadata return `Ok(None)`. Only filesystem read
/// failures are reported as errors. The returned data owns all of its strings,
/// so it can outlive the file buffer and move between threads.
pub fn read(path: &Path) -> Result<Option<ExifData<'static>>, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let capacity = file
        .metadata()
        .map(|metadata| metadata.len().min(MAX_METADATA_BYTES) as usize)
        .unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.take(MAX_METADATA_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(image77_exif::parse(&bytes).map(ExifData::into_owned))
}
