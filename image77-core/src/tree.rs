//! Pure directory-tree model: nodes, expansion state, and lazy load results.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::directory::{FolderContents, ImageFile};

/// Loading state of one directory node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState {
    /// Contents have not been requested yet.
    Idle,
    /// A background request with this identifier is in flight.
    Loading(u64),
    /// Contents were loaded successfully.
    Loaded,
    /// The last load failed with this message.
    Failed(String),
}

/// One directory node in the tree.
#[derive(Clone, Debug)]
pub struct Node {
    /// Full path of the directory.
    pub path: PathBuf,
    /// Display name of the directory.
    pub name: String,
    /// Whether children are shown in the tree.
    pub expanded: bool,
    /// Current loading state.
    pub state: LoadState,
    /// Image and RAW files directly inside this directory.
    pub files: Vec<ImageFile>,
    /// Loaded subdirectories.
    pub children: Vec<Node>,
    /// Shared row path retained for event handlers.
    shared_path: Arc<Path>,
    /// Shared display name reused by the view without allocating.
    name_shared: Rc<str>,
    /// Cached widget key for this row, formatted once per node.
    widget_key: Rc<str>,
    /// Cached widget keys aligned with `files`.
    file_keys: Vec<Rc<str>>,
    /// Shared file paths aligned with `files`.
    file_paths: Vec<Arc<Path>>,
    /// Shared file display names aligned with `files`.
    file_names: Vec<Rc<str>>,
}

impl Node {
    fn new(path: PathBuf) -> Self {
        let name = display_name(&path);
        let shared_path: Arc<Path> = Arc::from(path.as_path());
        let name_shared: Rc<str> = Rc::from(name.as_str());
        let widget_key: Rc<str> = Rc::from(row_key(&path));
        Self {
            path,
            name,
            expanded: false,
            state: LoadState::Idle,
            files: Vec::new(),
            children: Vec::new(),
            shared_path,
            name_shared,
            widget_key,
            file_keys: Vec::new(),
            file_paths: Vec::new(),
            file_names: Vec::new(),
        }
    }

    /// Returns the cached widget key for this tree row.
    pub fn widget_key(&self) -> &Rc<str> {
        &self.widget_key
    }

    /// Returns the shared directory path for event handlers.
    pub fn shared_path(&self) -> &Arc<Path> {
        &self.shared_path
    }

    /// Returns the shared display name reused by text elements.
    pub fn name_shared(&self) -> &Rc<str> {
        &self.name_shared
    }

    /// Returns the cached widget key for `files[index]`, when present.
    pub fn file_key_at(&self, index: usize) -> Option<&Rc<str>> {
        self.file_keys.get(index)
    }

    /// Returns the shared path for `files[index]`, when present.
    pub fn file_path_at(&self, index: usize) -> Option<&Arc<Path>> {
        self.file_paths.get(index)
    }

    /// Returns the shared display name for `files[index]`, when present.
    pub fn file_name_at(&self, index: usize) -> Option<&Rc<str>> {
        self.file_names.get(index)
    }

    fn find(&self, path: &Path) -> Option<&Node> {
        if self.path == path {
            Some(self)
        } else {
            self.children.iter().find_map(|child| child.find(path))
        }
    }

    fn find_with_route<'a>(&'a self, path: &Path, route: &mut Vec<usize>) -> Option<&'a Node> {
        if self.path == path {
            return Some(self);
        }
        for (index, child) in self.children.iter().enumerate() {
            route.push(index);
            if let Some(node) = child.find_with_route(path, route) {
                return Some(node);
            }
            route.pop();
        }
        None
    }

    fn descend(&self, route: &[usize]) -> Option<&Node> {
        let mut node = self;
        for &index in route {
            node = node.children.get(index)?;
        }
        Some(node)
    }

    fn find_mut(&mut self, path: &Path) -> Option<&mut Node> {
        if self.path == path {
            Some(self)
        } else {
            self.children
                .iter_mut()
                .find_map(|child| child.find_mut(path))
        }
    }

    /// Whether this node should show a disclosure indicator.
    pub fn has_children(&self) -> bool {
        match self.state {
            LoadState::Idle | LoadState::Loading(_) => true,
            LoadState::Loaded => !self.children.is_empty(),
            LoadState::Failed(_) => false,
        }
    }

    fn collect_visible<F: FnMut(&Node, usize)>(&self, depth: usize, f: &mut F) {
        f(self, depth);
        if self.expanded {
            for child in &self.children {
                child.collect_visible(depth + 1, f);
            }
        }
    }

    fn nth_visible<'a>(&'a self, wanted: usize, seen: &mut usize) -> Option<&'a Node> {
        if *seen == wanted {
            return Some(self);
        }
        *seen += 1;
        if self.expanded {
            for child in &self.children {
                if let Some(node) = child.nth_visible(wanted, seen) {
                    return Some(node);
                }
            }
        }
        None
    }

    fn collect_rows(&self, depth: usize, out: &mut Vec<Row>) {
        out.push(Row {
            path: self.path.clone(),
            name: self.name.clone(),
            depth,
            expanded: self.expanded,
            has_children: self.has_children(),
        });
        if self.expanded {
            for child in &self.children {
                child.collect_rows(depth + 1, out);
            }
        }
    }
}

