//! Sidebar tab controls.

use image77_core::browser::SidebarTab;
use rune::{El, Tx, row};
use rune_kit::SegmentedControl;
use rune_kit::glyphs;

use crate::app::{State, select_sidebar_tab};
use crate::view::style::Style;

use super::SIDEBAR_WIDTH;

/// Builds the tree/search segmented control pinned above the scrollable body.
pub(super) fn tabs(s: &State, style: &Style) -> El {
    let selected = match s.session.sidebar_tab {
        SidebarTab::Tree => 0,
        SidebarTab::Search => 1,
    };
    let control = SegmentedControl::new(&["Tree", "Search"], Some(selected))
        .key("sidebar-tabs")
        .segment_key(0, "sidebar-tab-tree")
        .segment_key(1, "sidebar-tab-search")
        .icon(0, &glyphs::FOLDER)
        .icon(1, &glyphs::SEARCH)
        .as_tabs()
        .width(Some(SIDEBAR_WIDTH - 12.0))
        .on_pick(|state: &mut State, index: usize, _tx: &mut Tx| {
            let tab = match index {
                0 => SidebarTab::Tree,
                _ => SidebarTab::Search,
            };
            select_sidebar_tab(state, tab);
        })
        .build(&style.kit);
    row()
        .key("sidebar-tab-bar")
        .w_full()
        .h(40.0)
        .px(6.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], style.border())
        .child(control)
}
