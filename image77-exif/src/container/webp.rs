//! WebP RIFF chunk scanning.

use super::strip_exif_prefix;
use crate::parse::Collector;

pub(super) fn scan<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    let mut offset: usize = 12;
    while let Some(data_start) = offset.checked_add(8) {
        let Some(header) = bytes.get(offset..data_start) else {
            break;
        };
        let fourcc = &header[0..4];
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let Some(data_end) = data_start.checked_add(size) else {
            break;
        };
        let Some(data) = bytes.get(data_start..data_end) else {
            break;
        };
        if fourcc == b"EXIF" {
            collector.add_exif(strip_exif_prefix(data));
        }
        let Some(padded) = size.checked_add(size & 1) else {
            break;
        };
        let Some(next) = data_start.checked_add(padded) else {
            break;
        };
        if next <= offset {
            break;
        }
        offset = next;
    }
}
