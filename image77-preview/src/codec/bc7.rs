//! Minimal BC7 (BPTC) encoder and test decoder.
//!
//! The encoder uses BC7 mode 6 only: one subset, four-bit indices, seven-bit channels with a
//! per-endpoint parity bit, and full alpha. Mode 6 keeps the implementation small while still
//! representing every RGBA8 endpoint exactly enough for thumbnails. The decoder handles mode 6
//! blocks and is used by tests and callers that need RGBA readback.

use super::CodecError;
use crate::identity::PreviewFormat;

/// BC7 four-bit interpolation weights out of 64.
const WEIGHTS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

fn expected_len(width: u32, height: u32) -> Result<usize, CodecError> {
    PreviewFormat::Bc7
        .encoded_len(width, height)
        .ok_or(CodecError::InvalidDimensions { width, height })
}

struct BitWriter {
    bits: u128,
    pos: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self { bits: 0, pos: 0 }
    }

    fn write(&mut self, value: u32, count: u32) {
        debug_assert!(count <= 32);
        debug_assert!(self.pos + count <= 128);
        if count == 0 {
            return;
        }
        let mask = (1u128 << count) - 1;
        self.bits |= (u128::from(value) & mask) << self.pos;
        self.pos += count;
    }

    fn finish(self) -> [u8; 16] {
        self.bits.to_le_bytes()
    }
}

fn quantize_endpoint(value: [i32; 4], parity: i32) -> ([u32; 4], [u8; 4]) {
    let mut seven = [0u32; 4];
    let mut eight = [0u8; 4];
    for channel in 0..4 {
        let wanted = value[channel].clamp(0, 255);
        let k = ((wanted - parity) as f32 / 2.0).round().clamp(0.0, 127.0) as i32;
        let expanded = 2 * k + parity;
        seven[channel] = k as u32;
        eight[channel] = expanded.clamp(0, 255) as u8;
    }
    (seven, eight)
}

fn interpolate(a: u8, b: u8, weight: i32) -> i32 {
    ((64 - weight) * i32::from(a) + weight * i32::from(b) + 32) >> 6
}

struct Candidate {
    p0: u8,
    p1: u8,
    seven0: [u32; 4],
    seven1: [u32; 4],
    eight0: [u8; 4],
    eight1: [u8; 4],
    indices: [u8; 16],
    error: u64,
}

fn endpoint_pairs(block: &[[u8; 4]; 16]) -> [([i32; 4], [i32; 4]); 2] {
    let mut min = [255i32; 4];
    let mut max = [0i32; 4];
    for pixel in block {
        for channel in 0..4 {
            let value = i32::from(pixel[channel]);
            min[channel] = min[channel].min(value);
            max[channel] = max[channel].max(value);
        }
    }
    let mut far_a = [0i32; 4];
    let mut far_b = [0i32; 4];
    let mut best_distance = -1i64;
    for i in 0..16 {
        for j in (i + 1)..16 {
            let mut distance = 0i64;
            for channel in 0..4 {
                let delta = i32::from(block[i][channel]) - i32::from(block[j][channel]);
                distance += i64::from(delta) * i64::from(delta);
            }
            if distance > best_distance {
                best_distance = distance;
                for channel in 0..4 {
                    far_a[channel] = i32::from(block[i][channel]);
                    far_b[channel] = i32::from(block[j][channel]);
                }
            }
        }
    }
    if best_distance < 0 {
        far_a = min;
        far_b = max;
    }
    [(min, max), (far_a, far_b)]
}

fn evaluate_candidate(
    block: &[[u8; 4]; 16],
    low: [i32; 4],
    high: [i32; 4],
    p0: u8,
    p1: u8,
) -> Candidate {
    let (seven0, eight0) = quantize_endpoint(low, i32::from(p0));
    let (seven1, eight1) = quantize_endpoint(high, i32::from(p1));
    let mut indices = [0u8; 16];
    let mut error = 0u64;
    for (i, pixel) in block.iter().enumerate() {
        let mut best_index = 0u8;
        let mut best_error = u64::MAX;
        for (index, &weight) in WEIGHTS.iter().enumerate() {
            let mut current = 0u64;
            for channel in 0..4 {
                let value = interpolate(eight0[channel], eight1[channel], weight)
                    - i32::from(pixel[channel]);
                current += (value * value) as u64;
            }
            if current < best_error {
                best_error = current;
                best_index = index as u8;
            }
        }
        indices[i] = best_index;
        error += best_error;
    }
    Candidate {
        p0,
        p1,
        seven0,
        seven1,
        eight0,
        eight1,
        indices,
        error,
    }
}

