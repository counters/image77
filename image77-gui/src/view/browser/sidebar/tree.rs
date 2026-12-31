//! Directory tree tab.

use std::path::Path;
use std::sync::Arc;

use image77_core::tree::Node;
use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Key, Span, Tx, col, el, row, text, text_static};

use crate::app::{
    State, collapse_tree_dir, expand_tree_dir, move_tree_selection, open_tree_dir,
    select_parent_tree_dir, toggle_tree_dir,
};
use crate::view::style::Style;

/// Builds the directory tree for the current root folder.
pub(super) fn tree(s: &State, style: &Style) -> El {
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
            rows = Some(current.child(tree_row(selected, node, depth, style)));
        });
    }
    let rows = rows.expect("directory rows initialized");

    col().key("directory-tree-content").w_full().child(rows)
}

fn focus_tree_row(tx: &mut Tx, key: &str) {
    tx.focus(key.to_owned(), true);
    tx.scroll_into_view(key.to_owned());
}

fn tree_row(selected: Option<&Path>, entry: &Node, depth: usize, style: &Style) -> El {
    let accent = style.accent();
    let hover_fill = accent.alpha(0.18);
    let selected_fill = style.hover();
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
    let open_path = Arc::clone(entry.shared_path());
    let double_path = Arc::clone(entry.shared_path());
    let key_path = Arc::clone(entry.shared_path());
    let focus_key = entry.widget_key().to_string();
    let chevron_text = text_static(chevron)
        .a11y_hidden()
        .font(type_::LABEL)
        .color(style.muted());

    let arrow = if has_children {
        let arrow_path = Arc::clone(entry.shared_path());
        let arrow_focus_key = focus_key.clone();
        el().key(format!("{}:toggle", entry.widget_key()))
            .size(18.0, 20.0)
            .center()
            .radius(tok::radius::SM)
            .cursor(Cursor::Pointer)
            .hover_fill(hover_fill)
            .press_fill(style.pressed())
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.focus(arrow_focus_key.clone(), true);
                toggle_tree_dir(s, &arrow_path);
            })
            .child(chevron_text)
    } else {
        el().size(18.0, 20.0).center().child(chevron_text)
    };

    let mut name = text(entry.name_shared())
        .grow(1.0)
        .min_w(0.0)
        .font(type_::BODY)
        .color(if is_selected {
            style.text()
        } else {
            style.muted()
        })
        .truncate();
    if is_selected {
        name = name.spans([Span::new(0, entry.name.len()).bold()]);
    }

    let content = row()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center_y()
        .radius(tok::radius::SM)
        .cursor(Cursor::Pointer)
        .hover_fill(hover_fill)
        .press_fill(style.pressed())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.focus(focus_key.clone(), true);
            open_tree_dir(s, &open_path);
        })
        .on_double_press(move |s: &mut State| toggle_tree_dir(s, &double_path))
        .child(name);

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
            selected_fill
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(hover_fill)
        .press_fill(style.pressed())
        .role("treeitem")
        .label(entry.name.clone())
        .level((depth + 1) as u32)
        .focus_selected(is_selected)
        .focusable(true)
        .on_key(move |s: &mut State, ev, tx| match ev.key {
            Key::Enter => {
                open_tree_dir(s, &key_path);
                true
            }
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
        .child(arrow)
        .child(content);

    if has_children {
        item = item.expanded(entry.expanded);
    }
    item
}
