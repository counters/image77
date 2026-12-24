//! Image selection and fullscreen viewer actions.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rune::SurfaceFit;

use image77_core::directory::FileKind;
use image77_core::exif;

use super::startup::WINDOW_SIZE;
use super::state::{ExifResult, ExifState, State, Viewer, animation_limits, viewer_image_box};

#[derive(Clone, Copy)]
enum ViewerDirection {
    Previous,
    Next,
}

fn viewer_position(state: &State) -> Option<(usize, usize)> {
    let viewer = state.viewer.as_ref()?;
    let files = state.current_files()?;
    if files
        .get(viewer.file_index)
        .is_some_and(|file| file.path.as_path() == viewer.path())
    {
        return Some((viewer.file_index, files.len()));
    }
    let index = files
        .iter()
        .position(|file| file.path.as_path() == viewer.path())?;
    Some((index, files.len()))
}

fn adjacent_viewer_index(state: &State, direction: ViewerDirection) -> Option<usize> {
    let (index, len) = viewer_position(state)?;
    let target = match direction {
        ViewerDirection::Previous => index.checked_sub(1),
        ViewerDirection::Next => index.checked_add(1),
    };
    target.filter(|target| *target < len)
}

/// Returns whether the viewer has a previous or next file in the current folder.
pub(crate) fn viewer_navigation(state: &State) -> (bool, bool) {
    let Some((index, len)) = viewer_position(state) else {
        return (false, false);
    };
    let previous = index.checked_sub(1).is_some();
    let next = index.checked_add(1).is_some_and(|next| next < len);
    (previous, next)
}

fn navigate_viewer(state: &mut State, direction: ViewerDirection) {
    let Some(index) = adjacent_viewer_index(state, direction) else {
        return;
    };
    let Some(path) = state.current_file_path(index) else {
        return;
    };
    open_viewer(state, &path);
}

/// Opens the previous file in the fullscreen viewer, when it exists.
pub(crate) fn previous_viewer(state: &mut State) {
    navigate_viewer(state, ViewerDirection::Previous);
}

/// Opens the next file in the fullscreen viewer, when it exists.
pub(crate) fn next_viewer(state: &mut State) {
    navigate_viewer(state, ViewerDirection::Next);
}

/// Decoded preview size used to read the selected image's dimensions.
const STATUS_PREVIEW_MAX_PX: f32 = 140.0;

fn select_file_at(
    state: &mut State,
    path: &Path,
    file_index: Option<usize>,
    is_image: bool,
    shared_path: Arc<Path>,
) {
    let preview = is_image.then(|| {
        let image = state.cache.file_resized(
            path,
            [STATUS_PREVIEW_MAX_PX, STATUS_PREVIEW_MAX_PX],
            1.0,
            SurfaceFit::Fit,
        );
        (shared_path, image)
    });
    state.selected_image_ready = preview
        .as_ref()
        .is_none_or(|(_, image)| image.is_ready() || image.error().is_some());
    state.selected_image = preview;
    state.selected_file = Some(path.to_path_buf());
    state.selected_file_index = file_index;
}

/// Tracks the thumbnail under the pointer so only the hovered grid tile can animate.
pub(crate) fn hover_file(state: &mut State, path: &Arc<Path>, inside: bool) {
    if inside {
        if !state
            .hovered_file
            .as_ref()
            .is_some_and(|hovered| same_path(hovered, path))
        {
            state.hovered_file = Some(Arc::clone(path));
        }
    } else if state
        .hovered_file
        .as_ref()
        .is_some_and(|hovered| same_path(hovered, path))
    {
        state.hovered_file = None;
    }
}

/// Compares shared paths without allocating, fast-pathing identical allocations.
fn same_path(left: &Arc<Path>, right: &Arc<Path>) -> bool {
    Arc::ptr_eq(left, right) || left.as_ref() == right.as_ref()
}

/// Selects an image in the thumbnail grid.
pub(crate) fn select_file(state: &mut State, path: &Path) {
    let (file_index, is_image) = match state.current_files() {
        Some(files) => match files.iter().position(|file| file.path.as_path() == path) {
            Some(index) => (Some(index), files[index].kind == FileKind::Image),
            None => (None, false),
        },
        None => (None, false),
    };
    let shared_path = file_index
        .and_then(|index| state.current_file_path(index))
        .unwrap_or_else(|| Arc::from(path));
    select_file_at(state, path, file_index, is_image, shared_path);
}

/// Opens an image in the fullscreen viewer and starts reading its EXIF metadata.
pub(crate) fn open_viewer(state: &mut State, path: &Path) {
    let Some((file_index, file)) = state.file_with_index(path) else {
        return;
    };
    let file = file.clone();
    let node = state.current_node();
    let shared_path = node
        .and_then(|node| node.file_path_at(file_index))
        .cloned()
        .unwrap_or_else(|| Arc::from(path));
    let name_shared = node
        .and_then(|node| node.file_name_at(file_index))
        .cloned()
        .unwrap_or_else(|| Rc::from(file.name.as_str()));
    select_file_at(
        state,
        path,
        Some(file_index),
        file.kind == FileKind::Image,
        Arc::clone(&shared_path),
    );
    let request_id = state.next_request;
    state.next_request += 1;
    let image = (file.kind == FileKind::Image).then(|| {
        state.cache.file_resized_with_limits(
            &file.path,
            viewer_image_box(WINDOW_SIZE),
            1.0,
            SurfaceFit::Fit,
            animation_limits(),
        )
    });
    let image_ready = image
        .as_ref()
        .is_none_or(|image| image.is_ready() || image.error().is_some());
    state.hovered_file = None;
    state.viewer = Some(Viewer {
        file,
        image,
        image_ready,
        request_id,
        exif: ExifState::Loading,
        exif_rows: Vec::new(),
        file_index,
        name_shared,
    });
    let exif_tx = state.exif_tx.clone();
    let waker = state.waker.clone();
    std::thread::spawn(move || {
        let result = exif::read(&shared_path);
        let _ = exif_tx.send(ExifResult {
            path: shared_path,
            request_id,
            result,
        });
        waker();
    });
}

/// Closes the fullscreen viewer and returns to the folder browser.
pub(crate) fn close_viewer(state: &mut State) {
    state.viewer = None;
    state.viewer_nav_hover = false;
}
