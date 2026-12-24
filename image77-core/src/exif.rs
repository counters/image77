//! Small EXIF reader for JPEG, PNG, WebP, and TIFF-based files.
//!
//! The parser is deliberately tolerant: malformed or missing metadata yields an empty result
//! instead of failing the viewer.

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;

/// Maximum number of leading bytes scanned for metadata.
const MAX_METADATA_BYTES: u64 = 8 * 1024 * 1024;

/// Maximum size of one metadata value, guarding against corrupt counts.
const MAX_VALUE_BYTES: usize = 256 * 1024;

/// Brief EXIF fields shown in the fullscreen viewer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifData {
    /// Camera manufacturer.
    pub make: Option<Cow<'static, str>>,
    /// Camera model.
    pub model: Option<Cow<'static, str>>,
    /// Lens model.
    pub lens_model: Option<Cow<'static, str>>,
    /// Capture date and time, normalized to `YYYY-MM-DD HH:MM:SS`.
    pub date_taken: Option<Cow<'static, str>>,
    /// Shutter speed, for example `1/125 s`.
    pub exposure_time: Option<Cow<'static, str>>,
    /// Aperture, for example `f/2.8`.
    pub f_number: Option<Cow<'static, str>>,
    /// Sensitivity, for example `ISO 400`.
    pub iso: Option<Cow<'static, str>>,
    /// Focal length, for example `50 mm`.
    pub focal_length: Option<Cow<'static, str>>,
    /// 35 mm equivalent focal length.
    pub focal_length_35mm: Option<Cow<'static, str>>,
    /// Exposure compensation, for example `+0.3 EV`.
    pub exposure_bias: Option<Cow<'static, str>>,
    /// Flash summary.
    pub flash: Option<Cow<'static, str>>,
    /// White balance mode.
    pub white_balance: Option<Cow<'static, str>>,
    /// Metering mode.
    pub metering_mode: Option<Cow<'static, str>>,
    /// Exposure program.
    pub exposure_program: Option<Cow<'static, str>>,
    /// Software that produced the file.
    pub software: Option<Cow<'static, str>>,
    /// Artist tag.
    pub artist: Option<Cow<'static, str>>,
    /// Copyright tag.
    pub copyright: Option<Cow<'static, str>>,
    /// Image orientation.
    pub orientation: Option<Cow<'static, str>>,
    /// Pixel width recorded in EXIF, when present.
    pub width: Option<u32>,
    /// Pixel height recorded in EXIF, when present.
    pub height: Option<u32>,
}

/// Clones a static-or-owned field while keeping `'static`, so borrowed strings stay zero-copy.
///
/// A macro rather than a helper: clippy's `ptr_arg` rejects the natural `&Cow` parameter.
macro_rules! static_or_owned {
    ($value:expr) => {
        match $value {
            Cow::Borrowed(text) => Cow::Borrowed(*text),
            Cow::Owned(text) => Cow::Owned(text.clone()),
        }
    };
}

impl ExifData {
    /// Returns `true` when no metadata fields were found.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// Combines manufacturer and model into one display string.
    pub fn camera_name(&self) -> Option<Cow<'static, str>> {
        match (&self.make, &self.model) {
            (Some(make), Some(model)) => {
                let starts_with_make = model
                    .as_bytes()
                    .get(..make.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(make.as_bytes()));
                if starts_with_make {
                    Some(static_or_owned!(model))
                } else {
                    Some(Cow::Owned(format!("{make} {model}")))
                }
            }
            (Some(make), None) => Some(static_or_owned!(make)),
            (None, Some(model)) => Some(static_or_owned!(model)),
            (None, None) => None,
        }
    }
}

/// Reads EXIF metadata from the leading bytes of `path`.
///
/// A file without EXIF metadata returns an empty [`ExifData`]; only filesystem read failures
/// are reported as errors.
pub fn read(path: &Path) -> Result<ExifData, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let capacity = file
        .metadata()
        .map(|metadata| metadata.len().min(MAX_METADATA_BYTES) as usize)
        .unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.take(MAX_METADATA_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(parse(&bytes))
}

