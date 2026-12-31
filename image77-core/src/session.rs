//! Frontend-independent session state and transitions shared by GUI and future APIs.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use image77_storage::Database;

use crate::browser::{Browser, SidebarTab};
use crate::directory::{FileKind, FolderContents, ImageFile, may_animate};
use crate::exif::ExifData;
use crate::index::{IndexService, IndexStatus, Wake};
use crate::search::{self, SearchForm};
use crate::settings::Settings;
use crate::tree::Tree;
use crate::viewer::{ExifState, Viewer};

/// A background folder read the frontend should start.
#[derive(Clone, Debug)]
pub struct LoadRequest {
    /// Directory to read.
    pub path: Arc<Path>,
    /// Request identifier used by the tree to reject stale results.
    pub request_id: u64,
}

/// A background metadata read the frontend should start.
#[derive(Clone, Debug)]
pub struct ExifRequest {
    /// File whose metadata should be read.
    pub path: Arc<Path>,
    /// Request identifier used by the viewer to reject stale results.
    pub request_id: u64,
}

/// Result of selecting a file in the current folder.
#[derive(Clone, Debug)]
pub struct Selection {
    /// Shared path of the selected file.
    pub shared_path: Arc<Path>,
    /// Whether the selected file is an image rather than a RAW placeholder.
    pub is_image: bool,
}

/// Effects requested when the fullscreen viewer opens a file.
#[derive(Clone, Debug)]
pub struct ViewerOpened {
    /// Shared path of the opened file.
    pub shared_path: Arc<Path>,
    /// Whether the opened file is an image rather than a RAW placeholder.
    pub is_image: bool,
    /// Metadata read to start for the opened file.
    pub exif: ExifRequest,
}

/// Result of moving the tree selection with the keyboard.
#[derive(Clone, Debug)]
pub struct TreeSelection {
    /// Cached widget key of the newly selected row for keyboard focus.
    pub focus_key: Rc<str>,
    /// Folder read to start, when the target directory still needs loading.
    pub load: Option<LoadRequest>,
}

#[derive(Clone, Copy)]
enum ViewerDirection {
    Previous,
    Next,
}

/// How the opened top-level folder relates to the stored indexing roots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum IndexCoverage {
    /// No stored root covers the opened folder.
    #[default]
    Uncovered,
    /// The opened folder is inside a stored root, but is not the root itself.
    Nested,
    /// The opened folder is an exact stored root.
    Exact,
}

fn lookup_coverage(database: Option<&Database>, path: &Path) -> IndexCoverage {
    let Some(database) = database else {
        return IndexCoverage::Uncovered;
    };
    match database.covering_index_root(&path.to_string_lossy()) {
        Ok(Some(root)) if root.relative_prefix.is_empty() => IndexCoverage::Exact,
        Ok(Some(_)) => IndexCoverage::Nested,
        Ok(None) | Err(_) => IndexCoverage::Uncovered,
    }
}

/// Application session combining the folder browser, viewer, and settings.
pub struct Session {
    /// Folder-browser state.
    pub browser: Browser,
    /// Fullscreen viewer state, when an image is open.
    pub viewer: Option<Viewer>,
    /// Persisted user settings loaded at startup.
    pub settings: Settings,
    /// Which sidebar tab is active.
    pub sidebar_tab: SidebarTab,
    /// Current search form values.
    pub search_form: SearchForm,
    /// Last search error, if any.
    pub search_error: Option<String>,
    database: Option<Database>,
    index_coverage: IndexCoverage,
    index: Option<IndexService>,
    next_request: u64,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            browser: Browser::default(),
            viewer: None,
            settings: Settings::default(),
            sidebar_tab: SidebarTab::Tree,
            search_form: SearchForm::default(),
            search_error: None,
            database: None,
            index_coverage: IndexCoverage::Uncovered,
            index: None,
            next_request: 1,
        }
    }
}

impl Session {
    /// Activates a newly chosen root folder, cancelling older indexing and resetting browser and
    /// viewer state.
    pub fn choose_folder(&mut self, path: PathBuf) -> Option<LoadRequest> {
        if let Some(index) = self.index.as_mut() {
            index.cancel();
        }
        let coverage = lookup_coverage(self.database.as_ref(), &path);
        let tree = Tree::new(path);
        let root_path = Arc::clone(tree.root_node().shared_path());
        self.browser.selected = Some(tree.root_path().to_path_buf());
        self.browser.error = None;
        self.browser.selected_file = None;
        self.browser.selected_file_index = None;
        self.browser.hovered_file = None;
        self.browser.clear_search_results();
        self.sidebar_tab = SidebarTab::Tree;
        self.search_error = None;
        self.viewer = None;
        self.browser.tree = Some(tree);
        self.index_coverage = coverage;
        if coverage == IndexCoverage::Exact
            && let Some(index) = self.index.as_mut()
        {
            index.start(root_path.as_ref());
        }
        self.start_load(root_path)
    }

