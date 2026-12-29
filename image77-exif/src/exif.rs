//! TIFF EXIF IFD parsing.

mod reader;

use std::borrow::Cow;

use self::reader::{Entry, Reader};
use crate::metadata::{
    Aperture, ExifDate, ExifPhotoData, ExposureBias, ExposureProgram, ExposureTime, Flash,
    FocalLength, MeteringMode, Orientation, WhiteBalance,
};

const MAX_IFDS: usize = 8;

pub(crate) fn parse(data: &[u8]) -> Option<ExifPhotoData<'_>> {
    let reader = Reader::new(data)?;
    let ifd0 = reader.ifd0()?;
    let mut parser = Parser::default();
    let mut queue = [0u32; MAX_IFDS];
    let mut pending = 1;
    queue[0] = u32::try_from(ifd0).ok()?;
    let mut visited = [0u32; MAX_IFDS];
    let mut visited_len = 0;
    while pending > 0 {
        pending -= 1;
        let offset = queue[pending];
        if offset == 0 || visited[..visited_len].contains(&offset) {
            continue;
        }
        if visited_len == visited.len() {
            break;
        }
        visited[visited_len] = offset;
        visited_len += 1;
        parse_ifd(
            &reader,
            offset as usize,
            &mut parser,
            &mut queue,
            &mut pending,
        );
    }
    (!parser.photo.is_empty()).then_some(parser.photo)
}

fn parse_ifd<'a>(
    reader: &Reader<'a>,
    offset: usize,
    parser: &mut Parser<'a>,
    queue: &mut [u32; MAX_IFDS],
    pending: &mut usize,
) {
    let Some(count) = reader.entry_count(offset) else {
        return;
    };
    let Some(entries_start) = offset.checked_add(2) else {
        return;
    };
    for index in 0..count {
        let Some(entry_offset) = entries_start.checked_add(index * 12) else {
            break;
        };
        let Some(entry) = reader.entry(entry_offset) else {
            continue;
        };
        if entry.tag == 0x8769 {
            let Some(sub_ifd) = entry.unsigned() else {
                continue;
            };
            if sub_ifd > 0 && *pending < queue.len() && !queue[..*pending].contains(&sub_ifd) {
                queue[*pending] = sub_ifd;
                *pending += 1;
            }
            continue;
        }
        parser.apply(&entry);
    }
}

#[derive(Default)]
struct Parser<'a> {
    photo: ExifPhotoData<'a>,
    date_priority: u8,
    offset_priority: u8,
}

impl<'a> Parser<'a> {
    fn apply(&mut self, entry: &Entry<'a>) {
        match entry.tag {
            0x0100 | 0xA002 => {
                if let Some(value) = entry.unsigned() {
                    self.photo.width = Some(value);
                }
            }
            0x0101 | 0xA003 => {
                if let Some(value) = entry.unsigned() {
                    self.photo.height = Some(value);
                }
            }
            0x010F => self.photo.make = text(entry.value),
            0x0110 => self.photo.model = text(entry.value),
            0x0112 => {
                self.photo.orientation = entry.unsigned().map(Orientation::from_code);
            }
            0x0131 => self.photo.software = text(entry.value),
            0x0132 => self.set_date(entry.value, 1),
            0x013B => self.photo.artist = text(entry.value),
            0x8298 => self.photo.copyright = text(entry.value),
            0x829A => {
                self.photo.exposure_time = entry
                    .rational()
                    .filter(|value| value.numerator > 0 && value.denominator > 0)
                    .map(ExposureTime);
            }
            0x829D => {
                self.photo.f_number = entry
                    .rational()
                    .filter(|value| value.numerator > 0 && value.denominator > 0)
                    .map(Aperture);
            }
            0x8822 => {
                self.photo.exposure_program = entry.unsigned().map(ExposureProgram::from_code);
            }
            0x8827 | 0x8833 => {
                self.photo.iso = entry.unsigned().filter(|&value| value > 0);
            }
            0x9003 => self.set_date(entry.value, 2),
            0x9010 => self.set_offset(entry.value, 1),
            0x9011 => self.set_offset(entry.value, 3),
            0x9012 => self.set_offset(entry.value, 2),
            0x9204 => {
                self.photo.exposure_bias = entry
                    .signed_rational()
                    .filter(|value| value.denominator != 0)
                    .map(ExposureBias);
            }
            0x9207 => {
                self.photo.metering_mode = entry.unsigned().map(MeteringMode::from_code);
            }
            0x9209 => self.photo.flash = entry.unsigned().map(Flash),
            0x920A => {
                self.photo.focal_length = entry
                    .rational()
                    .filter(|value| value.numerator > 0 && value.denominator > 0)
                    .map(FocalLength);
            }
            0xA403 => {
                self.photo.white_balance = entry.unsigned().map(WhiteBalance::from_code);
            }
            0xA405 => {
                self.photo.focal_length_35mm = entry.unsigned().filter(|&value| value > 0);
            }
            0xA434 => self.photo.lens_model = text(entry.value),
            _ => {}
        }
    }

    fn set_offset(&mut self, value: &'a [u8], priority: u8) {
        if priority <= self.offset_priority {
            return;
        }
        let Some(text) = text(value) else {
            return;
        };
        let Some(offset) = parse_utc_offset(&text) else {
            return;
        };
        self.photo.taken_utc_offset_minutes = Some(offset);
        self.offset_priority = priority;
    }

    fn set_date(&mut self, value: &'a [u8], priority: u8) {
        if priority <= self.date_priority {
            return;
        }
        let Some(text) = text(value) else {
            return;
        };
        let Some(date) = ExifDate::parse(&text) else {
            return;
        };
        self.photo.date_taken = Some(date);
        self.date_priority = priority;
    }
}

/// Reads an EXIF text value, borrowing valid UTF-8 directly from the input.
fn text(value: &[u8]) -> Option<Cow<'_, str>> {
    let end = value
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(value.len());
    let bytes = value[..end].trim_ascii();
    if bytes.is_empty() {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(Cow::Borrowed(text)),
        Err(_) => Some(Cow::Owned(
            bytes.iter().map(|&byte| char::from(byte)).collect(),
        )),
    }
}

/// Parses an EXIF `OffsetTime*` value (`±HH:MM`) into signed minutes east of UTC.
fn parse_utc_offset(text: &str) -> Option<i16> {
    let bytes = text.trim_ascii().as_bytes();
    if bytes.len() != 6 || bytes[3] != b':' {
        return None;
    }
    let sign = match bytes[0] {
        b'+' => 1i16,
        b'-' => -1i16,
        _ => return None,
    };
    let digits = |slice: &[u8]| -> Option<i16> {
        slice.iter().try_fold(0i16, |value, &byte| {
            byte.is_ascii_digit()
                .then_some(value * 10 + i16::from(byte - b'0'))
        })
    };
    let hours = digits(&bytes[1..3])?;
    let minutes = digits(&bytes[4..6])?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 60 + minutes))
}
