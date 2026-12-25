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
    let Some((keyword, text)) = split_zero(data) else {
        return;
    };
    if let Some(exif) = raw_profile_exif(keyword, text) {
        collector.add_exif_owned(strip_exif_prefix(&exif));
        return;
    }
    let Some(kind) = SourceKind::from_keyword(keyword) else {
        return;
    };
    collector.add_ai(kind, latin1_or_utf8(text));
}

/// Decodes ImageMagick's `Raw profile type exif` / `APP1` hex profile.
fn raw_profile_exif(keyword: &[u8], text: &[u8]) -> Option<Vec<u8>> {
    let name = keyword.strip_prefix(b"Raw profile type ")?;
    if !name.eq_ignore_ascii_case(b"exif") && !name.eq_ignore_ascii_case(b"app1") {
        return None;
    }
    let mut lines = text.split(|&byte| byte == b'\n');
    if !lines.next()?.trim_ascii().is_empty() {
        return None;
    }
    let profile = lines.next()?.trim_ascii();
    if !profile.eq_ignore_ascii_case(b"exif") && !profile.eq_ignore_ascii_case(b"app1") {
        return None;
    }
    let declared = parse_decimal(lines.next()?.trim_ascii())?;
    let mut decoded = Vec::with_capacity(declared.min(text.len() / 2));
    let mut high: Option<u8> = None;
    for line in lines {
        for &byte in line {
            if byte.is_ascii_whitespace() {
                continue;
            }
            let nibble = (byte as char).to_digit(16)? as u8;
            match high.take() {
                Some(high) => decoded.push((high << 4) | nibble),
                None => high = Some(nibble),
            }
        }
    }
    if high.is_some() || decoded.len() != declared {
        return None;
    }
    Some(decoded)
}

fn parse_decimal(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let mut value: usize = 0;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add(usize::from(byte - b'0'))?;
    }
    Some(value)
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
