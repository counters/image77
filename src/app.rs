//! Application state, folder-picker handlers, background directory loads, and startup wiring.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{
    AppSpec, FileDialogOptions, FileDialogResult, Image, ImageCache, SurfaceFit, Tx, Waker,
};

use crate::directory::{self, FileKind, ImageFile};
use crate::exif::{self, ExifData};
use crate::tree::{LoadState, Tree};
use crate::view;
use crate::view::thumbnails::{THUMB_H, THUMB_W};

const TITLE: &str = "image77";

/// Default window size in logical points.
pub const WINDOW_SIZE: (f32, f32) = (960.0, 640.0);

/// Minimum window size in logical points.
const MIN_WINDOW_SIZE: (f32, f32) = (640.0, 420.0);

/// Decoded preview size used to read the selected image's dimensions.
const STATUS_PREVIEW_MAX_PX: f32 = 140.0;

/// Viewer toolbar height in logical points.
pub(crate) const VIEWER_TOOLBAR_H: f32 = 50.0;
/// Viewer metadata panel width in logical points.
pub(crate) const VIEWER_PANEL_W: f32 = 320.0;
/// Padding around the image in the viewer in logical points.
pub(crate) const VIEWER_IMAGE_PADDING: f32 = 20.0;

/// Returns the logical box available for the image in the fullscreen viewer.
pub(crate) fn viewer_image_box(window_size: (f32, f32)) -> [f32; 2] {
    let available = VIEWER_IMAGE_PADDING * 2.0;
    [
        (window_size.0 - VIEWER_PANEL_W - available).max(120.0),
        (window_size.1 - VIEWER_TOOLBAR_H - available).max(100.0),
    ]
}

struct LoadResult {
    path: PathBuf,
    request_id: u64,
    result: Result<directory::FolderContents, String>,
}

struct ExifResult {
    path: PathBuf,
    request_id: u64,
    result: Result<ExifData, String>,
}

/// Retained thumbnail preview for one image file.
pub struct PreviewEntry {
    /// The cached image handle; keeping it alive holds the decode request.
    pub image: Image,
    /// Whether decoding has finished (successfully or with an error).
    pub done: bool,
}

/// Background loading state of EXIF metadata for the fullscreen viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExifState {
    /// Metadata is being read in the background.
    Loading,
    /// Metadata was read; an empty value means the file has no EXIF fields.
    Ready(Box<ExifData>),
    /// Reading metadata failed.
    Failed(String),
}

/// State of the fullscreen image viewer.
#[derive(Clone, Debug)]
pub struct Viewer {
    /// Image file shown fullscreen.
    pub file: ImageFile,
    /// Retained preview handle that keeps the image decode request alive.
    pub image: Option<Image>,
    /// Whether the preview has finished decoding or failed.
    image_ready: bool,
    /// Identifier of the background EXIF request.
    pub request_id: u64,
    /// Current EXIF loading state.
    pub exif: ExifState,
}

impl Viewer {
    /// Returns the path of the image shown in the viewer.
    pub fn path(&self) -> &Path {
        &self.file.path
    }
}

/// Application state derived from user actions, picker results, and background folder loads.
pub struct State {
    /// Last successfully selected folder, if any.
    pub selected: Option<PathBuf>,
    /// Error from the most recent picker presentation, if any.
    pub error: Option<String>,
    /// Whether a folder picker is currently pending.
    pub picking: bool,
    /// Directory tree for the selected folder.
    pub tree: Option<Tree>,
    /// Image selected in the thumbnail grid, if any.
    pub selected_file: Option<PathBuf>,
    selected_image: Option<(PathBuf, Image)>,
    selected_image_ready: bool,
    /// Retained thumbnail previews for the image files of the current folder.
    pub previews: HashMap<PathBuf, PreviewEntry>,
    /// Fullscreen viewer, when an image is open.
    pub viewer: Option<Viewer>,
    /// Image cache used by thumbnails; replaced with a UI-waking cache by [`setup`].
    pub cache: ImageCache,
    waker: Waker,
    results_tx: Sender<LoadResult>,
    results_rx: Receiver<LoadResult>,
    exif_tx: Sender<ExifResult>,
    exif_rx: Receiver<ExifResult>,
    next_request: u64,
}

impl Default for State {
    fn default() -> Self {
        let (results_tx, results_rx) = mpsc::channel();
        let (exif_tx, exif_rx) = mpsc::channel();
        let waker: Waker = Arc::new(|| {});
        Self {
            selected: None,
            error: None,
            picking: false,
            tree: None,
            selected_file: None,
            selected_image: None,
            selected_image_ready: true,
            previews: HashMap::new(),
            viewer: None,
            cache: ImageCache::new(waker.clone()),
            waker,
            results_tx,
            results_rx,
            exif_tx,
            exif_rx,
            next_request: 1,
        }
    }
}

