//! Fullscreen image viewer shell: toolbar, keyboard shortcuts, image pane, and metadata panel.

mod image;
mod info;

use image77_core::directory::FileKind;
use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Key, Mods, col, el, row, text, text_static};

use crate::app::{
    ExifState, State, VIEWER_IMAGE_PADDING, VIEWER_TOOLBAR_H, close_viewer, next_viewer,
    previous_viewer, viewer_image_box,
};

/// Builds the fullscreen viewer screen for the current image.
pub fn viewer(state: &State, t: &tok::Theme, dark: bool, window_size: (f32, f32)) -> El {
    let Some(viewer) = state.session.viewer.as_ref() else {
        return el();
    };
    let accent = tok::accent(0, dark);
    let back = el()
        .key("viewer-back")
        .role("button")
        .label_static("Back to folder")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(14.0)
        .py(7.0)
        .radius(tok::radius::MD)
        .fill(accent)
        .hover_fill(accent.mix(Color::WHITE, 0.14))
        .press_fill(accent.mix(Color::BLACK, 0.12))
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(close_viewer)
        .child(
            text_static("Back to folder")
                .a11y_hidden()
                .font(type_::TITLE)
                .color(Color::WHITE),
        );

    let header = row()
        .key("viewer-toolbar")
        .w_full()
        .h(VIEWER_TOOLBAR_H)
        .items_center()
        .gap(12.0)
        .px(12.0)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(back)
        .child(
            text(&viewer.name_shared)
                .key("viewer-title")
                .grow(1.0)
                .min_w(0.0)
                .font(type_::TITLE)
                .color(t.text)
                .truncate_middle(),
        );

    let [box_w, box_h] = viewer_image_box(window_size);
    let image = match viewer.file.kind {
        FileKind::Image => state.viewer_image.as_ref(),
        FileKind::Raw => None,
    };
    let dimensions = image
        .and_then(|image| image.intrinsic_size())
        .map(|[width, height]| [width.round() as u32, height.round() as u32])
        .or_else(|| match &viewer.exif {
            ExifState::Ready(Some(data)) => match data.as_ref() {
                image77_core::exif::ExifData::Photo(photo) => {
                    photo.width.zip(photo.height).map(|(w, h)| [w, h])
                }
                image77_core::exif::ExifData::AiGen(_) => None,
            },
            _ => None,
        });

    let mut frame = col()
        .key("viewer-image-frame")
        .w(box_w)
        .h(box_h)
        .center()
        .on_hover_change(|s: &mut State, inside, _| s.viewer_nav_hover = inside)
        .child(image::image_preview(viewer, image, t));
    if state.viewer_nav_hover {
        frame = frame.child(image::navigation_overlay(state, accent));
    }

    let image_area = col()
        .key("viewer-image-area")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .center()
        .padding(VIEWER_IMAGE_PADDING)
        .fill(t.bg)
        .child(frame);

    let panel = info::metadata_panel(viewer, &state.exif_rows, dimensions, t);

    col()
        .key("viewer")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.bg)
        .on_escape(|s: &mut State, _| close_viewer(s))
        .key_layer(|s: &mut State, ev, _| {
            if ev.mods != Mods::default() {
                return false;
            }
            match ev.key {
                Key::Escape | Key::Backspace => {
                    close_viewer(s);
                    true
                }
                Key::Left => {
                    previous_viewer(s);
                    true
                }
                Key::Right => {
                    next_viewer(s);
                    true
                }
                _ => false,
            }
        })
        .child(header)
        .child(
            row()
                .key("viewer-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(image_area)
                .child(panel),
        )
}
