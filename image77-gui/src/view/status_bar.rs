//! Bottom status bar showing details for the selected image, as in a file manager.

use std::borrow::Cow;
use std::fmt::Write as _;

use rune::tok::{self, type_};
use rune::{El, row, text, text_static};

use crate::app::State;
use image77_core::directory::{
    ExtensionDisplay, FileKind, ImageFile, ModifiedDisplay, SizeDisplay,
};

/// Builds the bottom status bar for the folder browser.
pub fn status_bar(s: &State, t: &tok::Theme) -> El {
    let details: Cow<'static, str> = selected_file(s)
        .map(|file| Cow::Owned(describe_file(s, file)))
        .unwrap_or_else(|| item_summary(s));

    let mut bar = row()
        .key("status-bar")
        .w_full()
        .h(28.0)
        .items_center()
        .px(12.0)
        .fill(t.card)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.separator)
        .role("status");
    match details {
        Cow::Borrowed(details) => {
            bar = bar
                .label_static(details)
                .child(style_status_text(text_static(details), t));
        }
        Cow::Owned(details) => {
            let summary = style_status_text(text(details.as_str()), t);
            bar = bar.label(details).child(summary);
        }
    }
    bar
}

fn style_status_text(summary: El, t: &tok::Theme) -> El {
    summary
        .key("status-text")
        .w_full()
        .min_w(0.0)
        .font(type_::LABEL)
        .color(t.text_secondary)
        .truncate_middle()
}

fn selected_file(s: &State) -> Option<&ImageFile> {
    s.selected_file_entry()
}

fn item_summary(s: &State) -> Cow<'static, str> {
    match s.current_files() {
        Some(files) => match files.len() {
            0 => Cow::Borrowed("No images"),
            1 => Cow::Borrowed("1 item"),
            count => Cow::Owned(format!("{count} items")),
        },
        None => Cow::Borrowed(""),
    }
}

fn describe_file(s: &State, file: &ImageFile) -> String {
    let mut details = String::with_capacity(file.name.len() + 64);
    details.push_str(&file.name);
    let _ = write!(
        details,
        " \u{00b7} {} \u{00b7} {}",
        SizeDisplay(file.size),
        ModifiedDisplay(file.modified)
    );
    let extension = ExtensionDisplay(&file.path);
    match file.kind {
        FileKind::Image => {
            if let Some([width, height]) = image_dimensions(s) {
                let _ = write!(details, " \u{00b7} {width} \u{00d7} {height} px");
            }
            if extension.is_empty() {
                details.push_str(" \u{00b7} Image");
            } else {
                let _ = write!(details, " \u{00b7} {extension} image");
            }
        }
        FileKind::Raw => {
            if extension.is_empty() {
                details.push_str(" \u{00b7} RAW");
            } else {
                let _ = write!(details, " \u{00b7} {extension} RAW");
            }
        }
    }
    details
}

fn image_dimensions(s: &State) -> Option<[u32; 2]> {
    let [width, height] = s.selected_image()?.intrinsic_size()?;
    Some([width.round() as u32, height.round() as u32])
}
