//! Folder browser screen: toolbar, directory tree sidebar, thumbnail grid, and status bar.

mod directory_tree;
mod status_bar;
pub(crate) mod thumbnails;
mod toolbar;

use std::path::Path;

use rune::tok;
use rune::{El, col, row};

use crate::app::State;

/// Builds the folder browser screen for the current root folder.
pub(crate) fn browser(s: &State, root: &Path, t: &tok::Theme, dark: bool, scale: f32) -> El {
    let toolbar = toolbar::toolbar(s, root, t, dark);
    let sidebar = directory_tree::directory_tree(s, t, dark);
    let thumbnails = thumbnails::thumbnails(s, t, dark, scale);
    let status = status_bar::status_bar(s, t, dark);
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
