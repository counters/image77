//! Application state shared by views and background workers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{Image, ImageCache, ImageLimits, TextStr, Waker};

use image77_core::directory::{self, ImageFile};
use image77_core::exif::ExifData as MetadataData;
use image77_core::settings::Settings;
use image77_core::tree::{LoadState, Node, Tree};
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

/// Decoded animation frames up to this size stay in memory; larger animations stream frames
/// through the shared background decoder instead of holding every frame.
const STREAM_ANIMATIONS_OVER_BYTES: u64 = 32 * 1024 * 1024;

/// Decode limits that let animated GIF, WebP, and APNG files play back while bounding memory.
pub(crate) const fn animation_limits() -> ImageLimits {
    ImageLimits::new().with_stream_animations_over(STREAM_ANIMATIONS_OVER_BYTES)
}

pub(super) struct LoadResult {
    pub(super) path: Arc<Path>,
    pub(super) request_id: u64,
    pub(super) result: Result<directory::FolderContents, String>,
}

pub(super) struct ExifResult {
    pub(super) path: Arc<Path>,
    pub(super) request_id: u64,
    pub(super) result: Result<Option<MetadataData<'static>>, String>,
}

/// Retained thumbnail preview for one image file.
pub struct PreviewEntry {
    /// The cached image handle; keeping it alive holds the decode request.
    pub image: Image,
    /// Whether decoding has finished (successfully or with an error).
    pub done: bool,
    /// Animated decode of the same file, created on demand while the thumbnail is selected or
    /// hovered.
    pub animation: Option<Image>,
    /// Whether `animation` has finished decoding (successfully or with an error).
    pub animation_done: bool,
}

/// One pre-rendered EXIF metadata row displayed in the viewer panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExifRow {
    pub(crate) label: &'static str,
    pub(crate) key: &'static str,
    pub(crate) value: TextStr,
}

/// Background loading state of EXIF metadata for the fullscreen viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExifState {
    /// Metadata is being read in the background.
    Loading,
    /// Metadata was read; `None` means the file has no recognized metadata.
    Ready(Option<Box<MetadataData<'static>>>),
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
    /// Pre-rendered EXIF rows, rebuilt once when metadata finishes loading.
    pub(crate) exif_rows: Vec<ExifRow>,
    /// Index of the file in the current folder, for O(1) navigation.
    pub(super) file_index: usize,
    /// Shared file name reused by viewer elements without allocating.
    pub(crate) name_shared: Rc<str>,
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
    /// Index of `selected_file` in the current folder, when known.
    pub(super) selected_file_index: Option<usize>,
    pub(super) selected_image: Option<(Arc<Path>, Image)>,
    pub(super) selected_image_ready: bool,
    /// Thumbnail under the pointer in the grid, whose preview may animate.
    pub(super) hovered_file: Option<Arc<Path>>,
    /// Retained thumbnail previews for the image files of the current folder.
    pub previews: HashMap<PathBuf, PreviewEntry>,
    /// Directory whose image files are currently synced into `previews`.
    pub(super) previews_synced: Option<Arc<Path>>,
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
            selected_file_index: None,
            selected_image: None,
            selected_image_ready: true,
            hovered_file: None,
            previews: HashMap::new(),
            previews_synced: None,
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

    /// Returns the node of the currently selected directory, when present.
    pub(crate) fn current_node(&self) -> Option<&Node> {
        self.tree.as_ref()?.selected_node()
    }

    /// Returns the files of the currently selected directory once loaded.
    pub fn current_files(&self) -> Option<&[ImageFile]> {
        let node = self.current_node()?;
        matches!(node.state, LoadState::Loaded).then_some(node.files.as_slice())
    }

    /// Returns the cached widget key for `index` in the currently loaded directory.
    pub(crate) fn current_file_key(&self, index: usize) -> Option<&str> {
        let node = self.current_node()?;
        if !matches!(node.state, LoadState::Loaded) {
            return None;
        }
        node.file_key_at(index).map(|key| key.as_ref())
    }

    /// Returns `index` and the file entry for `path` in the currently loaded directory.
    pub(crate) fn file_with_index(&self, path: &Path) -> Option<(usize, &ImageFile)> {
        let files = self.current_files()?;
        if let Some(index) = self.selected_file_index
            && self.selected_file.as_deref() == Some(path)
            && let Some(file) = files.get(index)
            && file.path.as_path() == path
        {
            return Some((index, file));
        }
        files
            .iter()
            .enumerate()
            .find(|(_, file)| file.path.as_path() == path)
    }

    /// Returns the shared path for `index` in the currently loaded directory.
    pub(crate) fn current_file_path(&self, index: usize) -> Option<Arc<Path>> {
        let node = self.current_node()?;
        if !matches!(node.state, LoadState::Loaded) {
            return None;
        }
        node.file_path_at(index).cloned()
    }

    /// Returns the loading state of the currently selected directory.
    pub fn current_state(&self) -> Option<&LoadState> {
        Some(&self.current_node()?.state)
    }

    /// Looks up an image file in the currently loaded directory.
    pub fn find_file(&self, path: &Path) -> Option<&ImageFile> {
        self.file_with_index(path).map(|(_, file)| file)
    }

    /// Returns the currently selected file without scanning the folder on the common path.
    pub(crate) fn selected_file_entry(&self) -> Option<&ImageFile> {
        let path = self.selected_file.as_deref()?;
        self.file_with_index(path).map(|(_, file)| file)
    }

    /// Returns the grid thumbnail under the pointer, when any.
    pub fn hovered_file(&self) -> Option<&Path> {
        self.hovered_file.as_deref()
    }

    /// Returns the retained preview for the selected image, when ready or decoding.
    pub fn selected_image(&self) -> Option<&Image> {
        let selected = self.selected_file.as_deref()?;
        let (path, image) = self.selected_image.as_ref()?;
        (path.as_ref() == selected).then_some(image)
    }

    /// Returns the retained preview entry for a path, if any.
    pub fn preview_entry(&self, path: &Path) -> Option<&PreviewEntry> {
        self.previews.get(path)
    }
}
