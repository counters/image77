//! Binary `.pack` format: fixed header, aligned preview blocks, and a sorted index at the end.

use std::fmt;
use std::sync::Arc;

use crate::identity::{ALIGNMENT, FileStamp, PreviewFormat, hex_encode};

/// File magic at the start of every `.pack` file.
pub const MAGIC: &[u8; 8] = b"IMG77PK\0";
/// Current pack format version.
pub const VERSION: u32 = 1;
/// Size of the fixed header in bytes.
pub const HEADER_LEN: u64 = 64;
/// Maximum accepted serialized index size when reading a pack.
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
/// Serialized bytes of one entry excluding its name.
const ENTRY_FIXED_LEN: usize = 52;

/// Returns the CRC-32 (IEEE) checksum used for index and block validation.
pub fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

/// Metadata for one preview entry stored in a pack index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryMeta {
    /// File name within the directory, without parent components.
    pub name: String,
    /// File modification stamp used to validate hits.
    pub stamp: FileStamp,
    /// Upright source image dimensions `[width, height]` before preview scaling.
    pub source_size: [u32; 2],
    /// Preview width in pixels.
    pub width: u32,
    /// Preview height in pixels.
    pub height: u32,
    /// Byte offset of the encoded preview block from the start of the pack.
    pub offset: u64,
    /// Encoded preview byte length.
    pub len: u64,
    /// CRC-32 of the encoded preview block.
    pub crc32: u32,
}

/// One entry to insert or replace in a pack.
#[derive(Clone, Debug)]
pub struct NewEntry {
    /// File name within the directory, without parent components.
    pub name: String,
    /// File modification stamp recorded for cache-hit validation.
    pub stamp: FileStamp,
    /// Upright source image dimensions `[width, height]`.
    pub source_size: [u32; 2],
    /// Preview width in pixels.
    pub width: u32,
    /// Preview height in pixels.
    pub height: u32,
    /// Encoded preview bytes in the pack's format.
    pub data: Arc<[u8]>,
}

/// Sorted index of entries stored in a `.pack` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackIndex {
    entries: Vec<EntryMeta>,
}

impl PackIndex {
    /// Returns all entries sorted by file name.
    pub fn entries(&self) -> &[EntryMeta] {
        &self.entries
    }

    /// Returns the number of entries in the index.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the index has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up an entry by exact file name.
    pub fn get(&self, name: &str) -> Option<&EntryMeta> {
        self.entries
            .binary_search_by(|entry| entry.name.as_str().cmp(name))
            .ok()
            .map(|index| &self.entries[index])
    }

    /// Looks up a cache hit requiring both the file name and matching metadata stamp.
    pub fn lookup(&self, name: &str, stamp: FileStamp) -> Option<&EntryMeta> {
        self.get(name).filter(|entry| entry.stamp == stamp)
    }
}

/// Validated index and identity of one `.pack` file.
#[derive(Clone, Debug)]
pub struct Pack {
    pub(crate) path: std::path::PathBuf,
    pub(crate) format: PreviewFormat,
    pub(crate) bucket_px: u32,
    pub(crate) index: PackIndex,
}

impl Pack {
    /// Returns the pack file path.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Returns the preview encoding stored in this pack.
    pub fn format(&self) -> PreviewFormat {
        self.format
    }

    /// Returns the preview bucket size in pixels.
    pub fn bucket_px(&self) -> u32 {
        self.bucket_px
    }

    /// Returns the validated pack index.
    pub fn index(&self) -> &PackIndex {
        &self.index
    }

    /// Returns all entries sorted by file name.
    pub fn entries(&self) -> &[EntryMeta] {
        self.index.entries()
    }

    /// Looks up a cache entry matching the name and file stamp.
    pub fn lookup(&self, name: &str, stamp: FileStamp) -> Option<&EntryMeta> {
        self.index.lookup(name, stamp)
    }
}

