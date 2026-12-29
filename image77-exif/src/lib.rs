//! EXIF and AI generation metadata parser for JPEG, PNG, WebP, TIFF, HEIC, AVIF,
//! and Canon CR3.
//!
//! The crate performs no filesystem or network I/O. Callers provide image
//! bytes and receive metadata that borrows from those bytes whenever possible.
//! Compressed or escaped text is decoded into owned strings.
//!
//! ```
//! let png = [
//!     b"\x89PNG\r\n\x1a\n",
//!     &[0, 0, 0, 30][..],
//!     b"tEXtparameters\0cobalt fern at noon",
//!     &[0, 0, 0, 0],
//!     &[0, 0, 0, 0],
//!     b"IEND",
//!     &[0, 0, 0, 0],
//! ]
//! .concat();
//! let data = image77_exif::parse(&png).unwrap();
//! let image77_exif::ExifData::AiGen(ai) = data else {
//!     panic!("expected AI metadata");
//! };
//! assert_eq!(ai.prompt.as_deref(), Some("cobalt fern at noon"));
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod ai;
mod container;
mod exif;
mod metadata;
mod parse;
mod range;

pub use metadata::{
    Aperture, ExifAiGenData, ExifData, ExifDate, ExifPhotoData, ExposureBias, ExposureProgram,
    ExposureTime, Flash, FocalLength, MeteringMode, Orientation, Rational, SignedRational,
    WhiteBalance,
};
pub use parse::parse;
pub use range::{RangeSource, parse_ranges};
