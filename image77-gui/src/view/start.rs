//! Start screen with the folder picker entry.

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, col, el, text_static};

use crate::app::{State, request_folder};

/// Builds the initial screen shown before a folder is chosen.
pub(crate) fn start_screen(s: &State, t: &tok::Theme, dark: bool) -> El {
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

    let button = el()
        .key("open-folder")
        .role("button")
        .label_static("Open folder")
        .focusable(true)
        .disabled(s.picking)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(22.0)
        .py(11.0)
        .min_w(140.0)
        .radius(tok::radius::LG)
        .fill(button_fill)
        .hover_fill(button_fill_hover)
        .press_fill(button_fill_press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(request_folder)
        .child(
            text_static("Open folder")
                .a11y_hidden()
                .font(type_::TITLE)
                .color(button_text),
        );

    col().w_full().h_full().center().fill(t.bg).child(button)
}
