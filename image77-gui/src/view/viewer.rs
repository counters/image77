//! Fullscreen image viewer with an image pane and a scrollable metadata/EXIF panel.

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Image, Key, Mods, ScrollSpec, SurfaceFit, col, el, row, text};

use crate::app::{
    ExifState, State, VIEWER_IMAGE_PADDING, VIEWER_PANEL_W, VIEWER_TOOLBAR_H, Viewer, close_viewer,
    next_viewer, previous_viewer, viewer_image_box, viewer_navigation,
};
use image77_core::directory::{FileKind, ImageFile, extension_label, format_modified, format_size};
use image77_core::exif::ExifData;

const NAVIGATION_BUTTON_W: f32 = 44.0;
const NAVIGATION_BUTTON_H: f32 = 36.0;
const NAVIGATION_GAP: f32 = 12.0;

/// Builds the fullscreen viewer screen for the current image.
pub fn viewer(state: &State, t: &tok::Theme, dark: bool, window_size: (f32, f32)) -> El {
    let Some(viewer) = state.viewer.as_ref() else {
        return el();
    };
    let accent = tok::accent(0, dark);
    let back = el()
        .key("viewer-back")
        .role("button")
        .label("Back to folder")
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
            text("Back to folder")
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
            text(viewer.file.name.clone())
                .key("viewer-title")
                .grow(1.0)
                .min_w(0.0)
                .font(type_::TITLE)
                .color(t.text)
                .truncate_middle(),
        );

    let [box_w, box_h] = viewer_image_box(window_size);
    let image = match viewer.file.kind {
        FileKind::Image => viewer.image.as_ref(),
        FileKind::Raw => None,
    };
    let dimensions = image
        .and_then(|image| image.intrinsic_size())
        .map(|[width, height]| [width.round() as u32, height.round() as u32])
        .or_else(|| match &viewer.exif {
            ExifState::Ready(data) => data.width.zip(data.height).map(|(w, h)| [w, h]),
            _ => None,
        });

    let mut frame = col()
        .key("viewer-image-frame")
        .w(box_w)
        .h(box_h)
        .center()
        .on_hover_change(|s: &mut State, inside, _| s.viewer_nav_hover = inside)
        .child(image_preview(viewer, image, t));
    if state.viewer_nav_hover {
        frame = frame.child(navigation_overlay(state, accent));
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

    let panel = metadata_panel(viewer, dimensions, t);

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

/// Overlay row with the translucent navigation buttons; it is pinned over the image frame and
/// only contains the directions that actually have a neighbor file.
fn navigation_overlay(state: &State, accent: Color) -> El {
    let (has_previous, has_next) = viewer_navigation(state);
    let mut overlay = row()
        .key("viewer-nav-overlay")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .items_center()
        .justify_between()
        .px(NAVIGATION_GAP);
    if has_previous {
        overlay = overlay.child(navigation_button(
            "viewer-previous",
            "Previous image",
            "\u{2190}",
            accent,
            previous_viewer,
        ));
    }
    if has_next {
        overlay = overlay.child(navigation_button(
            "viewer-next",
            "Next image",
            "\u{2192}",
            accent,
            next_viewer,
        ));
    }
    overlay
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
        .label(label)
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
            text(symbol)
                .a11y_hidden()
                .font(type_::TITLE)
                .color(Color::WHITE),
        )
}

fn image_preview(viewer: &Viewer, image: Option<&Image>, t: &tok::Theme) -> El {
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
                        text("Loading\u{2026}")
                            .font(type_::BODY)
                            .color(t.text_secondary),
                    )
            }
        }
    }
}

fn message_box_style(message: &str, t: &tok::Theme) -> El {
    col()
        .w(240.0)
        .h(140.0)
        .center()
        .radius(tok::radius::MD)
        .fill(t.control_track)
        .child(text(message).font(type_::BODY).color(t.text_secondary))
}

fn raw_placeholder(file: &ImageFile, t: &tok::Theme) -> El {
    let mut placeholder = col()
        .w(320.0)
        .h(220.0)
        .center()
        .gap(6.0)
        .radius(tok::radius::MD)
        .fill(t.control_off)
        .child(text("RAW").font(type_::TITLE).color(t.text_secondary));
    let extension = extension_label(&file.path);
    if !extension.is_empty() {
        placeholder = placeholder.child(text(extension).font(type_::BODY).color(t.text_secondary));
    }
    placeholder.child(
        text("Preview is not supported yet")
            .font(type_::LABEL)
            .color(t.text_secondary),
    )
}

