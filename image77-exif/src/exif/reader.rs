//! Bounds-checked TIFF and EXIF IFD reading.

use crate::metadata::{Rational, SignedRational};

const MAX_ENTRIES: usize = 2048;
const MAX_VALUE_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Endian {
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

    fn i32(self, bytes: [u8; 4]) -> i32 {
        match self {
            Self::Little => i32::from_le_bytes(bytes),
            Self::Big => i32::from_be_bytes(bytes),
        }
    }
}

/// A TIFF data block with validated header and endianness.
pub(super) struct Reader<'a> {
    data: &'a [u8],
    endian: Endian,
}

impl<'a> Reader<'a> {
    pub(super) fn new(data: &'a [u8]) -> Option<Self> {
        if data.len() < 8 {
            return None;
        }
        let endian = match &data[0..2] {
            b"II" => Endian::Little,
            b"MM" => Endian::Big,
            _ => return None,
        };
        if endian.u16([data[2], data[3]]) != 42 {
            return None;
        }
        Some(Self { data, endian })
    }

    pub(super) fn ifd0(&self) -> Option<usize> {
        self.u32(4).map(|offset| offset as usize)
    }

    pub(super) fn u16(&self, offset: usize) -> Option<u16> {
        let bytes = self.data.get(offset..offset.checked_add(2)?)?;
        Some(self.endian.u16([bytes[0], bytes[1]]))
    }

    pub(super) fn u32(&self, offset: usize) -> Option<u32> {
        let bytes = self.data.get(offset..offset.checked_add(4)?)?;
        Some(self.endian.u32([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(super) fn entry_count(&self, ifd_offset: usize) -> Option<usize> {
        self.u16(ifd_offset)
            .map(|count| usize::from(count).min(MAX_ENTRIES))
    }

    pub(super) fn entry(&self, offset: usize) -> Option<Entry<'a>> {
        let entry = self.data.get(offset..offset.checked_add(12)?)?;
        let tag = self.endian.u16([entry[0], entry[1]]);
        let typ = self.endian.u16([entry[2], entry[3]]);
        let count = self.endian.u32([entry[4], entry[5], entry[6], entry[7]]) as usize;
        let type_size = match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let total = count.checked_mul(type_size)?;
        if total == 0 || total > MAX_VALUE_BYTES {
            return None;
        }
        let value = if total <= 4 {
            entry.get(8..8 + total)?
        } else {
            let value_offset = self.endian.u32([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let end = value_offset.checked_add(total)?;
            self.data.get(value_offset..end)?
        };
        Some(Entry {
            tag,
            typ,
            endian: self.endian,
            value,
        })
    }
}

/// One IFD entry with its value bytes resolved to the TIFF data block.
pub(super) struct Entry<'a> {
    pub(super) tag: u16,
    typ: u16,
    endian: Endian,
    pub(super) value: &'a [u8],
}

impl Entry<'_> {
    pub(super) fn unsigned(&self) -> Option<u32> {
        match self.typ {
            1 => self.value.first().map(|&byte| u32::from(byte)),
            3 => self.u16_at(0).map(u32::from),
            4 => self.u32_at(0),
            _ => None,
        }
    }

    pub(super) fn rational(&self) -> Option<Rational> {
        if self.typ != 5 {
            return None;
        }
        Some(Rational {
            numerator: self.u32_at(0)?,
            denominator: self.u32_at(4)?,
        })
    }

    pub(super) fn signed_rational(&self) -> Option<SignedRational> {
        if self.typ != 10 {
            return None;
        }
        Some(SignedRational {
            numerator: self.i32_at(0)?,
            denominator: self.i32_at(4)?,
        })
    }

    fn u16_at(&self, offset: usize) -> Option<u16> {
        let bytes = self.value.get(offset..offset.checked_add(2)?)?;
        Some(self.endian.u16([bytes[0], bytes[1]]))
    }

    fn u32_at(&self, offset: usize) -> Option<u32> {
        let bytes = self.value.get(offset..offset.checked_add(4)?)?;
        Some(self.endian.u32([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn i32_at(&self, offset: usize) -> Option<i32> {
        let bytes = self.value.get(offset..offset.checked_add(4)?)?;
        Some(self.endian.i32([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}
