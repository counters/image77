//! Background recursive EXIF indexing and indexing status for the open folder root.

mod service;
mod store;

use std::path::PathBuf;
#[cfg(test)]
use std::path::Path;
use std::sync::Arc;

use image77_storage::Database;

pub use service::IndexService;

/// Callback invoked after background indexing progress is published.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Current phase of the background indexing worker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum IndexPhase {
    /// No indexing is running and none has completed for the current root.
    #[default]
    Idle,
    /// The current root is being indexed.
    Running,
    /// The current root finished indexing successfully.
    Finished,
    /// The current root indexing stopped with an error.
    Failed(String),
}

/// Frontend-visible indexing status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexStatus {
    /// Current phase.
    pub phase: IndexPhase,
    /// Number of files processed for the current generation.
    pub processed: u64,
}

impl IndexStatus {
    /// Returns whether an indexing worker is currently running.
    pub fn is_running(&self) -> bool {
        matches!(self.phase, IndexPhase::Running)
    }
}

pub(crate) enum IndexEvent {
    Progress { generation: u64, processed: u64 },
    Finished { generation: u64, processed: u64 },
    Failed { generation: u64, message: String },
}

/// Starts background indexing of `root` using `database`.
pub(crate) fn start_root(
    database: Database,
    root: PathBuf,
    generation: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    sender: std::sync::mpsc::Sender<IndexEvent>,
    wake: Wake,
) {
    store::run_worker(database, root, generation, cancel, sender, wake);
}

/// Convenience wrapper used by tests: indexes `root` synchronously in the current thread.
#[cfg(test)]
pub(crate) fn index_root_blocking(database: &Database, root: &Path) -> Result<u64, String> {
    store::index_root_sync(database, root)
}
