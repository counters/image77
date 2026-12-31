//! Folder browser screen: directory tree sidebar, thumbnail grid, and status bar.

mod sidebar;
mod status_bar;
pub(crate) mod thumbnails;

use rune::{El, col, row};

use crate::app::State;
use crate::view::style::Style;

/// Builds the folder browser screen for the current root folder.
pub(crate) fn browser(s: &State, style: &Style, scale: f32, menu: El) -> El {
    let sidebar = sidebar::sidebar(s, style, menu);
    let thumbnails = thumbnails::thumbnails(s, style, scale);
    let status = status_bar::status_bar(s, style);
    col()
        .key("browser")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(style.page())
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
