//! Start-screen navigation and shared per-folder GUI state cleanup.

use super::state::State;

/// Clears GUI state derived from the previously open folder.
pub(super) fn clear_folder_view(state: &mut State) {
    state.selected_image = None;
    state.selected_image_ready = true;
    state.selected_image_size = None;
    state.viewer_image = None;
    state.viewer_image_ready = true;
    state.exif_rows.clear();
    state.previews.clear();
    state.previews_synced = None;
    state.preview_source_sizes.clear();
    state.viewer_nav_hover = false;
    state.aux_screen = None;
    state.preview_recursive_root = None;
    if let Some(service) = state.preview_cache.as_ref() {
        service.cancel_recursive();
    }
}

/// Leaves the current folder and returns to the start screen.
pub(crate) fn open_start(state: &mut State) {
    state.menu_open = false;
    state.session.leave_folder();
    clear_folder_view(state);
}
