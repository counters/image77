//! Background folder and EXIF I/O and Rune preview handle synchronization.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image77_core::browser::DisplayKey;
use image77_core::directory::{self, FileKind};
use image77_core::session::LoadRequest;
use image77_core::viewer::ExifState;
use image77_preview::{FileStamp, file_stamp};
use rune::{ImageCache, SurfaceFit, Tx};

use crate::view::browser::thumbnails::{THUMB_H, THUMB_W};

use super::cache::{self, CacheEvent, ReadyPreview, VisibleFile};
use super::exif_rows::exif_rows;
use super::state::{ExifRow, LoadResult, PreviewEntry, State, animation_limits};

/// Applies completed background reads before the frame is committed.
pub fn poll(state: &mut State, _time: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if state.maximize_on_start {
        state.maximize_on_start = false;
        if !tx.window_maximized() {
            tx.toggle_maximized();
            changed = true;
        }
    }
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
    if let Some(service) = state.preview_cache.as_ref() {
        let events = service.drain_events();
        for event in events {
            changed |= apply_cache_event(state, event);
        }
    }
    changed |= refresh_previews(state);
    changed |= state.session.poll_index();
    let selected_ready = state
        .selected_image
        .as_ref()
        .is_none_or(|(_, image)| image.is_ready() || image.error().is_some());
    if state.selected_image_ready != selected_ready {
        state.selected_image_ready = selected_ready;
        changed = true;
    }
    if let Some((_, image)) = state.selected_image.as_ref()
        && state.selected_image_size.is_none()
        && (image.is_ready() || image.error().is_some())
        && let Some([width, height]) = image.intrinsic_size()
    {
        state.selected_image_size = Some([width.round() as u32, height.round() as u32]);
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

/// Applies one background cache result to the current folder previews.
fn apply_cache_event(state: &mut State, event: CacheEvent) -> bool {
    match event {
        CacheEvent::Ready(ready) => apply_ready_preview(state, ready),
        CacheEvent::Fallback { path, stamp } => {
            if current_image_stamp(state, &path) != Some(stamp)
                || state.previews.contains_key(&path)
            {
                return false;
            }
            let image = state
                .cache
                .file_resized(&path, [THUMB_W, THUMB_H], 1.0, SurfaceFit::Fit);
            let done = image.is_ready() || image.error().is_some();
            state.previews.insert(
                path.clone(),
                PreviewEntry {
                    image,
                    done,
                    animation: None,
                    animation_done: false,
                },
            );
            let mut changed = true;
            if state.session.browser.selected_file.as_deref() == Some(path.as_path())
                && state.selected_image.is_none()
            {
                let image = state
                    .cache
                    .file_resized(&path, [140.0, 140.0], 1.0, SurfaceFit::Fit);
                state.selected_image_ready = image.is_ready() || image.error().is_some();
                state.selected_image = Some((Arc::from(path.as_path()), image));
                changed = true;
            }
            changed
        }
    }
}

fn apply_ready_preview(state: &mut State, ready: ReadyPreview) -> bool {
    if current_image_stamp(state, &ready.path) != Some(ready.stamp) {
        return false;
    }
    let path = ready.path.clone();
    let source_size = ready.source_size;
    let image = ready.into_image(&state.cache);
    let done = image.is_ready() || image.error().is_some();
    let (animation, animation_done) = state
        .previews
        .get(&path)
        .map(|entry| (entry.animation.clone(), entry.animation_done))
        .unwrap_or((None, false));
    state.previews.insert(
        path.clone(),
        PreviewEntry {
            image: image.clone(),
            done,
            animation,
            animation_done,
        },
    );
    state.preview_source_sizes.insert(path.clone(), source_size);
    if state.session.browser.selected_file.as_deref() == Some(path.as_path()) {
        state.selected_image_size = Some(source_size);
        state.selected_image_ready = done;
        state.selected_image = Some((Arc::from(path.as_path()), image));
    }
    true
}

fn current_image_stamp(state: &State, path: &Path) -> Option<FileStamp> {
    let file = state
        .current_files()?
        .iter()
        .find(|file| file.path == path && file.kind == FileKind::Image)?;
    file_stamp(file.modified, file.size)
}

/// Retains thumbnail previews for the image files of the current collection
/// and reports when any preview becomes ready or fails.
fn refresh_previews(state: &mut State) -> bool {
    let Some(display_key) = state.session.browser.display_key() else {
        let cleared = !state.previews.is_empty()
            || !state.preview_source_sizes.is_empty()
            || state.session.browser.hovered_file().is_some();
        state.previews.clear();
        state.preview_source_sizes.clear();
        state.session.browser.clear_hover();
        state.previews_synced = None;
        return cleared;
    };

    let mut changed = false;
    if state.previews_synced.as_ref() != Some(&display_key) {
        let files = state
            .session
            .browser
            .current_files()
            .unwrap_or(&[])
            .to_vec();
        let image_paths: HashSet<&Path> = files
            .iter()
            .filter(|file| file.kind == FileKind::Image)
            .map(|file| file.path.as_path())
            .collect();
        state
            .previews
            .retain(|path, _| image_paths.contains(path.as_path()));
        state
            .preview_source_sizes
            .retain(|path, _| image_paths.contains(path.as_path()));

        let mut cache_files = Vec::new();
        for file in files.iter().filter(|file| file.kind == FileKind::Image) {
            if state.previews.contains_key(&file.path) {
                continue;
            }
            if state.preview_cache.is_some()
                && !cache::is_svg_path(&file.path)
                && let Some(stamp) = file_stamp(file.modified, file.size)
            {
                cache_files.push(VisibleFile {
                    name: file.name.clone(),
                    path: file.path.clone(),
                    stamp,
                });
            } else {
                let image =
                    state
                        .cache
                        .file_resized(&file.path, [THUMB_W, THUMB_H], 1.0, SurfaceFit::Fit);
                state.previews.insert(
                    file.path.clone(),
                    PreviewEntry {
                        image,
                        done: false,
                        animation: None,
                        animation_done: false,
                    },
                );
            }
        }

        let mut accepted = HashSet::new();
        if !cache_files.is_empty()
            && let Some(service) = state.preview_cache.as_ref()
        {
            match &display_key {
                DisplayKey::Folder(directory) => {
                    let paths: Vec<PathBuf> =
                        cache_files.iter().map(|file| file.path.clone()).collect();
                    if service.request_visible(Arc::clone(directory), cache_files) {
                        accepted.extend(paths);
                    }
                }
                DisplayKey::Search(_) => {
                    accepted = service.request_search(cache_files);
                }
            }
        }
        for file in files.iter().filter(|file| file.kind == FileKind::Image) {
            if state.previews.contains_key(&file.path) || accepted.contains(&file.path) {
                continue;
            }
            let image =
                state
                    .cache
                    .file_resized(&file.path, [THUMB_W, THUMB_H], 1.0, SurfaceFit::Fit);
            state.previews.insert(
                file.path.clone(),
                PreviewEntry {
                    image,
                    done: false,
                    animation: None,
                    animation_done: false,
                },
            );
        }

        let is_folder = matches!(display_key, DisplayKey::Folder(_));
        state.previews_synced = Some(display_key);
        if is_folder
            && let Some(service) = state.preview_cache.as_ref()
            && state.session.settings.recursive_cache_active()
            && let Some(root) = state.session.browser.selected.clone()
            && state.preview_recursive_root.as_deref() != Some(root.as_path())
        {
            service.cancel_recursive();
            service.start_recursive(root.clone());
            state.preview_recursive_root = Some(root);
        }
        state.session.browser.clear_hover();
        changed = true;
    }

    // Only active tiles of the visible grid may animate; every other animated handle is
    // released so its playback and decoded frames stop.
    for (path, entry) in state.previews.iter_mut() {
        if state.session.should_animate_thumbnail(path) {
            ensure_animation(entry, &state.cache, path);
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
