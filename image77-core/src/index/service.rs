//! Background indexing worker orchestration.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use image77_storage::Database;

use super::{IndexEvent, IndexPhase, IndexStatus, Wake, start_root};

/// Manages one background indexing worker for the open folder root.
pub struct IndexService {
    database: Database,
    wake: Wake,
    sender: Sender<IndexEvent>,
    receiver: Receiver<IndexEvent>,
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
    status: IndexStatus,
}

impl IndexService {
    /// Creates a service without starting any thread or performing filesystem I/O.
    pub fn new(database: Database, wake: Wake) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            database,
            wake,
            sender,
            receiver,
            generation: 0,
            cancel: None,
            handle: None,
            status: IndexStatus::default(),
        }
    }

    /// Stops the running worker, if any, and waits for it to exit before returning.
    fn stop_worker(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    /// Starts recursive indexing of `root`, cancelling and waiting for any older run first.
    pub fn start(&mut self, root: impl AsRef<Path>) {
        self.stop_worker();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&cancel));
        self.status = IndexStatus {
            phase: IndexPhase::Running,
            processed: 0,
        };
        let database = self.database.clone();
        let root = root.as_ref().to_path_buf();
        let sender = self.sender.clone();
        let wake = Arc::clone(&self.wake);
        self.handle = Some(thread::spawn(move || {
            start_root(database, root, generation, cancel, sender, wake);
        }));
    }

    /// Cancels a running indexing worker, waits for it, and ignores remaining events from it.
    pub fn cancel(&mut self) {
        self.stop_worker();
        self.generation = self.generation.wrapping_add(1);
        self.status = IndexStatus::default();
    }

    /// Drains published indexing events and returns whether the visible status changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                IndexEvent::Progress {
                    generation,
                    processed,
                } if generation == self.generation => {
                    if self.status.phase == IndexPhase::Running
                        && self.status.processed != processed
                    {
                        self.status.processed = processed;
                        changed = true;
                    }
                }
                IndexEvent::Finished {
                    generation,
                    processed,
                } if generation == self.generation => {
                    if self.status.phase == IndexPhase::Running {
                        self.status.phase = IndexPhase::Finished;
                        self.status.processed = processed;
                        self.cancel = None;
                        changed = true;
                    }
                }
                IndexEvent::Failed {
                    generation,
                    message,
                } if generation == self.generation && self.status.phase == IndexPhase::Running => {
                    self.status.phase = IndexPhase::Failed(message);
                    self.cancel = None;
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Returns the current indexing status.
    pub fn status(&self) -> &IndexStatus {
        &self.status
    }
}

impl Drop for IndexService {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::time::Duration;

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(test: &str, files: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "image77-index-service-{test}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            for file in files {
                std::fs::write(path.join(file), b"\x89PNG\r\n\x1a\n").unwrap();
            }
            Self { path }
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn starting_a_new_root_waits_for_the_cancelled_worker() {
        let first_root = TempRoot::new("first", &["a.png", "b.png", "c.png", "d.png"]);
        let second_root = TempRoot::new("second", &["x.png", "y.png"]);
        let (blocked_tx, blocked_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = std::sync::Mutex::new(release_rx);
        let first_wake = Arc::new(AtomicBool::new(true));
        let wake: Wake = Arc::new(move || {
            if first_wake.swap(false, Ordering::AcqRel) {
                let _ = blocked_tx.send(());
                let _ = release_rx.lock().unwrap().recv();
            }
        });
        let database = Database::open_in_memory().unwrap();
        let mut service = IndexService::new(database.clone(), wake);
        service.start(&first_root.path);
        blocked_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let first_root_id = database
            .covering_index_root(&first_root.path.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        assert_eq!(database.indexed_file_meta(first_root_id).unwrap().len(), 1);

        let started = Arc::new(AtomicBool::new(false));
        let second_root_path = second_root.path.clone();
        std::thread::scope(|scope| {
            let started_flag = Arc::clone(&started);
            let service_ref = &mut service;
            scope.spawn(move || {
                service_ref.start(&second_root_path);
                started_flag.store(true, Ordering::Release);
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(!started.load(Ordering::Acquire));
            release_tx.send(()).unwrap();
        });
        assert!(started.load(Ordering::Acquire));

        for _ in 0..1000 {
            service.poll();
            if service.status().phase == IndexPhase::Finished {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(service.status().phase, IndexPhase::Finished);
        assert_eq!(database.indexed_file_meta(first_root_id).unwrap().len(), 1);
        let second_root_id = database
            .covering_index_root(&second_root.path.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        assert_eq!(database.indexed_file_meta(second_root_id).unwrap().len(), 2);
    }
}
