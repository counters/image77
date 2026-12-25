//! Preview encoders and decoders.

pub mod bc7;
pub mod rgba8;

use std::fmt;

use crate::identity::PreviewFormat;

/// Errors returned by preview codecs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodecError {
    /// Image dimensions are zero or overflow the byte length calculation.
    InvalidDimensions {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// Input pixel or encoded byte length does not match the dimensions.
    InvalidLength {
        /// Expected byte length.
        expected: usize,
        /// Actual byte length.
        actual: usize,
    },
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid preview dimensions {width}x{height}")
            }
            Self::InvalidLength { expected, actual } => {
                write!(
                    f,
                    "invalid preview byte length: expected {expected}, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for CodecError {}

/// Encodes straight-alpha sRGB RGBA8 pixels into the selected preview format.
pub fn encode(
    format: PreviewFormat,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, CodecError> {
    match format {
        PreviewFormat::Bc7 => bc7::encode(width, height, rgba),
        PreviewFormat::Rgba8 => rgba8::encode(width, height, rgba),
    }
}

/// Decodes preview bytes into straight-alpha sRGB RGBA8 pixels.
pub fn decode(
    format: PreviewFormat,
    width: u32,
    height: u32,
    bytes: &[u8],
) -> Result<Vec<u8>, CodecError> {
    match format {
        PreviewFormat::Bc7 => bc7::decode(width, height, bytes),
        PreviewFormat::Rgba8 => rgba8::decode(width, height, bytes),
    }
}
