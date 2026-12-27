//! ISO BMFF (HEIC, AVIF, Canon CR3) box scanning.

use super::exif_tiff;
use crate::exif;
use crate::parse::Collector;

const MAX_ASSEMBLED_BYTES: usize = 8 * 1024 * 1024;

const IMAGE_BRANDS: [&[u8]; 12] = [
    b"mif1", b"msf1", b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"hevm", b"hevs",
    b"avif", b"avis",
];
const CR3_BRAND: &[u8] = b"crx ";
pub(crate) const CANON_CR3_UUID: &[u8] =
    b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Heif,
    Cr3,
}

/// Returns `true` when the bytes start with an `ftyp` box for HEIC, AVIF, or CR3.
pub(super) fn is_image_bmff(bytes: &[u8]) -> bool {
    detect(bytes).is_some()
}

pub(super) fn scan<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    match detect(bytes) {
        Some(Format::Heif) => scan_heif(bytes, collector),
        Some(Format::Cr3) => scan_cr3(bytes, collector),
        None => {}
    }
}

fn detect(bytes: &[u8]) -> Option<Format> {
    if bytes.get(4..8)? != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(bytes.get(0..4)?.try_into().ok()?) as usize;
    let end = bytes.len().min(size);
    if end < 16 {
        return None;
    }
    detect_brand_payload(bytes.get(8..end)?)
}

/// Detects the supported BMFF variant from the `ftyp` box payload.
pub(crate) fn detect_brand_payload(payload: &[u8]) -> Option<Format> {
    if payload.len() < 8 {
        return None;
    }
    let (brands, _) = payload.as_chunks::<4>();
    let mut format = None;
    for (index, brand) in brands.iter().enumerate() {
        // Brand list layout: major brand, minor version, then compatible brands.
        if index == 1 {
            continue;
        }
        let brand = brand.as_slice();
        if brand == CR3_BRAND {
            return Some(Format::Cr3);
        }
        if IMAGE_BRANDS.contains(&brand) {
            format = Some(Format::Heif);
        }
    }
    format
}

#[derive(Clone, Copy)]
struct BmffBox<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
}

struct BoxIter<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for BoxIter<'a> {
    type Item = BmffBox<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self.rest;
        if rest.len() < 8 {
            self.rest = &[];
            return None;
        }
        let kind = [rest[4], rest[5], rest[6], rest[7]];
        let size32 = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let (header, size) = match size32 {
            0 => (8usize, rest.len()),
            1 => {
                if rest.len() < 16 {
                    self.rest = &[];
                    return None;
                }
                let size64 = u64::from_be_bytes([
                    rest[8], rest[9], rest[10], rest[11], rest[12], rest[13], rest[14], rest[15],
                ]);
                let Ok(size) = usize::try_from(size64) else {
                    self.rest = &[];
                    return None;
                };
                (16usize, size)
            }
            size => (8usize, size as usize),
        };
        if size < header || size > rest.len() {
            self.rest = &[];
            return None;
        }
        let payload = &rest[header..size];
        self.rest = &rest[size..];
        Some(BmffBox { kind, payload })
    }
}

fn boxes(data: &[u8]) -> BoxIter<'_> {
    BoxIter { rest: data }
}

struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(rest: &'a [u8]) -> Self {
        Self { rest }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        if self.rest.len() < len {
            return None;
        }
        let (head, tail) = self.rest.split_at(len);
        self.rest = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.take(2)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes = self.take(4)?;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn uint(&mut self, size: usize) -> Option<u64> {
        if size > 8 {
            return None;
        }
        let mut value = 0u64;
        for &byte in self.take(size)? {
            value = (value << 8) | u64::from(byte);
        }
        Some(value)
    }
}

fn scan_heif<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    for top in boxes(bytes) {
        if &top.kind != b"meta" {
            continue;
        }
        // `meta` is a FullBox: 4 bytes of version and flags precede its children.
        let Some(children) = top.payload.get(4..) else {
            break;
        };
        let mut iinf = None;
        let mut iloc = None;
        let mut idat = None;
        for child in boxes(children) {
            match &child.kind {
                b"iinf" => iinf = Some(child.payload),
                b"iloc" => iloc = Some(child.payload),
                b"idat" => idat = Some(child.payload),
                _ => {}
            }
        }
        let (Some(iinf), Some(iloc)) = (iinf, iloc) else {
            break;
        };
        let Some(item_id) = exif_item_id(iinf) else {
            break;
        };
        let Some(location) = exif_item_location(iloc, item_id) else {
            break;
        };
        let source = match location.construction {
            0 => bytes,
            1 => match idat {
                Some(data) => data,
                None => break,
            },
            _ => break,
        };
        let Some(payload) = gather(source, &location.extents) else {
            break;
        };
        match payload {
            Payload::Borrowed(data) => {
                if let Some(tiff) = exif_payload_tiff(data) {
                    collector.add_exif(tiff);
                }
            }
            Payload::Owned(data) => {
                if let Some(tiff) = exif_payload_tiff(&data) {
                    collector.add_exif_owned(tiff);
                }
            }
        }
        break;
    }
}

pub(crate) fn exif_item_id(iinf: &[u8]) -> Option<u32> {
    let mut cursor = Cursor::new(iinf);
    let version = cursor.u8()?;
    cursor.take(3)?;
    if version == 0 {
        cursor.u16()?;
    } else {
        cursor.u32()?;
    }
    for entry in boxes(cursor.rest) {
        if &entry.kind != b"infe" {
            continue;
        }
        if let Some(item_id) = infe_exif_id(entry.payload) {
            return Some(item_id);
        }
    }
    None
}