/// Builds a `.pack` path for the given store root, directory identity, format, and bucket.
///
/// The pack is placed in a two-level hex shard directory (`<hh>/<hhhh>/`) so a single directory
/// never holds thousands of pack files.
pub(crate) fn pack_path(
    root: &std::path::Path,
    directory: &std::path::Path,
    format: PreviewFormat,
    bucket_px: u32,
) -> std::path::PathBuf {
    let key = crate::identity::directory_key(directory, format, bucket_px);
    let hex = hex_encode(&key);
    root.join("blobs")
        .join(format!("{bucket_px}x{bucket_px}"))
        .join(&hex[0..2])
        .join(&hex[2..4])
        .join(format!("{hex}.pack"))
}

struct Header {
    format: PreviewFormat,
    bucket_px: u32,
    entry_count: u32,
    index_offset: u64,
    index_len: u64,
    index_crc32: u32,
    file_len: u64,
}

fn encode_header(header: &Header) -> [u8; HEADER_LEN as usize] {
    let mut out = [0u8; HEADER_LEN as usize];
    out[0..8].copy_from_slice(MAGIC);
    out[8..12].copy_from_slice(&VERSION.to_le_bytes());
    out[12..16].copy_from_slice(&header.format.as_code().to_le_bytes());
    out[16..20].copy_from_slice(&header.bucket_px.to_le_bytes());
    out[20..24].copy_from_slice(&header.entry_count.to_le_bytes());
    out[24..32].copy_from_slice(&header.index_offset.to_le_bytes());
    out[32..40].copy_from_slice(&header.index_len.to_le_bytes());
    out[40..44].copy_from_slice(&header.index_crc32.to_le_bytes());
    out[48..56].copy_from_slice(&header.file_len.to_le_bytes());
    let crc = crc32(&out[..56]);
    out[56..60].copy_from_slice(&crc.to_le_bytes());
    out
}

