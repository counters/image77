//! Left browser sidebar: fixed menu row and tabs above a scrollable tree/search body.

mod content;
mod header;
mod search;
mod tabs;
mod tree;

use rune::{El, col};

use crate::app::State;
use crate::view::style::Style;

const SIDEBAR_WIDTH: f32 = 240.0;

/// Builds the sidebar with a fixed header and a scroll viewport for the active tab.
pub(super) fn sidebar(s: &State, style: &Style, menu: El) -> El {
    col()
        .key("sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(style.surface())
        .border_sides([0.0, 0.0, 1.0, 0.0], style.border())
        .child(header::header(s, style, menu))
        .child(tabs::tabs(s, style))
        .child(content::content(s, style))
}
