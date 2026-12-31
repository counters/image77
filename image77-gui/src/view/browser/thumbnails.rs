//! Right pane: loading/empty/error states and the virtualized thumbnail grid.

use std::borrow::Cow;
use std::sync::Arc;

use rune::tok::{self, type_};
use rune::{Cursor, El, Key, ScrollSpec, SurfaceFit, col, el, text, text_static};
use rune_kit::{Kit, ScrollBar, ScrollBarStyle};

use crate::app::{State, hover_file, open_viewer, select_file};
use crate::view::components::error_color;
use image77_core::directory::{ExtensionDisplay, FileKind, ImageFile, may_animate};
use image77_core::tree::LoadState;

/// Tile width in logical points.
const CELL_W: f32 = 156.0;
/// Tile height in logical points.
const CELL_H: f32 = 176.0;
/// Thumbnail preview width in logical points.
pub(crate) const THUMB_W: f32 = 140.0;
/// Thumbnail preview height in logical points.
pub(crate) const THUMB_H: f32 = 128.0;

/// Builds the right-hand pane for the currently displayed collection.
pub fn thumbnails(s: &State, t: &tok::Theme, dark: bool, scale: f32) -> El {
    let accent = tok::accent(0, dark);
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
    if tree.selected().is_none() {
        return pane.child(centered_message("Choose a folder", t));
    }

    if s.session.browser.showing_search_results() {
        if s.session.search_prompt_visible() {
            return pane.child(centered_message("Enable indexing to search", t));
        }
        if s.session.browser.search_results.is_none() {
            return pane.child(centered_message("Run a search", t));
        }
        let files = s.current_files().unwrap_or(&[]);
        if files.is_empty() {
            return pane.child(centered_message("No matching images", t));
        }
        return pane.child(thumbnail_grid(files.len(), t, dark, accent, scale));
    }

    let Some(state) = s.current_state() else {
        return pane.child(centered_message("Folder is unavailable", t));
    };
    match state {
        LoadState::Idle | LoadState::Loading(_) => {
            pane = pane.child(centered_message("Loading\u{2026}", t));
        }
        LoadState::Failed(error) => {
            pane = pane.child(centered_error(error, dark));
        }
        LoadState::Loaded => {
            let files = s.current_files().unwrap_or(&[]);
            if files.is_empty() {
                pane = pane.child(centered_message("No images in this folder", t));
            } else {
                pane = pane.child(thumbnail_grid(files.len(), t, dark, accent, scale));
            }
        }
    }
    pane
}

fn thumbnail_grid(count: usize, t: &tok::Theme, dark: bool, accent: rune::Color, scale: f32) -> El {
    let theme = *t;
    let bar_style = ScrollBarStyle::from_kit(&Kit::neutral(dark)).always_visible();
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
                    |s: &State, i| match s.current_file_key(i) {
                        Some(key) => Cow::Borrowed(key.as_ref()),
                        None => Cow::Owned(format!("file-{i}")),
                    },
                    move |s: &State, i| thumbnail_cell(s, i, &theme, accent, scale),
                ),
        )
        .scroll_bar_styled(bar_style)
}

fn centered_message(message: &'static str, t: &tok::Theme) -> El {
    col().w_full().grow(1.0).center().child(
        text_static(message)
            .font(type_::BODY)
            .color(t.text_secondary)
            .align(rune::Align::Center)
            .max_w(420.0)
            .wrap(),
    )
}

fn centered_error(message: &str, dark: bool) -> El {
    col().w_full().grow(1.0).center().child(
        text(message)
            .key("thumb-error")
            .font(type_::BODY)
            .color(error_color(dark))
            .align(rune::Align::Center)
            .max_w(420.0)
            .wrap(),
    )
}

fn thumbnail_cell(s: &State, i: usize, t: &tok::Theme, accent: rune::Color, scale: f32) -> El {
    let Some(file) = s.current_files().and_then(|files| files.get(i)) else {
        return el();
    };
    let selected = s.session.browser.selected_file.as_deref() == Some(file.path.as_path());
    let animating = selected || s.hovered_file() == Some(file.path.as_path());
    let kind_label = match file.kind {
        FileKind::Image => "Image",
        FileKind::Raw => "RAW",
    };
    let Some(shared_path) = s.current_file_path(i) else {
        return el();
    };
    let Some(key) = s.current_file_key(i) else {
        return el();
    };
    let Some(name) = s.current_file_name(i) else {
        return el();
    };
    let preview = match file.kind {
        FileKind::Raw => raw_placeholder(file, t),
        FileKind::Image => image_thumbnail(s, file, t, scale, animating),
    };
    let hover_path = may_animate(&file.path).then(|| Arc::clone(&shared_path));
    let press_path = Arc::clone(&shared_path);
    let open_path = Arc::clone(&shared_path);
    let open_key_path = shared_path;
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
        .on_press(move |s: &mut State| select_file(s, &press_path))
        .on_double_press(move |s: &mut State| open_viewer(s, &open_path))
        .on_key(move |s: &mut State, ev, _| match ev.key {
            Key::Enter => {
                open_viewer(s, &open_key_path);
                true
            }
            _ => false,
        });
    if let Some(hover_path) = hover_path {
        cell = cell
            .on_hover_change(move |s: &mut State, inside, _| hover_file(s, &hover_path, inside));
    }
    cell.child(preview).child(
        text(&name)
            .w_full()
            .min_w(0.0)
            .font(type_::LABEL)
            .color(if selected { t.text } else { t.text_secondary })
            .truncate(),
    )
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
        .child(
            text_static("RAW")
                .font(type_::TITLE)
                .color(t.text_secondary),
        );
    let extension = ExtensionDisplay(&file.path);
    if !extension.is_empty() {
        box_el = box_el.child(
            text(format_args!("{extension}"))
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    box_el
}

fn image_thumbnail(
    s: &State,
    file: &ImageFile,
    t: &tok::Theme,
    _scale: f32,
    animating: bool,
) -> El {
    let Some(entry) = s.preview_entry(&file.path) else {
        return message_box("Loading\u{2026}", t);
    };
    if !entry.done {
        return message_box("Loading\u{2026}", t);
    }
    // The animated handle takes over only while the tile is selected or hovered; otherwise
    // the static first-frame preview stays on screen.
    let image = entry
        .animation
        .as_ref()
        .filter(|animation| animating && animation.is_ready())
        .unwrap_or(&entry.image);
    if image.is_ready() {
        el().w(THUMB_W)
            .h(THUMB_H)
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .a11y_hidden()
    } else if image.error().is_some() {
        message_box(
            if image.is_not_found() {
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

fn message_box(message: &'static str, t: &tok::Theme) -> El {
    col()
        .w(THUMB_W)
        .h(THUMB_H)
        .center()
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .a11y_hidden()
        .child(
            text_static(message)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}
