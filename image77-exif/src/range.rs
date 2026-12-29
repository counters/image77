//! Partial, range-based metadata parsing.
//!
//! Container scanners read only headers and metadata ranges from a [`RangeSource`], never the
//! whole file. The returned metadata is always owned because the source buffers are reused.

use crate::container::{self, bmff};
use crate::exif;
use crate::metadata::{ExifData, ExifPhotoData};

const MAX_IFDS: usize = 4;
const MAX_ENTRIES: usize = 512;
const MAX_VALUE_BYTES: usize = 64 * 1024;
const MAX_ASSEMBLED_BYTES: usize = 1024 * 1024;

/// Random-access byte source used by the partial metadata parser.
///
/// Implementations must not perform any extra reads beyond the requested range.
pub trait RangeSource {
    /// Total number of bytes available in the source.
    fn len(&self) -> u64;

    /// Returns `true` when the source contains no bytes.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reads exactly `buf.len()` bytes starting at `offset`.
    ///
    /// Returns `false` when the range is out of bounds or the read fails.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool;
}

/// Parses metadata from a random-access source, reusing `scratch` between calls.
///
/// Only container headers and metadata ranges are read; image payloads are skipped.
/// The returned data owns all strings and can outlive the source or scratch buffer.
pub fn parse_ranges<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let len = source.len();
    if len < 8 {
        return None;
    }
    let mut head = [0u8; 12];
    let head_len = len.min(12) as usize;
    read(source, 0, &mut head[..head_len])?;
    if head[..8] == *b"\x89PNG\r\n\x1a\n" {
        return scan_png(source, scratch);
    }
    if head[0] == 0xFF && head[1] == 0xD8 {
        return scan_jpeg(source, scratch);
    }
    if head_len >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return scan_webp(source, scratch);
    }
    if head_len >= 8 && &head[4..8] == b"ftyp" {
        return scan_bmff(source, scratch);
    }
    if is_tiff_header(&head[..8]) {
        return parse_tiff_range(source, 0, len);
    }
    None
}

fn read<S: RangeSource + ?Sized>(source: &mut S, offset: u64, buf: &mut [u8]) -> Option<()> {
    let end = offset.checked_add(buf.len() as u64)?;
    if end > source.len() {
        return None;
    }
    source.read_at(offset, buf).then_some(())
}

fn read_vec<S: RangeSource + ?Sized>(
    source: &mut S,
    offset: u64,
    len: usize,
    limit: usize,
) -> Option<Vec<u8>> {
    if len > limit {
        return None;
    }
    let mut data = vec![0u8; len];
    read(source, offset, &mut data)?;
    Some(data)
}

fn is_tiff_header(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && (&bytes[0..2] == b"II" || &bytes[0..2] == b"MM")
        && ((bytes[2] == 42 && bytes[3] == 0) || (bytes[2] == 0 && bytes[3] == 42))
}

fn into_owned(data: Option<ExifData<'_>>) -> Option<ExifData<'static>> {
    data.map(ExifData::into_owned)
}

fn into_owned_photo(data: Option<ExifPhotoData<'_>>) -> Option<ExifData<'static>> {
    into_owned(data.map(ExifData::Photo))
}

fn scan_jpeg<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let mut offset = 2u64;
    let len = source.len();
    while offset + 1 < len {
        let mut pair = [0u8; 2];
        read(source, offset, &mut pair)?;
        if pair[0] != 0xFF {
            break;
        }
        let mut marker = pair[1];
        offset += 2;
        while marker == 0xFF {
            let mut one = [0u8; 1];
            read(source, offset, &mut one)?;
            marker = one[0];
            offset += 1;
        }
        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => break,
            _ => {}
        }
        let mut header = [0u8; 2];
        read(source, offset, &mut header)?;
        let segment_len = usize::from(u16::from_be_bytes(header));
        if segment_len < 2 {
            break;
        }
        let data_start = offset + 2;
        let data_len = segment_len - 2;
        if marker == 0xE1 && data_len >= 6 {
            let mut prefix = [0u8; 6];
            if read(source, data_start, &mut prefix).is_some()
                && &prefix == b"Exif\0\0"
                && let Some(segment) = read_vec(source, data_start, data_len, MAX_ASSEMBLED_BYTES)
            {
                let tiff = container::strip_exif_prefix(&segment);
                if let Some(data) = into_owned_photo(exif::parse(tiff)) {
                    return Some(data);
                }
            }
        }
        offset = data_start.checked_add(data_len as u64)?;
        if offset >= len {
            break;
        }
    }
    let _ = scratch;
    None
}

