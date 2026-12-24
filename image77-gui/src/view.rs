//! Pure view function and screen composition.

mod directory_tree;
mod settings;
mod status_bar;
pub(crate) mod thumbnails;
mod toolbar;
mod viewer;

use rune::tok::{self, type_};
use rune::{Align, Color, Cursor, Cx, El, col, el, row, text, text_static};

use crate::app::{State, open_settings, request_folder};

/// Renders the application screen from the current state.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let screen = match (&s.selected, &s.viewer) {
        (Some(_), Some(_)) => {
            let window_size = cx.window_size();
            viewer::viewer(s, &t, dark, window_size)
        }
        (Some(root), None) => {
            let scale = cx.env().scale;
            let toolbar = toolbar::toolbar(s, root, &t, dark);
            let sidebar = directory_tree::directory_tree(s, &t, dark);
            let thumbnails = thumbnails::thumbnails(s, &t, dark, scale);
            let status = status_bar::status_bar(s, &t);
            col()
                .key("browser")
                .w_full()
                .h_full()
                .min_h(0.0)
                .fill(t.bg)
                .child(toolbar)
                .child(
                    row()
                        .key("browser-body")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .child(sidebar)
                        .child(thumbnails),
                )
                .child(status)
        }
        (None, _) => start_screen(s, &t, dark),
    };
    if s.settings_open {
        col()
            .key("app-root")
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(screen)
            .child(settings::settings_dialog(s, &t, dark))
    } else {
        screen
    }
}

fn start_screen(s: &State, t: &tok::Theme, dark: bool) -> El {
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

    let settings_button = el()
        .key("open-settings")
        .role("button")
        .label_static("Settings")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(18.0)
        .py(9.0)
        .min_w(140.0)
        .radius(tok::radius::LG)
        .fill(t.card)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .border(1.0, t.card_border)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(open_settings)
        .child(
            text_static("Settings")
                .a11y_hidden()
                .font(type_::BODY)
                .color(t.text),
        );

    let mut screen = col()
        .w_full()
        .h_full()
        .center()
        .gap(18.0)
        .fill(t.bg)
        .child(button)
        .child(settings_button);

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
