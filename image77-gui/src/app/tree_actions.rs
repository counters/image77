//! Directory tree selection, expansion, and keyboard navigation adapters.

use std::path::Path;
use std::rc::Rc;

use image77_core::session::TreeSelection;

use super::image_actions::sync_selected_preview;
use super::loading::start_load;
use super::state::State;

/// Opens a tree directory without changing whether it is expanded.
pub(crate) fn open_tree_dir(state: &mut State, path: &Path) {
    let request = state.session.open_tree_dir(path);
    start_request(state, request);
    sync_selected_preview(state);
}

/// Activates a tree directory row, toggling expansion and loading children when needed.
pub(crate) fn toggle_tree_dir(state: &mut State, path: &Path) {
    let request = state.session.toggle_tree_dir(path);
    start_request(state, request);
    sync_selected_preview(state);
}

/// Moves selection to an adjacent visible tree row without wrapping past the tree root.
///
/// Returns the cached widget key of the newly selected row for keyboard focus.
pub(crate) fn move_tree_selection(
    state: &mut State,
    path: &Path,
    offset: isize,
) -> Option<Rc<str>> {
    let TreeSelection { focus_key, load } = state.session.move_tree_selection(path, offset)?;
    start_request(state, load);
    sync_selected_preview(state);
    Some(focus_key)
}

/// Selects the parent of `path` when it belongs to the tree.
///
/// Returns the cached widget key of the parent row for keyboard focus.
pub(crate) fn select_parent_tree_dir(state: &mut State, path: &Path) -> Option<Rc<str>> {
    let TreeSelection { focus_key, load } = state.session.select_parent_tree_dir(path)?;
    start_request(state, load);
    sync_selected_preview(state);
    Some(focus_key)
}

/// Expands a tree directory and loads its children when needed.
pub(crate) fn expand_tree_dir(state: &mut State, path: &Path) {
    let request = state.session.expand_tree_dir(path);
    start_request(state, request);
}

/// Collapses a tree directory; hiding the selected descendant moves selection to it.
pub(crate) fn collapse_tree_dir(state: &mut State, path: &Path) {
    state.session.collapse_tree_dir(path);
    sync_selected_preview(state);
}

fn start_request(state: &mut State, request: Option<image77_core::LoadRequest>) {
    if let Some(request) = request {
        start_load(state, request);
    }
}
