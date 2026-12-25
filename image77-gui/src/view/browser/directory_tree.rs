//! Left sidebar directory tree.

use std::path::Path;
use std::sync::Arc;

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Key, ScrollSpec, Tx, col, row, text, text_static};

use crate::app::{
    State, collapse_tree_dir, expand_tree_dir, move_tree_selection, select_parent_tree_dir,
    toggle_tree_dir,
};
use image77_core::tree::Node;

const SIDEBAR_WIDTH: f32 = 240.0;

/// Builds the directory tree sidebar for the current root folder.
pub fn directory_tree(s: &State, t: &tok::Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    let mut rows = Some(
        col()
            .key("directory-tree")
            .role("tree")
            .label_static("Directories")
            .w_full()
            .padding(6.0)
            .gap(2.0),
    );

    if let Some(tree) = s.tree() {
        let selected = tree.selected();
        tree.for_each_visible(|node, depth| {
            let current = rows.take().expect("directory rows initialized");
            rows = Some(current.child(tree_row(selected, node, depth, t, accent)));
        });
    }
    let rows = rows.expect("directory rows initialized");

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

fn focus_tree_row(tx: &mut Tx, key: &str) {
    tx.focus(key.to_owned(), true);
    tx.scroll_into_view(key.to_owned());
}

fn tree_row(
    selected: Option<&Path>,
    entry: &Node,
    depth: usize,
    t: &tok::Theme,
    accent: Color,
) -> El {
    let is_selected = selected == Some(entry.shared_path().as_ref());
    let has_children = entry.has_children();
    let indent = 8.0 + depth as f32 * 14.0;
    let chevron = if has_children {
        if entry.expanded {
            "\u{25be}"
        } else {
            "\u{25b8}"
        }
    } else {
        " "
    };
    let press_path = Arc::clone(entry.shared_path());
    let key_path = Arc::clone(entry.shared_path());

    let mut item = row()
        .key(entry.widget_key())
        .w_full()
        .h(28.0)
        .pl(indent)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .radius(tok::radius::SM)
        .fill(if is_selected {
            accent.alpha(0.18)
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .press_fill(t.press)
        .cursor(Cursor::Pointer)
        .role("treeitem")
        .label(entry.name.clone())
        .level((depth + 1) as u32)
        .focus_selected(is_selected)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State| toggle_tree_dir(s, &press_path))
        .on_key(move |s: &mut State, ev, tx| match ev.key {
            Key::Up => {
                if let Some(key) = move_tree_selection(s, &key_path, -1) {
                    focus_tree_row(tx, &key);
                }
                true
            }
            Key::Down => {
                if let Some(key) = move_tree_selection(s, &key_path, 1) {
                    focus_tree_row(tx, &key);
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
                } else if let Some(key) = select_parent_tree_dir(s, &key_path) {
                    focus_tree_row(tx, &key);
                }
                true
            }
            _ => false,
        })
        .child(
            text_static(chevron)
                .a11y_hidden()
                .font(type_::LABEL)
                .color(t.text_secondary)
                .w(12.0),
        )
        .child(
            text(entry.name_shared())
                .grow(1.0)
                .min_w(0.0)
                .font(type_::BODY)
                .color(if is_selected {
                    t.text
                } else {
                    t.text_secondary
                })
                .truncate(),
        );

    if has_children {
        item = item.expanded(entry.expanded);
    }
    if is_selected {
        item = item.border(1.0, accent.alpha(0.35));
    }
    item
}
