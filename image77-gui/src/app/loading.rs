//! Background folder and EXIF loads and preview retention.

use std::collections::HashSet;
use std::path::PathBuf;

use rune::{SurfaceFit, Tx};

use crate::view::thumbnails::{THUMB_H, THUMB_W};
use image77_core::directory::{self, FileKind};

use super::state::{ExifState, LoadResult, PreviewEntry, State};

/// Applies completed background folder reads before the frame is committed.
pub fn poll(state: &mut State, _time: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(done) = state.results_rx.try_recv() {
        if let Some(tree) = state.tree.as_mut() {
            changed |= tree.apply(&done.path, done.request_id, done.result);
        }
    }
    while let Ok(done) = state.exif_rx.try_recv() {
        if let Some(viewer) = state.viewer.as_mut()
            && viewer.file.path == done.path
            && viewer.request_id == done.request_id
        {
            viewer.exif = match done.result {
                Ok(data) => ExifState::Ready(Box::new(data)),
                Err(error) => ExifState::Failed(error),
            };
            changed = true;
        }
    }
    changed |= refresh_previews(state);
    let selected_ready = state
        .selected_image
        .as_ref()
        .is_none_or(|(_, image)| image.is_ready() || image.error().is_some());
    if state.selected_image_ready != selected_ready {
        state.selected_image_ready = selected_ready;
        changed = true;
    }
    if let Some(viewer) = state.viewer.as_mut() {
        let viewer_ready = viewer
            .image
            .as_ref()
            .is_none_or(|image| image.is_ready() || image.error().is_some());
        if viewer.image_ready != viewer_ready {
            viewer.image_ready = viewer_ready;
            changed = true;
        }
    }
    changed
}

/// Retains thumbnail previews for the image files of the current folder
/// and reports when any preview becomes ready or fails.
fn refresh_previews(state: &mut State) -> bool {
    let mut changed = false;
    let image_paths: Vec<PathBuf> = state
        .current_files()
        .into_iter()
        .flatten()
        .filter(|file| file.kind == FileKind::Image)
        .map(|file| file.path.clone())
        .collect();
    for path in image_paths {
        if state.previews.contains_key(&path) {
            continue;
        }
        let image = state
            .cache
            .file_resized(&path, [THUMB_W, THUMB_H], 1.0, SurfaceFit::Fit);
        state
            .previews
            .insert(path, PreviewEntry { image, done: false });
        changed = true;
    }
    let current: HashSet<PathBuf> = state
        .current_files()
        .into_iter()
        .flatten()
        .map(|file| file.path.clone())
        .collect();
    state.previews.retain(|path, _| current.contains(path));
    for entry in state.previews.values_mut() {
        if !entry.done && (entry.image.is_ready() || entry.image.error().is_some()) {
            entry.done = true;
            changed = true;
        }
    }
    changed
}

/// Starts a background directory read for `path`, skipping unchanged requests.
pub(super) fn start_load(state: &mut State, path: PathBuf) {
    let request_id = state.next_request;
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    if !tree.begin_load(&path, request_id) {
        return;
    }
    state.next_request += 1;
    let results_tx = state.results_tx.clone();
    let waker = state.waker.clone();
    std::thread::spawn(move || {
        let result = directory::read_folder(&path);
        let _ = results_tx.send(LoadResult {
            path,
            request_id,
            result,
        });
        waker();
    });
}
