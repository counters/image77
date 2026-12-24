//! Background folder and EXIF loads and preview retention.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rune::{ImageCache, SurfaceFit, TextStr, Tx};

use crate::view::thumbnails::{THUMB_H, THUMB_W};
use image77_core::directory::{self, FileKind, may_animate};
use image77_core::exif::{ExifAiGenData, ExifData, ExifPhotoData};
use image77_core::tree::LoadState;

use super::state::{ExifRow, ExifState, LoadResult, PreviewEntry, State, animation_limits};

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
            && viewer.file.path.as_path() == done.path.as_ref()
            && viewer.request_id == done.request_id
        {
            viewer.exif = match done.result {
                Ok(data) => {
                    viewer.exif_rows = data.as_ref().map(exif_rows).unwrap_or_default();
                    ExifState::Ready(data.map(Box::new))
                }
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
    let grid_visible = state.viewer.is_none();
    let State {
        tree,
        previews,
        previews_synced,
        cache,
        selected_file,
        hovered_file,
        ..
    } = state;
    let node = tree
        .as_ref()
        .and_then(|tree| tree.selected_node())
        .filter(|node| matches!(node.state, LoadState::Loaded));
    let Some(node) = node else {
        let cleared = !previews.is_empty() || hovered_file.is_some();
        previews.clear();
        *hovered_file = None;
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
        *hovered_file = None;
        changed = true;
    }
    // Only the selected and hovered tiles of the visible grid may animate; every other
    // animated handle is released so its playback and decoded frames stop.
    let selected_path = if grid_visible {
        selected_file.as_deref()
    } else {
        None
    };
    let hovered_path = if grid_visible {
        hovered_file.as_deref()
    } else {
        None
    };
    for (path, entry) in previews.iter_mut() {
        let active = selected_path == Some(path.as_path()) || hovered_path == Some(path.as_path());
        if active {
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
    if entry.animation.is_some() || entry.image.error().is_some() || !may_animate(path) {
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

/// Converts metadata into UI-ready strings once, when it arrives.
fn exif_rows(data: &ExifData<'_>) -> Vec<ExifRow> {
    match data {
        ExifData::Photo(photo) => photo_rows(photo),
        ExifData::AiGen(ai) => ai_rows(ai),
    }
}

fn photo_rows(data: &ExifPhotoData<'_>) -> Vec<ExifRow> {
    let mut rows = Vec::new();
    push_row(
        &mut rows,
        "Camera",
        "exif-camera",
        data.camera_name().map(|name| name.into_owned()),
    );
    push_row(
        &mut rows,
        "Lens",
        "exif-lens",
        data.lens_model.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Date taken",
        "exif-date",
        data.date_taken.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Exposure",
        "exif-exposure",
        data.exposure_time.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Aperture",
        "exif-aperture",
        data.f_number.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "ISO",
        "exif-iso",
        data.iso.map(|value| format!("ISO {value}")),
    );
    push_row(
        &mut rows,
        "Focal length",
        "exif-focal",
        data.focal_length.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "35 mm equivalent",
        "exif-focal-35",
        data.focal_length_35mm.map(|value| format!("{value} mm")),
    );
    push_row(
        &mut rows,
        "Exposure compensation",
        "exif-bias",
        data.exposure_bias.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Flash",
        "exif-flash",
        data.flash.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "White balance",
        "exif-white-balance",
        data.white_balance.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Metering",
        "exif-metering",
        data.metering_mode.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Exposure program",
        "exif-program",
        data.exposure_program.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Orientation",
        "exif-orientation",
        data.orientation.map(|value| value.to_string()),
    );
    push_row(
        &mut rows,
        "Software",
        "exif-software",
        data.software.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Artist",
        "exif-artist",
        data.artist.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Copyright",
        "exif-copyright",
        data.copyright.as_deref().map(str::to_owned),
    );
    rows
}

fn ai_rows(data: &ExifAiGenData<'_>) -> Vec<ExifRow> {
    let mut rows = Vec::new();
    push_row(
        &mut rows,
        "Prompt",
        "exif-prompt",
        data.prompt.as_deref().map(str::to_owned),
    );
    push_row(
        &mut rows,
        "Negative prompt",
        "exif-negative-prompt",
        data.negative_prompt.as_deref().map(|text| {
            if text.is_empty() {
                "\u{2014}".to_owned()
            } else {
                text.to_owned()
            }
        }),
    );
    push_row(
        &mut rows,
        "Model",
        "exif-model",
        data.model.as_deref().map(str::to_owned),
    );
    rows
}

fn push_row(
    rows: &mut Vec<ExifRow>,
    label: &'static str,
    key: &'static str,
    value: Option<String>,
) {
    let Some(value) = value else {
        return;
    };
    rows.push(ExifRow {
        label,
        key,
        value: TextStr::from_shared(Rc::from(value.as_str())),
    });
}

/// Starts a background directory read for `path`, skipping unchanged requests.
pub(super) fn start_load(state: &mut State, path: Arc<Path>) {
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
