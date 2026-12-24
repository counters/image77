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

fn owned_cow(value: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(value.into_owned())
}
