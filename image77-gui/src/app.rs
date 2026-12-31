//! Application state, folder-picker handlers, background loads, and startup wiring.

mod cache;
mod exif_rows;
mod image_actions;
mod loading;
mod picker;
mod search_actions;
mod settings_actions;
mod start_actions;
mod startup;
mod state;
mod tree_actions;

pub(crate) use image_actions::{
    close_viewer, hover_file, next_viewer, open_viewer, previous_viewer, select_file,
    viewer_navigation,
};
pub use image77_core::viewer::{ExifState, Viewer};
pub use loading::poll;
pub(crate) use picker::request_folder;
pub(crate) use search_actions::{
    decline_indexing, enable_indexing, select_sidebar_tab, submit_search, toggle_search_ai,
};
pub(crate) use settings_actions::{
    close_about, close_settings, open_about, open_settings, select_language, set_cache_previews,
    set_cache_recursive,
};
pub(crate) use start_actions::open_start;
pub use startup::{WINDOW_SIZE, setup, start};
pub(crate) use state::ExifRow;
pub use state::{AuxScreen, PreviewEntry, State};
pub(crate) use state::{HEADER_H, VIEWER_IMAGE_PADDING, VIEWER_PANEL_W, viewer_image_box};
pub(crate) use tree_actions::{
    collapse_tree_dir, expand_tree_dir, move_tree_selection, open_tree_dir, select_parent_tree_dir,
    toggle_tree_dir,
};