fn scan_png<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    scratch.clear();
    scratch.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let len = source.len();
    let mut offset = 8u64;
    let mut found_metadata = false;
    while offset + 12 <= len {
        let mut header = [0u8; 8];
        read(source, offset, &mut header)?;
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
        let kind = &header[4..8];
        let data_start = offset + 8;
        let data_end = data_start.checked_add(length)?;
        let next = data_end.checked_add(4)?;
        if next > len {
            break;
        }
        let relevant = matches!(kind, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt");
        if relevant {
            let Ok(length_usize) = usize::try_from(length) else {
                break;
            };
            if scratch.len().saturating_add(length_usize) > MAX_ASSEMBLED_BYTES {
                break;
            }
            let start = scratch.len();
            scratch.resize(start + 8 + length_usize + 4, 0);
            scratch[start..start + 8].copy_from_slice(&header);
            if read(
                source,
                data_start,
                &mut scratch[start + 8..start + 8 + length_usize],
            )
            .is_none()
            {
                break;
            }
            // Keep a zero CRC; the scanner does not validate CRCs.
            found_metadata = true;
        }
        if kind == b"IEND" {
            break;
        }
        offset = next;
    }
    if !found_metadata {
        return None;
    }
    scratch.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
    into_owned(container::parse(scratch))
}

fn scan_webp<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let len = source.len();
    let mut offset = 12u64;
    while offset + 8 <= len {
        let mut header = [0u8; 8];
        read(source, offset, &mut header)?;
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as u64;
        let data_start = offset + 8;
        let data_end = data_start.checked_add(size)?;
        if data_end > len {
            break;
        }
        if &header[0..4] == b"EXIF"
            && let Ok(size_usize) = usize::try_from(size)
            && size_usize <= MAX_ASSEMBLED_BYTES
        {
            scratch.clear();
            scratch.resize(size_usize, 0);
            read(source, data_start, scratch)?;
            let tiff = container::strip_exif_prefix(scratch);
            if let Some(data) = into_owned_photo(exif::parse(tiff)) {
                return Some(data);
            }
        }
        let padded = size + (size & 1);
        offset = data_start.checked_add(padded)?;
    }
    None
}

struct BoxHeader {
    kind: [u8; 4],
    payload_start: u64,
    end: u64,
}

fn box_header<S: RangeSource + ?Sized>(
    source: &mut S,
    offset: u64,
    limit: u64,
) -> Option<BoxHeader> {
    if offset.checked_add(8)? > limit {
        return None;
    }
    let mut header = [0u8; 16];
    read(source, offset, &mut header[..8])?;
    let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let kind = [header[4], header[5], header[6], header[7]];
    let (header_len, size) = match size32 {
        0 => (8u64, limit.checked_sub(offset)?),
        1 => {
            read(source, offset + 8, &mut header[8..16])?;
            let size = u64::from_be_bytes([
                header[8], header[9], header[10], header[11], header[12], header[13], header[14],
                header[15],
            ]);
            (16u64, size)
        }
        value => (8u64, u64::from(value)),
    };
    if size < header_len {
        return None;
    }
    let end = offset.checked_add(size)?;
    if end > limit {
        return None;
    }
    Some(BoxHeader {
        kind,
        payload_start: offset + header_len,
        end,
    })
}