fn encode_block(block: &[[u8; 4]; 16]) -> [u8; 16] {
    let pairs = endpoint_pairs(block);
    let mut best = evaluate_candidate(block, pairs[0].0, pairs[0].1, 0, 0);
    for (low, high) in pairs {
        for (p0, p1) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let candidate = evaluate_candidate(block, low, high, p0, p1);
            if candidate.error < best.error {
                best = candidate;
            }
        }
    }
    // The anchor texel (0) stores only three bits, so its index must be at most 7. Swapping
    // endpoints and mirroring every index preserves all interpolated values exactly.
    if best.indices[0] > 7 {
        std::mem::swap(&mut best.seven0, &mut best.seven1);
        std::mem::swap(&mut best.eight0, &mut best.eight1);
        std::mem::swap(&mut best.p0, &mut best.p1);
        for index in &mut best.indices {
            *index = 15 - *index;
        }
    }

    let mut writer = BitWriter::new();
    // Mode 6: six zero bits followed by a one bit (bit 6).
    writer.write(0b100_0000, 7);
    // Partition, rotation and index selection are all zero-width in mode 6.
    for channel in 0..4 {
        writer.write(best.seven0[channel], 7);
        writer.write(best.seven1[channel], 7);
    }
    writer.write(u32::from(best.p0), 1);
    writer.write(u32::from(best.p1), 1);
    writer.write(u32::from(best.indices[0]), 3);
    for &index in &best.indices[1..] {
        writer.write(u32::from(index), 4);
    }
    writer.finish()
}

/// Encodes straight-alpha RGBA8 pixels into BC7 blocks.
pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, CodecError> {
    let expected = expected_len(width, height)?;
    let w = width as usize;
    let h = height as usize;
    let rgba_len = w
        .checked_mul(h)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(CodecError::InvalidDimensions { width, height })?;
    if rgba.len() != rgba_len {
        return Err(CodecError::InvalidLength {
            expected: rgba_len,
            actual: rgba.len(),
        });
    }
    let blocks_x = w.div_ceil(4);
    let blocks_y = h.div_ceil(4);
    let mut out = Vec::with_capacity(expected);
    let mut block = [[0u8; 4]; 16];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            for y in 0..4 {
                let sy = (by * 4 + y).min(h - 1);
                for x in 0..4 {
                    let sx = (bx * 4 + x).min(w - 1);
                    let offset = (sy * w + sx) * 4;
                    block[y * 4 + x].copy_from_slice(&rgba[offset..offset + 4]);
                }
            }
            out.extend_from_slice(&encode_block(&block));
        }
    }
    debug_assert_eq!(out.len(), expected);
    Ok(out)
}

struct BitReader<'a> {
    bytes: &'a [u8],
    pos: u32,
}

impl BitReader<'_> {
    fn read(&mut self, count: u32) -> u32 {
        let mut value = 0u32;
        for bit in 0..count {
            let index = (self.pos + bit) as usize;
            let byte = self.bytes[index / 8];
            value |= u32::from((byte >> (index % 8)) & 1) << bit;
        }
        self.pos += count;
        value
    }
}

fn decode_block(block: &[u8; 16], out: &mut [[u8; 4]; 16]) -> bool {
    let mode_bits = u8::from_le_bytes([block[0]]);
    if mode_bits == 0 || mode_bits.trailing_zeros() != 6 {
        return false;
    }
    let mut reader = BitReader {
        bytes: block,
        pos: 7,
    };
    let mut seven = [[0u32; 4]; 2];
    for channel in 0..4 {
        for endpoint in &mut seven {
            endpoint[channel] = reader.read(7);
        }
    }
    let p = [reader.read(1), reader.read(1)];
    let mut endpoints = [[0u8; 4]; 2];
    for e in 0..2 {
        for channel in 0..4 {
            endpoints[e][channel] = ((seven[e][channel] << 1) | p[e]) as u8;
        }
    }
    let mut indices = [0u8; 16];
    indices[0] = reader.read(3) as u8;
    for index in &mut indices[1..] {
        *index = reader.read(4) as u8;
    }
    for i in 0..16 {
        let weight = WEIGHTS[usize::from(indices[i])];
        for channel in 0..4 {
            out[i][channel] =
                interpolate(endpoints[0][channel], endpoints[1][channel], weight) as u8;
        }
    }
    true
}

