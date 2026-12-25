//! Toolbar for the folder browser: change-folder action, current root path, and errors.

use std::path::Path;

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, row, text, text_static};

use crate::app::{State, open_settings, request_folder};
use crate::view::components::error_color;

/// Builds the top toolbar shown while browsing a folder.
pub fn toolbar(s: &State, root: &Path, t: &tok::Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    let button_fill = if s.picking {
        accent.alpha(0.55)
    } else {
        accent
    };
    let button_fill_hover = if s.picking {
        button_fill
    } else {
        accent.mix(Color::WHITE, 0.14)
    };
    let button_fill_press = if s.picking {
        button_fill
    } else {
        accent.mix(Color::BLACK, 0.12)
    };
    let button_text = if s.picking {
        Color::WHITE.alpha(0.75)
    } else {
        Color::WHITE
    };

    let change_button = rune::el()
        .key("change-folder")
        .role("button")
        .label_static("Change folder")
        .focusable(true)
        .disabled(s.picking)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(14.0)
        .py(7.0)
        .radius(tok::radius::MD)
        .fill(button_fill)
        .hover_fill(button_fill_hover)
        .press_fill(button_fill_press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(request_folder)
        .child(
            text_static("Change folder")
                .a11y_hidden()
                .font(type_::TITLE)
                .color(button_text),
        );

    let settings_button = rune::el()
        .key("open-settings")
        .role("button")
        .label_static("Settings")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(14.0)
        .py(7.0)
        .radius(tok::radius::MD)
        .fill(t.control_track)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(open_settings)
        .child(
            text_static("Settings")
                .a11y_hidden()
                .font(type_::LABEL)
                .color(t.text),
        );

    let mut bar = row()
        .key("toolbar")
        .w_full()
        .h(50.0)
        .items_center()
        .gap(12.0)
        .px(12.0)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(change_button)
        .child(
            text(format_args!("{}", root.display()))
                .key("selected-path")
                .grow(1.0)
                .min_w(0.0)
                .font(type_::BODY)
                .color(t.text_secondary)
                .truncate_middle()
                .selectable(true),
        );

    if let Some(error) = &s.session.browser.error {
        bar = bar.child(
            text(error.as_str())
                .key("error")
                .font(type_::LABEL)
                .color(error_color(dark))
                .max_w(240.0)
                .truncate(),
        );
    }

    bar.child(settings_button)
}