/// Parses EXIF metadata from known image container headers.
fn parse(bytes: &[u8]) -> ExifData {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        parse_jpeg(bytes)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        parse_png(bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        parse_webp(bytes)
    } else if looks_like_tiff(bytes) {
        parse_tiff(bytes)
    } else {
        ExifData::default()
    }
}

fn looks_like_tiff(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && (&bytes[0..2] == b"II" || &bytes[0..2] == b"MM")
        && ((bytes[2] == 42 && bytes[3] == 0) || (bytes[2] == 0 && bytes[3] == 42))
}

fn parse_jpeg(bytes: &[u8]) -> ExifData {
    let mut offset = 2;
    while offset + 1 < bytes.len() {
        if bytes[offset] != 0xFF {
            break;
        }
        while offset < bytes.len() && bytes[offset] == 0xFF {
            offset += 1;
        }
        if offset >= bytes.len() {
            break;
        }
        let marker = bytes[offset];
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
        if data_end > bytes.len() {
            break;
        }
        if marker == 0xE1
            && data_end - data_start >= 6
            && &bytes[data_start..data_start + 6] == b"Exif\0\0"
        {
            return parse_tiff(&bytes[data_start + 6..data_end]);
        }
        offset = data_end;
    }
    ExifData::default()
}

fn parse_png(bytes: &[u8]) -> ExifData {
    let mut offset = 8;
    while offset + 12 <= bytes.len() {
        let length = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        let data_start = offset + 8;
        let Some(data_end) = data_start.checked_add(length) else {
            break;
        };
        let Some(next) = data_end.checked_add(4) else {
            break;
        };
        if next > bytes.len() {
            break;
        }
        if chunk_type == b"eXIf" {
            return parse_tiff(&bytes[data_start..data_end]);
        }
        if chunk_type == b"IEND" {
            break;
        }
        offset = next;
    }
    ExifData::default()
}

fn parse_webp(bytes: &[u8]) -> ExifData {
    let mut offset = 12;
    while offset + 8 <= bytes.len() {
        let fourcc = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let data_start = offset + 8;
        let Some(data_end) = data_start.checked_add(size) else {
            break;
        };
        if data_end > bytes.len() {
            break;
        }
        if fourcc == b"EXIF" {
            let data = &bytes[data_start..data_end];
            let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
            return parse_tiff(tiff);
        }
        let padded = size + (size & 1);
        let Some(next) = data_start.checked_add(padded) else {
            break;
        };
        if next <= offset {
            break;
        }
        offset = next;
    }
    ExifData::default()
}

fn parse_tiff(data: &[u8]) -> ExifData {
    if data.len() < 8 {
        return ExifData::default();
    }
    let little = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return ExifData::default(),
    };
    if read_u16(data, 2, little) != Some(42) {
        return ExifData::default();
    }
    let Some(ifd0) = read_u32(data, 4, little).map(|value| value as usize) else {
        return ExifData::default();
    };
    let mut out = ExifData::default();
    let mut pending = Vec::new();
    let mut visited = Vec::new();
    parse_ifd(data, little, ifd0, &mut out, &mut pending);
    visited.push(ifd0);
    let mut index = 0;
    while index < pending.len() && visited.len() < 8 {
        let offset = pending[index];
        index += 1;
        if offset == 0 || visited.contains(&offset) {
            continue;
        }
        visited.push(offset);
        parse_ifd(data, little, offset, &mut out, &mut pending);
    }
    out
}

