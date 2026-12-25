mod common;

use std::borrow::Cow;

use common::*;
use image77_exif::{
    Aperture, ExifData, ExifDate, ExifPhotoData, ExposureBias, ExposureProgram, ExposureTime,
    Flash, FocalLength, MeteringMode, Orientation, Rational, SignedRational, WhiteBalance,
};

fn parse_photo(bytes: &[u8]) -> ExifPhotoData<'_> {
    match image77_exif::parse(bytes) {
        Some(ExifData::Photo(photo)) => photo,
        other => panic!("expected photo metadata, got {other:?}"),
    }
}

fn assert_sample_photo(bytes: &[u8]) -> ExifPhotoData<'_> {
    let photo = parse_photo(bytes);
    assert_eq!(photo.make.as_deref(), Some("Acme"));
    assert_eq!(photo.model.as_deref(), Some("Acme Camera X"));
    assert_eq!(photo.camera_name().as_deref(), Some("Acme Camera X"));
    assert_eq!(photo.lens_model.as_deref(), Some("Acme 50mm"));
    assert_eq!(
        photo.date_taken,
        Some(ExifDate {
            year: 2024,
            month: 5,
            day: 7,
            hour: 8,
            minute: 9,
            second: 10,
        })
    );
    assert_eq!(
        photo.exposure_time,
        Some(ExposureTime(Rational {
            numerator: 1,
            denominator: 125,
        }))
    );
    assert_eq!(
        photo.f_number,
        Some(Aperture(Rational {
            numerator: 28,
            denominator: 10,
        }))
    );
    assert_eq!(photo.iso, Some(400));
    assert_eq!(
        photo.focal_length,
        Some(FocalLength(Rational {
            numerator: 50,
            denominator: 1,
        }))
    );
    assert_eq!(photo.focal_length_35mm, Some(75));
    assert_eq!(
        photo.exposure_bias,
        Some(ExposureBias(SignedRational {
            numerator: -3,
            denominator: 10,
        }))
    );
    assert_eq!(photo.flash, Some(Flash(1)));
    assert_eq!(photo.white_balance, Some(WhiteBalance::Auto));
    assert_eq!(photo.metering_mode, Some(MeteringMode::Pattern));
    assert_eq!(
        photo.exposure_program,
        Some(ExposureProgram::AperturePriority)
    );
    assert_eq!(photo.software.as_deref(), Some("Acme Firmware"));
    assert_eq!(photo.artist.as_deref(), Some("Ada Lovelace"));
    assert_eq!(photo.copyright.as_deref(), Some("Acme Rights"));
    assert_eq!(photo.orientation, Some(Orientation::Rotate90Cw));
    assert_eq!(photo.width, Some(4000));
    assert_eq!(photo.height, Some(3000));
    assert!(!photo.is_empty());
    photo
}

#[test]
fn parses_exif_from_tiff_and_known_containers() {
    let tiff = sample_tiff(Endian::Little);
    let jpeg = jpeg_with_exif(&tiff);
    let png = png_with_exif(&tiff);
    let webp = webp_with_exif(&tiff);

    for bytes in [&tiff, &jpeg, &png, &webp] {
        let photo = assert_sample_photo(bytes);
        let model = photo.model.as_ref().unwrap();
        assert!(matches!(model, Cow::Borrowed(_)));
        assert!(pointer_is_within(bytes, model));
        let lens = photo.lens_model.as_ref().unwrap();
        assert!(matches!(lens, Cow::Borrowed(_)));
        assert!(pointer_is_within(bytes, lens));
    }
}

#[test]
fn png_exif_chunk_accepts_exif_prefix() {
    let tiff = sample_tiff(Endian::Little);
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let png = png_with_chunks(&[(b"eXIf", payload)]);
    assert_sample_photo(&png);
}

#[test]
fn parses_big_endian_tiff_and_borrowed_text() {
    let mut tiff = new_tiff(Endian::Big);
    append_ifd(
        &mut tiff,
        Endian::Big,
        &[
            (0x0100, TestValue::Long(1200)),
            (0x0101, TestValue::Long(800)),
            (0x010F, TestValue::Ascii("BigCam")),
            (0x0112, TestValue::Short(6)),
        ],
        0,
    );
    let photo = parse_photo(&tiff);
    assert_eq!(photo.make.as_deref(), Some("BigCam"));
    assert!(matches!(photo.make, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&tiff, photo.make.as_deref().unwrap()));
    assert_eq!(photo.orientation, Some(Orientation::Rotate90Cw));
    assert_eq!(photo.width, Some(1200));
    assert_eq!(photo.height, Some(800));
    assert_eq!(photo.camera_name().as_deref(), Some("BigCam"));
}

