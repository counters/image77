//! Application state shared by views and background workers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{Image, ImageCache, Waker};

use image77_core::directory::{self, ImageFile};
use image77_core::exif::ExifData;
use image77_core::settings::Settings;
use image77_core::tree::{LoadState, Tree};
use image77_storage::Database;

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

pub(super) struct LoadResult {
    pub(super) path: PathBuf,
    pub(super) request_id: u64,
    pub(super) result: Result<directory::FolderContents, String>,
}

pub(super) struct ExifResult {
    pub(super) path: PathBuf,
    pub(super) request_id: u64,
    pub(super) result: Result<ExifData, String>,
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
    pub(super) image_ready: bool,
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
    pub(super) selected_image: Option<(PathBuf, Image)>,
    pub(super) selected_image_ready: bool,
    /// Retained thumbnail previews for the image files of the current folder.
    pub previews: HashMap<PathBuf, PreviewEntry>,
    /// Fullscreen viewer, when an image is open.
    pub viewer: Option<Viewer>,
    /// Whether the pointer currently hovers the fullscreen image frame.
    pub viewer_nav_hover: bool,
    /// Persisted user settings loaded at startup.
    pub settings: Settings,
    /// Whether the settings dialog is open.
    pub settings_open: bool,
    /// Embedded settings database, when opening succeeded.
    pub database: Option<Database>,
    /// Error from opening or saving settings, if any.
    pub settings_error: Option<String>,
    /// Image cache used by thumbnails; replaced with a UI-waking cache by [`super::setup`].
    pub cache: ImageCache,
    pub(super) waker: Waker,
    pub(super) results_tx: Sender<LoadResult>,
    pub(super) results_rx: Receiver<LoadResult>,
    pub(super) exif_tx: Sender<ExifResult>,
    pub(super) exif_rx: Receiver<ExifResult>,
    pub(super) next_request: u64,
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
            viewer_nav_hover: false,
            settings: Settings::default(),
            settings_open: false,
            database: None,
            settings_error: None,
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
