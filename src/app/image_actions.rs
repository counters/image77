//! Image selection and fullscreen viewer actions.

use std::path::PathBuf;

use rune::SurfaceFit;

use crate::directory::FileKind;
use crate::exif;

use super::startup::WINDOW_SIZE;
use super::state::{ExifResult, ExifState, State, Viewer, viewer_image_box};

/// Decoded preview size used to read the selected image's dimensions.
const STATUS_PREVIEW_MAX_PX: f32 = 140.0;

/// Selects an image in the thumbnail grid.
pub(crate) fn select_file(state: &mut State, path: PathBuf) {
    let is_image = state
        .find_file(&path)
        .is_some_and(|file| file.kind == FileKind::Image);
    let preview = is_image.then(|| {
        let image = state.cache.file_resized(
            &path,
            [STATUS_PREVIEW_MAX_PX, STATUS_PREVIEW_MAX_PX],
            1.0,
            SurfaceFit::Fit,
        );
        (path.clone(), image)
    });
    state.selected_image_ready = preview
        .as_ref()
        .is_none_or(|(_, image)| image.is_ready() || image.error().is_some());
    state.selected_image = preview;
    state.selected_file = Some(path);
}

/// Opens an image in the fullscreen viewer and starts reading its EXIF metadata.
pub(crate) fn open_viewer(state: &mut State, path: PathBuf) {
    let Some(file) = state.find_file(&path).cloned() else {
        return;
    };
    select_file(state, path.clone());
    let request_id = state.next_request;
    state.next_request += 1;
    let image = (file.kind == FileKind::Image).then(|| {
        state
            .cache
            .file_resized(&path, viewer_image_box(WINDOW_SIZE), 1.0, SurfaceFit::Fit)
    });
    let image_ready = image
        .as_ref()
        .is_none_or(|image| image.is_ready() || image.error().is_some());
    state.viewer = Some(Viewer {
        file,
        image,
        image_ready,
        request_id,
        exif: ExifState::Loading,
    });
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
    state.viewer = None;
}
