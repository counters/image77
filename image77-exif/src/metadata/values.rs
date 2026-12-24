//! Typed EXIF values and their display formatting.

use std::fmt::{self, Write as _};

/// An unsigned rational number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rational {
    /// Numerator.
    pub numerator: u32,
    /// Denominator.
    pub denominator: u32,
}

/// A signed rational number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignedRational {
    /// Numerator.
    pub numerator: i32,
    /// Denominator.
    pub denominator: i32,
}

/// Shutter speed, displayed as `1/125 s`, `2 s`, or `1.3 s`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExposureTime(pub Rational);

/// Lens aperture, displayed as `f/2.8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aperture(pub Rational);

/// Focal length in millimeters, displayed as `50 mm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocalLength(pub Rational);

/// Exposure compensation in EV, displayed as `+0.3 EV`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExposureBias(pub SignedRational);

/// Capture date and time from an EXIF date tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExifDate {
    /// Four-digit year.
    pub year: u16,
    /// Month from 1 to 12.
    pub month: u8,
    /// Day of the month.
    pub day: u8,
    /// Hour from 0 to 23.
    pub hour: u8,
    /// Minute from 0 to 59.
    pub minute: u8,
    /// Second from 0 to 60.
    pub second: u8,
}

impl ExifDate {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() < 19
            || !matches!(bytes[4], b':' | b'-')
            || !matches!(bytes[7], b':' | b'-')
            || !matches!(bytes[10], b' ' | b'T')
            || bytes[13] != b':'
            || bytes[16] != b':'
        {
            return None;
        }
        let year = digits(&bytes[0..4])? as u16;
        let month = digits(&bytes[5..7])? as u8;
        let day = digits(&bytes[8..10])? as u8;
        let hour = digits(&bytes[11..13])? as u8;
        let minute = digits(&bytes[14..16])? as u8;
        let second = digits(&bytes[17..19])? as u8;
        (1..=12)
            .contains(&month)
            .then_some(())
            .filter(|()| (1..=31).contains(&day))
            .filter(|()| hour <= 23 && minute <= 59 && second <= 60)?;
        Some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }
}

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |value, &byte| {
        byte.is_ascii_digit()
            .then_some(value * 10 + u32::from(byte - b'0'))
    })
}

impl fmt::Display for ExifDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

impl fmt::Display for ExposureTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (numerator, denominator) = (self.0.numerator, self.0.denominator);
        if numerator == 0 || denominator == 0 {
            return f.write_str("0 s");
        }
        let value = f64::from(numerator) / f64::from(denominator);
        if value < 1.0 {
            let reciprocal = (f64::from(denominator) / f64::from(numerator))
                .round()
                .max(1.0) as i64;
            return write!(f, "1/{reciprocal} s");
        }
        if (value - value.round()).abs() < 0.05 {
            return write!(f, "{} s", value.round() as i64);
        }
        write_trimmed_decimal(f, value, 1)?;
        f.write_str(" s")
    }
}

impl fmt::Display for Aperture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.denominator == 0 {
            return f.write_str("f/0");
        }
        f.write_str("f/")?;
        write_trimmed_decimal(
            f,
            f64::from(self.0.numerator) / f64::from(self.0.denominator),
            1,
        )
    }
}

impl fmt::Display for FocalLength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.denominator == 0 {
            return f.write_str("0 mm");
        }
        write_trimmed_decimal(
            f,
            f64::from(self.0.numerator) / f64::from(self.0.denominator),
            1,
        )?;
        f.write_str(" mm")
    }
}

impl fmt::Display for ExposureBias {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (numerator, denominator) = (self.0.numerator, self.0.denominator);
        if denominator == 0 {
            return f.write_str("0 EV");
        }
        let value = f64::from(numerator) / f64::from(denominator);
        if value > 0.0 {
            f.write_str("+")?;
        }
        write_trimmed_decimal(f, value, 1)?;
        f.write_str(" EV")
    }
}

struct StackBuffer {
    bytes: [u8; 48],
    len: usize,
}

impl StackBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0; 48],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl fmt::Write for StackBuffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        let target = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        target.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

fn write_trimmed_decimal(f: &mut fmt::Formatter<'_>, value: f64, decimals: usize) -> fmt::Result {
    let value = if value == 0.0 { 0.0 } else { value };
    let mut buffer = StackBuffer::new();
    write!(buffer, "{value:.decimals$}")?;
    let mut text = buffer.as_str();
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.');
    }
    if text == "-0" {
        text = "0";
    }
    f.write_str(text)
}

