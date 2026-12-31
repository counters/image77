//! Application header with the main hamburger menu for screens without a folder path.

use rune::tok;
use rune::{El, row, text};

use crate::app::{HEADER_H, State};
use crate::view::components::error_color;
use crate::view::menu_layer;
use crate::view::style::Style;

/// Builds the application header and returns its overlay layer.
pub(crate) fn header(s: &State, style: &Style) -> (El, Vec<El>) {
    let (menu, layer) = menu_layer::menu_control(s, style);
    let mut bar = row()
        .key("app-header")
        .role("banner")
        .w_full()
        .h(HEADER_H)
        .items_center()
        .justify_between()
        .gap(12.0)
        .px(12.0)
        .fill(style.surface())
        .border_sides([0.0, 0.0, 1.0, 0.0], style.border())
        .child(menu);

    if let Some(error) = &s.session.browser.error {
        bar = bar.child(
            text(error.as_str())
                .key("error")
                .font(tok::type_::LABEL)
                .color(error_color(style.dark))
                .max_w(240.0)
                .truncate(),
        );
    }

    (bar, layer)
}
