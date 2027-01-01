//! Scrollable sidebar body that hosts the active tab.

use image77_core::browser::SidebarTab;
use rune::{El, ScrollSpec, col};
use rune_kit::ScrollBar;

use crate::app::State;
use crate::view::style::Style;

use super::{search, tree};

/// Builds the scroll viewport for the selected tab.
pub(super) fn content(s: &State, style: &Style) -> El {
    match s.session.sidebar_tab {
        SidebarTab::Tree => scroll_pane("sidebar-tree-scroll", style, tree::tree(s, style)),
        SidebarTab::Search => scroll_pane("sidebar-search-scroll", style, search::search(s, style)),
    }
}

fn scroll_pane(key: &'static str, style: &Style, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(content)
        .scroll_bar_styled(style.scroll_bar())
}
