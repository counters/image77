//! Folder-browser state and pure transition rules.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::directory::ImageFile;
use crate::tree::{LoadState, Node, Tree};

/// Which view the directory-tree sidebar currently shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarTab {
    /// The folder tree.
    #[default]
    Tree,
    /// EXIF metadata search form and results.
    Search,
}

/// Identity of the file collection currently displayed in the thumbnail grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayKey {
    /// Files of one loaded folder.
    Folder(Arc<Path>),
    /// Search results identified by their generation.
    Search(u64),
}

/// Cached search results prepared for the shared thumbnail grid.
#[derive(Clone, Debug)]
pub struct SearchView {
    /// Matching image files.
    pub files: Vec<ImageFile>,
    /// Cached widget keys aligned with `files`.
    file_keys: Vec<Rc<str>>,
    /// Shared file paths aligned with `files`.
    file_paths: Vec<Arc<Path>>,
    /// Shared display names aligned with `files`.
    file_names: Vec<Rc<str>>,
}

impl SearchView {
    fn new(files: Vec<ImageFile>, generation: u64) -> Self {
        let mut file_keys = Vec::with_capacity(files.len());
        let mut file_paths = Vec::with_capacity(files.len());
        let mut file_names = Vec::with_capacity(files.len());
        for file in &files {
            file_keys.push(Rc::from(format!(
                "search:{generation}:{}",
                file.path.display()
            )));
            file_paths.push(Arc::from(file.path.as_path()));
            file_names.push(Rc::from(file.name.as_str()));
        }
        Self {
            files,
            file_keys,
            file_paths,
            file_names,
        }
    }

    fn file_key_at(&self, index: usize) -> Option<&Rc<str>> {
        self.file_keys.get(index)
    }

    fn file_path_at(&self, index: usize) -> Option<&Arc<Path>> {
        self.file_paths.get(index)
    }

    fn file_name_at(&self, index: usize) -> Option<&Rc<str>> {
        self.file_names.get(index)
    }
}

/// Folder-browser state: directory tree, selected image, and pointer hover.
#[derive(Default)]
pub struct Browser {
    /// Last successfully selected folder, if any.
    pub selected: Option<PathBuf>,
    /// Error from the most recent picker presentation, if any.
    pub error: Option<String>,
    /// Directory tree for the selected folder.
    pub tree: Option<Tree>,
    /// Image selected in the thumbnail grid, if any.
    pub selected_file: Option<PathBuf>,
    /// Index of `selected_file` in the current folder, when known.
    pub selected_file_index: Option<usize>,
    /// Thumbnail under the pointer in the grid, whose preview may animate.
    pub hovered_file: Option<Arc<Path>>,
    /// Search results cached for the thumbnail grid.
    pub search_results: Option<SearchView>,
    /// Whether the grid currently shows search results instead of the selected folder.
    search_visible: bool,
    /// Generation of the latest search result set, used by preview cache keys.
    search_generation: u64,
}

