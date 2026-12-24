#![allow(dead_code)]

#[derive(Clone, Copy)]
pub enum Endian {
    Little,
    Big,
}

pub enum TestValue {
    Short(u16),
    Long(u32),
    Ascii(&'static str),
    RawAscii(&'static [u8]),
    UnsupportedType,
    Rational(u32, u32),
    SignedRational(i32, i32),
}

fn u16_bytes(value: u16, endian: Endian) -> [u8; 2] {
    match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    }
}

fn u32_bytes(value: u32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    }
}

fn i32_bytes(value: i32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    }
}

pub fn new_tiff(endian: Endian) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(match endian {
        Endian::Little => b"II",
        Endian::Big => b"MM",
    });
    bytes.extend_from_slice(&u16_bytes(42, endian));
    bytes.extend_from_slice(&u32_bytes(8, endian));
    bytes
}

pub fn append_ifd(
    bytes: &mut Vec<u8>,
    endian: Endian,
    entries: &[(u16, TestValue)],
    next_ifd: u32,
) -> usize {
    let start = bytes.len();
    let ifd_size = 2 + entries.len() * 12 + 4;
    let mut extra_cursor = start + ifd_size;
    let mut extra = Vec::new();
    bytes.extend_from_slice(&u16_bytes(entries.len() as u16, endian));
    for (tag, value) in entries {
        let (typ, count, inline, data): (u16, u32, Option<[u8; 4]>, Vec<u8>) = match value {
            TestValue::Short(value) => {
                let mut inline = [0u8; 4];
                inline[..2].copy_from_slice(&u16_bytes(*value, endian));
                (3, 1, Some(inline), Vec::new())
            }
            TestValue::Long(value) => (4, 1, Some(u32_bytes(*value, endian)), Vec::new()),
            TestValue::Ascii(text) => {
                let mut data = text.as_bytes().to_vec();
                data.push(0);
                let count = data.len() as u32;
                if data.len() <= 4 {
                    let mut inline = [0u8; 4];
                    inline[..data.len()].copy_from_slice(&data);
                    (2, count, Some(inline), Vec::new())
                } else {
                    (2, count, None, data)
                }
            }
            TestValue::RawAscii(raw) => {
                let data = raw.to_vec();
                let count = data.len() as u32;
                if data.len() <= 4 {
                    let mut inline = [0u8; 4];
                    inline[..data.len()].copy_from_slice(&data);
                    (2, count, Some(inline), Vec::new())
                } else {
                    (2, count, None, data)
                }
            }
            TestValue::UnsupportedType => (0xFF, 1, Some([0u8; 4]), Vec::new()),
            TestValue::Rational(num, den) => {
                let mut data = Vec::new();
                data.extend_from_slice(&u32_bytes(*num, endian));
                data.extend_from_slice(&u32_bytes(*den, endian));
                (5, 1, None, data)
            }
            TestValue::SignedRational(num, den) => {
                let mut data = Vec::new();
                data.extend_from_slice(&i32_bytes(*num, endian));
                data.extend_from_slice(&i32_bytes(*den, endian));
                (10, 1, None, data)
            }
        };
        bytes.extend_from_slice(&u16_bytes(*tag, endian));
        bytes.extend_from_slice(&u16_bytes(typ, endian));
        bytes.extend_from_slice(&u32_bytes(count, endian));
        if let Some(inline) = inline {
            bytes.extend_from_slice(&inline);
        } else {
            bytes.extend_from_slice(&u32_bytes(extra_cursor as u32, endian));
            extra.extend_from_slice(&data);
            extra_cursor += data.len();
        }
    }
    bytes.extend_from_slice(&u32_bytes(next_ifd, endian));
    bytes.extend_from_slice(&extra);
    start
}

pub fn patch_u32(bytes: &mut [u8], offset: usize, value: u32, endian: Endian) {
    bytes[offset..offset + 4].copy_from_slice(&u32_bytes(value, endian));
}

pub fn sample_tiff(endian: Endian) -> Vec<u8> {
    let mut tiff = new_tiff(endian);
    let ifd0 = append_ifd(
        &mut tiff,
        endian,
        &[
            (0x0100, TestValue::Long(640)),
            (0x0101, TestValue::Long(480)),
            (0x010F, TestValue::Ascii("Acme")),
            (0x0110, TestValue::Ascii("Acme Camera X")),
            (0x0112, TestValue::Short(6)),
            (0x0131, TestValue::Ascii("Acme Firmware")),
            (0x0132, TestValue::Ascii("2024:05:06 07:08:09")),
            (0x013B, TestValue::Ascii("Ada Lovelace")),
            (0x8298, TestValue::Ascii("Acme Rights")),
            (0x8769, TestValue::Long(0)),
        ],
        0,
    );
    let exif_ifd = tiff.len();
    patch_u32(&mut tiff, ifd0 + 2 + 9 * 12 + 8, exif_ifd as u32, endian);
    append_ifd(
        &mut tiff,
        endian,
        &[
            (0x829A, TestValue::Rational(1, 125)),
            (0x829D, TestValue::Rational(28, 10)),
            (0x8822, TestValue::Short(3)),
            (0x8827, TestValue::Short(400)),
            (0x8833, TestValue::Long(400)),
            (0x9003, TestValue::Ascii("2024:05:07 08:09:10")),
            (0x9204, TestValue::SignedRational(-3, 10)),
            (0x9207, TestValue::Short(5)),
            (0x9209, TestValue::Short(1)),
            (0x920A, TestValue::Rational(50, 1)),
            (0xA002, TestValue::Long(4000)),
            (0xA003, TestValue::Long(3000)),
            (0xA403, TestValue::Short(0)),
            (0xA405, TestValue::Short(75)),
            (0xA434, TestValue::Ascii("Acme 50mm")),
        ],
        0,
    );
    tiff
}

