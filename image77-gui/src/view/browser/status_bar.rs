//! Bottom status bar showing details for the selected image, as in a file manager.

use std::borrow::Cow;
use std::fmt::Write as _;

use image77_core::directory::{
    ExtensionDisplay, FileKind, ImageFile, ModifiedDisplay, SizeDisplay,
};
use image77_core::index::IndexPhase;
use rune::tok::{self, type_};
use rune::{El, LoopSpec, el, row, text, text_static};

use crate::app::State;
use crate::view::components::error_color;
use crate::view::style::Style;

/// Builds the bottom status bar for the folder browser.
pub fn status_bar(s: &State, style: &Style) -> El {
    let t = &style.theme;
    let dark = style.dark;
    let details: Cow<'static, str> = selected_file(s)
        .map(|file| Cow::Owned(describe_file(s, file)))
        .unwrap_or_else(|| item_summary(s));

    let mut bar = row()
        .key("status-bar")
        .w_full()
        .h(28.0)
        .items_center()
        .px(12.0)
        .fill(style.surface())
        .border_sides([1.0, 0.0, 0.0, 0.0], style.border())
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
    if let Some(indexing) = indexing_status(s, t, dark) {
        bar = bar.child(indexing);
    }
    bar
}

fn style_status_text(summary: El, t: &tok::Theme) -> El {
    summary
        .key("status-text")
        .grow(1.0)
        .min_w(0.0)
        .font(type_::LABEL)
        .color(t.text_secondary)
        .truncate_middle()
}

fn indexing_status(s: &State, t: &tok::Theme, dark: bool) -> Option<El> {
    let status = s.session.index_status()?;
    match &status.phase {
        IndexPhase::Running => {
            let accent = tok::accent(0, dark);
            let spinner = el()
                .key("indexing-spinner")
                .size(12.0, 12.0)
                .a11y_hidden()
                .looping(LoopSpec::rotation(1.0).fps(12.0))
                .child(
                    el().size(4.0, 4.0)
                        .absolute(4.0, 0.0)
                        .radius(2.0)
                        .fill(accent)
                        .a11y_hidden(),
                );
            Some(
                row()
                    .key("indexing-status")
                    .h(20.0)
                    .px(8.0)
                    .gap(6.0)
                    .items_center()
                    .child(spinner)
                    .child(
                        text(format_args!("Indexing: {} files", status.processed))
                            .key("indexing-status-text")
                            .font(type_::LABEL)
                            .color(t.text_secondary),
                    ),
            )
        }
        IndexPhase::Failed(message) => Some(
            row()
                .key("indexing-status")
                .h(20.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .child(
                    text(message.as_str())
                        .key("indexing-status-text")
                        .font(type_::LABEL)
                        .color(error_color(dark))
                        .truncate_middle(),
                ),
        ),
        IndexPhase::Idle | IndexPhase::Finished => None,
    }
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
    s.selected_dimensions()
}