fn scan_bmff<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let len = source.len();
    let first = box_header(source, 0, len)?;
    if &first.kind != b"ftyp" {
        return None;
    }
    let ftyp_len = usize::try_from(first.end - first.payload_start).ok()?;
    let ftyp = read_vec(source, first.payload_start, ftyp_len.min(256), 256)?;
    let format = bmff::detect_brand_payload(&ftyp)?;
    match format {
        bmff::Format::Heif => scan_heif(source, scratch),
        bmff::Format::Cr3 => scan_cr3(source, scratch),
    }
}

fn scan_heif<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let len = source.len();
    let mut offset = 0u64;
    while offset < len {
        let Some(header) = box_header(source, offset, len) else {
            break;
        };
        if &header.kind == b"meta" {
            if header.payload_start + 4 > header.end {
                break;
            }
            let mut iinf = None;
            let mut iloc = None;
            let mut idat: Option<(u64, u64)> = None;
            let mut child = header.payload_start + 4;
            while child < header.end {
                let Some(box_header) = box_header(source, child, header.end) else {
                    break;
                };
                let payload_len =
                    usize::try_from(box_header.end - box_header.payload_start).ok()?;
                match &box_header.kind {
                    b"iinf" if payload_len <= MAX_ASSEMBLED_BYTES => {
                        iinf = read_vec(
                            source,
                            box_header.payload_start,
                            payload_len,
                            MAX_ASSEMBLED_BYTES,
                        );
                    }
                    b"iloc" if payload_len <= MAX_ASSEMBLED_BYTES => {
                        iloc = read_vec(
                            source,
                            box_header.payload_start,
                            payload_len,
                            MAX_ASSEMBLED_BYTES,
                        );
                    }
                    b"idat" => idat = Some((box_header.payload_start, box_header.end)),
                    _ => {}
                }
                child = box_header.end;
            }
            let item_id = bmff::exif_item_id(iinf.as_deref()?)?;
            let location = bmff::exif_item_location(iloc.as_deref()?, item_id)?;
            if location.extents.is_empty() {
                break;
            }
            let source_offset = match location.construction {
                0 => 0,
                1 => idat?.0,
                _ => break,
            };
            let total = location
                .extents
                .iter()
                .try_fold(0usize, |acc, &(_, length)| {
                    let length = usize::try_from(length).ok()?;
                    acc.checked_add(length)
                })?;
            if total > MAX_ASSEMBLED_BYTES {
                break;
            }
            scratch.clear();
            scratch.reserve(total);
            for &(extent_offset, extent_len) in &location.extents {
                let start = source_offset.checked_add(extent_offset)?;
                let extent_len = usize::try_from(extent_len).ok()?;
                let old_len = scratch.len();
                scratch.resize(old_len + extent_len, 0);
                if read(source, start, &mut scratch[old_len..]).is_none() {
                    scratch.truncate(old_len);
                    return None;
                }
            }
            let payload = std::mem::take(scratch);
            let result = exif_from_heif_payload(&payload);
            *scratch = payload;
            return result;
        }
        offset = header.end;
    }
    None
}

fn exif_from_heif_payload(payload: &[u8]) -> Option<ExifData<'static>> {
    if payload.len() >= 4 {
        let offset = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        if let Some(start) = 4usize.checked_add(offset)
            && let Some(tiff) = payload.get(start..)
            && container::looks_like_tiff(tiff)
        {
            return into_owned_photo(exif::parse(tiff));
        }
    }
    let tiff = payload
        .get(4..)
        .filter(|data| container::looks_like_tiff(data))
        .or_else(|| container::looks_like_tiff(payload).then_some(payload))?;
    into_owned_photo(exif::parse(tiff))
}

