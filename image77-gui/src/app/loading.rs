//! Background folder and EXIF I/O and Rune preview handle synchronization.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use image77_core::directory::{self, FileKind};
use image77_core::session::LoadRequest;
use image77_core::viewer::ExifState;
use rune::{ImageCache, SurfaceFit, Tx};

use crate::view::browser::thumbnails::{THUMB_H, THUMB_W};

use super::exif_rows::exif_rows;
use super::state::{ExifRow, LoadResult, PreviewEntry, State, animation_limits};

/// Applies completed background reads before the frame is committed.
pub fn poll(state: &mut State, _time: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(done) = state.results_rx.try_recv() {
        changed |= state
            .session
            .apply_folder_result(&done.path, done.request_id, done.result);
    }
    let mut exif_changed = false;
    while let Ok(done) = state.exif_rx.try_recv() {
        exif_changed |= state
            .session
            .apply_exif_result(&done.path, done.request_id, done.result);
    }
    if exif_changed {
        refresh_exif_rows(state);
        changed = true;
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
    if state.session.viewer.is_some() {
        let viewer_ready = state
            .viewer_image
            .as_ref()
            .is_none_or(|image| image.is_ready() || image.error().is_some());
        if state.viewer_image_ready != viewer_ready {
            state.viewer_image_ready = viewer_ready;
            changed = true;
        }
    }
    changed
}

/// Rebuilds the cached EXIF presenter rows from the viewer's domain state.
fn refresh_exif_rows(state: &mut State) {
    let rows: Vec<ExifRow> = state
        .session
        .viewer
        .as_ref()
        .and_then(|viewer| match &viewer.exif {
            ExifState::Ready(Some(data)) => Some(exif_rows(data)),
            _ => None,
        })
        .unwrap_or_default();
    state.exif_rows = rows;
}

/// Retains thumbnail previews for the image files of the current folder
/// and reports when any preview becomes ready or fails.
fn refresh_previews(state: &mut State) -> bool {
    let State {
        session,
        previews,
        previews_synced,
        cache,
        ..
    } = state;
    let Some(node) = session.browser.loaded_node() else {
        let cleared = !previews.is_empty() || session.browser.hovered_file().is_some();
        previews.clear();
        session.browser.clear_hover();
        *previews_synced = None;
        return cleared;
    };
    let mut changed = false;
    if previews_synced.as_deref() != Some(node.shared_path().as_ref()) {
        let files = node.files.as_slice();
        let image_paths: HashSet<&Path> = files
            .iter()
            .filter(|file| file.kind == FileKind::Image)
            .map(|file| file.path.as_path())
            .collect();
        previews.retain(|path, _| image_paths.contains(path.as_path()));
        for file in files.iter().filter(|file| file.kind == FileKind::Image) {
            if previews.contains_key(&file.path) {
                continue;
            }
            let image = cache.file_resized(&file.path, [THUMB_W, THUMB_H], 1.0, SurfaceFit::Fit);
            previews.insert(
                file.path.clone(),
                PreviewEntry {
                    image,
                    done: false,
                    animation: None,
                    animation_done: false,
                },
            );
        }
        *previews_synced = Some(Arc::clone(node.shared_path()));
        session.browser.clear_hover();
        changed = true;
    }
    // Only active tiles of the visible grid may animate; every other animated handle is
    // released so its playback and decoded frames stop.
    for (path, entry) in previews.iter_mut() {
        if session.should_animate_thumbnail(path) {
            ensure_animation(entry, cache, path);
        } else if entry.animation.is_some() {
            entry.animation = None;
            entry.animation_done = false;
            changed = true;
        }
        if !entry.done && (entry.image.is_ready() || entry.image.error().is_some()) {
            entry.done = true;
            changed = true;
        }
        if !entry.animation_done
            && let Some(animation) = entry.animation.as_ref()
            && (animation.is_ready() || animation.error().is_some())
        {
            entry.animation_done = true;
            changed = true;
        }
    }
    changed
}

/// Starts an animated preview decode for an active thumbnail when its format can animate and
/// no animated handle exists yet.
fn ensure_animation(entry: &mut PreviewEntry, cache: &ImageCache, path: &Path) {
    if entry.animation.is_some() || entry.image.error().is_some() {
        return;
    }
    entry.animation = Some(cache.file_resized_with_limits(
        path,
        [THUMB_W, THUMB_H],
        1.0,
        SurfaceFit::Fit,
        animation_limits(),
    ));
}

/// Starts a background directory read for a request prepared by the session.
pub(super) fn start_load(state: &mut State, request: LoadRequest) {
    let results_tx = state.results_tx.clone();
    let waker = state.waker.clone();
    std::thread::spawn(move || {
        let result = directory::read_folder(&request.path);
        let _ = results_tx.send(LoadResult {
            path: request.path,
            request_id: request.request_id,
            result,
        });
        waker();
    });
}