    /// Leaves the current folder and resets the browser and viewer to the start screen.
    ///
    /// Settings, the attached database, and the index service stay available for the next folder.
    pub fn leave_folder(&mut self) {
        if let Some(index) = self.index.as_mut() {
            index.cancel();
        }
        self.browser = Browser::default();
        self.viewer = None;
        self.sidebar_tab = SidebarTab::Tree;
        self.search_form = SearchForm::default();
        self.search_error = None;
        self.index_coverage = IndexCoverage::Uncovered;
    }

    /// Marks `path` as loading in the tree and returns the request to execute.
    pub fn start_load(&mut self, path: Arc<Path>) -> Option<LoadRequest> {
        let request_id = self.next_request;
        let tree = self.browser.tree.as_mut()?;
        if !tree.begin_load(&path, request_id) {
            return None;
        }
        self.next_request += 1;
        Some(LoadRequest { path, request_id })
    }

    /// Applies a background folder read, ignoring stale request identifiers.
    pub fn apply_folder_result(
        &mut self,
        path: &Path,
        request_id: u64,
        result: Result<FolderContents, String>,
    ) -> bool {
        self.browser
            .tree
            .as_mut()
            .is_some_and(|tree| tree.apply(path, request_id, result))
    }

    /// Applies a background metadata read, ignoring stale viewer requests.
    pub fn apply_exif_result(
        &mut self,
        path: &Path,
        request_id: u64,
        result: Result<Option<ExifData<'static>>, String>,
    ) -> bool {
        let Some(viewer) = self.viewer.as_mut() else {
            return false;
        };
        if viewer.file.path.as_path() != path || viewer.request_id != request_id {
            return false;
        }
        viewer.exif = match result {
            Ok(data) => ExifState::Ready(data.map(Box::new)),
            Err(error) => ExifState::Failed(error),
        };
        true
    }

    /// Selects an image in the thumbnail grid.
    pub fn select_file(&mut self, path: &Path) -> Selection {
        let (file_index, is_image) = match self.browser.file_with_index(path) {
            Some((index, file)) => (Some(index), file.kind == FileKind::Image),
            None => (None, false),
        };
        let shared_path = file_index
            .and_then(|index| self.browser.current_file_path(index))
            .unwrap_or_else(|| Arc::from(path));
        self.browser.selected_file = Some(path.to_path_buf());
        self.browser.selected_file_index = file_index;
        Selection {
            shared_path,
            is_image,
        }
    }

    /// Tracks the thumbnail under the pointer so only the hovered tile can animate.
    pub fn hover_file(&mut self, path: &Arc<Path>, inside: bool) {
        self.browser.hover_file(path, inside);
    }

    /// Opens an image in the fullscreen viewer and starts its metadata request.
    pub fn open_viewer(&mut self, path: &Path) -> Option<ViewerOpened> {
        let (file_index, file) = {
            let files = self.browser.current_files()?;
            let index = files.iter().position(|file| file.path.as_path() == path)?;
            (index, files[index].clone())
        };
        let shared_path = self
            .browser
            .current_file_path(file_index)
            .unwrap_or_else(|| Arc::from(path));
        let name_shared = self
            .browser
            .current_file_name(file_index)
            .unwrap_or_else(|| Rc::from(file.name.as_str()));
        let is_image = file.kind == FileKind::Image;
        self.browser.selected_file = Some(path.to_path_buf());
        self.browser.selected_file_index = Some(file_index);
        self.browser.hovered_file = None;
        let request_id = self.next_request;
        self.next_request += 1;
        self.viewer = Some(Viewer {
            file,
            request_id,
            exif: ExifState::Loading,
            file_index,
            name_shared,
        });
        Some(ViewerOpened {
            shared_path: Arc::clone(&shared_path),
            is_image,
            exif: ExifRequest {
                path: shared_path,
                request_id,
            },
        })
    }