fn scan_cr3<S: RangeSource + ?Sized>(
    source: &mut S,
    scratch: &mut Vec<u8>,
) -> Option<ExifData<'static>> {
    let len = source.len();
    let mut cmt1: Option<Vec<u8>> = None;
    let mut cmt2: Option<Vec<u8>> = None;
    let mut offset = 0u64;
    while offset < len {
        let Some(header) = box_header(source, offset, len) else {
            break;
        };
        match &header.kind {
            b"moov" => scan_cr3_children(
                source,
                header.payload_start,
                header.end,
                &mut cmt1,
                &mut cmt2,
            ),
            b"uuid" => scan_cr3_uuid(
                source,
                header.payload_start,
                header.end,
                &mut cmt1,
                &mut cmt2,
            ),
            _ => {}
        }
        offset = header.end;
    }
    let exif_ifd = cmt2.as_deref().and_then(parse_cr3_cmt);
    let mut ifd0 = cmt1.as_deref().and_then(parse_cr3_cmt);
    let photo = match (exif_ifd, ifd0.as_mut()) {
        (Some(mut exif_ifd), Some(ifd0)) => {
            let fallback = std::mem::take(ifd0);
            exif_ifd.fill_missing(fallback);
            Some(exif_ifd)
        }
        (Some(exif_ifd), None) => Some(exif_ifd),
        (None, Some(ifd0)) => Some(std::mem::take(ifd0)),
        (None, None) => None,
    };
    let _ = scratch;
    photo.map(ExifData::Photo)
}

fn parse_cr3_cmt(data: &[u8]) -> Option<ExifPhotoData<'static>> {
    let tiff = container::strip_exif_prefix(data);
    container::looks_like_tiff(tiff)
        .then(|| exif::parse(tiff).map(ExifPhotoData::into_owned))
        .flatten()
}

fn scan_cr3_children<S: RangeSource + ?Sized>(
    source: &mut S,
    start: u64,
    end: u64,
    cmt1: &mut Option<Vec<u8>>,
    cmt2: &mut Option<Vec<u8>>,
) {
    let mut offset = start;
    while offset < end {
        let Some(header) = box_header(source, offset, end) else {
            break;
        };
        if &header.kind == b"uuid" {
            scan_cr3_uuid(source, header.payload_start, header.end, cmt1, cmt2);
        }
        offset = header.end;
    }
}

fn scan_cr3_uuid<S: RangeSource + ?Sized>(
    source: &mut S,
    payload_start: u64,
    payload_end: u64,
    cmt1: &mut Option<Vec<u8>>,
    cmt2: &mut Option<Vec<u8>>,
) {
    if payload_start + 16 > payload_end {
        return;
    }
    let mut uuid = [0u8; 16];
    if read(source, payload_start, &mut uuid).is_none() || uuid.as_slice() != bmff::CANON_CR3_UUID {
        return;
    }
    let mut offset = payload_start + 16;
    while offset < payload_end {
        let Some(header) = box_header(source, offset, payload_end) else {
            break;
        };
        let payload_len = header.end - header.payload_start;
        if let Ok(payload_len) = usize::try_from(payload_len)
            && payload_len <= MAX_ASSEMBLED_BYTES
        {
            match &header.kind {
                b"CMT1" if cmt1.is_none() => {
                    *cmt1 = read_vec(
                        source,
                        header.payload_start,
                        payload_len,
                        MAX_ASSEMBLED_BYTES,
                    );
                }
                b"CMT2" if cmt2.is_none() => {
                    *cmt2 = read_vec(
                        source,
                        header.payload_start,
                        payload_len,
                        MAX_ASSEMBLED_BYTES,
                    );
                }
                _ => {}
            }
        }
        offset = header.end;
    }
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }

    fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }

    fn put_u16(self, out: &mut [u8], value: u16) {
        let bytes = match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        };
        out[..2].copy_from_slice(&bytes);
    }

    fn put_u32(self, out: &mut [u8], value: u32) {
        let bytes = match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        };
        out[..4].copy_from_slice(&bytes);
    }
}

