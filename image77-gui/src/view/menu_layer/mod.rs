//! Menu layer: hamburger menu with contextual text such as the current directory path.

mod current_path;
mod menu;

use rune::tok;
use rune::{El, row};

use crate::app::State;

pub(crate) use current_path::current_path;

/// Builds the hamburger menu control and returns its overlay layer.
pub(crate) fn menu_control(s: &State, dark: bool) -> (El, Vec<El>) {
    menu::build(s, dark)
}

/// Builds the browser menu layer with the menu button and right-aligned content.
pub(crate) fn menu_layer(s: &State, t: &tok::Theme, dark: bool, content: El) -> (El, Vec<El>) {
    let (menu, layer) = menu::build(s, dark);
    let bar = row()
        .key("menu-layer")
        .w_full()
        .h(34.0)
        .items_center()
        .gap(8.0)
        .px(tok::space::S3)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(menu)
        .child(content);
    (bar, layer)
}
