//! Image selection and fullscreen viewer actions, bridging core transitions to Rune handles.

use std::path::Path;
use std::sync::Arc;

use image77_core::exif;
use image77_core::session::{ExifRequest, Selection, ViewerOpened};
use rune::SurfaceFit;

use super::cache;
use super::startup::WINDOW_SIZE;
use super::state::{ExifResult, State, animation_limits, viewer_image_box};

/// Decoded preview size used to read the selected image's dimensions.
const STATUS_PREVIEW_MAX_PX: f32 = 140.0;

/// Returns whether the viewer has a previous or next file in the current folder.
pub(crate) fn viewer_navigation(state: &State) -> (bool, bool) {
    state.session.viewer_navigation()
}

/// Opens the previous file in the fullscreen viewer, when it exists.
pub(crate) fn previous_viewer(state: &mut State) {
    if let Some(opened) = state.session.previous_viewer() {
        let path = Arc::clone(&opened.shared_path);
        present_viewer(state, &path, opened);
    }
}

/// Opens the next file in the fullscreen viewer, when it exists.
pub(crate) fn next_viewer(state: &mut State) {
    if let Some(opened) = state.session.next_viewer() {
        let path = Arc::clone(&opened.shared_path);
        present_viewer(state, &path, opened);
    }
}

/// Tracks the thumbnail under the pointer so only the hovered grid tile can animate.
pub(crate) fn hover_file(state: &mut State, path: &Arc<Path>, inside: bool) {
    state.session.hover_file(path, inside);
}

/// Selects an image in the thumbnail grid.
pub(crate) fn select_file(state: &mut State, path: &Path) {
    let Selection {
        shared_path,
        is_image,
    } = state.session.select_file(path);
    set_selected_preview(state, path, shared_path, is_image);
}

/// Decodes and retains the small preview used by the status bar.
fn set_selected_preview(state: &mut State, path: &Path, shared_path: Arc<Path>, is_image: bool) {
    state.selected_image_size = None;
    if !is_image {
        state.selected_image = None;
        state.selected_image_ready = true;
        return;
    }
    let cacheable = state.preview_cache.is_some()
        && !cache::is_svg_path(path)
        && state
            .find_file(path)
            .is_some_and(|file| file.modified.is_some());
    let preview = if cacheable {
        state.selected_image_size = state.preview_source_sizes.get(path).copied();
        // Prefer an already-ready cached preview. If it is not ready yet, decode it instantly
        // (re-reading just this one file) so the status bar is not empty while waiting for the
        // cache worker; the cached preview replaces it as soon as it becomes ready.
        match state.previews.get(path) {
            Some(entry) if entry.done => Some((Arc::clone(&shared_path), entry.image.clone())),
            _ => {
                let image = state.cache.file_resized(
                    path,
                    [STATUS_PREVIEW_MAX_PX, STATUS_PREVIEW_MAX_PX],
                    1.0,
                    SurfaceFit::Fit,
                );
                Some((shared_path, image))
            }
        }
    } else {
        let image = state.cache.file_resized(
            path,
            [STATUS_PREVIEW_MAX_PX, STATUS_PREVIEW_MAX_PX],
            1.0,
            SurfaceFit::Fit,
        );
        Some((shared_path, image))
    };
    state.selected_image_ready = preview
        .as_ref()
        .is_none_or(|(_, image)| image.is_ready() || image.error().is_some());
    state.selected_image = preview;
}

/// Clears the status-bar preview when the core selection dropped the selected file.
pub(super) fn sync_selected_preview(state: &mut State) {
    if state.session.browser.selected_file.is_none() {
        state.selected_image = None;
        state.selected_image_ready = true;
        state.selected_image_size = None;
    }
}

/// Opens an image in the fullscreen viewer and starts reading its EXIF metadata.
pub(crate) fn open_viewer(state: &mut State, path: &Path) {
    let Some(opened) = state.session.open_viewer(path) else {
        return;
    };
    state.menu_open = false;
    present_viewer(state, path, opened);
}

/// Applies viewer side effects for a viewer opened by the core session.
fn present_viewer(state: &mut State, path: &Path, opened: ViewerOpened) {
    let ViewerOpened {
        shared_path,
        is_image,
        exif,
    } = opened;
    set_selected_preview(state, path, shared_path, is_image);
    let viewer_image = is_image.then(|| {
        state.cache.file_resized_with_limits(
            path,
            viewer_image_box(WINDOW_SIZE),
            1.0,
            SurfaceFit::Fit,
            animation_limits(),
        )
    });
    state.viewer_image_ready = viewer_image
        .as_ref()
        .is_none_or(|image| image.is_ready() || image.error().is_some());
    state.viewer_image = viewer_image;
    state.exif_rows.clear();
    let ExifRequest { path, request_id } = exif;
    let exif_tx = state.exif_tx.clone();
    let waker = state.waker.clone();
    std::thread::spawn(move || {
        let result = exif::read(&path);
        let _ = exif_tx.send(ExifResult {
            path,
            request_id,
            result,
        });
        waker();
    });
}

/// Closes the fullscreen viewer and returns to the folder browser.
pub(crate) fn close_viewer(state: &mut State) {
    state.session.close_viewer();
    state.viewer_image = None;
    state.viewer_image_ready = true;
    state.exif_rows.clear();
    state.viewer_nav_hover = false;
}
