//! Fullscreen image viewer with an image pane and a scrollable metadata/EXIF panel.

use std::fmt;

use rune::tok::{self, type_};
use rune::{
    Color, Cursor, El, Image, IntoTextStr, Key, Mods, ScrollSpec, SurfaceFit, col, el, row, text,
    text_static,
};

use crate::app::{
    ExifState, State, VIEWER_IMAGE_PADDING, VIEWER_PANEL_W, VIEWER_TOOLBAR_H, Viewer, close_viewer,
    next_viewer, previous_viewer, viewer_image_box, viewer_navigation,
};
use image77_core::directory::{
    ExtensionDisplay, FileKind, ImageFile, ModifiedDisplay, SizeDisplay,
};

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
        FileKind::Image => viewer.image.as_ref(),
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

fn metadata_panel(viewer: &Viewer, dimensions: Option<[u32; 2]>, t: &tok::Theme) -> El {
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
            if viewer.exif_rows.is_empty() {
                exif_section = exif_section.child(metadata_note("No metadata", t));
            } else {
                for row in &viewer.exif_rows {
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