    /// Closes the fullscreen viewer and returns to the folder browser.
    pub fn close_viewer(&mut self) {
        self.viewer = None;
    }

    /// Returns whether the viewer has a previous or next file in the current folder.
    pub fn viewer_navigation(&self) -> (bool, bool) {
        let Some((index, len)) = self.viewer_position() else {
            return (false, false);
        };
        let previous = index.checked_sub(1).is_some();
        let next = index.checked_add(1).is_some_and(|next| next < len);
        (previous, next)
    }

    /// Opens the previous file in the fullscreen viewer, when it exists.
    pub fn previous_viewer(&mut self) -> Option<ViewerOpened> {
        let index = self.adjacent_viewer_index(ViewerDirection::Previous)?;
        let path = self.browser.current_file_path(index)?;
        self.open_viewer(&path)
    }

    /// Opens the next file in the fullscreen viewer, when it exists.
    pub fn next_viewer(&mut self) -> Option<ViewerOpened> {
        let index = self.adjacent_viewer_index(ViewerDirection::Next)?;
        let path = self.browser.current_file_path(index)?;
        self.open_viewer(&path)
    }

    fn viewer_position(&self) -> Option<(usize, usize)> {
        let viewer = self.viewer.as_ref()?;
        let files = self.browser.current_files()?;
        if files
            .get(viewer.file_index)
            .is_some_and(|file| file.path.as_path() == viewer.path())
        {
            return Some((viewer.file_index, files.len()));
        }
        let index = files
            .iter()
            .position(|file| file.path.as_path() == viewer.path())?;
        Some((index, files.len()))
    }

    fn adjacent_viewer_index(&self, direction: ViewerDirection) -> Option<usize> {
        let (index, len) = self.viewer_position()?;
        let target = match direction {
            ViewerDirection::Previous => index.checked_sub(1),
            ViewerDirection::Next => index.checked_add(1),
        };
        target.filter(|target| *target < len)
    }

    /// Selects a tree directory and loads its contents without changing expansion.
    pub fn open_tree_dir(&mut self, path: &Path) -> Option<LoadRequest> {
        if !self.select_tree_dir(path) {
            return None;
        }
        let shared_path = self
            .browser
            .tree()
            .and_then(|tree| tree.node(path))
            .map(|node| Arc::clone(node.shared_path()))?;
        self.start_load(shared_path)
    }

    /// Activates a tree directory row, toggling expansion and loading children when needed.
    pub fn toggle_tree_dir(&mut self, path: &Path) -> Option<LoadRequest> {
        if !self.select_tree_dir(path) {
            return None;
        }
        let expanded = self
            .browser
            .tree()
            .and_then(|tree| tree.node(path))
            .is_some_and(|node| node.expanded && node.has_children());
        if expanded {
            self.collapse_tree_dir_inner(path);
            None
        } else {
            self.expand_tree_dir(path)
        }
    }

    /// Selects a tree directory and clears the active file when the directory changes.
    fn select_tree_dir(&mut self, path: &Path) -> bool {
        let selected_changed = {
            let Some(tree) = self.browser.tree.as_mut() else {
                return false;
            };
            let selected_changed = tree.selected() != Some(path);
            if !tree.select(path) {
                return false;
            }
            selected_changed
        };
        if selected_changed {
            self.browser.selected_file = None;
            self.browser.selected_file_index = None;
            self.browser.hovered_file = None;
        }
        true
    }

    /// Moves selection to an adjacent visible tree row without wrapping past the tree root.
    pub fn move_tree_selection(&mut self, path: &Path, offset: isize) -> Option<TreeSelection> {
        let (target_path, target_key) = {
            let tree = self.browser.tree()?;
            let node = tree.adjacent_visible_node(path, offset)?;
            (Arc::clone(node.shared_path()), Rc::clone(node.widget_key()))
        };
        if !self.select_tree_dir(&target_path) {
            return None;
        }
        let load = self.start_load(target_path);
        Some(TreeSelection {
            focus_key: target_key,
            load,
        })
    }

    /// Selects the parent of `path` when it belongs to the tree.
    pub fn select_parent_tree_dir(&mut self, path: &Path) -> Option<TreeSelection> {
        let (parent_path, parent_key) = {
            let tree = self.browser.tree()?;
            let parent = path.parent()?;
            let node = tree.node(parent)?;
            (Arc::clone(node.shared_path()), Rc::clone(node.widget_key()))
        };
        if !self.select_tree_dir(&parent_path) {
            return None;
        }
        let load = self.start_load(parent_path);
        Some(TreeSelection {
            focus_key: parent_key,
            load,
        })
    }