impl State {
    /// Returns the tree for the current root folder.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()
    }

    /// Returns the files of the currently selected directory once loaded.
    pub fn current_files(&self) -> Option<&[ImageFile]> {
        let tree = self.tree.as_ref()?;
        let node = tree.node(tree.selected()?)?;
        matches!(node.state, LoadState::Loaded).then_some(node.files.as_slice())
    }

    /// Returns the loading state of the currently selected directory.
    pub fn current_state(&self) -> Option<&LoadState> {
        let tree = self.tree.as_ref()?;
        Some(&tree.node(tree.selected()?)?.state)
    }

    /// Looks up an image file in the currently loaded directory.
    pub fn find_file(&self, path: &Path) -> Option<&ImageFile> {
        self.current_files()?.iter().find(|file| file.path == path)
    }

    /// Returns the retained preview for the selected image, when ready or decoding.
    pub fn selected_image(&self) -> Option<&Image> {
        let selected = self.selected_file.as_deref()?;
        let (path, image) = self.selected_image.as_ref()?;
        (path == selected).then_some(image)
    }

    /// Returns the retained preview entry for a path, if any.
    pub fn preview_entry(&self, path: &Path) -> Option<&PreviewEntry> {
        self.previews.get(path)
    }
}

/// Starts the Rune desktop application.
pub fn start() {
    let mut spec = AppSpec::new(TITLE, WINDOW_SIZE, State::default, view::view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.min_size = Some(MIN_WINDOW_SIZE);
    rune::run(spec);
}

/// Installs the UI waker so decoded thumbnails repaint when they become ready.
pub fn setup(state: &mut State, waker: Waker) {
    state.cache = ImageCache::new(waker.clone());
    state.waker = waker;
}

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

pub(crate) fn request_folder(state: &mut State, tx: &mut Tx) {
    if state.picking {
        return;
    }
    state.picking = true;
    tx.open_folder(
        FileDialogOptions {
            title: "Open folder".into(),
            ..Default::default()
        },
        |state: &mut State, result, _| apply_folder_result(state, result),
    );
}

fn apply_folder_result(state: &mut State, result: FileDialogResult) {
    state.picking = false;
    match result {
        Ok(Some(path)) => {
            state.selected = Some(path.clone());
            state.error = None;
            state.selected_file = None;
            state.selected_image = None;
            state.previews.clear();
            state.viewer = None;
            state.tree = Some(Tree::new(path.clone()));
            start_load(state, path);
        }
        Ok(None) => {}
        Err(error) => state.error = Some(error.to_string()),
    }
}

fn start_load(state: &mut State, path: PathBuf) {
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

/// Activates a tree directory row, toggling expansion and loading children when needed.
pub(crate) fn toggle_tree_dir(state: &mut State, path: PathBuf) {
    if !select_tree_dir(state, &path) {
        return;
    }
    let expanded = state
        .tree()
        .and_then(|tree| tree.node(&path))
        .is_some_and(|node| node.expanded && node.has_children());
    if expanded {
        collapse_tree_dir(state, &path);
    } else {
        expand_tree_dir(state, &path);
    }
}

/// Selects a tree directory and clears the active file when the directory changes.
fn select_tree_dir(state: &mut State, path: &Path) -> bool {
    let selected_changed = {
        let Some(tree) = state.tree.as_mut() else {
            return false;
        };
        let selected_changed = tree.selected() != Some(path);
        if !tree.select(path) {
            return false;
        }
        selected_changed
    };
    if selected_changed {
        state.selected_file = None;
        state.selected_image = None;
    }
    true
}

/// Moves selection to an adjacent visible tree row without wrapping past the tree root.
pub(crate) fn move_tree_selection(
    state: &mut State,
    path: &Path,
    offset: isize,
) -> Option<PathBuf> {
    let target = {
        let tree = state.tree()?;
        let rows = tree.visible_rows();
        let index = rows.iter().position(|row| row.path == path)?;
        let target = rows.get(index.checked_add_signed(offset)?)?;
        target.path.clone()
    };
    if !select_tree_dir(state, &target) {
        return None;
    }
    start_load(state, target.clone());
    Some(target)
}

/// Selects the parent of `path` when it belongs to the tree.
pub(crate) fn select_parent_tree_dir(state: &mut State, path: &Path) -> Option<PathBuf> {
    let parent = {
        let tree = state.tree()?;
        let parent = path.parent()?;
        tree.node(parent)?;
        parent.to_path_buf()
    };
    if !select_tree_dir(state, &parent) {
        return None;
    }
    start_load(state, parent.clone());
    Some(parent)
}

/// Expands a tree directory and loads its children when needed.
pub(crate) fn expand_tree_dir(state: &mut State, path: &Path) {
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    tree.expand(path);
    start_load(state, path.to_path_buf());
}

/// Collapses a tree directory; hiding the selected descendant moves selection to it.
pub(crate) fn collapse_tree_dir(state: &mut State, path: &Path) {
    let Some(tree) = state.tree.as_mut() else {
        return;
    };
    tree.collapse(path);
    let selected_is_descendant = tree
        .selected()
        .is_some_and(|selected| selected != path && selected.starts_with(path));
    if selected_is_descendant {
        tree.select(path);
        state.selected_file = None;
        state.selected_image = None;
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::FileDialogError;

    #[test]
    fn picker_errors_are_reported_without_losing_the_selection() {
        let mut state = State {
            picking: true,
            ..State::default()
        };
        let chosen = PathBuf::from("/tmp/photo-library");

        apply_folder_result(&mut state, Ok(Some(chosen.clone())));
        assert_eq!(state.selected, Some(chosen.clone()));
        assert!(!state.picking);
        assert!(state.tree.is_some());

        state.picking = true;
        apply_folder_result(
            &mut state,
            Err(FileDialogError("portal unavailable".into())),
        );

        assert_eq!(state.selected, Some(chosen));
        assert_eq!(state.error.as_deref(), Some("portal unavailable"));
        assert!(!state.picking);
    }
}
