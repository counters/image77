//! Background indexing worker orchestration.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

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
            status: IndexStatus::default(),
        }
    }

    /// Starts recursive indexing of `root`, cancelling and invalidating any older run.
    pub fn start(&mut self, root: impl AsRef<Path>) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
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
        thread::spawn(move || {
            start_root(database, root, generation, cancel, sender, wake);
        });
    }

    /// Cancels a running indexing worker and ignores any remaining events from it.
    pub fn cancel(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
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
                } if generation == self.generation => {
                    if self.status.phase == IndexPhase::Running {
                        self.status.phase = IndexPhase::Failed(message);
                        self.cancel = None;
                        changed = true;
                    }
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