    /// Expands a tree directory and returns the load request for its children.
    pub fn expand_tree_dir(&mut self, path: &Path) -> Option<LoadRequest> {
        let tree = self.browser.tree.as_mut()?;
        tree.expand(path);
        let shared_path = tree.node(path).map(|node| Arc::clone(node.shared_path()))?;
        self.start_load(shared_path)
    }

    /// Collapses a tree directory; hiding the selected descendant moves selection to it.
    pub fn collapse_tree_dir(&mut self, path: &Path) {
        self.collapse_tree_dir_inner(path);
    }

    fn collapse_tree_dir_inner(&mut self, path: &Path) {
        let Some(tree) = self.browser.tree.as_mut() else {
            return;
        };
        tree.collapse(path);
        let selected_is_descendant = tree
            .selected()
            .is_some_and(|selected| selected != path && selected.starts_with(path));
        if selected_is_descendant {
            tree.select(path);
            self.browser.selected_file = None;
            self.browser.selected_file_index = None;
            self.browser.hovered_file = None;
        }
    }

    /// Whether the grid is visible (the fullscreen viewer is closed).
    pub fn grid_visible(&self) -> bool {
        self.viewer.is_none()
    }

    /// Whether a thumbnail's animated decode should currently be active.
    ///
    /// Only the selected and hovered tiles of the visible grid animate, and only for formats
    /// that can carry an animation.
    pub fn should_animate_thumbnail(&self, path: &Path) -> bool {
        self.grid_visible()
            && may_animate(path)
            && (self.browser.selected_file.as_deref() == Some(path)
                || self.browser.hovered_file() == Some(path))
    }

    /// Returns the currently selected file in the loaded directory, if any.
    pub fn selected_file_entry(&self) -> Option<&ImageFile> {
        self.browser.selected_file_entry()
    }

    /// Switches the sidebar tab and shows or hides search results in the grid.
    pub fn set_sidebar_tab(&mut self, tab: SidebarTab) {
        if self.sidebar_tab == tab {
            return;
        }
        self.sidebar_tab = tab;
        self.browser.show_search_results(tab == SidebarTab::Search);
        self.browser.selected_file = None;
        self.browser.selected_file_index = None;
        self.browser.hovered_file = None;
    }

    /// Returns whether the consent prompt for indexing the opened folder should be shown.
    pub fn search_prompt_visible(&self) -> bool {
        self.sidebar_tab == SidebarTab::Search
            && self.browser.tree().is_some()
            && self.index_coverage == IndexCoverage::Uncovered
    }

    /// Returns whether the search form should be shown.
    pub fn search_form_visible(&self) -> bool {
        self.sidebar_tab == SidebarTab::Search
            && self.browser.tree().is_some()
            && self.index_coverage != IndexCoverage::Uncovered
    }

    /// Attaches the indexing service used for background recursive indexing.
    pub fn attach_index(&mut self, database: &Database, wake: Wake) {
        self.database = Some(database.clone());
        if let Some(index) = self.index.take() {
            drop(index);
        }
        let mut service = IndexService::new(database.clone(), wake);
        if let Some(root) = self
            .browser
            .tree()
            .map(|tree| tree.root_path().to_path_buf())
        {
            let coverage = lookup_coverage(Some(database), &root);
            self.index_coverage = coverage;
            if coverage == IndexCoverage::Exact {
                service.start(&root);
            }
        }
        self.index = Some(service);
    }

    /// Adds the opened folder to the indexing roots and starts incremental indexing.
    pub fn enable_indexing(&mut self, database: &Database) -> Result<(), String> {
        let Some(root) = self
            .browser
            .tree()
            .map(|tree| tree.root_path().to_path_buf())
        else {
            let message = "No folder is open".to_string();
            self.search_error = Some(message.clone());
            return Err(message);
        };
        if let Some(index) = self.index.as_mut() {
            index.cancel();
        }
        self.database = Some(database.clone());
        let root_text = root.to_string_lossy().into_owned();
        database
            .add_index_root(&root_text)
            .map_err(|error| error.to_string())?;
        self.index_coverage = IndexCoverage::Exact;
        self.search_error = None;
        if let Some(index) = self.index.as_mut() {
            index.start(&root);
        }
        Ok(())
    }