#[test]
fn parses_chained_sub_ifds_without_panicking() {
    let endian = Endian::Little;
    let mut tiff = new_tiff(endian);
    let ifd0 = append_ifd(
        &mut tiff,
        endian,
        &[
            (0x010F, TestValue::Ascii("Chain")),
            (0x8769, TestValue::Long(0)),
        ],
        0,
    );
    let mut previous = ifd0;
    for _ in 0..16 {
        let sub = append_ifd(
            &mut tiff,
            endian,
            &[
                (0x0131, TestValue::Ascii("Sub")),
                (0x8769, TestValue::Long(0)),
            ],
            0,
        );
        patch_u32(&mut tiff, previous + 2 + 12 + 8, sub as u32, endian);
        previous = sub;
    }
    let photo = parse_photo(&tiff);
    assert_eq!(photo.make.as_deref(), Some("Chain"));
    assert_eq!(photo.software.as_deref(), Some("Sub"));
}

#[test]
fn skips_invalid_entries_and_decodes_latin1_text() {
    let endian = Endian::Little;
    let mut tiff = new_tiff(endian);
    append_ifd(
        &mut tiff,
        endian,
        &[
            (0x0100, TestValue::UnsupportedType),
            (0x010F, TestValue::RawAscii(b"Caf\xe9\0")),
            (0x0110, TestValue::Ascii("Borrowed")),
        ],
        0,
    );
    let photo = parse_photo(&tiff);
    assert_eq!(photo.width, None);
    assert_eq!(photo.make.as_deref(), Some("Café"));
    assert_eq!(photo.model.as_deref(), Some("Borrowed"));
    assert!(matches!(photo.make, Some(Cow::Owned(_))));
    assert!(matches!(photo.model, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&tiff, photo.model.as_deref().unwrap()));
}

#[test]
fn parses_signed_rational_and_unknown_codes() {
    let endian = Endian::Little;
    let mut tiff = new_tiff(endian);
    append_ifd(
        &mut tiff,
        endian,
        &[
            (0x9204, TestValue::SignedRational(3, 10)),
            (0x0112, TestValue::Short(99)),
            (0x8822, TestValue::Short(42)),
            (0x9207, TestValue::Short(42)),
            (0xA403, TestValue::Short(7)),
        ],
        0,
    );
    let photo = parse_photo(&tiff);
    assert_eq!(
        photo.exposure_bias,
        Some(ExposureBias(SignedRational {
            numerator: 3,
            denominator: 10,
        }))
    );
    assert_eq!(photo.orientation, Some(Orientation::Unknown(99)));
    assert_eq!(photo.exposure_program, Some(ExposureProgram::Other(42)));
    assert_eq!(photo.metering_mode, Some(MeteringMode::Other(42)));
    assert_eq!(photo.white_balance, Some(WhiteBalance::Unknown(7)));
}

#[test]
fn ignores_missing_or_malformed_metadata() {
    for bytes in [
        &b""[..],
        b"not an image",
        &[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x02],
        b"II*\0\x08\0\0\0\xff\xff",
        b"II*\0\xff\xff\xff\xff",
        b"MM\0*\0\0\0\x08\0\0\0\0\0\0\0",
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0],
        b"RIFF\x04\0\0\0WEBP",
    ] {
        assert!(image77_exif::parse(bytes).is_none());
    }
}

#[test]
fn truncated_container_segments_are_ignored() {
    let tiff = sample_tiff(Endian::Little);
    let jpeg = jpeg_with_exif(&tiff);
    let png = png_with_exif(&tiff);
    let webp = webp_with_exif(&tiff);

    assert!(image77_exif::parse(&jpeg[..jpeg.len() - 10]).is_none());
    assert!(image77_exif::parse(&png[..png.len() - 30]).is_none());
    assert!(image77_exif::parse(&webp[..webp.len() - 10]).is_none());
}

