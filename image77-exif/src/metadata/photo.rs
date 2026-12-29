//! Camera and photograph metadata.

use std::borrow::Cow;

use super::values::{
    Aperture, ExifDate, ExposureBias, ExposureProgram, ExposureTime, Flash, FocalLength,
    MeteringMode, Orientation, WhiteBalance,
};

/// EXIF fields of a photograph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifPhotoData<'a> {
    /// Camera manufacturer.
    pub make: Option<Cow<'a, str>>,
    /// Camera model.
    pub model: Option<Cow<'a, str>>,
    /// Lens model.
    pub lens_model: Option<Cow<'a, str>>,
    /// Capture date and time.
    pub date_taken: Option<ExifDate>,
    /// Offset of the recorded local capture time from UTC, in minutes east of UTC.
    pub taken_utc_offset_minutes: Option<i16>,
    /// Shutter speed.
    pub exposure_time: Option<ExposureTime>,
    /// Lens aperture.
    pub f_number: Option<Aperture>,
    /// ISO sensitivity.
    pub iso: Option<u32>,
    /// Focal length.
    pub focal_length: Option<FocalLength>,
    /// 35 mm equivalent focal length in millimeters.
    pub focal_length_35mm: Option<u32>,
    /// Exposure compensation.
    pub exposure_bias: Option<ExposureBias>,
    /// Flash status and mode.
    pub flash: Option<Flash>,
    /// White balance mode.
    pub white_balance: Option<WhiteBalance>,
    /// Light metering mode.
    pub metering_mode: Option<MeteringMode>,
    /// Exposure program.
    pub exposure_program: Option<ExposureProgram>,
    /// Software that produced the file.
    pub software: Option<Cow<'a, str>>,
    /// Artist tag.
    pub artist: Option<Cow<'a, str>>,
    /// Copyright tag.
    pub copyright: Option<Cow<'a, str>>,
    /// Image orientation.
    pub orientation: Option<Orientation>,
    /// Pixel width recorded in EXIF, when present.
    pub width: Option<u32>,
    /// Pixel height recorded in EXIF, when present.
    pub height: Option<u32>,
}

impl ExifPhotoData<'_> {
    /// Returns `true` when no photo metadata fields were found.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// Combines manufacturer and model into one display string.
    pub fn camera_name(&self) -> Option<Cow<'_, str>> {
        match (&self.make, &self.model) {
            (Some(make), Some(model)) => {
                let starts_with_make = model
                    .as_bytes()
                    .get(..make.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(make.as_bytes()));
                if starts_with_make {
                    Some(Cow::Borrowed(model.as_ref()))
                } else {
                    Some(Cow::Owned(format!("{make} {model}")))
                }
            }
            (Some(make), None) => Some(Cow::Borrowed(make.as_ref())),
            (None, Some(model)) => Some(Cow::Borrowed(model.as_ref())),
            (None, None) => None,
        }
    }
}

impl ExifPhotoData<'_> {
    /// Converts all borrowed text into owned strings.
    pub fn into_owned(self) -> ExifPhotoData<'static> {
        ExifPhotoData {
            make: self.make.map(owned_cow),
            model: self.model.map(owned_cow),
            lens_model: self.lens_model.map(owned_cow),
            date_taken: self.date_taken,
            taken_utc_offset_minutes: self.taken_utc_offset_minutes,
            exposure_time: self.exposure_time,
            f_number: self.f_number,
            iso: self.iso,
            focal_length: self.focal_length,
            focal_length_35mm: self.focal_length_35mm,
            exposure_bias: self.exposure_bias,
            flash: self.flash,
            white_balance: self.white_balance,
            metering_mode: self.metering_mode,
            exposure_program: self.exposure_program,
            software: self.software.map(owned_cow),
            artist: self.artist.map(owned_cow),
            copyright: self.copyright.map(owned_cow),
            orientation: self.orientation,
            width: self.width,
            height: self.height,
        }
    }
}

impl<'a> ExifPhotoData<'a> {
    /// Fills fields that are missing in `self` from `fallback`.
    pub(crate) fn fill_missing(&mut self, fallback: ExifPhotoData<'a>) {
        if self.make.is_none() {
            self.make = fallback.make;
        }
        if self.model.is_none() {
            self.model = fallback.model;
        }
        if self.lens_model.is_none() {
            self.lens_model = fallback.lens_model;
        }
        if self.date_taken.is_none() {
            self.date_taken = fallback.date_taken;
        }
        if self.taken_utc_offset_minutes.is_none() {
            self.taken_utc_offset_minutes = fallback.taken_utc_offset_minutes;
        }
        if self.exposure_time.is_none() {
            self.exposure_time = fallback.exposure_time;
        }
        if self.f_number.is_none() {
            self.f_number = fallback.f_number;
        }
        if self.iso.is_none() {
            self.iso = fallback.iso;
        }
        if self.focal_length.is_none() {
            self.focal_length = fallback.focal_length;
        }
        if self.focal_length_35mm.is_none() {
            self.focal_length_35mm = fallback.focal_length_35mm;
        }
        if self.exposure_bias.is_none() {
            self.exposure_bias = fallback.exposure_bias;
        }
        if self.flash.is_none() {
            self.flash = fallback.flash;
        }
        if self.white_balance.is_none() {
            self.white_balance = fallback.white_balance;
        }
        if self.metering_mode.is_none() {
            self.metering_mode = fallback.metering_mode;
        }
        if self.exposure_program.is_none() {
            self.exposure_program = fallback.exposure_program;
        }
        if self.software.is_none() {
            self.software = fallback.software;
        }
        if self.artist.is_none() {
            self.artist = fallback.artist;
        }
        if self.copyright.is_none() {
            self.copyright = fallback.copyright;
        }
        if self.orientation.is_none() {
            self.orientation = fallback.orientation;
        }
        if self.width.is_none() {
            self.width = fallback.width;
        }
        if self.height.is_none() {
            self.height = fallback.height;
        }
    }
}

fn owned_cow(value: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(value.into_owned())
}