/// Decodes BC7 mode 6 blocks into straight-alpha RGBA8 pixels.
///
/// Unsupported block modes are returned as transparent black texels.
pub fn decode(width: u32, height: u32, blocks: &[u8]) -> Result<Vec<u8>, CodecError> {
    let expected = expected_len(width, height)?;
    if blocks.len() != expected {
        return Err(CodecError::InvalidLength {
            expected,
            actual: blocks.len(),
        });
    }
    let w = width as usize;
    let h = height as usize;
    let blocks_x = w.div_ceil(4);
    let blocks_y = h.div_ceil(4);
    let mut out = vec![0u8; w * h * 4];
    let mut decoded = [[0u8; 4]; 16];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let offset = (by * blocks_x + bx) * 16;
            let mut block = [0u8; 16];
            block.copy_from_slice(&blocks[offset..offset + 16]);
            if !decode_block(&block, &mut decoded) {
                decoded = [[0u8; 4]; 16];
            }
            let cols = (w - bx * 4).min(4);
            let rows = (h - by * 4).min(4);
            for y in 0..rows {
                for x in 0..cols {
                    let dst = ((by * 4 + y) * w + bx * 4 + x) * 4;
                    out[dst..dst + 4].copy_from_slice(&decoded[y * 4 + x]);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip_4x4(pixels: [[u8; 4]; 16], tolerance: i16) {
        let mut rgba = Vec::with_capacity(64);
        for pixel in pixels {
            rgba.extend_from_slice(&pixel);
        }
        let blocks = encode(4, 4, &rgba).unwrap();
        assert_eq!(blocks.len(), 16);
        assert_ne!(blocks[0], 0);
        let decoded = decode(4, 4, &blocks).unwrap();
        for (original, actual) in pixels.iter().zip(decoded.as_chunks::<4>().0) {
            for channel in 0..4 {
                let diff = i16::from(original[channel]) - i16::from(actual[channel]);
                assert!(diff.abs() <= tolerance, "{original:?} vs {actual:?}");
            }
        }
    }

    #[test]
    fn mode6_round_trip_preserves_smooth_gradients_and_alpha() {
        let mut smooth = [[0u8; 4]; 16];
        let mut alpha = [[0u8; 4]; 16];
        for i in 0..16u8 {
            let t = i * 17;
            smooth[usize::from(i)] = [t, t / 2, t / 4, 255];
            alpha[usize::from(i)] = [10, 20, 30, t];
        }
        round_trip_4x4(smooth, 6);
        round_trip_4x4(alpha, 6);
    }

    #[test]
    fn mode6_round_trip_preserves_two_color_blocks() {
        let mut pixels = [[0u8; 4]; 16];
        for (index, pixel) in pixels.iter_mut().enumerate() {
            *pixel = if index % 2 == 0 {
                [240, 20, 10, 255]
            } else {
                [10, 30, 230, 255]
            };
        }
        round_trip_4x4(pixels, 3);
    }

    #[test]
    fn encodes_partial_blocks_by_replicating_edge_pixels() {
        let width = 7u32;
        let height = 5u32;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[80, 120, 200, 255]);
        }
        let blocks = encode(width, height, &rgba).unwrap();
        assert_eq!(blocks.len(), expected_len(width, height).unwrap());
        let decoded = decode(width, height, &blocks).unwrap();
        assert_eq!(decoded.len(), rgba.len());
        for (original, actual) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(decoded.as_chunks::<4>().0)
        {
            for channel in 0..4 {
                let diff = i16::from(original[channel]) - i16::from(actual[channel]);
                assert!(diff.abs() <= 1, "{original:?} vs {actual:?}");
            }
        }
    }

    #[test]
    fn solid_color_is_within_one_level() {
        let rgba = [12u8, 34, 200, 255].repeat(16);
        let blocks = encode(4, 4, &rgba).unwrap();
        let decoded = decode(4, 4, &blocks).unwrap();
        for (original, actual) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(decoded.as_chunks::<4>().0)
        {
            for channel in 0..4 {
                let diff = i16::from(original[channel]) - i16::from(actual[channel]);
                assert!(diff.abs() <= 1, "{original:?} vs {actual:?}");
            }
        }
    }

    #[test]
    fn rejects_bad_lengths_and_zero_dimensions() {
        assert_eq!(
            encode(0, 4, &[]),
            Err(CodecError::InvalidDimensions {
                width: 0,
                height: 4
            })
        );
        assert!(matches!(
            encode(4, 4, &[0; 4]),
            Err(CodecError::InvalidLength { .. })
        ));
        assert!(matches!(
            decode(4, 4, &[0; 8]),
            Err(CodecError::InvalidLength { .. })
        ));
    }
}