fn metadata_panel(viewer: &Viewer, dimensions: Option<[u32; 2]>, t: &tok::Theme) -> El {
    let mut content = col()
        .key("viewer-metadata")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .child(text("File").font(type_::SECTION).color(t.text))
        .child(metadata_row("Name", viewer.file.name.clone(), None, t));
    if let Some(parent) = viewer.file.path.parent() {
        content = content.child(metadata_row(
            "Folder",
            parent.display().to_string(),
            None,
            t,
        ));
    }
    content = content
        .child(metadata_row("Size", format_size(viewer.file.size), None, t))
        .child(metadata_row(
            "Modified",
            format_modified(viewer.file.modified),
            None,
            t,
        ))
        .child(metadata_row("Type", type_label(&viewer.file), None, t));
    if let Some([width, height]) = dimensions {
        content = content.child(metadata_row(
            "Dimensions",
            format!("{width} \u{00d7} {height} px"),
            Some("viewer-dimensions"),
            t,
        ));
    }
    let mut exif_section = col()
        .w_full()
        .mt(8.0)
        .gap(8.0)
        .key("viewer-exif")
        .child(text("EXIF").font(type_::SECTION).color(t.text));
    match &viewer.exif {
        ExifState::Loading => {
            exif_section = exif_section.child(metadata_note("Loading EXIF\u{2026}", t));
        }
        ExifState::Failed(_) => {
            exif_section = exif_section.child(metadata_note("EXIF metadata is unavailable", t));
        }
        ExifState::Ready(data) => {
            let rows = exif_rows(data);
            if rows.is_empty() {
                exif_section = exif_section.child(metadata_note("No EXIF metadata", t));
            } else {
                for (label, value, key) in rows {
                    exif_section = exif_section.child(metadata_row(label, value, Some(key), t));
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

fn type_label(file: &ImageFile) -> String {
    let extension = extension_label(&file.path);
    match file.kind {
        FileKind::Image => {
            if extension.is_empty() {
                "Image".into()
            } else {
                format!("{extension} image")
            }
        }
        FileKind::Raw => {
            if extension.is_empty() {
                "RAW".into()
            } else {
                format!("RAW ({extension})")
            }
        }
    }
}

fn metadata_row(
    label: &'static str,
    value: String,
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
            text(label)
                .w(96.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(value_text)
}

fn metadata_note(message: &str, t: &tok::Theme) -> El {
    text(message)
        .font(type_::LABEL)
        .color(t.text_secondary)
        .wrap()
}

fn exif_rows(data: &ExifData) -> Vec<(&'static str, String, &'static str)> {
    let mut rows = Vec::new();
    if let Some(camera) = data.camera_name() {
        rows.push(("Camera", camera, "exif-camera"));
    }
    if let Some(value) = &data.lens_model {
        rows.push(("Lens", value.clone(), "exif-lens"));
    }
    if let Some(value) = &data.date_taken {
        rows.push(("Date taken", value.clone(), "exif-date"));
    }
    if let Some(value) = &data.exposure_time {
        rows.push(("Exposure", value.clone(), "exif-exposure"));
    }
    if let Some(value) = &data.f_number {
        rows.push(("Aperture", value.clone(), "exif-aperture"));
    }
    if let Some(value) = &data.iso {
        rows.push(("ISO", value.clone(), "exif-iso"));
    }
    if let Some(value) = &data.focal_length {
        rows.push(("Focal length", value.clone(), "exif-focal"));
    }
    if let Some(value) = &data.focal_length_35mm {
        rows.push(("35 mm equivalent", value.clone(), "exif-focal-35"));
    }
    if let Some(value) = &data.exposure_bias {
        rows.push(("Exposure compensation", value.clone(), "exif-bias"));
    }
    if let Some(value) = &data.flash {
        rows.push(("Flash", value.clone(), "exif-flash"));
    }
    if let Some(value) = &data.white_balance {
        rows.push(("White balance", value.clone(), "exif-white-balance"));
    }
    if let Some(value) = &data.metering_mode {
        rows.push(("Metering", value.clone(), "exif-metering"));
    }
    if let Some(value) = &data.exposure_program {
        rows.push(("Exposure program", value.clone(), "exif-program"));
    }
    if let Some(value) = &data.orientation {
        rows.push(("Orientation", value.clone(), "exif-orientation"));
    }
    if let Some(value) = &data.software {
        rows.push(("Software", value.clone(), "exif-software"));
    }
    if let Some(value) = &data.artist {
        rows.push(("Artist", value.clone(), "exif-artist"));
    }
    if let Some(value) = &data.copyright {
        rows.push(("Copyright", value.clone(), "exif-copyright"));
    }
    rows
}
