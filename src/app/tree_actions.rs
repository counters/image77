//! Directory tree selection, expansion, and keyboard navigation.

use std::path::{Path, PathBuf};

use super::loading::start_load;
use super::state::State;

/// Activates a tree directory row, toggling expansion and loading children when needed.
pub(crate) fn toggle_tree_dir(state: &mut State, path: PathBuf) {
    if !select_tree_dir(state, &path) {
        return;
    }
    let expanded = state
        .tree()
        .and_then(|tree| tree.node(&path))
        .is_some_and(|node| node.expanded && node.has_children());
    if expanded {
        collapse_tree_dir(state, &path);
    } else {
        expand_tree_dir(state, &path);
    }
}

/// Selects a tree directory and clears the active file when the directory changes.
fn select_tree_dir(state: &mut State, path: &Path) -> bool {
    let selected_changed = {
        let Some(tree) = state.tree.as_mut() else {
            return false;
        };
        let selected_changed = tree.selected() != Some(path);
        if !tree.select(path) {
            return false;
        }
        selected_changed
    };
    if selected_changed {
        state.selected_file = None;
        state.selected_image = None;
    }
    true
}

/// Moves selection to an adjacent visible tree row without wrapping past the tree root.
pub(crate) fn move_tree_selection(
    state: &mut State,
    path: &Path,
    offset: isize,
) -> Option<PathBuf> {
    let target = {
        let tree = state.tree()?;
        let rows = tree.visible_rows();
        let index = rows.iter().position(|row| row.path == path)?;
        let target = rows.get(index.checked_add_signed(offset)?)?;
        target.path.clone()
    };
    if !select_tree_dir(state, &target) {
        return None;
    }
    start_load(state, target.clone());
    Some(target)
}

/// Selects the parent of `path` when it belongs to the tree.
pub(crate) fn select_parent_tree_dir(state: &mut State, path: &Path) -> Option<PathBuf> {
    let parent = {
        let tree = state.tree()?;
        let parent = path.parent()?;
        tree.node(parent)?;
        parent.to_path_buf()
    };
    if !select_tree_dir(state, &parent) {
        return None;
    }
    start_load(state, parent.clone());
    Some(parent)
}

/// Expands a tree directory and loads its children when needed.
pub(crate) fn expand_tree_dir(state: &mut State, path: &Path) {
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    tree.expand(path);
    start_load(state, path.to_path_buf());
}

/// Collapses a tree directory; hiding the selected descendant moves selection to it.
pub(crate) fn collapse_tree_dir(state: &mut State, path: &Path) {
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    tree.collapse(path);
    let selected_is_descendant = tree
        .selected()
        .is_some_and(|selected| selected != path && selected.starts_with(path));
    if selected_is_descendant {
        tree.select(path);
        state.selected_file = None;
        state.selected_image = None;
    }
}
