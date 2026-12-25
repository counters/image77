//! Raw straight-alpha sRGB RGBA8 preview codec.

use super::CodecError;
use crate::identity::PreviewFormat;

fn expected_len(width: u32, height: u32) -> Result<usize, CodecError> {
    PreviewFormat::Rgba8
        .encoded_len(width, height)
        .ok_or(CodecError::InvalidDimensions { width, height })
}

/// Validates and copies straight-alpha RGBA8 pixels.
pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, CodecError> {
    let expected = expected_len(width, height)?;
    if rgba.len() != expected {
        return Err(CodecError::InvalidLength {
            expected,
            actual: rgba.len(),
        });
    }
    Ok(rgba.to_vec())
}

/// Validates raw RGBA8 preview bytes and returns a copy.
pub fn decode(width: u32, height: u32, bytes: &[u8]) -> Result<Vec<u8>, CodecError> {
    encode(width, height, bytes)
}
