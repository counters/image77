//! Right-hand metadata and EXIF panel of the fullscreen viewer.

use std::fmt;

use image77_core::directory::{
    ExtensionDisplay, FileKind, ImageFile, ModifiedDisplay, SizeDisplay,
};
use rune::tok::{self, type_};
use rune::{El, IntoTextStr, ScrollSpec, col, row, text, text_static};

use crate::app::{ExifRow, ExifState, VIEWER_PANEL_W, Viewer};

pub(super) fn metadata_panel(
    viewer: &Viewer,
    exif_rows: &[ExifRow],
    dimensions: Option<[u32; 2]>,
    t: &tok::Theme,
) -> El {
    let mut content = col()
        .key("viewer-metadata")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .child(text_static("File").font(type_::SECTION).color(t.text))
        .child(metadata_row("Name", &viewer.name_shared, None, t));
    if let Some(parent) = viewer.file.path.parent() {
        content = content.child(metadata_row(
            "Folder",
            format_args!("{}", parent.display()),
            None,
            t,
        ));
    }
    content = content
        .child(metadata_row(
            "Size",
            format_args!("{}", SizeDisplay(viewer.file.size)),
            None,
            t,
        ))
        .child(metadata_row(
            "Modified",
            format_args!("{}", ModifiedDisplay(viewer.file.modified)),
            None,
            t,
        ))
        .child(metadata_row(
            "Type",
            format_args!("{}", TypeDisplay(&viewer.file)),
            None,
            t,
        ));
    if let Some([width, height]) = dimensions {
        content = content.child(metadata_row(
            "Dimensions",
            format_args!("{width} \u{00d7} {height} px"),
            Some("viewer-dimensions"),
            t,
        ));
    }
    let mut exif_section = col()
        .w_full()
        .mt(8.0)
        .gap(8.0)
        .key("viewer-exif")
        .child(text_static("Metadata").font(type_::SECTION).color(t.text));
    match &viewer.exif {
        ExifState::Loading => {
            exif_section = exif_section.child(metadata_note("Loading metadata\u{2026}", t));
        }
        ExifState::Failed(_) => {
            exif_section = exif_section.child(metadata_note("Metadata is unavailable", t));
        }
        ExifState::Ready(_) => {
            if exif_rows.is_empty() {
                exif_section = exif_section.child(metadata_note("No metadata", t));
            } else {
                for row in exif_rows {
                    exif_section = exif_section.child(metadata_row(
                        row.label,
                        row.value.clone(),
                        Some(row.key),
                        t,
                    ));
                }
            }
        }
    }
    content = content.child(exif_section);

    col()
        .key("viewer-panel")
        .w(VIEWER_PANEL_W)
        .h_full()
        .min_h(0.0)
        .fill(t.card)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.separator)
        .scroll(ScrollSpec::default())
        .child(content)
}

struct TypeDisplay<'a>(&'a ImageFile);

impl fmt::Display for TypeDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let extension = ExtensionDisplay(&self.0.path);
        match self.0.kind {
            FileKind::Image if extension.is_empty() => f.write_str("Image"),
            FileKind::Image => write!(f, "{extension} image"),
            FileKind::Raw if extension.is_empty() => f.write_str("RAW"),
            FileKind::Raw => write!(f, "RAW ({extension})"),
        }
    }
}

fn metadata_row(
    label: &'static str,
    value: impl IntoTextStr,
    key: Option<&'static str>,
    t: &tok::Theme,
) -> El {
    let mut value_text = text(value)
        .grow(1.0)
        .min_w(0.0)
        .font(type_::BODY)
        .color(t.text)
        .wrap();
    if let Some(key) = key {
        value_text = value_text.key(key);
    }
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            text_static(label)
                .w(96.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(value_text)
}

fn metadata_note(message: &'static str, t: &tok::Theme) -> El {
    text_static(message)
        .font(type_::LABEL)
        .color(t.text_secondary)
        .wrap()
}