#[test]
fn displays_typed_values() {
    assert_eq!(
        ExposureTime(Rational {
            numerator: 1,
            denominator: 125,
        })
        .to_string(),
        "1/125 s"
    );
    assert_eq!(
        ExposureTime(Rational {
            numerator: 2,
            denominator: 1,
        })
        .to_string(),
        "2 s"
    );
    assert_eq!(
        ExposureTime(Rational {
            numerator: 13,
            denominator: 10,
        })
        .to_string(),
        "1.3 s"
    );
    assert_eq!(
        Aperture(Rational {
            numerator: 28,
            denominator: 10,
        })
        .to_string(),
        "f/2.8"
    );
    assert_eq!(
        FocalLength(Rational {
            numerator: 50,
            denominator: 1,
        })
        .to_string(),
        "50 mm"
    );
    assert_eq!(
        ExposureBias(SignedRational {
            numerator: 3,
            denominator: 10,
        })
        .to_string(),
        "+0.3 EV"
    );
    assert_eq!(
        ExposureBias(SignedRational {
            numerator: -3,
            denominator: 10,
        })
        .to_string(),
        "-0.3 EV"
    );
    assert_eq!(
        ExposureBias(SignedRational {
            numerator: 0,
            denominator: 1,
        })
        .to_string(),
        "0 EV"
    );
    assert_eq!(
        ExifDate {
            year: 2024,
            month: 5,
            day: 6,
            hour: 7,
            minute: 8,
            second: 9,
        }
        .to_string(),
        "2024-05-06 07:08:09"
    );
    assert_eq!(Orientation::Rotate270Cw.to_string(), "Rotate 270° CW");
    assert_eq!(
        ExposureProgram::ShutterPriority.to_string(),
        "Shutter priority"
    );
    assert_eq!(MeteringMode::CenterWeighted.to_string(), "Center-weighted");
    assert_eq!(
        Flash(0x001D).to_string(),
        "Auto, fired, return light not detected"
    );
    assert_eq!(Flash(0xFFFF).to_string(), "Fired");
    assert_eq!(Flash(0xFFFE).to_string(), "Did not fire");
    assert_eq!(WhiteBalance::Manual.to_string(), "Manual");
}

#[test]
fn builds_camera_name() {
    let base = ExifPhotoData::default();
    assert_eq!(base.camera_name(), None);
    assert!(base.is_empty());

    let make_only = ExifPhotoData {
        make: Some(Cow::Borrowed("Canon")),
        ..Default::default()
    };
    assert_eq!(make_only.camera_name().as_deref(), Some("Canon"));
    assert_eq!(make_only.camera_name(), Some(Cow::Borrowed("Canon")));

    let model_only = ExifPhotoData {
        model: Some(Cow::Borrowed("EOS R5")),
        ..Default::default()
    };
    assert_eq!(model_only.camera_name().as_deref(), Some("EOS R5"));

    let combined = ExifPhotoData {
        make: Some(Cow::Borrowed("Canon")),
        model: Some(Cow::Borrowed("EOS R5")),
        ..Default::default()
    };
    assert_eq!(combined.camera_name().as_deref(), Some("Canon EOS R5"));

    let prefixed = ExifPhotoData {
        make: Some(Cow::Borrowed("Canon")),
        model: Some(Cow::Borrowed("Canon EOS R5")),
        ..Default::default()
    };
    assert_eq!(prefixed.camera_name(), Some(Cow::Borrowed("Canon EOS R5")));
}

#[test]
fn parses_png_raw_profile_exif() {
    let tiff = sample_tiff(Endian::Little);
    let exif_profile = raw_profile_text("exif", &tiff);
    let png = png_with_chunks(&[(b"tEXt", text_chunk("Raw profile type exif", &exif_profile))]);
    let photo = assert_sample_photo(&png);
    assert!(matches!(photo.make, Some(Cow::Owned(_))));

    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff);
    let app1_png = png_with_chunks(&[(
        b"tEXt",
        text_chunk("Raw profile type APP1", &raw_profile_text("APP1", &app1)),
    )]);
    assert_sample_photo(&app1_png);
}

#[test]
fn ignores_malformed_png_raw_profiles() {
    let tiff = sample_tiff(Endian::Little);
    let mut bad_hex = raw_profile_text("exif", &tiff);
    bad_hex.push_str("zz");
    for png in [
        png_with_chunks(&[(b"tEXt", text_chunk("Raw profile type exif", &bad_hex))]),
        png_with_chunks(&[(
            b"tEXt",
            text_chunk(
                "Raw profile type exif",
                "\nexif\n      99999999999999999999\n00",
            ),
        )]),
        png_with_chunks(&[(
            b"tEXt",
            text_chunk("Raw profile type xmp", &raw_profile_text("xmp", &tiff)),
        )]),
    ] {
        assert!(image77_exif::parse(&png).is_none());
    }
}