fn parse_ifd(
    data: &[u8],
    little: bool,
    offset: usize,
    out: &mut ExifData,
    pending: &mut Vec<usize>,
) {
    let Some(entry_count) = read_u16(data, offset, little) else {
        return;
    };
    let entry_count = usize::from(entry_count).min(2048);
    let Some(entries_start) = offset.checked_add(2) else {
        return;
    };
    for index in 0..entry_count {
        let Some(entry_offset) = entries_start.checked_add(index * 12) else {
            break;
        };
        let Some(tag) = read_u16(data, entry_offset, little) else {
            break;
        };
        let Some(typ) = read_u16(data, entry_offset + 2, little) else {
            break;
        };
        let Some(count) = read_u32(data, entry_offset + 4, little) else {
            break;
        };
        let count = count as usize;
        if tag == 0x8769 {
            if let Some(bytes) = value_bytes(data, entry_offset, typ, count, little)
                && let Some(sub_ifd) = read_u32(bytes, 0, little)
                && sub_ifd > 0
            {
                pending.push(sub_ifd as usize);
            }
            continue;
        }
        let Some(value) = value_bytes(data, entry_offset, typ, count, little) else {
            continue;
        };
        apply_tag(tag, typ, value, little, out);
    }
}

fn value_bytes(
    data: &[u8],
    entry_offset: usize,
    typ: u16,
    count: usize,
    little: bool,
) -> Option<&[u8]> {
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
    let entry = data.get(entry_offset..entry_offset.checked_add(12)?)?;
    if total <= 4 {
        entry.get(8..8 + total)
    } else {
        let offset = read_u32(entry, 8, little)? as usize;
        let end = offset.checked_add(total)?;
        data.get(offset..end)
    }
}

fn apply_tag(tag: u16, typ: u16, value: &[u8], little: bool, out: &mut ExifData) {
    match tag {
        0x0100 | 0xA002 => {
            if let Some(value) = unsigned_value(value, typ, little) {
                out.width = Some(value);
            }
        }
        0x0101 | 0xA003 => {
            if let Some(value) = unsigned_value(value, typ, little) {
                out.height = Some(value);
            }
        }
        0x010F => {
            if let Some(text) = ascii(value) {
                out.make = Some(Cow::Owned(text));
            }
        }
        0x0110 => {
            if let Some(text) = ascii(value) {
                out.model = Some(Cow::Owned(text));
            }
        }
        0x0112 => {
            if let Some(code) = unsigned_value(value, typ, little) {
                out.orientation = Some(Cow::Borrowed(orientation_text(code)));
            }
        }
        0x0131 => {
            if let Some(text) = ascii(value) {
                out.software = Some(Cow::Owned(text));
            }
        }
        0x0132 | 0x9003 => {
            if let Some(text) = ascii(value) {
                out.date_taken = Some(Cow::Owned(normalize_date(text)));
            }
        }
        0x013B => {
            if let Some(text) = ascii(value) {
                out.artist = Some(Cow::Owned(text));
            }
        }
        0x8298 => {
            if let Some(text) = ascii(value) {
                out.copyright = Some(Cow::Owned(text));
            }
        }
        0x829A => {
            if let Some((num, den)) = rational(value, little, false)
                && let Some(text) = format_exposure(num, den)
            {
                out.exposure_time = Some(Cow::Owned(text));
            }
        }
        0x829D => {
            if let Some((num, den)) = rational(value, little, false)
                && let Some(text) = format_decimal_ratio(num, den, 1)
            {
                out.f_number = Some(Cow::Owned(format!("f/{text}")));
            }
        }
        0x8822 => {
            if let Some(code) = unsigned_value(value, typ, little) {
                out.exposure_program = Some(Cow::Borrowed(exposure_program_text(code)));
            }
        }
        0x8827 | 0x8833 => {
            if let Some(code) = unsigned_value(value, typ, little)
                && code > 0
            {
                out.iso = Some(Cow::Owned(format!("ISO {code}")));
            }
        }
        0x9204 => {
            if let Some((num, den)) = rational(value, little, true)
                && den != 0
            {
                let bias = num as f64 / den as f64;
                let formatted = trim_decimal(bias, 1);
                let prefix = if bias > 0.0 { "+" } else { "" };
                out.exposure_bias = Some(Cow::Owned(format!("{prefix}{formatted} EV")));
            }
        }
        0x9207 => {
            if let Some(code) = unsigned_value(value, typ, little) {
                out.metering_mode = Some(Cow::Borrowed(metering_text(code)));
            }
        }
        0x9209 => {
            if let Some(code) = unsigned_value(value, typ, little) {
                out.flash = Some(Cow::Borrowed(flash_text(code)));
            }
        }
        0x920A => {
            if let Some((num, den)) = rational(value, little, false)
                && let Some(text) = format_decimal_ratio(num, den, 1)
            {
                out.focal_length = Some(Cow::Owned(format!("{text} mm")));
            }
        }
        0xA403 => {
            if let Some(code) = unsigned_value(value, typ, little) {
                out.white_balance = Some(Cow::Borrowed(match code {
                    0 => "Auto",
                    1 => "Manual",
                    _ => "Unknown",
                }));
            }
        }
        0xA405 => {
            if let Some(code) = unsigned_value(value, typ, little)
                && code > 0
            {
                out.focal_length_35mm = Some(Cow::Owned(format!("{code} mm")));
            }
        }
        0xA434 => {
            if let Some(text) = ascii(value) {
                out.lens_model = Some(Cow::Owned(text));
            }
        }
        _ => {}
    }
}

