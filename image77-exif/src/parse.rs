//! Entry point and aggregation of metadata sources.

use std::borrow::Cow;

use crate::ai::{self, SourceKind};
use crate::container;
use crate::exif;
use crate::metadata::{ExifAiGenData, ExifData, ExifPhotoData};

/// Parses metadata from complete or leading image bytes.
///
/// The parser is tolerant: missing, unsupported, or malformed metadata returns
/// `None`. The returned data borrows from `bytes` whenever no decoding is
/// required.
pub fn parse(bytes: &[u8]) -> Option<ExifData<'_>> {
    container::parse(bytes)
}

/// Collects metadata found by container scanners and selects the result.
#[derive(Default)]
pub(crate) struct Collector<'a> {
    photo: Option<ExifPhotoData<'a>>,
    ai: Option<(u8, ExifAiGenData<'a>)>,
}

impl<'a> Collector<'a> {
    pub(crate) fn add_exif(&mut self, data: &'a [u8]) {
        if self.photo.is_none() {
            self.photo = exif::parse(data);
        }
    }

    /// Adds EXIF data that was decoded into a temporary owned buffer.
    pub(crate) fn add_exif_owned(&mut self, data: &[u8]) {
        if self.photo.is_none() {
            self.photo = exif::parse(data).map(ExifPhotoData::into_owned);
        }
    }

    pub(crate) fn add_photo(&mut self, photo: ExifPhotoData<'a>) {
        if self.photo.is_none() {
            self.photo = Some(photo);
        }
    }

    pub(crate) fn add_ai(&mut self, kind: SourceKind, text: Cow<'a, str>) {
        let rank = kind.rank();
        if self
            .ai
            .as_ref()
            .is_some_and(|(current, _)| *current >= rank)
        {
            return;
        }
        if let Some(data) = ai::parse(kind, text) {
            self.ai = Some((rank, data));
        }
    }

    pub(crate) fn finish(self) -> Option<ExifData<'a>> {
        if let Some((_, ai)) = self.ai {
            return Some(ExifData::AiGen(ai));
        }
        self.photo.map(ExifData::Photo)
    }
}