pub fn jpeg_with_exif(tiff: &[u8]) -> Vec<u8> {
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(tiff);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&payload);
    jpeg.extend_from_slice(&[0xFF, 0xDA]);
    jpeg
}

pub fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(12 + data.len());
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    chunk.extend_from_slice(&[0; 4]);
    chunk
}

pub fn png_with_chunks(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in chunks {
        png.extend_from_slice(&png_chunk(kind, data));
    }
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

pub fn png_with_exif(tiff: &[u8]) -> Vec<u8> {
    png_with_chunks(&[(b"eXIf", tiff.to_vec())])
}

pub fn text_chunk(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(text.as_bytes());
    data
}

pub fn zxt_chunk(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.push(0);
    data.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(
        text.as_bytes(),
        6,
    ));
    data
}

pub fn itxt_chunk(keyword: &str, text: &str, compressed: bool) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.push(u8::from(compressed));
    data.push(0);
    data.extend_from_slice(&[0, 0]);
    if compressed {
        data.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(
            text.as_bytes(),
            6,
        ));
    } else {
        data.extend_from_slice(text.as_bytes());
    }
    data
}

pub fn webp_with_exif(tiff: &[u8]) -> Vec<u8> {
    let mut payload = b"EXIF".to_vec();
    payload.extend_from_slice(&(tiff.len() as u32).to_le_bytes());
    payload.extend_from_slice(tiff);
    if payload.len() % 2 == 1 {
        payload.push(0);
    }
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&(4 + payload.len() as u32).to_le_bytes());
    webp.extend_from_slice(b"WEBP");
    webp.extend_from_slice(&payload);
    webp
}

pub fn raw_profile_text(name: &str, data: &[u8]) -> String {
    let hex: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut text = format!("\n{name}\n      {}\n", data.len());
    for line in hex.as_bytes().chunks(72) {
        text.push_str(std::str::from_utf8(line).expect("hex digits are ASCII"));
        text.push('\n');
    }
    text
}

pub fn bmff_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + payload.len());
    bytes.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(payload);
    bytes
}

pub fn ftyp_box(major: &[u8; 4], compatible: &[&[u8; 4]]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8 + compatible.len() * 4);
    payload.extend_from_slice(major);
    payload.extend_from_slice(&[0, 0, 0, 0]);
    for brand in compatible {
        payload.extend_from_slice(*brand);
    }
    bmff_box(b"ftyp", &payload)
}

pub fn heif_with_exif(major: &[u8; 4], compatible: &[&[u8; 4]], tiff: &[u8]) -> Vec<u8> {
    let mut exif = 6u32.to_be_bytes().to_vec();
    exif.extend_from_slice(b"Exif\0\0");
    exif.extend_from_slice(tiff);
    let ftyp = ftyp_box(major, compatible);
    let mut data_offset = 0u32;
    loop {
        let infe = bmff_box(
            b"infe",
            &[
                &[2, 0, 0, 0][..],
                &1u16.to_be_bytes(),
                &0u16.to_be_bytes(),
                b"Exif\0",
            ]
            .concat(),
        );
        let iinf = bmff_box(
            b"iinf",
            &[&[0, 0, 0, 0][..], &1u16.to_be_bytes(), &infe].concat(),
        );
        let mut iloc_payload = vec![0, 0, 0, 0, 0x44, 0x00, 0, 1, 0, 1, 0, 0, 0, 1];
        iloc_payload.extend_from_slice(&data_offset.to_be_bytes());
        iloc_payload.extend_from_slice(&(exif.len() as u32).to_be_bytes());
        let iloc = bmff_box(b"iloc", &iloc_payload);
        let meta = bmff_box(b"meta", &[&[0, 0, 0, 0][..], &iinf, &iloc].concat());
        let offset = (ftyp.len() + meta.len() + 8) as u32;
        if offset == data_offset {
            let mut bytes = ftyp;
            bytes.extend_from_slice(&meta);
            bytes.extend_from_slice(&bmff_box(b"mdat", &exif));
            return bytes;
        }
        data_offset = offset;
    }
}

pub fn cr3_with_exif(ifd0: &[u8], exif_ifd: &[u8]) -> Vec<u8> {
    const CANON_UUID: [u8; 16] = [
        0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a,
        0x48,
    ];
    let mut canon = CANON_UUID.to_vec();
    canon.extend_from_slice(&bmff_box(b"CMT1", ifd0));
    canon.extend_from_slice(&bmff_box(b"CMT2", exif_ifd));
    let uuid = bmff_box(b"uuid", &canon);
    let moov = bmff_box(b"moov", &uuid);
    let mut bytes = ftyp_box(b"crx ", &[b"crx ", b"isom"]);
    bytes.extend_from_slice(&moov);
    bytes
}

pub fn pointer_is_within(bytes: &[u8], text: &str) -> bool {
    let start = bytes.as_ptr() as usize;
    let end = start + bytes.len();
    let text_start = text.as_ptr() as usize;
    let text_end = text_start + text.len();
    start <= text_start && text_end <= end
}