fn read_u16(data: &[u8], offset: usize, little: bool) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let bytes: [u8; 2] = data.get(offset..end)?.try_into().ok()?;
    Some(if little {
        u16::from_le_bytes(bytes)
    } else {
        u16::from_be_bytes(bytes)
    })
}

fn read_u32(data: &[u8], offset: usize, little: bool) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes: [u8; 4] = data.get(offset..end)?.try_into().ok()?;
    Some(if little {
        u32::from_le_bytes(bytes)
    } else {
        u32::from_be_bytes(bytes)
    })
}

fn read_i32(data: &[u8], offset: usize, little: bool) -> Option<i32> {
    let end = offset.checked_add(4)?;
    let bytes: [u8; 4] = data.get(offset..end)?.try_into().ok()?;
    Some(if little {
        i32::from_le_bytes(bytes)
    } else {
        i32::from_be_bytes(bytes)
    })
}

fn unsigned_value(value: &[u8], typ: u16, little: bool) -> Option<u32> {
    match typ {
        1 => value.first().map(|&byte| u32::from(byte)),
        3 => read_u16(value, 0, little).map(u32::from),
        4 => read_u32(value, 0, little),
        _ => None,
    }
}

fn rational(value: &[u8], little: bool, signed: bool) -> Option<(i64, i64)> {
    if signed {
        let num = i64::from(read_i32(value, 0, little)?);
        let den = i64::from(read_i32(value, 4, little)?);
        Some((num, den))
    } else {
        let num = i64::from(read_u32(value, 0, little)?);
        let den = i64::from(read_u32(value, 4, little)?);
        Some((num, den))
    }
}

