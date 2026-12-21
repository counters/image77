//! Pure directory-tree model: nodes, expansion state, and lazy load results.

use std::path::{Path, PathBuf};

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
}

impl Node {
    fn new(path: PathBuf) -> Self {
        let name = display_name(&path);
        Self {
            path,
            name,
            expanded: false,
            state: LoadState::Idle,
            files: Vec::new(),
            children: Vec::new(),
        }
    }

    fn find(&self, path: &Path) -> Option<&Node> {
        if self.path == path {
            Some(self)
        } else {
            self.children.iter().find_map(|child| child.find(path))
        }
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
    selected: Option<PathBuf>,
}

impl Tree {
    /// Creates a tree rooted at `root`, initially expanded.
    pub fn new(root: PathBuf) -> Self {
        let mut node = Node::new(root.clone());
        node.expanded = true;
        Self {
            root: node,
            selected: Some(root),
        }
    }

    /// Path of the root directory.
    pub fn root_path(&self) -> &Path {
        &self.root.path
    }

    /// Path of the currently selected directory.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    /// Looks up a node by path.
    pub fn node(&self, path: &Path) -> Option<&Node> {
        self.root.find(path)
    }

    /// Selects `path` if it exists in the tree.
    pub fn select(&mut self, path: &Path) -> bool {
        if self.root.find(path).is_some() {
            self.selected = Some(path.to_path_buf());
            true
        } else {
            false
        }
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
                node.state = LoadState::Loaded;
                node.files = contents.files;
                node.children = contents.directories.into_iter().map(Node::new).collect();
            }
            Err(error) => {
                node.state = LoadState::Failed(error);
                node.files.clear();
                node.children.clear();
            }
        }
        true
    }

    /// Flattens visible nodes into rows in display order.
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