/// One visible row in the flattened tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Directory path for the row.
    pub path: PathBuf,
    /// Display name.
    pub name: String,
    /// Nesting depth, starting at zero for the root.
    pub depth: usize,
    /// Whether children are shown.
    pub expanded: bool,
    /// Whether a disclosure indicator should be shown.
    pub has_children: bool,
}

/// Tree state rooted at the chosen folder.
#[derive(Clone, Debug)]
pub struct Tree {
    root: Node,
    selected: Option<Arc<Path>>,
    /// Child-index route from the root to the selected node for O(depth) lookups.
    selected_route: Option<Vec<usize>>,
}

impl Tree {
    /// Creates a tree rooted at `root`, initially expanded.
    pub fn new(root: PathBuf) -> Self {
        let mut node = Node::new(root);
        node.expanded = true;
        let selected = Some(Arc::clone(&node.shared_path));
        Self {
            root: node,
            selected,
            selected_route: Some(Vec::new()),
        }
    }

    /// Path of the root directory.
    pub fn root_path(&self) -> &Path {
        &self.root.path
    }

    /// Root node of the tree.
    pub fn root_node(&self) -> &Node {
        &self.root
    }

    /// Path of the currently selected directory.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Looks up a node by path.
    pub fn node(&self, path: &Path) -> Option<&Node> {
        self.root.find(path)
    }

    /// Returns the currently selected node without scanning the whole tree.
    pub fn selected_node(&self) -> Option<&Node> {
        self.selected.as_deref()?;
        self.root.descend(self.selected_route.as_deref()?)
    }

    /// Selects `path` if it exists in the tree.
    pub fn select(&mut self, path: &Path) -> bool {
        let mut route = Vec::new();
        let Some(node) = self.root.find_with_route(path, &mut route) else {
            return false;
        };
        self.selected = Some(Arc::clone(&node.shared_path));
        self.selected_route = Some(route);
        true
    }

    fn refresh_selected_route(&mut self) {
        let Some(selected) = self.selected.as_deref() else {
            self.selected_route = None;
            return;
        };
        let mut route = Vec::new();
        self.selected_route = self
            .root
            .find_with_route(selected, &mut route)
            .map(|_| route);
    }

    /// Marks a node expanded.
    pub fn expand(&mut self, path: &Path) -> bool {
        let Some(node) = self.root.find_mut(path) else {
            return false;
        };
        if node.expanded {
            return false;
        }
        node.expanded = true;
        true
    }

    /// Marks a node collapsed.
    pub fn collapse(&mut self, path: &Path) -> bool {
        let Some(node) = self.root.find_mut(path) else {
            return false;
        };
        if !node.expanded {
            return false;
        }
        node.expanded = false;
        true
    }

    /// Begins loading `path` with `request_id` unless it is already loaded or loading.
    pub fn begin_load(&mut self, path: &Path, request_id: u64) -> bool {
        let Some(node) = self.root.find_mut(path) else {
            return false;
        };
        match node.state {
            LoadState::Idle | LoadState::Failed(_) => {
                node.state = LoadState::Loading(request_id);
                true
            }
            LoadState::Loading(_) | LoadState::Loaded => false,
        }
    }