    /// Declines indexing consent and returns to the Tree tab.
    pub fn decline_indexing(&mut self) {
        self.set_sidebar_tab(SidebarTab::Tree);
    }

    /// Runs the current search form against `database` within the open folder.
    pub fn submit_search(&mut self, database: &Database) -> Result<(), String> {
        let Some(scope) = self
            .browser
            .tree()
            .map(|tree| tree.root_path().to_path_buf())
        else {
            let message = "No folder is open".to_string();
            self.search_error = Some(message.clone());
            return Err(message);
        };
        let query = self.search_form.query();
        if query.is_empty() {
            self.browser.set_search_results(Vec::new());
            self.search_error = None;
            self.viewer = None;
            return Ok(());
        }
        match search::execute(database, &scope, &query) {
            Ok(results) => {
                self.browser.set_search_results(results.files);
                self.search_error = None;
                self.viewer = None;
                Ok(())
            }
            Err(error) => {
                self.browser.clear_search_results();
                self.sidebar_tab = SidebarTab::Search;
                self.browser.show_search_results(true);
                self.search_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Polls background indexing events, returning whether status changed.
    pub fn poll_index(&mut self) -> bool {
        self.index.as_mut().is_some_and(IndexService::poll)
    }

    /// Returns the current indexing status, when the service is attached.
    pub fn index_status(&self) -> Option<&IndexStatus> {
        self.index.as_ref().map(IndexService::status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directory::FileKind;
    use crate::tree::LoadState;

    fn file(name: &str, kind: FileKind) -> ImageFile {
        ImageFile {
            name: name.to_owned(),
            path: PathBuf::from(name),
            kind,
            size: 0,
            modified: None,
        }
    }

    fn contents(directories: &[&str], files: Vec<ImageFile>) -> FolderContents {
        FolderContents {
            directories: directories.iter().map(PathBuf::from).collect(),
            files,
        }
    }

    fn loaded_session(files: Vec<ImageFile>) -> Session {
        let mut session = Session::default();
        let request = session
            .choose_folder(PathBuf::from("/photos"))
            .expect("choosing a folder must start a load");
        assert!(session.apply_folder_result(
            Path::new("/photos"),
            request.request_id,
            Ok(contents(&[], files)),
        ));
        session
    }

    #[test]
    fn folder_results_ignore_stale_requests() {
        let mut session = Session::default();
        let first = session
            .choose_folder(PathBuf::from("/photos"))
            .expect("choosing a folder must start a load");
        assert!(!session.apply_folder_result(
            Path::new("/photos"),
            first.request_id + 1,
            Ok(contents(
                &[],
                vec![file("/photos/stale.png", FileKind::Image)]
            )),
        ));
        assert!(session.apply_folder_result(
            Path::new("/photos"),
            first.request_id,
            Ok(contents(&[], vec![file("/photos/a.png", FileKind::Image)])),
        ));
        assert_eq!(
            session.browser.current_files().map(<[ImageFile]>::len),
            Some(1)
        );

        let second = session
            .choose_folder(PathBuf::from("/photos"))
            .expect("reopening a folder must start a new load");
        assert_ne!(second.request_id, first.request_id);
        assert!(!session.apply_folder_result(
            Path::new("/photos"),
            first.request_id,
            Ok(contents(
                &[],
                vec![file("/photos/old.png", FileKind::Image)]
            )),
        ));
        assert!(session.apply_folder_result(
            Path::new("/photos"),
            second.request_id,
            Ok(contents(&[], vec![file("/photos/b.png", FileKind::Image)])),
        ));
        let files = session.browser.current_files().expect("loaded files");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, PathBuf::from("/photos/b.png"));
    }

    #[test]
    fn selection_hover_and_animation_policy_follow_active_visible_tile() {
        let mut session = loaded_session(vec![
            file("/photos/a.gif", FileKind::Image),
            file("/photos/b.gif", FileKind::Image),
            file("/photos/c.jpg", FileKind::Image),
            file("/photos/d.CR3", FileKind::Raw),
        ]);
        let a = PathBuf::from("/photos/a.gif");
        let b = PathBuf::from("/photos/b.gif");
        let c = PathBuf::from("/photos/c.jpg");
        let d = PathBuf::from("/photos/d.CR3");
        for path in [&a, &b, &c, &d] {
            assert!(!session.should_animate_thumbnail(path));
        }

        let shared_a = session
            .browser
            .current_file_path(0)
            .expect("shared path for a");
        session.hover_file(&shared_a, true);
        assert!(session.should_animate_thumbnail(&a));
        assert!(!session.should_animate_thumbnail(&b));

        session.select_file(&b);
        session.hover_file(&shared_a, false);
        assert!(!session.should_animate_thumbnail(&a));
        assert!(session.should_animate_thumbnail(&b));

        session.select_file(&c);
        assert!(!session.should_animate_thumbnail(&c));
        session.select_file(&d);
        assert!(!session.should_animate_thumbnail(&d));

        session.select_file(&b);
        let opened = session.open_viewer(&b).expect("viewer opens");
        assert!(opened.is_image);
        assert!(!session.grid_visible());
        assert!(!session.should_animate_thumbnail(&b));
        session.close_viewer();
        session.select_file(&b);
        assert!(session.should_animate_thumbnail(&b));
    }

    #[test]
    fn opening_a_tree_directory_loads_it_without_expanding() {
        let mut session = Session::default();
        let root = session
            .choose_folder(PathBuf::from("/photos"))
            .expect("root load");
        assert!(session.apply_folder_result(
            Path::new("/photos"),
            root.request_id,
            Ok(contents(
                &["/photos/sub"],
                vec![file("/photos/a.png", FileKind::Image)]
            )),
        ));

        let request = session
            .open_tree_dir(Path::new("/photos/sub"))
            .expect("opening a directory starts its load");
        assert_eq!(
            session.browser.tree().unwrap().selected(),
            Some(Path::new("/photos/sub"))
        );
        assert!(
            session
                .browser
                .tree()
                .unwrap()
                .node(Path::new("/photos/sub"))
                .is_some_and(|node| !node.expanded)
        );
        assert!(session.browser.selected_file.is_none());

        assert!(session.apply_folder_result(
            Path::new("/photos/sub"),
            request.request_id,
            Ok(contents(
                &[],
                vec![file("/photos/sub/b.png", FileKind::Image)]
            )),
        ));
        let node = session
            .browser
            .tree()
            .unwrap()
            .node(Path::new("/photos/sub"))
            .expect("opened directory remains in the tree");
        assert!(!node.expanded);
        assert_eq!(node.state, LoadState::Loaded);
        assert_eq!(node.files.len(), 1);
    }

    #[test]
    fn collapsing_a_parent_moves_selection_and_clears_the_selected_file() {
        let mut session = Session::default();
        let root = session
            .choose_folder(PathBuf::from("/photos"))
            .expect("root load");
        assert!(session.apply_folder_result(
            Path::new("/photos"),
            root.request_id,
            Ok(contents(&["/photos/sub"], vec![])),
        ));

        let sub_request = session
            .toggle_tree_dir(Path::new("/photos/sub"))
            .expect("expanding a child starts its load");
        assert_eq!(
            session.browser.tree().unwrap().selected(),
            Some(Path::new("/photos/sub"))
        );
        assert!(session.apply_folder_result(
            Path::new("/photos/sub"),
            sub_request.request_id,
            Ok(contents(
                &[],
                vec![file("/photos/sub/a.png", FileKind::Image)]
            )),
        ));

        session.select_file(Path::new("/photos/sub/a.png"));
        assert!(session.browser.selected_file.is_some());

        session.collapse_tree_dir(Path::new("/photos"));
        assert_eq!(
            session.browser.tree().unwrap().selected(),
            Some(Path::new("/photos"))
        );
        assert!(session.browser.selected_file.is_none());
        assert!(session.browser.selected_file_index.is_none());
        assert!(session.browser.hovered_file().is_none());
    }

    #[test]
    fn viewer_navigation_is_bounded_and_rejects_stale_metadata() {
        let mut session = loaded_session(vec![
            file("/photos/a.png", FileKind::Image),
            file("/photos/b.png", FileKind::Image),
        ]);
        let a = PathBuf::from("/photos/a.png");
        let b = PathBuf::from("/photos/b.png");

        let opened = session.open_viewer(&a).expect("viewer opens on a");
        assert_eq!(session.viewer_navigation(), (false, true));
        assert!(!session.apply_exif_result(&a, opened.exif.request_id + 1, Ok(None),));
        assert!(matches!(
            session.viewer.as_ref().unwrap().exif,
            ExifState::Loading
        ));
        assert!(session.apply_exif_result(&a, opened.exif.request_id, Ok(None)));
        assert!(matches!(
            session.viewer.as_ref().unwrap().exif,
            ExifState::Ready(None)
        ));

        let next = session.next_viewer().expect("next viewer request");
        assert_eq!(session.viewer.as_ref().unwrap().path(), b.as_path());
        assert_eq!(session.viewer_navigation(), (true, false));
        assert!(!session.apply_exif_result(&a, opened.exif.request_id, Ok(None)));
        assert!(session.next_viewer().is_none());

        let previous = session.previous_viewer().expect("previous viewer request");
        assert_eq!(session.viewer.as_ref().unwrap().path(), a.as_path());
        assert_ne!(previous.exif.request_id, next.exif.request_id);
        assert!(session.previous_viewer().is_none());

        session.close_viewer();
        assert!(session.viewer.is_none());
        assert_eq!(session.viewer_navigation(), (false, false));
    }

    struct TempFolder {
        path: PathBuf,
    }

    impl TempFolder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "image77-session-{test}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn indexed_file(relative: &str, make: &str) -> image77_storage::IndexedFile {
        image77_storage::IndexedFile {
            path: relative.into(),
            name: relative.rsplit('/').next().unwrap_or(relative).into(),
            kind: image77_storage::INDEX_KIND_IMAGE,
            size: 10,
            modified_ns: Some(1_700_000_000_000_000_000),
            make: Some(make.into()),
            model: Some("EOS R5".into()),
            taken_at: None,
            taken_utc_offset_minutes: None,
            ai_generated: false,
            status: image77_storage::INDEX_STATUS_INDEXED,
            error: None,
        }
    }

    #[test]
    fn coverage_controls_search_prompt_and_starts_indexing_only_for_exact_root() {
        let folder = TempFolder::new("coverage");
        let root = folder.path.join("photos");
        let nested = root.join("trip");
        let uncovered = folder.path.join("other");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&uncovered).unwrap();
        let database = Database::open_in_memory().unwrap();
        database.add_index_root(&root.to_string_lossy()).unwrap();

        let mut session = Session::default();
        session.attach_index(&database, Arc::new(|| {}));
        session.choose_folder(nested.clone());
        session.set_sidebar_tab(SidebarTab::Search);
        assert!(!session.search_prompt_visible());
        assert!(session.search_form_visible());
        assert_eq!(
            session.index_status().map(|status| &status.phase),
            Some(&crate::index::IndexPhase::Idle)
        );

        session.choose_folder(root.clone());
        session.set_sidebar_tab(SidebarTab::Search);
        assert!(!session.search_prompt_visible());
        assert!(session.search_form_visible());
        assert_eq!(
            session.index_status().map(|status| &status.phase),
            Some(&crate::index::IndexPhase::Running)
        );

        session.choose_folder(uncovered.clone());
        assert_eq!(session.sidebar_tab, SidebarTab::Tree);
        assert_eq!(
            session.index_status().map(|status| &status.phase),
            Some(&crate::index::IndexPhase::Idle)
        );
        session.set_sidebar_tab(SidebarTab::Search);
        assert!(session.search_prompt_visible());
        assert!(!session.search_form_visible());

        session.decline_indexing();
        assert_eq!(session.sidebar_tab, SidebarTab::Tree);
        assert!(
            database
                .covering_index_root(&uncovered.to_string_lossy())
                .unwrap()
                .is_none()
        );

        session.set_sidebar_tab(SidebarTab::Search);
        session.enable_indexing(&database).unwrap();
        assert!(session.search_form_visible());
        assert!(!session.search_prompt_visible());
        assert_eq!(
            session.index_status().map(|status| &status.phase),
            Some(&crate::index::IndexPhase::Running)
        );
        assert_eq!(
            database
                .covering_index_root(&uncovered.to_string_lossy())
                .unwrap()
                .unwrap()
                .relative_prefix,
            ""
        );
    }

    #[test]
    fn consent_imports_nested_roots_into_the_opened_parent() {
        let folder = TempFolder::new("import");
        let parent = folder.path.join("photos");
        let child = parent.join("trip");
        std::fs::create_dir_all(&child).unwrap();
        let database = Database::open_in_memory().unwrap();
        database.add_index_root(&child.to_string_lossy()).unwrap();
        let mut session = Session::default();
        session.attach_index(&database, Arc::new(|| {}));
        session.choose_folder(parent.clone());
        session.set_sidebar_tab(SidebarTab::Search);
        assert!(session.search_prompt_visible());

        session.enable_indexing(&database).unwrap();

        let parent_root = database
            .covering_index_root(&parent.to_string_lossy())
            .unwrap()
            .unwrap();
        let child_covered = database
            .covering_index_root(&child.to_string_lossy())
            .unwrap()
            .unwrap();
        assert_eq!(parent_root.relative_prefix, "");
        assert_eq!(parent_root.root_id, child_covered.root_id);
        assert_eq!(child_covered.relative_prefix, "trip");
        assert!(session.search_form_visible());
    }

    #[test]
    fn search_is_scoped_to_the_open_folder_and_skips_empty_criteria() {
        let folder = TempFolder::new("search-scope");
        let parent = folder.path.join("photos");
        let child = parent.join("trip");
        std::fs::create_dir_all(&child).unwrap();
        let database = Database::open_in_memory().unwrap();
        let root_id = database.add_index_root(&parent.to_string_lossy()).unwrap();
        for relative in ["a.jpg", "trip/b.jpg", "trip/nested/c.jpg", "other.jpg"] {
            database
                .upsert_indexed_file(root_id, &indexed_file(relative, "Canon"))
                .unwrap();
        }
        let mut session = Session::default();
        session.attach_index(&database, Arc::new(|| {}));
        session.choose_folder(child.clone());
        session.set_sidebar_tab(SidebarTab::Search);
        assert!(session.search_form_visible());

        session.search_form.make = " canon ".into();
        session.submit_search(&database).unwrap();
        let paths: Vec<PathBuf> = session
            .browser
            .current_files()
            .unwrap()
            .iter()
            .map(|file| file.path.clone())
            .collect();
        assert_eq!(
            paths,
            vec![child.join("b.jpg"), child.join("nested").join("c.jpg"),]
        );

        session.search_form = SearchForm::default();
        session.submit_search(&database).unwrap();
        assert!(session.browser.current_files().unwrap().is_empty());
    }

    #[test]
    fn leaving_folder_resets_browser_viewer_and_search() {
        let mut session = loaded_session(vec![file("/photos/a.png", FileKind::Image)]);
        let image = PathBuf::from("/photos/a.png");
        session.select_file(&image);
        session.open_viewer(&image).expect("viewer opens");
        session.set_sidebar_tab(SidebarTab::Search);
        session.search_error = Some("failed".into());

        session.leave_folder();

        assert!(session.browser.selected.is_none());
        assert!(session.browser.tree().is_none());
        assert!(session.browser.selected_file.is_none());
        assert!(session.browser.current_files().is_none());
        assert!(session.viewer.is_none());
        assert_eq!(session.sidebar_tab, SidebarTab::Tree);
        assert!(session.search_error.is_none());
    }

    #[test]
    fn changing_folder_cancels_and_waits_for_the_previous_worker() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;

        let folder = TempFolder::new("cancel");
        let first_root = folder.path.join("first");
        let second_root = folder.path.join("second");
        std::fs::create_dir_all(&first_root).unwrap();
        std::fs::create_dir_all(&second_root).unwrap();
        for name in ["a.png", "b.png", "c.png"] {
            std::fs::write(first_root.join(name), b"x").unwrap();
        }
        let database = Database::open_in_memory().unwrap();
        database
            .add_index_root(&first_root.to_string_lossy())
            .unwrap();

        let (blocked_tx, blocked_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let first_wake = AtomicBool::new(true);
        let wake: Wake = Arc::new(move || {
            if first_wake.swap(false, Ordering::AcqRel) {
                let _ = blocked_tx.send(());
                let _ = release_rx.lock().unwrap().recv();
            }
        });

        let mut session = Session::default();
        session.attach_index(&database, wake);
        session.choose_folder(first_root.clone());
        blocked_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();

        let released = Arc::new(AtomicBool::new(false));
        let release_thread = {
            let released = Arc::clone(&released);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                released.store(true, Ordering::Release);
                let _ = release_tx.send(());
            })
        };
        session.choose_folder(second_root.clone());
        release_thread.join().unwrap();
        assert!(released.load(Ordering::Acquire));
        assert_eq!(
            session.index_status().map(|status| &status.phase),
            Some(&crate::index::IndexPhase::Idle)
        );
        let root_id = database
            .covering_index_root(&first_root.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        assert_eq!(database.indexed_file_meta(root_id).unwrap().len(), 1);
        assert!(
            database
                .covering_index_root(&second_root.to_string_lossy())
                .unwrap()
                .is_none()
        );
    }
}
