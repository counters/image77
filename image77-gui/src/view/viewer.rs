//! Fullscreen image viewer shell: toolbar, keyboard shortcuts, image pane, and metadata panel.

mod image;
mod info;

use image77_core::directory::FileKind;
use rune::tok;
use rune::{El, Key, Mods, col, el, row};

use crate::app::{
    ExifState, State, VIEWER_IMAGE_PADDING, close_viewer, next_viewer, previous_viewer,
    viewer_image_box,
};
use crate::view::style::Style;

/// Builds the fullscreen viewer screen for the current image.
pub fn viewer(state: &State, style: &Style, window_size: (f32, f32)) -> El {
    let t = &style.theme;
    let Some(viewer) = state.session.viewer.as_ref() else {
        return el();
    };
    let accent = tok::accent(0, style.dark);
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
        frame = frame
            .child(image::navigation_overlay(state, accent))
            .child(image::back_overlay(accent));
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