fn decode_header(bytes: &[u8; HEADER_LEN as usize]) -> Result<Header, PackError> {
    if &bytes[0..8] != MAGIC {
        return Err(PackError::new("bad pack magic"));
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    if version != VERSION {
        return Err(PackError::new("unsupported pack version"));
    }
    let header_crc = u32::from_le_bytes(bytes[56..60].try_into().unwrap());
    if crc32(&bytes[..56]) != header_crc {
        return Err(PackError::new("invalid pack header checksum"));
    }
    if bytes[44..48] != [0; 4] || bytes[60..64] != [0; 4] {
        return Err(PackError::new("nonzero reserved header bytes"));
    }
    let format = PreviewFormat::from_code(u32::from_le_bytes(bytes[12..16].try_into().unwrap()))
        .ok_or_else(|| PackError::new("unsupported pack preview format"))?;
    let header = Header {
        format,
        bucket_px: u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
        entry_count: u32::from_le_bytes(bytes[20..24].try_into().unwrap()),
        index_offset: u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
        index_len: u64::from_le_bytes(bytes[32..40].try_into().unwrap()),
        index_crc32: u32::from_le_bytes(bytes[40..44].try_into().unwrap()),
        file_len: u64::from_le_bytes(bytes[48..56].try_into().unwrap()),
    };
    Ok(header)
}

#[derive(Debug)]
pub(crate) struct PackError(&'static str);

impl PackError {
    fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

fn serialize_index(entries: &[EntryMeta]) -> Vec<u8> {
    let bytes_len: usize = entries
        .iter()
        .map(|entry| 4 + entry.name.len() + ENTRY_FIXED_LEN)
        .sum();
    let mut out = Vec::with_capacity(bytes_len);
    for entry in entries {
        out.extend_from_slice(&(entry.name.len() as u32).to_le_bytes());
        out.extend_from_slice(entry.name.as_bytes());
        out.extend_from_slice(&entry.stamp.mtime_ns.to_le_bytes());
        out.extend_from_slice(&entry.stamp.size.to_le_bytes());
        out.extend_from_slice(&entry.source_size[0].to_le_bytes());
        out.extend_from_slice(&entry.source_size[1].to_le_bytes());
        out.extend_from_slice(&entry.width.to_le_bytes());
        out.extend_from_slice(&entry.height.to_le_bytes());
        out.extend_from_slice(&entry.offset.to_le_bytes());
        out.extend_from_slice(&entry.len.to_le_bytes());
        out.extend_from_slice(&entry.crc32.to_le_bytes());
    }
    out
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], PackError> {
        let end = self
            .pos
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| PackError::new("truncated pack index"))?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, PackError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, PackError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64, PackError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

fn parse_index(
    bytes: &[u8],
    format: PreviewFormat,
    expected_count: u32,
    data_end: u64,
) -> Result<Vec<EntryMeta>, PackError> {
    let mut cursor = Cursor::new(bytes);
    let mut entries = Vec::new();
    let max_entries = (bytes.len() / ENTRY_FIXED_LEN + 1).min(u32::MAX as usize);
    if !usize::try_from(expected_count).is_ok_and(|count| count <= max_entries) {
        return Err(PackError::new("invalid pack entry count"));
    }
    for index in 0..expected_count {
        let name_len = cursor.u32()? as usize;
        if name_len == 0 {
            return Err(PackError::new("empty entry name"));
        }
        let name_bytes = cursor.take(name_len)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| PackError::new("non-UTF-8 entry name"))?
            .to_owned();
        let mtime_ns = cursor.i64()?;
        let size = cursor.u64()?;
        let source_width = cursor.u32()?;
        let source_height = cursor.u32()?;
        let width = cursor.u32()?;
        let height = cursor.u32()?;
        let offset = cursor.u64()?;
        let len = cursor.u64()?;
        let crc = cursor.u32()?;
        if index > 0
            && entries
                .last()
                .is_some_and(|prev: &EntryMeta| prev.name >= name)
        {
            return Err(PackError::new("pack index is not strictly sorted by name"));
        }
        if offset < ALIGNMENT || !offset.is_multiple_of(ALIGNMENT) {
            return Err(PackError::new("unaligned preview block offset"));
        }
        let end = offset
            .checked_add(len)
            .ok_or_else(|| PackError::new("preview block range overflow"))?;
        if end > data_end {
            return Err(PackError::new("preview block exceeds pack data region"));
        }
        let expected_len = format
            .encoded_len(width, height)
            .ok_or_else(|| PackError::new("invalid preview dimensions"))?;
        if len != expected_len as u64 {
            return Err(PackError::new(
                "preview block length does not match dimensions",
            ));
        }
        entries.push(EntryMeta {
            name,
            stamp: FileStamp { mtime_ns, size },
            source_size: [source_width, source_height],
            width,
            height,
            offset,
            len,
            crc32: crc,
        });
    }
    if cursor.pos != bytes.len() {
        return Err(PackError::new("trailing bytes in pack index"));
    }
    Ok(entries)
}

fn invalid_or_none(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::UnexpectedEof
}

fn read_header_and_index(
    file: &mut std::fs::File,
    file_len: u64,
) -> Result<Option<(Header, Vec<EntryMeta>)>, std::io::Error> {
    use std::io::{Read, Seek, SeekFrom};

    if file_len < HEADER_LEN {
        return Ok(None);
    }
    let mut header_bytes = [0u8; HEADER_LEN as usize];
    if let Err(error) = file.read_exact(&mut header_bytes) {
        if invalid_or_none(&error) {
            return Ok(None);
        }
        return Err(error);
    }
    let Ok(header) = decode_header(&header_bytes) else {
        return Ok(None);
    };
    if header.file_len != file_len
        || header.index_offset < HEADER_LEN
        || !header.index_offset.is_multiple_of(ALIGNMENT)
        || header.index_len > MAX_INDEX_BYTES
        || header
            .index_offset
            .checked_add(header.index_len)
            .is_none_or(|end| end != file_len)
    {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(header.index_offset))?;
    let index_len = usize::try_from(header.index_len).map_err(std::io::Error::other)?;
    let mut index_bytes = vec![0u8; index_len];
    if let Err(error) = file.read_exact(&mut index_bytes) {
        if invalid_or_none(&error) {
            return Ok(None);
        }
        return Err(error);
    }
    if crc32(&index_bytes) != header.index_crc32 {
        return Ok(None);
    }
    let Ok(entries) = parse_index(
        &index_bytes,
        header.format,
        header.entry_count,
        header.index_offset,
    ) else {
        return Ok(None);
    };
    Ok(Some((header, entries)))
}

pub(crate) fn read_pack(
    path: &std::path::Path,
    expected_format: PreviewFormat,
    expected_bucket_px: u32,
) -> Result<Option<Pack>, std::io::Error> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let file_len = file.metadata()?.len();
    let Some((header, entries)) = read_header_and_index(&mut file, file_len)? else {
        return Ok(None);
    };
    if header.format != expected_format || header.bucket_px != expected_bucket_px {
        return Ok(None);
    }
    Ok(Some(Pack {
        path: path.to_path_buf(),
        format: header.format,
        bucket_px: header.bucket_px,
        index: PackIndex { entries },
    }))
}

fn write_padding(file: &mut std::fs::File, position: u64) -> Result<u64, std::io::Error> {
    use std::io::Write;

    let aligned = position
        .checked_add(ALIGNMENT - 1)
        .map(|value| value / ALIGNMENT * ALIGNMENT)
        .ok_or_else(|| std::io::Error::other("pack offset overflow"))?;
    let padding = aligned.saturating_sub(position);
    if padding > 0 {
        const ZEROS: [u8; 256] = [0; 256];
        let mut remaining = padding;
        while remaining > 0 {
            let chunk = usize::try_from(remaining.min(ZEROS.len() as u64)).unwrap_or(ZEROS.len());
            file.write_all(&ZEROS[..chunk])?;
            remaining -= chunk as u64;
        }
    }
    Ok(aligned)
}

pub(crate) enum PendingSource {
    Existing { offset: u64, len: u64 },
    New(Arc<[u8]>),
}

pub(crate) struct PendingEntry {
    pub(crate) stamp: FileStamp,
    pub(crate) source_size: [u32; 2],
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) crc32: u32,
    pub(crate) source: PendingSource,
}