#[test]
fn parses_heic_and_avif_exif_items() {
    let tiff = sample_tiff(Endian::Big);
    let heic = heif_with_exif(b"heic", &[b"mif1", b"heic"], &tiff);
    let photo = assert_sample_photo(&heic);
    let model = photo.model.as_ref().unwrap();
    assert!(matches!(model, Cow::Borrowed(_)));
    assert!(pointer_is_within(&heic, model));

    let compat = heif_with_exif(b"hhhh", &[b"mif1", b"heic"], &tiff);
    assert_sample_photo(&compat);

    let avif = heif_with_exif(b"avif", &[b"mif1", b"avif"], &tiff);
    assert_sample_photo(&avif);

    let unknown = heif_with_exif(b"hhhh", &[b"mmmm"], &tiff);
    assert!(image77_exif::parse(&unknown).is_none());
}

#[test]
fn ignores_malformed_bmff_boxes() {
    let tiff = sample_tiff(Endian::Little);
    let heic = heif_with_exif(b"heic", &[b"mif1"], &tiff);
    assert!(image77_exif::parse(&heic[..heic.len() - 20]).is_none());

    let mut huge = ftyp_box(b"heic", &[b"mif1"]);
    huge.extend_from_slice(&1u32.to_be_bytes());
    huge.extend_from_slice(b"meta");
    huge.extend_from_slice(&u64::MAX.to_be_bytes());
    assert!(image77_exif::parse(&huge).is_none());

    let mut garbage_meta = ftyp_box(b"heic", &[b"mif1"]);
    garbage_meta.extend_from_slice(&bmff_box(b"meta", &[0, 0, 0, 0, 1, 2, 3]));
    assert!(image77_exif::parse(&garbage_meta).is_none());
}

#[test]
fn parses_cr3_and_merges_cmt_boxes() {
    let endian = Endian::Little;
    let mut ifd0 = new_tiff(endian);
    append_ifd(
        &mut ifd0,
        endian,
        &[
            (0x010F, TestValue::Ascii("Canon")),
            (0x0110, TestValue::Ascii("EOS Fixture")),
            (0x0112, TestValue::Short(1)),
            (0x0132, TestValue::Ascii("2020:01:02 03:04:05")),
        ],
        0,
    );
    let mut exif_ifd = new_tiff(endian);
    append_ifd(
        &mut exif_ifd,
        endian,
        &[
            (0x829A, TestValue::Rational(1, 100)),
            (0x829D, TestValue::Rational(28, 10)),
            (0x8822, TestValue::Short(3)),
            (0x8827, TestValue::Short(800)),
            (0x9003, TestValue::Ascii("2024:05:06 07:08:09")),
            (0x920A, TestValue::Rational(100, 1)),
            (0xA002, TestValue::Long(6000)),
            (0xA003, TestValue::Long(4000)),
            (0xA434, TestValue::Ascii("EF100mm f/2.8L Macro IS USM")),
        ],
        0,
    );
    let cr3 = cr3_with_exif(&ifd0, &exif_ifd);
    let photo = parse_photo(&cr3);
    assert_eq!(photo.make.as_deref(), Some("Canon"));
    assert_eq!(photo.model.as_deref(), Some("EOS Fixture"));
    assert_eq!(
        photo.date_taken.map(|date| date.to_string()).as_deref(),
        Some("2024-05-06 07:08:09")
    );
    assert_eq!(photo.iso, Some(800));
    assert_eq!(
        photo.f_number,
        Some(Aperture(Rational {
            numerator: 28,
            denominator: 10,
        }))
    );
    assert_eq!(
        photo.lens_model.as_deref(),
        Some("EF100mm f/2.8L Macro IS USM")
    );
    assert_eq!(photo.width, Some(6000));
    assert_eq!(photo.height, Some(4000));
    assert_eq!(photo.orientation, Some(Orientation::Normal));
    assert!(matches!(photo.make, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&cr3, photo.make.as_deref().unwrap()));

    let ifd0_only = cr3_with_exif(&ifd0, &[]);
    let photo = parse_photo(&ifd0_only);
    assert_eq!(photo.model.as_deref(), Some("EOS Fixture"));
    assert_eq!(
        photo.date_taken.map(|date| date.to_string()).as_deref(),
        Some("2020-01-02 03:04:05")
    );
}

#[test]
fn owned_metadata_outlives_input_buffer() {
    let bytes = jpeg_with_exif(&sample_tiff(Endian::Little));
    let owned = image77_exif::parse(&bytes).unwrap().into_owned();
    drop(bytes);
    let ExifData::Photo(photo) = owned else {
        panic!("expected photo metadata");
    };
    assert_eq!(photo.make.as_deref(), Some("Acme"));
    assert_eq!(photo.lens_model.as_deref(), Some("Acme 50mm"));
    assert_eq!(
        photo.date_taken.map(|date| date.to_string()).as_deref(),
        Some("2024-05-07 08:09:10")
    );
    assert!(matches!(photo.make, Some(Cow::Owned(_))));
}
