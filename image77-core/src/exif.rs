//! File-backed metadata loading for Image77 domain consumers.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub use image77_exif::{
    Aperture, ExifAiGenData, ExifData, ExifDate, ExifPhotoData, ExposureBias, ExposureProgram,
    ExposureTime, Flash, FocalLength, MeteringMode, Orientation, Rational, SignedRational,
    WhiteBalance,
};
use image77_exif::{RangeSource, parse_ranges};

/// Random-access file source used by the partial metadata parser.
struct FileRangeSource {
    file: File,
    len: u64,
}

impl FileRangeSource {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let len = file.metadata().map_err(|error| error.to_string())?.len();
        Ok(Self { file, len })
    }
}

impl RangeSource for FileRangeSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return false;
        }
        if self.file.seek(SeekFrom::Start(offset)).is_err() {
            return false;
        }
        self.file.read_exact(buf).is_ok()
    }
}

/// Reusable metadata reader for indexing workers.
///
/// One reader keeps a single scratch buffer that is reused across all files on the same worker.
pub struct Reader {
    scratch: Vec<u8>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    /// Creates a reader with an empty reusable scratch buffer.
    pub fn new() -> Self {
        Self {
            scratch: Vec::new(),
        }
    }

    /// Reads metadata from `path` by reading only container headers and metadata ranges.
    ///
    /// Files without recognized metadata return `Ok(None)`. Only filesystem read failures are
    /// reported as errors. The returned data owns all of its strings.
    pub fn read(&mut self, path: &Path) -> Result<Option<ExifData<'static>>, String> {
        let mut source = FileRangeSource::open(path)?;
        Ok(parse_ranges(&mut source, &mut self.scratch))
    }
}

/// Reads metadata from `path` using a fresh scratch buffer.
///
/// Prefer [`Reader::read`] in background workers that process many files.
pub fn read(path: &Path) -> Result<Option<ExifData<'static>>, String> {
    Reader::new().read(path)
}
