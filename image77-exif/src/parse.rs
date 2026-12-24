//! Entry point and aggregation of metadata sources.

use std::borrow::Cow;

use crate::ai::{self, SourceKind};
use crate::container;
use crate::exif;
use crate::metadata::{ExifAiGenData, ExifData};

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
    exif: Option<&'a [u8]>,
    ai: Option<(u8, ExifAiGenData<'a>)>,
}

impl<'a> Collector<'a> {
    pub(crate) fn add_exif(&mut self, data: &'a [u8]) {
        if self.exif.is_none() {
            self.exif = Some(data);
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
        exif::parse(self.exif?).map(ExifData::Photo)
    }
}