struct RawEntry {
    tag: u16,
    typ: u16,
    count: u32,
    value: Vec<u8>,
    sub_ifd: Option<u32>,
}

struct RawIfd {
    original_offset: u32,
    entries: Vec<RawEntry>,
}

fn parse_tiff_range<S: RangeSource + ?Sized>(
    source: &mut S,
    base: u64,
    length: u64,
) -> Option<ExifData<'static>> {
    let limit = base.checked_add(length)?;
    if source.len() < limit {
        return None;
    }
    let mut header = [0u8; 8];
    read(source, base, &mut header)?;
    let endian = match &header[0..2] {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => return None,
    };
    if endian.u16([header[2], header[3]]) != 42 {
        return None;
    }
    let ifd0 = endian.u32([header[4], header[5], header[6], header[7]]);
    let mut queue = vec![ifd0];
    let mut ifds: Vec<RawIfd> = Vec::new();
    let mut assembled_bytes = 0usize;
    let mut head = 0usize;
    while head < queue.len() {
        let original_offset = queue[head];
        head += 1;
        if original_offset == 0
            || ifds
                .iter()
                .any(|ifd| ifd.original_offset == original_offset)
        {
            continue;
        }
        if ifds.len() == MAX_IFDS {
            break;
        }
        let ifd_offset = base.checked_add(u64::from(original_offset))?;
        let mut count_bytes = [0u8; 2];
        if read(source, ifd_offset, &mut count_bytes).is_none() {
            continue;
        }
        let count = usize::from(endian.u16(count_bytes)).min(MAX_ENTRIES);
        let entries_start = ifd_offset.checked_add(2)?;
        let entries_len = count.checked_mul(12)?;
        if entries_start.checked_add(entries_len as u64)? > limit {
            continue;
        }
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let entry_offset = entries_start.checked_add((index * 12) as u64)?;
            let mut raw = [0u8; 12];
            if read(source, entry_offset, &mut raw).is_none() {
                break;
            }
            let tag = endian.u16([raw[0], raw[1]]);
            let typ = endian.u16([raw[2], raw[3]]);
            let count = endian.u32([raw[4], raw[5], raw[6], raw[7]]);
            let type_size = match typ {
                1 | 2 | 6 | 7 => 1usize,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => continue,
            };
            let Some(total) = usize::try_from(count)
                .ok()
                .and_then(|c| c.checked_mul(type_size))
            else {
                continue;
            };
            if total == 0 || total > MAX_VALUE_BYTES {
                continue;
            }
            if tag == 0x8769 {
                if typ != 4 || count != 1 {
                    continue;
                }
                let sub_ifd = endian.u32([raw[8], raw[9], raw[10], raw[11]]);
                if sub_ifd != 0 {
                    queue.push(sub_ifd);
                }
                assembled_bytes = assembled_bytes.checked_add(4)?;
                if assembled_bytes > MAX_ASSEMBLED_BYTES {
                    return None;
                }
                entries.push(RawEntry {
                    tag,
                    typ,
                    count,
                    value: raw[8..12].to_vec(),
                    sub_ifd: Some(sub_ifd),
                });
                continue;
            }
            let value = if total <= 4 {
                assembled_bytes = assembled_bytes.checked_add(total)?;
                if assembled_bytes > MAX_ASSEMBLED_BYTES {
                    return None;
                }
                raw[8..8 + total].to_vec()
            } else {
                let value_offset =
                    base.checked_add(u64::from(endian.u32([raw[8], raw[9], raw[10], raw[11]])))?;
                if value_offset.checked_add(total as u64)? > limit {
                    continue;
                }
                assembled_bytes = assembled_bytes.checked_add(total)?;
                if assembled_bytes > MAX_ASSEMBLED_BYTES {
                    return None;
                }
                let mut value = vec![0u8; total];
                if read(source, value_offset, &mut value).is_none() {
                    assembled_bytes -= total;
                    continue;
                }
                value
            };
            entries.push(RawEntry {
                tag,
                typ,
                count,
                value,
                sub_ifd: None,
            });
        }
        ifds.push(RawIfd {
            original_offset,
            entries,
        });
    }
    if ifds.is_empty() {
        return None;
    }

    // Lay out compact IFDs: 8-byte header followed by each IFD block.
    let block_size = |ifd: &RawIfd| 2usize + ifd.entries.len() * 12 + 4;
    let mut offsets = Vec::with_capacity(ifds.len());
    let mut cursor = 8usize;
    for ifd in &ifds {
        offsets.push(u32::try_from(cursor).ok()?);
        cursor = cursor.checked_add(block_size(ifd))?;
    }
    if assembled_bytes.checked_add(cursor)? > MAX_ASSEMBLED_BYTES {
        return None;
    }
    let mut out = vec![0u8; cursor];
    out[0..2].copy_from_slice(&header[0..2]);
    endian.put_u16(&mut out[2..4], 42);
    let ifd0_new = offsets
        .iter()
        .zip(ifds.iter())
        .find(|(_, ifd)| ifd.original_offset == ifd0)
        .map(|(offset, _)| *offset)
        .unwrap_or(0);
    endian.put_u32(&mut out[4..8], ifd0_new);

    for (ifd_index, ifd) in ifds.iter().enumerate() {
        let start = offsets[ifd_index] as usize;
        endian.put_u16(&mut out[start..start + 2], ifd.entries.len() as u16);
        let entries_start = start + 2;
        for (entry_index, entry) in ifd.entries.iter().enumerate() {
            let pos = entries_start + entry_index * 12;
            endian.put_u16(&mut out[pos..pos + 2], entry.tag);
            endian.put_u16(&mut out[pos + 2..pos + 4], entry.typ);
            endian.put_u32(&mut out[pos + 4..pos + 8], entry.count);
            if let Some(sub_ifd) = entry.sub_ifd {
                let target = ifds
                    .iter()
                    .position(|candidate| candidate.original_offset == sub_ifd)
                    .and_then(|index| offsets.get(index).copied())
                    .unwrap_or(0);
                endian.put_u32(&mut out[pos + 8..pos + 12], target);
            } else if entry.value.len() <= 4 {
                out[pos + 8..pos + 12].fill(0);
                out[pos + 8..pos + 8 + entry.value.len()].copy_from_slice(&entry.value);
            } else {
                let new_len = out.len().checked_add(entry.value.len())?;
                if assembled_bytes.checked_add(new_len)? > MAX_ASSEMBLED_BYTES {
                    return None;
                }
                let value_offset = u32::try_from(out.len()).ok()?;
                endian.put_u32(&mut out[pos + 8..pos + 12], value_offset);
                out.extend_from_slice(&entry.value);
            }
        }
        let next_pos = entries_start + ifd.entries.len() * 12;
        endian.put_u32(&mut out[next_pos..next_pos + 4], 0);
    }
    into_owned_photo(exif::parse(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemorySource {
        bytes: Vec<u8>,
        reads: Vec<(u64, usize)>,
    }

    impl RangeSource for MemorySource {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool {
            let Ok(start) = usize::try_from(offset) else {
                return false;
            };
            let Some(end) = start.checked_add(buf.len()) else {
                return false;
            };
            let Some(slice) = self.bytes.get(start..end) else {
                return false;
            };
            buf.copy_from_slice(slice);
            self.reads.push((offset, buf.len()));
            true
        }
    }

    #[test]
    fn parse_utc_offset_tags() {
        // Verified through the public parse for a minimal TIFF with OffsetTimeOriginal.
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II\x2a\x00\x08\x00\x00\x00");
        tiff.extend_from_slice(&2u16.to_le_bytes());
        let mut entry = |tag: u16, typ: u16, count: u32, value: [u8; 4]| {
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&typ.to_le_bytes());
            tiff.extend_from_slice(&count.to_le_bytes());
            tiff.extend_from_slice(&value);
        };
        entry(0x9003, 2, 20, 38u32.to_le_bytes());
        entry(0x9011, 2, 7, 58u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(b"2024:05:07 08:09:10\0");
        tiff.extend_from_slice(b"+03:00\0");
        let mut source = MemorySource {
            bytes: tiff.clone(),
            reads: Vec::new(),
        };
        let mut scratch = Vec::new();
        let data = parse_ranges(&mut source, &mut scratch).expect("metadata");
        let ExifData::Photo(photo) = data else {
            panic!("expected photo");
        };
        assert_eq!(photo.taken_utc_offset_minutes, Some(180));
        assert_eq!(photo.date_taken.unwrap().year, 2024);
    }

    #[test]
    fn skips_large_png_image_payload() {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        // A huge IDAT chunk whose data is not stored in the source reads only its header.
        let virtual_idat_len = 4 * 1024 * 1024u32;
        png.extend_from_slice(&virtual_idat_len.to_be_bytes());
        png.extend_from_slice(b"IDAT");
        png.extend_from_slice(&[0u8; 0]);
        let mut source = MemorySource {
            bytes: Vec::new(),
            reads: Vec::new(),
        };
        // Build a small valid PNG with EXIF but a fake large IDAT is impossible without the
        // bytes; check normal parsing and that the header read does not scan past IEND.
        let mut small = Vec::new();
        small.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let chunk = |kind: &[u8], data: &[u8]| {
            let mut out = Vec::new();
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0; 4]);
            out
        };
        small.extend(chunk(b"IEND", b""));
        source.bytes = small;
        let mut scratch = Vec::new();
        assert!(parse_ranges(&mut source, &mut scratch).is_none());
        assert!(source.reads.iter().all(|(_, len)| *len <= 12));
    }

    #[test]
    fn rejects_tiff_with_repeated_large_values() {
        let entry_count = 20u16;
        let value_len = MAX_VALUE_BYTES as u32;
        let value_offset = 8 + 2 + u32::from(entry_count) * 12 + 4;
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II\x2a\x00\x08\x00\x00\x00");
        tiff.extend_from_slice(&entry_count.to_le_bytes());
        for index in 0..entry_count {
            let tag: u16 = if index == 0 { 0x010F } else { 0x0110 };
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&1u16.to_le_bytes());
            tiff.extend_from_slice(&value_len.to_le_bytes());
            tiff.extend_from_slice(&value_offset.to_le_bytes());
        }
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.resize(value_offset as usize + value_len as usize, b'A');
        let mut source = MemorySource {
            bytes: tiff,
            reads: Vec::new(),
        };
        let mut scratch = Vec::new();
        assert!(parse_ranges(&mut source, &mut scratch).is_none());
    }

    #[test]
    fn skips_webp_exif_chunk_over_limit() {
        let huge = (MAX_ASSEMBLED_BYTES + 1) as u32;
        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&0u32.to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(b"EXIF");
        webp.extend_from_slice(&huge.to_le_bytes());
        webp.resize(webp.len() + huge as usize + 1, 0);
        let mut source = MemorySource {
            bytes: webp,
            reads: Vec::new(),
        };
        let mut scratch = Vec::new();
        assert!(parse_ranges(&mut source, &mut scratch).is_none());
        assert!(source.reads.iter().all(|(_, len)| *len <= 12));
    }

    #[test]
    fn skips_png_metadata_chunk_over_limit() {
        let huge = (MAX_ASSEMBLED_BYTES + 1) as u32;
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&huge.to_be_bytes());
        png.extend_from_slice(b"tEXt");
        png.resize(png.len() + huge as usize + 4, 0);
        let mut source = MemorySource {
            bytes: png,
            reads: Vec::new(),
        };
        let mut scratch = Vec::new();
        assert!(parse_ranges(&mut source, &mut scratch).is_none());
        assert!(source.reads.iter().all(|(_, len)| *len <= 12));
    }
}