/// Reads an EXIF ASCII value, trimming ASCII padding with at most one allocation.
fn ascii(value: &[u8]) -> Option<String> {
    let end = value
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(value.len());
    let bytes = value[..end].trim_ascii();
    if bytes.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn normalize_date(mut text: String) -> String {
    let bytes = text.as_bytes();
    if bytes.len() >= 19
        && bytes.get(4) == Some(&b':')
        && bytes.get(7) == Some(&b':')
        && bytes.get(13) == Some(&b':')
        && bytes.get(16) == Some(&b':')
    {
        let mut bytes = text.into_bytes();
        bytes[4] = b'-';
        bytes[7] = b'-';
        text = String::from_utf8(bytes).unwrap_or_default();
    }
    text
}

fn trim_decimal(value: f64, decimals: usize) -> String {
    let mut formatted = format!("{value:.decimals$}");
    if formatted.contains('.') {
        while formatted.ends_with('0') {
            formatted.pop();
        }
        if formatted.ends_with('.') {
            formatted.pop();
        }
    }
    if formatted == "-0" {
        "0".into()
    } else {
        formatted
    }
}

fn format_decimal_ratio(num: i64, den: i64, decimals: usize) -> Option<String> {
    if den == 0 {
        None
    } else {
        Some(trim_decimal(num as f64 / den as f64, decimals))
    }
}

fn format_exposure(num: i64, den: i64) -> Option<String> {
    if num == 0 || den == 0 {
        return None;
    }
    let value = num as f64 / den as f64;
    if value < 1.0 {
        let reciprocal = (den as f64 / num as f64).round().max(1.0) as i64;
        Some(format!("1/{reciprocal} s"))
    } else if (value - value.round()).abs() < 0.05 {
        Some(format!("{} s", value.round() as i64))
    } else {
        Some(format!("{} s", trim_decimal(value, 1)))
    }
}

fn orientation_text(code: u32) -> &'static str {
    match code {
        1 => "Normal",
        2 => "Mirror horizontal",
        3 => "Rotate 180°",
        4 => "Mirror vertical",
        5 => "Mirror horizontal, rotate 270° CW",
        6 => "Rotate 90° CW",
        7 => "Mirror horizontal, rotate 90° CW",
        8 => "Rotate 270° CW",
        _ => "Unknown",
    }
}

fn exposure_program_text(code: u32) -> &'static str {
    match code {
        0 => "Not defined",
        1 => "Manual",
        2 => "Program",
        3 => "Aperture priority",
        4 => "Shutter priority",
        5 => "Creative",
        6 => "Action",
        7 => "Portrait",
        8 => "Landscape",
        _ => "Other",
    }
}

fn metering_text(code: u32) -> &'static str {
    match code {
        0 => "Unknown",
        1 => "Average",
        2 => "Center-weighted",
        3 => "Spot",
        4 => "Multi-spot",
        5 => "Pattern",
        6 => "Partial",
        _ => "Other",
    }
}

