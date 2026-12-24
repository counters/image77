//! Parsed metadata models.

mod ai_generated;
mod photo;
mod values;

pub use ai_generated::ExifAiGenData;
pub use photo::ExifPhotoData;
pub use values::{
    Aperture, ExifDate, ExposureBias, ExposureProgram, ExposureTime, Flash, FocalLength,
    MeteringMode, Orientation, Rational, SignedRational, WhiteBalance,
};

/// Metadata recovered from an image.
///
/// A file describes either a photograph or an AI-generated image, so the two
/// kinds of metadata are mutually exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum ExifData<'a> {
    /// Camera and capture metadata.
    Photo(ExifPhotoData<'a>),
    /// AI image generation metadata.
    AiGen(ExifAiGenData<'a>),
}

impl ExifData<'_> {
    /// Converts all borrowed text into owned strings.
    pub fn into_owned(self) -> ExifData<'static> {
        match self {
            Self::Photo(photo) => ExifData::Photo(photo.into_owned()),
            Self::AiGen(ai) => ExifData::AiGen(ai.into_owned()),
        }
    }
}
