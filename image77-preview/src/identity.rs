//! Stable identities for directories, files, and cached preview images.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Fixed preview bucket size in pixels.
pub const BUCKET_PX: u32 = 256;

/// Fixed alignment of blocks and the index inside a `.pack` file.
pub const ALIGNMENT: u64 = 256;

/// Preview encoding stored in a cache pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum PreviewFormat {
    /// BC7 (BPTC) 4×4 blocks.
    Bc7 = 1,
    /// Straight-alpha sRGB RGBA8 pixels.
    Rgba8 = 2,
}

impl PreviewFormat {
    /// Parses a format code from a pack header.
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Bc7),
            2 => Some(Self::Rgba8),
            _ => None,
        }
    }

    /// Returns the numeric code stored in pack headers and directory keys.
    pub const fn as_code(self) -> u32 {
        self as u32
    }

    /// Returns the exact encoded byte length of a preview level, if dimensions are valid.
    pub fn encoded_len(self, width: u32, height: u32) -> Option<usize> {
        if width == 0 || height == 0 {
            return None;
        }
        match self {
            Self::Bc7 => {
                let blocks_x = usize::try_from(width.div_ceil(4)).ok()?;
                let blocks_y = usize::try_from(height.div_ceil(4)).ok()?;
                blocks_x.checked_mul(blocks_y)?.checked_mul(16)
            }
            Self::Rgba8 => {
                let pixels = usize::try_from(width)
                    .ok()?
                    .checked_mul(usize::try_from(height).ok()?)?;
                pixels.checked_mul(4)
            }
        }
    }
}

/// File modification stamp used to validate cache hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileStamp {
    /// Modification time in nanoseconds since the Unix epoch.
    pub mtime_ns: i64,
    /// File size in bytes.
    pub size: u64,
}

/// Converts filesystem metadata into a cache stamp, returning `None` when mtime is unavailable.
pub fn file_stamp(modified: Option<SystemTime>, size: u64) -> Option<FileStamp> {
    let modified = modified?;
    let mtime_ns = match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            let nanos = i128::from(duration.as_secs())
                .saturating_mul(1_000_000_000)
                .saturating_add(i128::from(duration.subsec_nanos()));
            i64::try_from(nanos).unwrap_or(i64::MAX)
        }
        Err(error) => {
            let duration = error.duration();
            let nanos = i128::from(duration.as_secs())
                .saturating_mul(1_000_000_000)
                .saturating_add(i128::from(duration.subsec_nanos()));
            i64::try_from(-nanos).unwrap_or(i64::MIN)
        }
    };
    Some(FileStamp { mtime_ns, size })
}

/// Computes the 32-byte pack identity for a directory, format, and bucket.
///
/// The path is canonicalized when possible so equivalent directory spellings share one pack.
pub fn directory_key(directory: &Path, format: PreviewFormat, bucket_px: u32) -> [u8; 32] {
    let canonical = std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"image77-preview-dir\0");
    hasher.update(canonical.as_os_str().as_encoded_bytes());
    hasher.update(&[0]);
    hasher.update(&format.as_code().to_le_bytes());
    hasher.update(&bucket_px.to_le_bytes());
    *hasher.finalize().as_bytes()
}

/// Encodes a directory key as lowercase hexadecimal.
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// Computes the 32-byte cache key passed to Rune's image cache for a verified pack entry.
pub fn preview_key(
    directory: &Path,
    format: PreviewFormat,
    bucket_px: u32,
    name: &str,
    stamp: FileStamp,
    dimensions: [u32; 2],
    crc32: u32,
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"image77-preview-image\0");
    hasher.update(&directory_key(directory, format, bucket_px));
    hasher.update(&(name.len() as u64).to_le_bytes());
    hasher.update(name.as_bytes());
    hasher.update(&format.as_code().to_le_bytes());
    hasher.update(&stamp.mtime_ns.to_le_bytes());
    hasher.update(&stamp.size.to_le_bytes());
    hasher.update(&dimensions[0].to_le_bytes());
    hasher.update(&dimensions[1].to_le_bytes());
    hasher.update(&crc32.to_le_bytes());
    *hasher.finalize().as_bytes()
}
