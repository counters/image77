//! Left sidebar directory tree.

use std::path::Path;

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Key, ScrollSpec, Tx, col, row, text};

use crate::app::{
    State, collapse_tree_dir, expand_tree_dir, move_tree_selection, select_parent_tree_dir,
    toggle_tree_dir,
};
use image77_core::tree::{self, Row};

const SIDEBAR_WIDTH: f32 = 240.0;

/// Builds the directory tree sidebar for the current root folder.
pub fn directory_tree(s: &State, t: &tok::Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    let mut rows = col()
        .key("directory-tree")
        .role("tree")
        .label("Directories")
        .w_full()
        .padding(6.0)
        .gap(2.0);

    if let Some(tree) = s.tree() {
        let rows_model = tree.visible_rows();
        for entry in &rows_model {
            rows = rows.child(tree_row(s, entry, t, accent));
        }
    }

    col()
        .key("sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .scroll(ScrollSpec::default())
        .child(rows)
}

fn focus_tree_row(tx: &mut Tx, path: &Path) {
    let key = tree::row_key(path);
    tx.focus(key.clone(), true);
    tx.scroll_into_view(key);
}

fn tree_row(s: &State, entry: &Row, t: &tok::Theme, accent: Color) -> El {
    let selected = s
        .tree()
        .and_then(|tree| tree.selected())
        .is_some_and(|selected| selected == entry.path.as_path());
    let indent = 8.0 + entry.depth as f32 * 14.0;
    let chevron = if entry.has_children {
        if entry.expanded {
            "\u{25be}"
        } else {
            "\u{25b8}"
        }
    } else {
        " "
    };
    let press_path = entry.path.clone();
    let key_path = entry.path.clone();
    let row_key = tree::row_key(&entry.path);

    let mut item = row()
        .key(row_key)
        .w_full()
        .h(28.0)
        .pl(indent)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .radius(tok::radius::SM)
        .fill(if selected {
            accent.alpha(0.18)
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .press_fill(t.press)
        .cursor(Cursor::Pointer)
        .role("treeitem")
        .label(entry.name.clone())
        .level((entry.depth + 1) as u32)
        .focus_selected(selected)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State| toggle_tree_dir(s, press_path.clone()))
        .on_key(move |s: &mut State, ev, tx| match ev.key {
            Key::Up => {
                if let Some(target) = move_tree_selection(s, &key_path, -1) {
                    focus_tree_row(tx, &target);
                }
                true
            }
            Key::Down => {
                if let Some(target) = move_tree_selection(s, &key_path, 1) {
                    focus_tree_row(tx, &target);
                }
                true
            }
            Key::Right => {
                expand_tree_dir(s, &key_path);
                true
            }
            Key::Left => {
                let expanded = s
                    .tree()
                    .and_then(|tree| tree.node(&key_path))
                    .is_some_and(|node| node.expanded && node.has_children());
                if expanded {
                    collapse_tree_dir(s, &key_path);
                } else if let Some(parent) = select_parent_tree_dir(s, &key_path) {
                    focus_tree_row(tx, &parent);
                }
                true
            }
            _ => false,
        })
        .child(
            text(chevron)
                .a11y_hidden()
                .font(type_::LABEL)
                .color(t.text_secondary)
                .w(12.0),
        )
        .child(
            text(entry.name.clone())
                .grow(1.0)
                .min_w(0.0)
                .font(type_::BODY)
                .color(if selected { t.text } else { t.text_secondary })
                .truncate(),
        );

    if entry.has_children {
        item = item.expanded(entry.expanded);
    }
    if selected {
        item = item.border(1.0, accent.alpha(0.35));
    }
    item
}
