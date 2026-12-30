//! Application state shared by views and background workers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use image77_core::browser::DisplayKey;
use image77_core::directory::{self, ImageFile};
use image77_core::exif::ExifData as MetadataData;
use image77_core::session::Session;
use image77_core::tree::{LoadState, Tree};
use image77_storage::Database;
use rune::{Image, ImageCache, ImageLimits, TextEdit, TextStr, Waker};

/// Application header height in logical points.
pub(crate) const HEADER_H: f32 = 44.0;
/// Viewer metadata panel width in logical points.
pub(crate) const VIEWER_PANEL_W: f32 = 320.0;
/// Padding around the image in the viewer in logical points.
pub(crate) const VIEWER_IMAGE_PADDING: f32 = 20.0;

/// Returns the logical box available for the image in the fullscreen viewer.
pub(crate) fn viewer_image_box(window_size: (f32, f32)) -> [f32; 2] {
    let available = VIEWER_IMAGE_PADDING * 2.0;
    [
        (window_size.0 - VIEWER_PANEL_W - available).max(120.0),
        (window_size.1 - available).max(100.0),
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

/// Auxiliary full-window screen shown instead of the browser or viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuxScreen {
    /// Language and preview cache settings.
    Settings,
    /// Project description, license, and source link.
    About,
}

/// One pre-rendered EXIF metadata row displayed in the viewer panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExifRow {
    pub(crate) label: &'static str,
    pub(crate) key: &'static str,
    pub(crate) value: TextStr,
}

/// Application state derived from user actions, picker results, and background loads.
pub struct State {
    /// Frontend-independent browser, viewer, and settings state.
    pub session: Session,
    /// Editable camera make filter for the EXIF search form.
    pub search_make: TextEdit,
    /// Editable camera model filter for the EXIF search form.
    pub search_model: TextEdit,
    /// Whether a folder picker is currently pending.
    pub picking: bool,
    /// Small decoded preview used by the status bar for the selected file.
    pub selected_image: Option<(Arc<Path>, Image)>,
    pub(super) selected_image_ready: bool,
    /// Original upright source dimensions for the selected file when known from the cache.
    pub(super) selected_image_size: Option<[u32; 2]>,
    /// Retained thumbnail previews for the image files of the current folder.
    pub previews: HashMap<PathBuf, PreviewEntry>,
    /// Identity of the file collection currently synced into `previews`.
    pub(super) previews_synced: Option<DisplayKey>,
    /// Original upright source dimensions of cached previews in the current folder.
    pub(super) preview_source_sizes: HashMap<PathBuf, [u32; 2]>,
    /// Configured preview cache root, when one is active for this state.
    pub(super) preview_cache_root: Option<PathBuf>,
    /// Background preview cache service, when enabled.
    pub(super) preview_cache: Option<super::cache::Service>,
    /// Folder root for which recursive cache preparation is currently running.
    pub(super) preview_recursive_root: Option<PathBuf>,
    /// Retained image decode for the fullscreen viewer.
    pub viewer_image: Option<Image>,
    /// Whether the viewer image has finished decoding or failed.
    pub(super) viewer_image_ready: bool,
    /// Pre-rendered EXIF rows, rebuilt once when metadata finishes loading.
    pub(crate) exif_rows: Vec<ExifRow>,
    /// Whether the pointer currently hovers the fullscreen image frame.
    pub viewer_nav_hover: bool,
    /// Auxiliary screen currently replacing the browser or viewer content.
    pub aux_screen: Option<AuxScreen>,
    /// Whether the main hamburger menu is open.
    pub menu_open: bool,
    /// Whether the main window should be maximized on the first frame.
    pub(super) maximize_on_start: bool,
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
}

impl Default for State {
    fn default() -> Self {
        let (results_tx, results_rx) = mpsc::channel();
        let (exif_tx, exif_rx) = mpsc::channel();
        let waker: Waker = Arc::new(|| {});
        Self {
            session: Session::default(),
            search_make: TextEdit::default(),
            search_model: TextEdit::default(),
            picking: false,
            selected_image: None,
            selected_image_ready: true,
            selected_image_size: None,
            previews: HashMap::new(),
            previews_synced: None,
            preview_source_sizes: HashMap::new(),
            preview_cache_root: None,
            preview_cache: None,
            preview_recursive_root: None,
            viewer_image: None,
            viewer_image_ready: true,
            exif_rows: Vec::new(),
            viewer_nav_hover: false,
            aux_screen: None,
            menu_open: false,
            maximize_on_start: false,
            database: None,
            settings_error: None,
            cache: ImageCache::new(waker.clone()),
            waker,
            results_tx,
            results_rx,
            exif_tx,
            exif_rx,
        }
    }
}

impl State {
    /// Configures the root directory used for persisted preview cache packs.
    ///
    /// Calling this starts the cache service when preview caching is enabled; [`State::default`]
    /// itself performs no filesystem I/O and starts no cache threads.
    pub fn set_preview_cache_root(&mut self, root: impl Into<PathBuf>) {
        super::cache::set_root(self, root.into());
    }

    /// Returns the source dimensions `[width, height]` of the selected image, when known.
    pub(crate) fn selected_dimensions(&self) -> Option<[u32; 2]> {
        self.selected_image_size.or_else(|| {
            let [width, height] = self.selected_image()?.intrinsic_size()?;
            Some([width.round() as u32, height.round() as u32])
        })
    }

    /// Returns the tree for the current root folder.
    pub fn tree(&self) -> Option<&Tree> {
        self.session.browser.tree()
    }

    /// Returns the files of the currently selected directory once loaded.
    pub fn current_files(&self) -> Option<&[ImageFile]> {
        self.session.browser.current_files()
    }

    /// Returns the cached widget key for `index` in the currently displayed collection.
    pub(crate) fn current_file_key(&self, index: usize) -> Option<&Rc<str>> {
        self.session.browser.current_file_key(index)
    }

    /// Returns the shared path for `index` in the currently displayed collection.
    pub(crate) fn current_file_path(&self, index: usize) -> Option<Arc<Path>> {
        self.session.browser.current_file_path(index)
    }

    /// Returns the cached display name for `index` in the currently displayed collection.
    pub(crate) fn current_file_name(&self, index: usize) -> Option<Rc<str>> {
        self.session.browser.current_file_name(index)
    }

    /// Returns the loading state of the currently selected directory.
    pub fn current_state(&self) -> Option<&LoadState> {
        self.session.browser.current_state()
    }

    /// Looks up an image file in the currently loaded directory.
    pub fn find_file(&self, path: &Path) -> Option<&ImageFile> {
        self.session.browser.find_file(path)
    }

    /// Returns the currently selected file without scanning the folder on the common path.
    pub(crate) fn selected_file_entry(&self) -> Option<&ImageFile> {
        self.session.browser.selected_file_entry()
    }

    /// Returns the grid thumbnail under the pointer, when any.
    pub fn hovered_file(&self) -> Option<&Path> {
        self.session.browser.hovered_file()
    }

    /// Returns the retained preview for the selected image, when ready or decoding.
    pub fn selected_image(&self) -> Option<&Image> {
        let selected = self.session.browser.selected_file.as_deref()?;
        let (path, image) = self.selected_image.as_ref()?;
        (path.as_ref() == selected).then_some(image)
    }

    /// Returns the retained preview entry for a path, if any.
    pub fn preview_entry(&self, path: &Path) -> Option<&PreviewEntry> {
        self.previews.get(path)
    }
}
