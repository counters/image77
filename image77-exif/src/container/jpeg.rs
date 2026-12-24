//! JPEG APP1 EXIF scanning.

use super::strip_exif_prefix;
use crate::parse::Collector;

const APP1: u8 = 0xE1;

pub(super) fn scan<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    let mut offset = 2;
    while offset + 1 < bytes.len() {
        if bytes[offset] != 0xFF {
            break;
        }
        while offset < bytes.len() && bytes[offset] == 0xFF {
            offset += 1;
        }
        let Some(&marker) = bytes.get(offset) else {
            break;
        };
        offset += 1;
        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => break,
            _ => {}
        }
        if offset + 2 > bytes.len() {
            break;
        }
        let segment_len = usize::from(u16::from_be_bytes([bytes[offset], bytes[offset + 1]]));
        if segment_len < 2 {
            break;
        }
        let data_start = offset + 2;
        let Some(data_end) = offset.checked_add(segment_len) else {
            break;
        };
        let Some(segment) = bytes.get(data_start..data_end) else {
            break;
        };
        if marker == APP1 && segment.len() >= 6 && &segment[..6] == b"Exif\0\0" {
            collector.add_exif(strip_exif_prefix(segment));
        }
        offset = data_end;
    }
}
