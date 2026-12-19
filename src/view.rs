//! Pure view function and presentational helpers.

use rune::tok::{self, type_};
use rune::{Align, Color, Cursor, Cx, El, col, el, text};

use crate::app::{State, request_folder};

/// Renders the application screen from the current state.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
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
        .label("Open folder")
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
            text("Open folder")
                .a11y_hidden()
                .font(type_::TITLE)
                .color(button_text),
        );

    let mut screen = col()
        .w_full()
        .h_full()
        .center()
        .gap(18.0)
        .fill(t.bg)
        .child(button);

    if let Some(error) = &s.error {
        screen = screen.child(
            text(error.as_str())
                .key("error")
                .font(type_::BODY)
                .color(error_color(dark))
                .align(Align::Center)
                .max_w(520.0)
                .wrap(),
        );
    } else if let Some(path) = &s.selected {
        screen = screen.child(
            col()
                .key("selection")
                .items_center()
                .gap(4.0)
                .child(
                    text("Selected folder")
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                )
                .child(
                    text(path.display().to_string())
                        .key("selected-path")
                        .font(type_::BODY)
                        .color(t.text)
                        .align(Align::Center)
                        .max_w(520.0)
                        .truncate_middle()
                        .selectable(true),
                ),
        );
    }

    screen
}

fn error_color(dark: bool) -> Color {
    if dark {
        Color::srgb_u8(255, 138, 138)
    } else {
        Color::srgb_u8(180, 35, 24)
    }
}
