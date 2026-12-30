//! Image pane of the fullscreen viewer with navigation overlay and loading states.

use image77_core::directory::{ExtensionDisplay, ImageFile};
use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Image, SurfaceFit, col, el, row, text, text_static};

use crate::app::{State, Viewer, close_viewer, next_viewer, previous_viewer, viewer_navigation};

const NAVIGATION_BUTTON_W: f32 = 44.0;
const NAVIGATION_BUTTON_H: f32 = 36.0;
const NAVIGATION_GAP: f32 = 12.0;

/// Overlay row with the translucent navigation buttons; it is pinned over the image frame and
/// only contains the directions that actually have a neighbor file.
pub(super) fn navigation_overlay(state: &State, accent: Color) -> El {
    let (has_previous, has_next) = viewer_navigation(state);
    let mut overlay = row()
        .key("viewer-nav-overlay")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .items_center()
        .justify_between()
        .px(NAVIGATION_GAP);
    // Keep two fixed slots so `justify_between` anchors the live button to its own side:
    // left slot is "previous", right slot is "next". A missing side is an empty spacer.
    if has_previous {
        overlay = overlay.child(navigation_button(
            "viewer-previous",
            "Previous image",
            "\u{2190}",
            accent,
            previous_viewer,
        ));
    } else {
        overlay = overlay.child(el());
    }
    if has_next {
        overlay = overlay.child(navigation_button(
            "viewer-next",
            "Next image",
            "\u{2192}",
            accent,
            next_viewer,
        ));
    } else {
        overlay = overlay.child(el());
    }
    overlay
}

/// Translucent back button pinned to the top-left corner of the image frame.
pub(super) fn back_overlay(accent: Color) -> El {
    el().key("viewer-back-overlay")
        .absolute(NAVIGATION_GAP, NAVIGATION_GAP)
        .child(navigation_button(
            "viewer-back",
            "Back to folder",
            "\u{2190}",
            accent,
            close_viewer,
        ))
}

fn navigation_button(
    key: &'static str,
    label: &'static str,
    symbol: &'static str,
    accent: Color,
    handler: fn(&mut State),
) -> El {
    el().key(key)
        .role("button")
        .label_static(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .w(NAVIGATION_BUTTON_W)
        .h(NAVIGATION_BUTTON_H)
        .radius(tok::radius::MD)
        .fill(Color::BLACK.alpha(0.45))
        .hover_fill(Color::BLACK.alpha(0.60))
        .press_fill(Color::BLACK.alpha(0.70))
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(handler)
        .child(
            text_static(symbol)
                .a11y_hidden()
                .font(type_::TITLE)
                .color(Color::WHITE),
        )
}

/// Builds the main image area: decoded image, error, loading, or RAW placeholder.
pub(super) fn image_preview(viewer: &Viewer, image: Option<&Image>, t: &tok::Theme) -> El {
    match image {
        None => raw_placeholder(&viewer.file, t),
        Some(image) => {
            if image.is_ready() {
                el().key("viewer-image")
                    .w_full()
                    .h_full()
                    .role("img")
                    .label(viewer.file.name.clone())
                    .radius(tok::radius::MD)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
            } else if image.error().is_some() {
                message_box_style(
                    if image.is_not_found() {
                        "File not found"
                    } else {
                        "Cannot decode image"
                    },
                    t,
                )
            } else {
                col()
                    .key("viewer-image-loading")
                    .w_full()
                    .h_full()
                    .center()
                    .radius(tok::radius::MD)
                    .fill(t.control_track)
                    .child(
                        text_static("Loading\u{2026}")
                            .font(type_::BODY)
                            .color(t.text_secondary),
                    )
            }
        }
    }
}

fn message_box_style(message: &'static str, t: &tok::Theme) -> El {
    col()
        .w(240.0)
        .h(140.0)
        .center()
        .radius(tok::radius::MD)
        .fill(t.control_track)
        .child(
            text_static(message)
                .font(type_::BODY)
                .color(t.text_secondary),
        )
}

fn raw_placeholder(file: &ImageFile, t: &tok::Theme) -> El {
    let mut placeholder = col()
        .w(320.0)
        .h(220.0)
        .center()
        .gap(6.0)
        .radius(tok::radius::MD)
        .fill(t.control_off)
        .child(
            text_static("RAW")
                .font(type_::TITLE)
                .color(t.text_secondary),
        );
    let extension = ExtensionDisplay(&file.path);
    if !extension.is_empty() {
        placeholder = placeholder.child(
            text(format_args!("{extension}"))
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    }
    placeholder.child(
        text_static("Preview is not supported yet")
            .font(type_::LABEL)
            .color(t.text_secondary),
    )
}