impl Browser {
    /// Returns the tree for the current root folder.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()
    }

    /// Returns the node of the currently selected directory, when present.
    pub fn current_node(&self) -> Option<&Node> {
        self.tree.as_ref()?.selected_node()
    }

    /// Returns the currently selected node when its folder finished loading.
    pub fn loaded_node(&self) -> Option<&Node> {
        self.current_node()
            .filter(|node| matches!(node.state, LoadState::Loaded))
    }

    /// Returns whether search results are currently shown in the grid.
    pub fn showing_search_results(&self) -> bool {
        self.search_visible
    }

    /// Shows or hides the cached search result set in the grid.
    pub fn show_search_results(&mut self, visible: bool) {
        self.search_visible = visible;
    }

    /// Stores fresh search results and makes them the displayed collection.
    pub fn set_search_results(&mut self, files: Vec<ImageFile>) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_results = Some(SearchView::new(files, self.search_generation));
        self.search_visible = true;
        self.selected_file = None;
        self.selected_file_index = None;
        self.hovered_file = None;
    }

    /// Clears cached search results and returns the grid to the folder view.
    pub fn clear_search_results(&mut self) {
        self.search_results = None;
        self.search_visible = false;
        self.selected_file = None;
        self.selected_file_index = None;
        self.hovered_file = None;
    }

    /// Returns the files of the currently displayed collection.
    ///
    /// In search mode this returns the cached matches (or an empty slice before the first
    /// search); otherwise it returns the loaded folder files.
    pub fn current_files(&self) -> Option<&[ImageFile]> {
        if self.search_visible {
            return Some(
                self.search_results
                    .as_ref()
                    .map_or(&[], |view| view.files.as_slice()),
            );
        }
        self.loaded_node().map(|node| node.files.as_slice())
    }

    /// Returns the cached widget key for `index` in the displayed collection.
    pub fn current_file_key(&self, index: usize) -> Option<&str> {
        if self.search_visible {
            return self
                .search_results
                .as_ref()?
                .file_key_at(index)
                .map(|key| key.as_ref());
        }
        self.loaded_node()?
            .file_key_at(index)
            .map(|key| key.as_ref())
    }

    /// Returns the shared path for `index` in the displayed collection.
    pub fn current_file_path(&self, index: usize) -> Option<Arc<Path>> {
        if self.search_visible {
            return self.search_results.as_ref()?.file_path_at(index).cloned();
        }
        self.loaded_node()?.file_path_at(index).cloned()
    }

    /// Returns the cached display name for `index` in the displayed collection.
    pub fn current_file_name(&self, index: usize) -> Option<Rc<str>> {
        if self.search_visible {
            return self.search_results.as_ref()?.file_name_at(index).cloned();
        }
        self.loaded_node()?.file_name_at(index).cloned()
    }

    /// Returns the identity of the collection currently displayed in the grid.
    pub fn display_key(&self) -> Option<DisplayKey> {
        if self.search_visible {
            return Some(DisplayKey::Search(self.search_generation));
        }
        self.loaded_node()
            .map(|node| DisplayKey::Folder(Arc::clone(node.shared_path())))
    }

    /// Returns `index` and the file entry for `path` in the displayed collection.
    pub fn file_with_index(&self, path: &Path) -> Option<(usize, &ImageFile)> {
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

    /// Returns the loading state of the currently selected directory.
    pub fn current_state(&self) -> Option<&LoadState> {
        Some(&self.current_node()?.state)
    }

    /// Looks up an image file in the currently loaded directory.
    pub fn find_file(&self, path: &Path) -> Option<&ImageFile> {
        self.file_with_index(path).map(|(_, file)| file)
    }

    /// Returns the currently selected file without scanning the folder on the common path.
    pub fn selected_file_entry(&self) -> Option<&ImageFile> {
        let path = self.selected_file.as_deref()?;
        self.file_with_index(path).map(|(_, file)| file)
    }

    /// Returns the grid thumbnail under the pointer, when any.
    pub fn hovered_file(&self) -> Option<&Path> {
        self.hovered_file.as_deref()
    }

    /// Tracks the thumbnail under the pointer.
    ///
    /// Updates the state only when the hovered path actually changes.
    pub fn hover_file(&mut self, path: &Arc<Path>, inside: bool) {
        if inside {
            if !self
                .hovered_file
                .as_ref()
                .is_some_and(|hovered| same_path(hovered, path))
            {
                self.hovered_file = Some(Arc::clone(path));
            }
        } else if self
            .hovered_file
            .as_ref()
            .is_some_and(|hovered| same_path(hovered, path))
        {
            self.hovered_file = None;
        }
    }

    /// Clears the hovered thumbnail.
    pub fn clear_hover(&mut self) {
        self.hovered_file = None;
    }
}

/// Compares shared paths without allocating, fast-pathing identical allocations.
fn same_path(left: &Arc<Path>, right: &Arc<Path>) -> bool {
    Arc::ptr_eq(left, right) || left.as_ref() == right.as_ref()
}
