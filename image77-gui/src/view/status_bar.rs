//! Bottom status bar showing details for the selected image, as in a file manager.

use rune::tok::{self, type_};
use rune::{El, row, text};

use crate::app::State;
use image77_core::directory::{FileKind, ImageFile, extension_label, format_modified, format_size};

/// Builds the bottom status bar for the folder browser.
pub fn status_bar(s: &State, t: &tok::Theme) -> El {
    let details = selected_file(s)
        .map(|file| describe_file(s, file))
        .unwrap_or_else(|| item_summary(s));

    row()
        .key("status-bar")
        .w_full()
        .h(28.0)
        .items_center()
        .px(12.0)
        .fill(t.card)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.separator)
        .role("status")
        .label(details.clone())
        .child(
            text(details)
                .key("status-text")
                .w_full()
                .min_w(0.0)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .truncate_middle(),
        )
}

fn selected_file(s: &State) -> Option<&ImageFile> {
    let path = s.selected_file.as_deref()?;
    s.find_file(path)
}

fn item_summary(s: &State) -> String {
    match s.current_files() {
        Some(files) => match files.len() {
            0 => "No images".into(),
            1 => "1 item".into(),
            count => format!("{count} items"),
        },
        None => String::new(),
    }
}

fn describe_file(s: &State, file: &ImageFile) -> String {
    let mut parts = vec![
        file.name.clone(),
        format_size(file.size),
        format_modified(file.modified),
    ];
    let extension = extension_label(&file.path);
    match file.kind {
        FileKind::Image => {
            if let Some([width, height]) = image_dimensions(s) {
                parts.push(format!("{width} \u{00d7} {height} px"));
            }
            if extension.is_empty() {
                parts.push("Image".into());
            } else {
                parts.push(format!("{extension} image"));
            }
        }
        FileKind::Raw => {
            if extension.is_empty() {
                parts.push("RAW".into());
            } else {
                parts.push(format!("{extension} RAW"));
            }
        }
    }
    parts.join(" \u{00b7} ")
}

fn image_dimensions(s: &State) -> Option<[u32; 2]> {
    let [width, height] = s.selected_image()?.intrinsic_size()?;
    Some([width.round() as u32, height.round() as u32])
}
