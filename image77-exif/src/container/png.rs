//! PNG chunk scanning, including compressed text chunks.

use std::borrow::Cow;

use super::strip_exif_prefix;
use crate::ai::SourceKind;
use crate::parse::Collector;

const MAX_DECOMPRESSED_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn scan<'a>(bytes: &'a [u8], collector: &mut Collector<'a>) {
    let mut offset: usize = 8;
    while let Some(data_start) = offset.checked_add(8) {
        let Some(header) = bytes.get(offset..data_start) else {
            break;
        };
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let chunk_type = &header[4..8];
        let Some(data_end) = data_start.checked_add(length) else {
            break;
        };
        let Some(next) = data_end.checked_add(4) else {
            break;
        };
        let Some(data) = bytes.get(data_start..data_end) else {
            break;
        };
        if next > bytes.len() {
            break;
        }

        match chunk_type {
            b"eXIf" => collector.add_exif(strip_exif_prefix(data)),
            b"tEXt" => scan_text(data, collector),
            b"zTXt" => scan_compressed_text(data, collector),
            b"iTXt" => scan_international_text(data, collector),
            b"IEND" => break,
            _ => {}
        }
        offset = next;
    }
}

fn scan_text<'a>(data: &'a [u8], collector: &mut Collector<'a>) {
    let Some((kind, text)) = text_after_keyword(data) else {
        return;
    };
    collector.add_ai(kind, latin1_or_utf8(text));
}

fn scan_compressed_text<'a>(data: &'a [u8], collector: &mut Collector<'a>) {
    let Some((kind, rest)) = keyword_and_rest(data) else {
        return;
    };
    let Some((&method, compressed)) = rest.split_first() else {
        return;
    };
    if method != 0 {
        return;
    }
    let Some(decompressed) = inflate(compressed) else {
        return;
    };
    collector.add_ai(kind, Cow::Owned(decode_latin1_or_utf8(&decompressed)));
}

fn scan_international_text<'a>(data: &'a [u8], collector: &mut Collector<'a>) {
    let Some((kind, rest)) = keyword_and_rest(data) else {
        return;
    };
    let Some((&flag, rest)) = rest.split_first() else {
        return;
    };
    let Some((&method, rest)) = rest.split_first() else {
        return;
    };
    if flag > 1 || method != 0 {
        return;
    }
    let Some((_, rest)) = split_zero(rest) else {
        return;
    };
    let Some((_, text)) = split_zero(rest) else {
        return;
    };
    if flag == 1 {
        let Some(decompressed) = inflate(text) else {
            return;
        };
        collector.add_ai(kind, Cow::Owned(utf8_or_lossy(&decompressed).into_owned()));
    } else {
        collector.add_ai(kind, utf8_or_lossy(text));
    }
}

fn text_after_keyword(data: &[u8]) -> Option<(SourceKind, &[u8])> {
    let (kind, rest) = keyword_and_rest(data)?;
    Some((kind, rest))
}

fn keyword_and_rest(data: &[u8]) -> Option<(SourceKind, &[u8])> {
    let (keyword, rest) = split_zero(data)?;
    let kind = SourceKind::from_keyword(keyword)?;
    Some((kind, rest))
}

fn split_zero(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let index = data.iter().position(|&byte| byte == 0)?;
    Some((&data[..index], &data[index + 1..]))
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, MAX_DECOMPRESSED_BYTES).ok()
}

fn latin1_or_utf8(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(decode_latin1(bytes)),
    }
}

fn decode_latin1_or_utf8(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_latin1(bytes),
    }
}

fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

fn utf8_or_lossy(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(String::from_utf8_lossy(bytes).into_owned()),
    }
}