/// Image orientation tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// Normal orientation.
    Normal,
    /// Mirrored horizontally.
    MirrorHorizontal,
    /// Rotated by 180 degrees.
    Rotate180,
    /// Mirrored vertically.
    MirrorVertical,
    /// Mirrored horizontally and rotated by 270 degrees clockwise.
    MirrorHorizontalRotate270Cw,
    /// Rotated by 90 degrees clockwise.
    Rotate90Cw,
    /// Mirrored horizontally and rotated by 90 degrees clockwise.
    MirrorHorizontalRotate90Cw,
    /// Rotated by 270 degrees clockwise.
    Rotate270Cw,
    /// An orientation code outside the EXIF specification.
    Unknown(u32),
}

impl Orientation {
    pub(crate) const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Normal,
            2 => Self::MirrorHorizontal,
            3 => Self::Rotate180,
            4 => Self::MirrorVertical,
            5 => Self::MirrorHorizontalRotate270Cw,
            6 => Self::Rotate90Cw,
            7 => Self::MirrorHorizontalRotate90Cw,
            8 => Self::Rotate270Cw,
            other => Self::Unknown(other),
        }
    }
}

impl fmt::Display for Orientation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Normal => "Normal",
            Self::MirrorHorizontal => "Mirror horizontal",
            Self::Rotate180 => "Rotate 180°",
            Self::MirrorVertical => "Mirror vertical",
            Self::MirrorHorizontalRotate270Cw => "Mirror horizontal, rotate 270° CW",
            Self::Rotate90Cw => "Rotate 90° CW",
            Self::MirrorHorizontalRotate90Cw => "Mirror horizontal, rotate 90° CW",
            Self::Rotate270Cw => "Rotate 270° CW",
            Self::Unknown(_) => "Unknown",
        })
    }
}

/// Exposure program mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExposureProgram {
    /// Program was not defined.
    NotDefined,
    /// Manual exposure.
    Manual,
    /// Automatic program exposure.
    Program,
    /// Aperture priority.
    AperturePriority,
    /// Shutter priority.
    ShutterPriority,
    /// Creative program.
    Creative,
    /// Action program.
    Action,
    /// Portrait program.
    Portrait,
    /// Landscape program.
    Landscape,
    /// A mode outside the EXIF specification.
    Other(u32),
}

impl ExposureProgram {
    pub(crate) const fn from_code(code: u32) -> Self {
        match code {
            0 => Self::NotDefined,
            1 => Self::Manual,
            2 => Self::Program,
            3 => Self::AperturePriority,
            4 => Self::ShutterPriority,
            5 => Self::Creative,
            6 => Self::Action,
            7 => Self::Portrait,
            8 => Self::Landscape,
            other => Self::Other(other),
        }
    }
}

impl fmt::Display for ExposureProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotDefined => "Not defined",
            Self::Manual => "Manual",
            Self::Program => "Program",
            Self::AperturePriority => "Aperture priority",
            Self::ShutterPriority => "Shutter priority",
            Self::Creative => "Creative",
            Self::Action => "Action",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
            Self::Other(_) => "Other",
        })
    }
}

/// Light metering mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeteringMode {
    /// Metering mode is unknown.
    Unknown,
    /// Average metering.
    Average,
    /// Center-weighted metering.
    CenterWeighted,
    /// Spot metering.
    Spot,
    /// Multi-spot metering.
    MultiSpot,
    /// Pattern metering.
    Pattern,
    /// Partial metering.
    Partial,
    /// A mode outside the EXIF specification.
    Other(u32),
}

impl MeteringMode {
    pub(crate) const fn from_code(code: u32) -> Self {
        match code {
            0 => Self::Unknown,
            1 => Self::Average,
            2 => Self::CenterWeighted,
            3 => Self::Spot,
            4 => Self::MultiSpot,
            5 => Self::Pattern,
            6 => Self::Partial,
            other => Self::Other(other),
        }
    }
}

impl fmt::Display for MeteringMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unknown => "Unknown",
            Self::Average => "Average",
            Self::CenterWeighted => "Center-weighted",
            Self::Spot => "Spot",
            Self::MultiSpot => "Multi-spot",
            Self::Pattern => "Pattern",
            Self::Partial => "Partial",
            Self::Other(_) => "Other",
        })
    }
}

/// White balance mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteBalance {
    /// Automatic white balance.
    Auto,
    /// Manual white balance.
    Manual,
    /// A code outside the EXIF specification.
    Unknown(u32),
}

impl WhiteBalance {
    pub(crate) const fn from_code(code: u32) -> Self {
        match code {
            0 => Self::Auto,
            1 => Self::Manual,
            other => Self::Unknown(other),
        }
    }
}

impl fmt::Display for WhiteBalance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "Auto",
            Self::Manual => "Manual",
            Self::Unknown(_) => "Unknown",
        })
    }
}

/// Flash status and mode bit field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flash(
    /// Raw EXIF flash value.
    pub u32,
);

impl fmt::Display for Flash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.0;
        f.write_str(match code {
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
        })
    }
}
