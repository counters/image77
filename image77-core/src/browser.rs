//! Folder-browser state and pure transition rules.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::directory::ImageFile;
use crate::tree::{LoadState, Node, Tree};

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

    /// Returns the files of the currently selected directory once loaded.
    pub fn current_files(&self) -> Option<&[ImageFile]> {
        self.loaded_node().map(|node| node.files.as_slice())
    }

    /// Returns the cached widget key for `index` in the currently loaded directory.
    pub fn current_file_key(&self, index: usize) -> Option<&str> {
        self.loaded_node()?
            .file_key_at(index)
            .map(|key| key.as_ref())
    }

    /// Returns `index` and the file entry for `path` in the currently loaded directory.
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

    /// Returns the shared path for `index` in the currently loaded directory.
    pub fn current_file_path(&self, index: usize) -> Option<Arc<Path>> {
        self.loaded_node()?.file_path_at(index).cloned()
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