/// Writes a complete pack atomically via a temporary file in the same directory.
pub(crate) fn write_pack(
    path: &std::path::Path,
    format: PreviewFormat,
    bucket_px: u32,
    entries: &std::collections::BTreeMap<String, PendingEntry>,
    old_path: Option<&std::path::Path>,
    temp_path: &std::path::Path,
) -> Result<Pack, std::io::Error> {
    use std::io::{Read, Seek, SeekFrom, Write};

    prepare_temp_file(temp_path)?;
    let result = (|| -> Result<Pack, std::io::Error> {
        let mut file = std::fs::OpenOptions::new().write(true).open(temp_path)?;
        file.write_all(&[0u8; HEADER_LEN as usize])?;
        write_padding(&mut file, HEADER_LEN)?;
        let mut old_file = match old_path {
            Some(path)
                if entries
                    .values()
                    .any(|entry| matches!(entry.source, PendingSource::Existing { .. })) =>
            {
                Some(std::fs::File::open(path)?)
            }
            _ => None,
        };
        let mut meta_entries = Vec::with_capacity(entries.len());
        let mut position = ALIGNMENT;
        let entry_count = u32::try_from(entries.len())
            .map_err(|_| std::io::Error::other("too many pack entries"))?;
        for (name, entry) in entries {
            position = write_padding(&mut file, position)?;
            let offset = position;
            let len = match &entry.source {
                PendingSource::New(data) => {
                    file.write_all(data)?;
                    data.len() as u64
                }
                PendingSource::Existing { offset, len } => {
                    let source = old_file
                        .as_mut()
                        .ok_or_else(|| std::io::Error::other("missing old pack file"))?;
                    source.seek(SeekFrom::Start(*offset))?;
                    let mut remaining = *len;
                    let mut buffer = [0u8; 64 * 1024];
                    while remaining > 0 {
                        let chunk = usize::try_from(remaining.min(buffer.len() as u64))
                            .unwrap_or(buffer.len());
                        source.read_exact(&mut buffer[..chunk])?;
                        file.write_all(&buffer[..chunk])?;
                        remaining -= chunk as u64;
                    }
                    *len
                }
            };
            position = offset
                .checked_add(len)
                .ok_or_else(|| std::io::Error::other("pack offset overflow"))?;
            meta_entries.push(EntryMeta {
                name: name.clone(),
                stamp: entry.stamp,
                source_size: entry.source_size,
                width: entry.width,
                height: entry.height,
                offset,
                len,
                crc32: entry.crc32,
            });
        }
        let index_offset = write_padding(&mut file, position)?;
        let index_bytes = serialize_index(&meta_entries);
        file.write_all(&index_bytes)?;
        let file_len = index_offset
            .checked_add(index_bytes.len() as u64)
            .ok_or_else(|| std::io::Error::other("pack length overflow"))?;
        let header = Header {
            format,
            bucket_px,
            entry_count,
            index_offset,
            index_len: index_bytes.len() as u64,
            index_crc32: crc32(&index_bytes),
            file_len,
        };
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&encode_header(&header))?;
        file.flush()?;
        drop(old_file);
        drop(file);
        std::fs::rename(temp_path, path)?;
        Ok(Pack {
            path: path.to_path_buf(),
            format,
            bucket_px,
            index: PackIndex {
                entries: meta_entries,
            },
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp_path);
    }
    result
}

fn prepare_temp_file(path: &std::path::Path) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

/// Validates that an entry's encoded bytes match its preview dimensions and format.
pub(crate) fn validate_entry(
    format: PreviewFormat,
    width: u32,
    height: u32,
    data_len: usize,
) -> Result<(), &'static str> {
    let expected = format
        .encoded_len(width, height)
        .ok_or("invalid preview dimensions")?;
    if data_len != expected {
        return Err("preview data length does not match dimensions");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_round_trips_and_requires_matching_stamp() {
        let stamp = FileStamp {
            mtime_ns: 123,
            size: 456,
        };
        let entries = vec![
            EntryMeta {
                name: "a.png".into(),
                stamp,
                source_size: [100, 50],
                width: 4,
                height: 4,
                offset: 256,
                len: 16,
                crc32: 7,
            },
            EntryMeta {
                name: "b.png".into(),
                stamp,
                source_size: [10, 20],
                width: 4,
                height: 4,
                offset: 512,
                len: 16,
                crc32: 9,
            },
        ];
        let bytes = serialize_index(&entries);
        let parsed = parse_index(&bytes, PreviewFormat::Bc7, 2, 4096).unwrap();
        assert_eq!(parsed, entries);
        let index = PackIndex { entries: parsed };
        assert!(index.lookup("a.png", stamp).is_some());
        assert!(
            index
                .lookup(
                    "a.png",
                    FileStamp {
                        mtime_ns: 1,
                        ..stamp
                    }
                )
                .is_none()
        );
        assert!(index.lookup("c.png", stamp).is_none());
    }

    #[test]
    fn rejects_unsorted_or_malformed_indexes() {
        let stamp = FileStamp {
            mtime_ns: 1,
            size: 1,
        };
        let entries = vec![
            EntryMeta {
                name: "b.png".into(),
                stamp,
                source_size: [4, 4],
                width: 4,
                height: 4,
                offset: 256,
                len: 16,
                crc32: 0,
            },
            EntryMeta {
                name: "a.png".into(),
                stamp,
                source_size: [4, 4],
                width: 4,
                height: 4,
                offset: 512,
                len: 16,
                crc32: 0,
            },
        ];
        let bytes = serialize_index(&entries);
        assert!(parse_index(&bytes, PreviewFormat::Bc7, 2, 4096).is_err());
        assert!(parse_index(&bytes[..bytes.len() - 1], PreviewFormat::Bc7, 2, 4096).is_err());
    }
}
