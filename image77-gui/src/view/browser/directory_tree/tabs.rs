//! Sidebar tab controls.

use image77_core::browser::SidebarTab;
use rune::tok::{self, type_};
use rune::{Color, Cursor, El, el, row, text_static};

use crate::app::{State, select_sidebar_tab};

/// Builds the tree/search tab list.
pub(super) fn tabs(s: &State, t: &tok::Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    row()
        .key("sidebar-tabs")
        .role("tablist")
        .label_static("Sidebar")
        .w_full()
        .h(40.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(tab(
            "sidebar-tab-tree",
            "Tree",
            s.session.sidebar_tab == SidebarTab::Tree,
            SidebarTab::Tree,
            t,
            accent,
        ))
        .child(tab(
            "sidebar-tab-search",
            "Search",
            s.session.sidebar_tab == SidebarTab::Search,
            SidebarTab::Search,
            t,
            accent,
        ))
}

fn tab(
    key: &'static str,
    label: &'static str,
    selected: bool,
    target: SidebarTab,
    t: &tok::Theme,
    accent: Color,
) -> El {
    el().key(key)
        .role("tab")
        .label_static(label)
        .a11y_selected(selected)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .center()
        .radius(tok::radius::SM)
        .fill(if selected {
            accent.alpha(0.18)
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .press_fill(t.press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(move |s: &mut State| select_sidebar_tab(s, target))
        .child(
            text_static(label)
                .a11y_hidden()
                .font(type_::LABEL)
                .color(if selected { t.text } else { t.text_secondary }),
        )
}
