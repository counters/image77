//! Background folder and EXIF loads and preview retention.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rune::{SurfaceFit, TextStr, Tx};

use crate::view::thumbnails::{THUMB_H, THUMB_W};
use image77_core::directory::{self, FileKind};
use image77_core::exif::ExifData;
use image77_core::tree::LoadState;

use super::state::{ExifRow, ExifState, LoadResult, PreviewEntry, State};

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
            viewer.exif_rows.clear();
            viewer.exif = match done.result {
                Ok(data) => {
                    viewer.exif_rows = exif_rows(&data);
                    ExifState::Ready(Box::new(data))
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
    let State {
        tree,
        previews,
        previews_synced,
        cache,
        ..
    } = state;
    let node = tree
        .as_ref()
        .and_then(|tree| tree.selected_node())
        .filter(|node| matches!(node.state, LoadState::Loaded));
    let Some(node) = node else {
        let cleared = !previews.is_empty();
        previews.clear();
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
            previews.insert(file.path.clone(), PreviewEntry { image, done: false });
        }
        *previews_synced = Some(Arc::clone(node.shared_path()));
        changed = true;
    }
    for entry in previews.values_mut() {
        if !entry.done && (entry.image.is_ready() || entry.image.error().is_some()) {
            entry.done = true;
            changed = true;
        }
    }
    changed
}

/// Converts EXIF metadata into UI-ready strings once, when it arrives.
fn exif_rows(data: &ExifData) -> Vec<ExifRow> {
    let mut rows = Vec::new();
    let camera = data.camera_name();
    push_exif_row(&mut rows, "Camera", "exif-camera", camera.as_ref());
    push_exif_row(&mut rows, "Lens", "exif-lens", data.lens_model.as_ref());
    push_exif_row(
        &mut rows,
        "Date taken",
        "exif-date",
        data.date_taken.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Exposure",
        "exif-exposure",
        data.exposure_time.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Aperture",
        "exif-aperture",
        data.f_number.as_ref(),
    );
    push_exif_row(&mut rows, "ISO", "exif-iso", data.iso.as_ref());
    push_exif_row(
        &mut rows,
        "Focal length",
        "exif-focal",
        data.focal_length.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "35 mm equivalent",
        "exif-focal-35",
        data.focal_length_35mm.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Exposure compensation",
        "exif-bias",
        data.exposure_bias.as_ref(),
    );
    push_exif_row(&mut rows, "Flash", "exif-flash", data.flash.as_ref());
    push_exif_row(
        &mut rows,
        "White balance",
        "exif-white-balance",
        data.white_balance.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Metering",
        "exif-metering",
        data.metering_mode.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Exposure program",
        "exif-program",
        data.exposure_program.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Orientation",
        "exif-orientation",
        data.orientation.as_ref(),
    );
    push_exif_row(
        &mut rows,
        "Software",
        "exif-software",
        data.software.as_ref(),
    );
    push_exif_row(&mut rows, "Artist", "exif-artist", data.artist.as_ref());
    push_exif_row(
        &mut rows,
        "Copyright",
        "exif-copyright",
        data.copyright.as_ref(),
    );
    rows
}

/// Borrowed EXIF field wrapper keeping static strings zero-copy and sharing owned strings.
struct ExifValue<'a>(&'a Cow<'static, str>);

impl ExifValue<'_> {
    fn into_text(self) -> TextStr {
        match self.0 {
            Cow::Borrowed(text) => TextStr::from_static(text),
            Cow::Owned(text) => TextStr::from_shared(Rc::from(text.as_str())),
        }
    }
}

fn push_exif_row(
    rows: &mut Vec<ExifRow>,
    label: &'static str,
    key: &'static str,
    value: Option<&Cow<'static, str>>,
) {
    let Some(value) = value else {
        return;
    };
    rows.push(ExifRow {
        label,
        key,
        value: ExifValue(value).into_text(),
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
