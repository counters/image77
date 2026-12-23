//! Directory tree selection, expansion, and keyboard navigation.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use super::loading::start_load;
use super::state::State;

/// Activates a tree directory row, toggling expansion and loading children when needed.
pub(crate) fn toggle_tree_dir(state: &mut State, path: &Path) {
    if !select_tree_dir(state, path) {
        return;
    }
    let expanded = state
        .tree()
        .and_then(|tree| tree.node(path))
        .is_some_and(|node| node.expanded && node.has_children());
    if expanded {
        collapse_tree_dir(state, path);
    } else {
        expand_tree_dir(state, path);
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
        state.selected_file_index = None;
        state.selected_image = None;
    }
    true
}

/// Moves selection to an adjacent visible tree row without wrapping past the tree root.
///
/// Returns the cached widget key of the newly selected row for keyboard focus.
pub(crate) fn move_tree_selection(
    state: &mut State,
    path: &Path,
    offset: isize,
) -> Option<Rc<str>> {
    let (target_path, target_key) = {
        let tree = state.tree()?;
        let node = tree.adjacent_visible_node(path, offset)?;
        (Arc::clone(node.shared_path()), Rc::clone(node.widget_key()))
    };
    if !select_tree_dir(state, &target_path) {
        return None;
    }
    start_load(state, target_path);
    Some(target_key)
}

/// Selects the parent of `path` when it belongs to the tree.
///
/// Returns the cached widget key of the parent row for keyboard focus.
pub(crate) fn select_parent_tree_dir(state: &mut State, path: &Path) -> Option<Rc<str>> {
    let (parent_path, parent_key) = {
        let tree = state.tree()?;
        let parent = path.parent()?;
        let node = tree.node(parent)?;
        (Arc::clone(node.shared_path()), Rc::clone(node.widget_key()))
    };
    if !select_tree_dir(state, &parent_path) {
        return None;
    }
    start_load(state, parent_path);
    Some(parent_key)
}

/// Expands a tree directory and loads its children when needed.
pub(crate) fn expand_tree_dir(state: &mut State, path: &Path) {
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    tree.expand(path);
    let Some(shared_path) = tree.node(path).map(|node| Arc::clone(node.shared_path())) else {
        return;
    };
    start_load(state, shared_path);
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
        state.selected_file_index = None;
        state.selected_image = None;
    }
}
