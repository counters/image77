//! Right pane: loading/empty/error states and the virtualized thumbnail grid.

use std::borrow::Cow;

use rune::tok::{self, type_};
use rune::{Cursor, El, Key, ScrollSpec, SurfaceFit, col, el, text};

use crate::app::{State, open_viewer, select_file};
use crate::view::error_color;
use image77_core::directory::{FileKind, ImageFile, extension_label};
use image77_core::tree::{self, LoadState};

/// Tile width in logical points.
const CELL_W: f32 = 156.0;
/// Tile height in logical points.
const CELL_H: f32 = 176.0;
/// Thumbnail preview width in logical points.
pub(crate) const THUMB_W: f32 = 140.0;
/// Thumbnail preview height in logical points.
pub(crate) const THUMB_H: f32 = 128.0;

/// Builds the right-hand pane for the currently selected directory.
pub fn thumbnails(s: &State, t: &tok::Theme, dark: bool, scale: f32) -> El {
    let mut pane = col()
        .key("thumbnails")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .fill(t.bg);

    let Some(tree) = s.tree() else {
        return pane.child(centered_message("Choose a folder", t));
    };
    let Some(selected) = tree.selected() else {
        return pane.child(centered_message("Choose a folder", t));
    };
    let Some(node) = tree.node(selected) else {
        return pane.child(centered_message("Folder is unavailable", t));
    };

    match &node.state {
        LoadState::Idle | LoadState::Loading(_) => {
            pane = pane.child(centered_message("Loading\u{2026}", t));
        }
        LoadState::Failed(error) => {
            pane = pane.child(centered_error(error, dark));
        }
        LoadState::Loaded => {
            if node.files.is_empty() {
                pane = pane.child(centered_message("No images in this folder", t));
            } else {
                let count = node.files.len();
                pane = pane.child(
                    col()
                        .key("thumb-scroll")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec::default())
                        .child(
                            col()
                                .key("thumb-grid")
                                .w_full()
                                .padding(12.0)
                                .gap(12.0)
                                .virtual_grid(
                                    count,
                                    (CELL_W, CELL_H),
                                    |s: &State, i| Cow::Owned(file_key_at(s, i)),
                                    move |s: &State, i| thumbnail_cell(s, i, dark, scale),
                                ),
                        ),
                );
            }
        }
    }
    pane
}

fn file_key_at(s: &State, i: usize) -> String {
    s.current_files()
        .and_then(|files| files.get(i))
        .map(|file| tree::file_key(&file.path))
        .unwrap_or_else(|| format!("file-{i}"))
}

fn centered_message(text_value: &str, t: &tok::Theme) -> El {
    col().w_full().grow(1.0).center().child(
        text(text_value)
            .font(type_::BODY)
            .color(t.text_secondary)
            .align(rune::Align::Center)
            .max_w(420.0)
            .wrap(),
    )
}

fn centered_error(text_value: &str, dark: bool) -> El {
    col().w_full().grow(1.0).center().child(
        text(text_value)
            .key("thumb-error")
            .font(type_::BODY)
            .color(error_color(dark))
            .align(rune::Align::Center)
            .max_w(420.0)
            .wrap(),
    )
}

fn thumbnail_cell(s: &State, i: usize, dark: bool, scale: f32) -> El {
    let t = tok::theme(dark);
    let t = &t;
    let accent = tok::accent(0, dark);
    let Some(file) = s.current_files().and_then(|files| files.get(i)) else {
        return el();
    };
    let selected = s.selected_file.as_deref() == Some(file.path.as_path());
    let kind_label = match file.kind {
        FileKind::Image => "Image",
        FileKind::Raw => "RAW",
    };
    let preview = match file.kind {
        FileKind::Raw => raw_placeholder(file, t),
        FileKind::Image => image_thumbnail(s, file, t, scale),
    };
    let press_path = file.path.clone();
    let open_path = file.path.clone();
    let open_key_path = file.path.clone();
    let key = tree::file_key(&file.path);
    let mut cell = col()
        .key(key)
        .w(CELL_W)
        .h(CELL_H)
        .padding(8.0)
        .gap(6.0)
        .items_center()
        .radius(tok::radius::MD)
        .fill(if selected { accent.alpha(0.16) } else { t.card })
        .hover_fill(t.hover)
        .press_fill(t.press)
        .border(1.0, if selected { accent } else { t.card_border })
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{}, {kind_label}", file.name))
        .focusable(true)
        .press_on_return()
        .focus_selected(selected)
        .on_press(move |s: &mut State| select_file(s, press_path.clone()))
        .on_double_press(move |s: &mut State| open_viewer(s, open_path.clone()))
        .on_key(move |s: &mut State, ev, _| match ev.key {
            Key::Enter => {
                open_viewer(s, open_key_path.clone());
                true
            }
            _ => false,
        })
        .child(preview)
        .child(
            text(file.name.clone())
                .w_full()
                .min_w(0.0)
                .font(type_::LABEL)
                .color(if selected { t.text } else { t.text_secondary })
                .truncate(),
        );
    if selected {
        cell = cell.focus_selected(true);
    }
    cell
}

fn raw_placeholder(file: &ImageFile, t: &tok::Theme) -> El {
    let mut box_el = col()
        .w(THUMB_W)
        .h(THUMB_H)
        .center()
        .gap(2.0)
        .radius(tok::radius::SM)
        .fill(t.control_off)
        .a11y_hidden()
        .child(text("RAW").font(type_::TITLE).color(t.text_secondary));
    let extension = extension_label(&file.path);
    if !extension.is_empty() {
        box_el = box_el.child(text(extension).font(type_::LABEL).color(t.text_secondary));
    }
    box_el
}

fn image_thumbnail(s: &State, file: &ImageFile, t: &tok::Theme, _scale: f32) -> El {
    let Some(entry) = s.preview_entry(&file.path) else {
        return message_box("Loading\u{2026}", t);
    };
    if !entry.done {
        return message_box("Loading\u{2026}", t);
    }
    if entry.image.is_ready() {
        el().w(THUMB_W)
            .h(THUMB_H)
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .pixels_fit(entry.image.pixels(), SurfaceFit::Fit)
            .a11y_hidden()
    } else if entry.image.error().is_some() {
        message_box(
            if entry.image.is_not_found() {
                "Not found"
            } else {
                "No preview"
            },
            t,
        )
    } else {
        message_box("Loading\u{2026}", t)
    }
}

fn message_box(message: &str, t: &tok::Theme) -> El {
    col()
        .w(THUMB_W)
        .h(THUMB_H)
        .center()
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .a11y_hidden()
        .child(text(message).font(type_::LABEL).color(t.text_secondary))
}