fn flash_text(code: u32) -> &'static str {
    match code {
        0x0000 => "No flash",
        0x0001 => "Fired",
        0x0005 => "Fired, return light not detected",
        0x0007 => "Fired, return light detected",
        0x0009 => "Fired, compulsory",
        0x000D => "Fired, compulsory, return light not detected",
        0x000F => "Fired, compulsory, return light detected",
        0x0010 => "Off, compulsory",
        0x0018 => "Auto, did not fire",
        0x0019 => "Auto, fired",
        0x001D => "Auto, fired, return light not detected",
        0x001F => "Auto, fired, return light detected",
        0x0020 => "No flash function",
        0x0041 => "Fired, red-eye reduction",
        0x0045 => "Fired, red-eye reduction, return light not detected",
        0x0047 => "Fired, red-eye reduction, return light detected",
        0x0049 => "On, red-eye reduction",
        0x004D => "Fired, compulsory, red-eye reduction",
        0x004F => "Fired, compulsory, red-eye reduction, return light detected",
        0x0059 => "Auto, fired, red-eye reduction",
        0x005D => "Auto, fired, red-eye reduction, return light not detected",
        0x005F => "Auto, fired, red-eye reduction, return light detected",
        _ if code & 1 == 1 => "Fired",
        _ => "Did not fire",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    enum Endian {
        Little,
        Big,
    }

    enum TestValue {
        Short(u16),
        Long(u32),
        Ascii(&'static str),
        Rational(u32, u32),
    }

    fn u16_bytes(value: u16, endian: Endian) -> [u8; 2] {
        match endian {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        }
    }

    fn u32_bytes(value: u32, endian: Endian) -> [u8; 4] {
        match endian {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        }
    }

    fn new_tiff(endian: Endian) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(match endian {
            Endian::Little => b"II",
            Endian::Big => b"MM",
        });
        bytes.extend_from_slice(&u16_bytes(42, endian));
        bytes.extend_from_slice(&u32_bytes(8, endian));
        bytes
    }

    fn append_ifd(
        bytes: &mut Vec<u8>,
        endian: Endian,
        entries: &[(u16, TestValue)],
        next_ifd: u32,
    ) -> usize {
        let start = bytes.len();
        let ifd_size = 2 + entries.len() * 12 + 4;
        let mut extra_cursor = start + ifd_size;
        let mut extra = Vec::new();
        bytes.extend_from_slice(&u16_bytes(entries.len() as u16, endian));
        for (tag, value) in entries {
            let (typ, count, inline, data): (u16, u32, Option<[u8; 4]>, Vec<u8>) = match value {
                TestValue::Short(value) => {
                    let mut inline = [0u8; 4];
                    inline[..2].copy_from_slice(&u16_bytes(*value, endian));
                    (3, 1, Some(inline), Vec::new())
                }
                TestValue::Long(value) => (4, 1, Some(u32_bytes(*value, endian)), Vec::new()),
                TestValue::Ascii(text) => {
                    let mut data = text.as_bytes().to_vec();
                    data.push(0);
                    let count = data.len() as u32;
                    (2, count, None, data)
                }
                TestValue::Rational(num, den) => {
                    let mut data = Vec::new();
                    data.extend_from_slice(&u32_bytes(*num, endian));
                    data.extend_from_slice(&u32_bytes(*den, endian));
                    (5, 1, None, data)
                }
            };
            bytes.extend_from_slice(&u16_bytes(*tag, endian));
            bytes.extend_from_slice(&u16_bytes(typ, endian));
            bytes.extend_from_slice(&u32_bytes(count, endian));
            if let Some(inline) = inline {
                bytes.extend_from_slice(&inline);
            } else {
                bytes.extend_from_slice(&u32_bytes(extra_cursor as u32, endian));
                extra.extend_from_slice(&data);
                extra_cursor += data.len();
            }
        }
        bytes.extend_from_slice(&u32_bytes(next_ifd, endian));
        bytes.extend_from_slice(&extra);
        start
    }

    fn patch_u32(bytes: &mut [u8], offset: usize, value: u32, endian: Endian) {
        bytes[offset..offset + 4].copy_from_slice(&u32_bytes(value, endian));
    }

    fn sample_tiff(endian: Endian) -> Vec<u8> {
        let mut tiff = new_tiff(endian);
        let ifd0 = append_ifd(
            &mut tiff,
            endian,
            &[
                (0x010F, TestValue::Ascii("Acme")),
                (0x0110, TestValue::Ascii("Acme Camera X")),
                (0x8769, TestValue::Long(0)),
            ],
            0,
        );
        let exif_ifd = tiff.len();
        patch_u32(&mut tiff, ifd0 + 2 + 2 * 12 + 8, exif_ifd as u32, endian);
        append_ifd(
            &mut tiff,
            endian,
            &[
                (0x829A, TestValue::Rational(1, 125)),
                (0x829D, TestValue::Rational(28, 10)),
                (0x8827, TestValue::Short(400)),
                (0x9003, TestValue::Ascii("2024:05:06 07:08:09")),
                (0x9209, TestValue::Short(1)),
                (0x920A, TestValue::Rational(50, 1)),
                (0xA002, TestValue::Long(4000)),
                (0xA003, TestValue::Long(3000)),
                (0xA403, TestValue::Short(0)),
                (0xA434, TestValue::Ascii("Acme 50mm")),
            ],
            0,
        );
        tiff
    }

    fn jpeg_with_exif(tiff: &[u8]) -> Vec<u8> {
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(tiff);
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&payload);
        jpeg.extend_from_slice(&[0xFF, 0xDA]);
        jpeg
    }

    fn png_with_exif(tiff: &[u8]) -> Vec<u8> {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&(tiff.len() as u32).to_be_bytes());
        png.extend_from_slice(b"eXIf");
        png.extend_from_slice(tiff);
        png.extend_from_slice(&[0, 0, 0, 0]);
        png.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
        png
    }

    fn webp_with_exif(tiff: &[u8]) -> Vec<u8> {
        let mut payload = b"EXIF".to_vec();
        payload.extend_from_slice(&(tiff.len() as u32).to_le_bytes());
        payload.extend_from_slice(tiff);
        if payload.len() % 2 == 1 {
            payload.push(0);
        }
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(4 + payload.len() as u32).to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(&payload);
        webp
    }

    #[test]
    fn parses_little_endian_jpeg_exif() {
        let tiff = sample_tiff(Endian::Little);
        for bytes in [
            tiff.clone(),
            jpeg_with_exif(&tiff),
            png_with_exif(&tiff),
            webp_with_exif(&tiff),
        ] {
            let data = parse(&bytes);
            assert_eq!(data.camera_name().as_deref(), Some("Acme Camera X"));
            assert_eq!(data.date_taken.as_deref(), Some("2024-05-06 07:08:09"));
            assert_eq!(data.exposure_time.as_deref(), Some("1/125 s"));
            assert_eq!(data.f_number.as_deref(), Some("f/2.8"));
            assert_eq!(data.iso.as_deref(), Some("ISO 400"));
            assert_eq!(data.focal_length.as_deref(), Some("50 mm"));
            assert_eq!(data.lens_model.as_deref(), Some("Acme 50mm"));
            assert_eq!(data.flash.as_deref(), Some("Fired"));
            assert_eq!(data.white_balance.as_deref(), Some("Auto"));
            assert_eq!(data.width, Some(4000));
            assert_eq!(data.height, Some(3000));
            assert!(!data.is_empty());
        }
    }

    #[test]
    fn parses_big_endian_tiff() {
        let mut tiff = new_tiff(Endian::Big);
        append_ifd(
            &mut tiff,
            Endian::Big,
            &[
                (0x0100, TestValue::Long(1200)),
                (0x0101, TestValue::Long(800)),
                (0x010F, TestValue::Ascii("BigCam")),
                (0x0112, TestValue::Short(6)),
            ],
            0,
        );
        let data = parse(&tiff);
        assert_eq!(data.make.as_deref(), Some("BigCam"));
        assert_eq!(data.orientation.as_deref(), Some("Rotate 90° CW"));
        assert_eq!(data.width, Some(1200));
        assert_eq!(data.height, Some(800));
    }

    #[test]
    fn ignores_missing_or_malformed_metadata() {
        assert!(parse(b"not an image").is_empty());
        assert!(parse(&[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x02]).is_empty());
        assert!(parse(b"II*\0\x08\0\0\0\xff\xff").is_empty());
        assert_eq!(ExifData::default().camera_name(), None);
    }

    #[test]
    fn formats_exposure_and_camera_names() {
        assert_eq!(format_exposure(1, 125).as_deref(), Some("1/125 s"));
        assert_eq!(format_exposure(2, 1).as_deref(), Some("2 s"));
        assert_eq!(format_exposure(13, 10).as_deref(), Some("1.3 s"));
        let data = ExifData {
            make: Some("Canon".into()),
            model: Some("Canon EOS R5".into()),
            ..Default::default()
        };
        assert_eq!(data.camera_name().as_deref(), Some("Canon EOS R5"));
        let data = ExifData {
            make: Some("Canon".into()),
            model: Some("EOS R5".into()),
            ..Default::default()
        };
        assert_eq!(data.camera_name().as_deref(), Some("Canon EOS R5"));
    }
}
