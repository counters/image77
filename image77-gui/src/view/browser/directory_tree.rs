//! Left sidebar with directory-tree and EXIF-search tabs.

mod search;
mod tabs;
mod tree;

use image77_core::browser::SidebarTab;
use rune::tok;
use rune::{El, ScrollSpec, col};

use crate::app::State;

const SIDEBAR_WIDTH: f32 = 240.0;

/// Builds the sidebar and selects the content for the active tab.
pub fn directory_tree(s: &State, t: &tok::Theme, dark: bool) -> El {
    let content = match s.session.sidebar_tab {
        SidebarTab::Tree => tree::tree(s, t, dark),
        SidebarTab::Search => search::search(s, t, dark),
    };
    col()
        .key("sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .scroll(ScrollSpec::default())
        .child(super::current_path::current_path(s, t))
        .child(tabs::tabs(s, t, dark))
        .child(content)
}