    /// Applies a background load result, ignoring stale request identifiers.
    pub fn apply(
        &mut self,
        path: &Path,
        request_id: u64,
        result: Result<FolderContents, String>,
    ) -> bool {
        let Some(node) = self.root.find_mut(path) else {
            return false;
        };
        if node.state != LoadState::Loading(request_id) {
            return false;
        }
        match result {
            Ok(contents) => {
                let FolderContents { directories, files } = contents;
                let mut file_keys = Vec::with_capacity(files.len());
                let mut file_paths = Vec::with_capacity(files.len());
                let mut file_names = Vec::with_capacity(files.len());
                for file in &files {
                    file_keys.push(Rc::from(file_key(&file.path)));
                    file_paths.push(Arc::from(file.path.as_path()));
                    file_names.push(Rc::from(file.name.as_str()));
                }
                node.file_keys = file_keys;
                node.file_paths = file_paths;
                node.file_names = file_names;
                node.state = LoadState::Loaded;
                node.files = files;
                node.children = directories.into_iter().map(Node::new).collect();
            }
            Err(error) => {
                node.state = LoadState::Failed(error);
                node.files.clear();
                node.file_keys.clear();
                node.file_paths.clear();
                node.file_names.clear();
                node.children.clear();
            }
        }
        self.refresh_selected_route();
        true
    }

    /// Visits visible nodes in display order together with their depth.
    pub fn for_each_visible(&self, mut f: impl FnMut(&Node, usize)) {
        self.root.collect_visible(0, &mut f);
    }

    /// Returns the visible node `offset` rows away from `path`.
    pub fn adjacent_visible_node(&self, path: &Path, offset: isize) -> Option<&Node> {
        let mut target_index = None;
        let mut visible_count = 0usize;
        self.for_each_visible(|node, _| {
            if node.path == path {
                target_index = Some(visible_count);
            }
            visible_count += 1;
        });
        let wanted = target_index?.checked_add_signed(offset)?;
        if wanted >= visible_count {
            return None;
        }
        let mut seen = 0usize;
        self.root.nth_visible(wanted, &mut seen)
    }

    /// Flattens visible nodes into owned rows in display order.
    pub fn visible_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        self.root.collect_rows(0, &mut rows);
        rows
    }
}

/// Derives a display name for a root path, including filesystem roots.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Stable widget key for a directory tree row.
pub fn row_key(path: &Path) -> String {
    format!("tree:{}", path.display())
}

/// Stable widget key for a thumbnail tile.
pub fn file_key(path: &Path) -> String {
    format!("file:{}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directory::{FileKind, ImageFile};

    fn folder(dirs: &[&str], files: &[&str]) -> FolderContents {
        FolderContents {
            directories: dirs.iter().map(PathBuf::from).collect(),
            files: files
                .iter()
                .map(|name| ImageFile {
                    name: (*name).into(),
                    path: PathBuf::from(*name),
                    kind: FileKind::Image,
                    size: 0,
                    modified: None,
                })
                .collect(),
        }
    }

    #[test]
    fn loads_expands_and_flattens_rows() {
        let mut tree = Tree::new(PathBuf::from("/photos"));
        assert!(tree.begin_load(Path::new("/photos"), 1));
        assert!(!tree.begin_load(Path::new("/photos"), 2));
        assert!(tree.apply(
            Path::new("/photos"),
            1,
            Ok(folder(&["/photos/trip", "/photos/work"], &["a.png"]))
        ));
        assert!(tree.expand(Path::new("/photos/trip")));
        assert!(tree.select(Path::new("/photos/work")));

        let rows = tree.visible_rows();
        let names: Vec<(&str, usize)> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.depth))
            .collect();
        assert_eq!(names, vec![("photos", 0), ("trip", 1), ("work", 1)]);
        assert_eq!(tree.selected(), Some(Path::new("/photos/work")));
    }

    #[test]
    fn ignores_stale_results_and_records_errors() {
        let mut tree = Tree::new(PathBuf::from("/photos"));
        assert!(tree.begin_load(Path::new("/photos"), 1));
        assert!(!tree.apply(Path::new("/photos"), 2, Ok(folder(&["/photos/stale"], &[]))));
        assert!(tree.apply(Path::new("/photos"), 1, Err("permission denied".into())));
        match tree.node(Path::new("/photos")).unwrap().state {
            LoadState::Failed(ref message) => assert_eq!(message, "permission denied"),
            ref other => panic!("unexpected state {other:?}"),
        }
        let rows = tree.visible_rows();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].has_children);
    }
}
