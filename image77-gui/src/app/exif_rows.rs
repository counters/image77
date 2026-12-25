//! Presentation formatting of EXIF metadata into cached Rune text rows.

use std::rc::Rc;

use image77_core::exif::{ExifAiGenData, ExifData, ExifPhotoData};
use rune::TextStr;

use super::state::ExifRow;

/// Converts metadata into UI-ready strings once, when it arrives.
pub(super) fn exif_rows(data: &ExifData<'_>) -> Vec<ExifRow> {
    match data {
        ExifData::Photo(photo) => photo_rows(photo),
        ExifData::AiGen(ai) => ai_rows(ai),
    }
}

fn photo_rows(data: &ExifPhotoData<'_>) -> Vec<ExifRow> {
    let mut rows = Vec::new();
    push_row(
        &mut rows,
        "Camera",
        "exif-camera",
        data.camera_name().map(|name| name.into_owned()),
    );
    push_row(
        &mut rows,
        "Lens",
        "exif-lens",
        data.lens_model.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Date taken",
        "exif-date",
        data.date_taken.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Exposure",
        "exif-exposure",
        data.exposure_time.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Aperture",
        "exif-aperture",
        data.f_number.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "ISO",
        "exif-iso",
        data.iso.map(|value| format!("ISO {value}")),
    );
    push_row(
        &mut rows,
        "Focal length",
        "exif-focal",
        data.focal_length.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "35 mm equivalent",
        "exif-focal-35",
        data.focal_length_35mm.map(|value| format!("{value} mm")),
    );
    push_row(
        &mut rows,
        "Exposure compensation",
        "exif-bias",
        data.exposure_bias.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Flash",
        "exif-flash",
        data.flash.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "White balance",
        "exif-white-balance",
        data.white_balance.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Metering",
        "exif-metering",
        data.metering_mode.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Exposure program",
        "exif-program",
        data.exposure_program.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Orientation",
        "exif-orientation",
        data.orientation.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Software",
        "exif-software",
        data.software.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Artist",
        "exif-artist",
        data.artist.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Copyright",
        "exif-copyright",
        data.copyright.as_deref().map(str::to_owned),
    );
    rows
}

fn ai_rows(data: &ExifAiGenData<'_>) -> Vec<ExifRow> {
    let mut rows = Vec::new();
    push_row(
        &mut rows,
        "Prompt",
        "exif-prompt",
        data.prompt.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Negative prompt",
        "exif-negative-prompt",
        data.negative_prompt.as_deref().map(|text| {
            if text.is_empty() {
                "\u{2014}".to_owned()
            } else {
                text.to_owned()
            }
        }),
    );
    push_row(
        &mut rows,
        "Model",
        "exif-model",
        data.model.as_deref().map(str::to_owned),
    );
    rows
}

fn push_row(
    rows: &mut Vec<ExifRow>,
    label: &'static str,
    key: &'static str,
    value: Option<String>,
) {
    let Some(value) = value else {
        return;
    };
    rows.push(ExifRow {
        label,
        key,
        value: TextStr::from_shared(Rc::from(value.as_str())),
    });
}