fn infe_exif_id(payload: &[u8]) -> Option<u32> {
    let mut cursor = Cursor::new(payload);
    let version = cursor.u8()?;
    cursor.take(3)?;
    let item_id = if version >= 3 {
        cursor.u32()?
    } else {
        u32::from(cursor.u16()?)
    };
    cursor.take(2)?; // item_protection_index
    if version < 2 {
        return None;
    }
    let item_type = cursor.take(4)?;
    (item_type == b"Exif").then_some(item_id)
}

pub(crate) struct ItemLocation {
    pub(crate) construction: u8,
    pub(crate) extents: Vec<(u64, u64)>,
}

pub(crate) fn exif_item_location(iloc: &[u8], target: u32) -> Option<ItemLocation> {
    let mut cursor = Cursor::new(iloc);
    let version = cursor.u8()?;
    cursor.take(3)?;
    let sizes = cursor.u8()?;
    let offset_size = usize::from(sizes >> 4);
    let length_size = usize::from(sizes & 0x0f);
    let base_and_index = cursor.u8()?;
    let base_offset_size = usize::from(base_and_index >> 4);
    let index_size = if version == 1 || version == 2 {
        usize::from(base_and_index & 0x0f)
    } else {
        0
    };
    let item_count = if version < 2 {
        u64::from(cursor.u16()?)
    } else {
        u64::from(cursor.u32()?)
    };
    for _ in 0..item_count {
        let item_id = if version < 2 {
            u32::from(cursor.u16()?)
        } else {
            cursor.u32()?
        };
        let construction = if version == 1 || version == 2 {
            (cursor.u16()? & 0x000f) as u8
        } else {
            0
        };
        cursor.u16()?; // data_reference_index
        let base_offset = cursor.uint(base_offset_size)?;
        let extent_count = cursor.u16()?;
        let mut extents = Vec::new();
        for _ in 0..extent_count {
            if index_size > 0 {
                cursor.uint(index_size)?;
            }
            let offset = cursor.uint(offset_size)?;
            let length = cursor.uint(length_size)?;
            if item_id == target {
                extents.push((base_offset.checked_add(offset)?, length));
            }
        }
        if item_id == target {
            return Some(ItemLocation {
                construction,
                extents,
            });
        }
    }
    None
}

enum Payload<'a> {
    Borrowed(&'a [u8]),
    Owned(Vec<u8>),
}

fn gather<'a>(source: &'a [u8], extents: &[(u64, u64)]) -> Option<Payload<'a>> {
    if extents.is_empty() {
        return None;
    }
    if extents.len() == 1 {
        let (offset, length) = extents[0];
        let start = usize::try_from(offset).ok()?;
        let length = usize::try_from(length).ok()?;
        let end = start.checked_add(length)?;
        return source.get(start..end).map(Payload::Borrowed);
    }
    let total = extents.iter().try_fold(0usize, |acc, &(_, length)| {
        let length = usize::try_from(length).ok()?;
        acc.checked_add(length)
    })?;
    if total > MAX_ASSEMBLED_BYTES {
        return None;
    }
    let mut data = Vec::with_capacity(total);
    for &(offset, length) in extents {
        let start = usize::try_from(offset).ok()?;
        let length = usize::try_from(length).ok()?;
        let end = start.checked_add(length)?;
        data.extend_from_slice(source.get(start..end)?);
    }
    Some(Payload::Owned(data))
}

/// Extracts the TIFF payload from a HEIF `Exif` item.
fn exif_payload_tiff(payload: &[u8]) -> Option<&[u8]> {
    if payload.len() >= 4 {
        let offset = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        if let Some(start) = 4usize.checked_add(offset)
            && let Some(tiff) = payload.get(start..).and_then(exif_tiff)
        {
            return Some(tiff);
        }
    }
    payload
        .get(4..)
        .and_then(exif_tiff)
        .or_else(|| exif_tiff(payload))
}

fn scan_cr3<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    let mut cmt1 = None;
    let mut cmt2 = None;
    for entry in boxes(bytes) {
        match &entry.kind {
            b"moov" => {
                for child in boxes(entry.payload) {
                    if &child.kind == b"uuid" {
                        canon_cmt_boxes(child.payload, &mut cmt1, &mut cmt2);
                    }
                }
            }
            b"uuid" => canon_cmt_boxes(entry.payload, &mut cmt1, &mut cmt2),
            _ => {}
        }
    }
    let exif_ifd = cmt2.and_then(exif_tiff).and_then(exif::parse);
    let ifd0 = cmt1.and_then(exif_tiff).and_then(exif::parse);
    let photo = match (exif_ifd, ifd0) {
        (Some(mut exif_ifd), Some(ifd0)) => {
            // Exif IFD dates are more specific than IFD0 ModifyDate.
            exif_ifd.fill_missing(ifd0);
            Some(exif_ifd)
        }
        (Some(exif_ifd), None) => Some(exif_ifd),
        (None, Some(ifd0)) => Some(ifd0),
        (None, None) => None,
    };
    if let Some(photo) = photo {
        collector.add_photo(photo);
    }
}

fn canon_cmt_boxes<'a>(
    payload: &'a [u8],
    cmt1: &mut Option<&'a [u8]>,
    cmt2: &mut Option<&'a [u8]>,
) {
    if payload.len() < 16 {
        return;
    }
    let (uuid, children) = payload.split_at(16);
    if uuid != CANON_CR3_UUID {
        return;
    }
    for entry in boxes(children) {
        match &entry.kind {
            b"CMT1" if cmt1.is_none() => *cmt1 = Some(entry.payload),
            b"CMT2" if cmt2.is_none() => *cmt2 = Some(entry.payload),
            _ => {}
        }
    }
}
