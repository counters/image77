//! Persistent preview cache adapter: background indexing, decoding, encoding, and pack writes.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use image77_core::directory::{FileKind, classify_path};
use image77_preview::{
    BUCKET_PX, FileStamp, NewEntry, Pack, PreviewFormat, Store, crc32, encode, file_stamp,
    preview_key,
};
use rune::{BlockFormat, Blocks, ColorGamut, Image, ImageCache, ImageLimits, Waker};

use super::state::State;

const WRITE_BATCH_WAIT: Duration = Duration::from_millis(5);
const WRITE_BATCH_MAX: usize = 256;

/// Maximum number of parent directories whose existing packs are probed for one search view.
const MAX_SEARCH_CACHE_DIRECTORIES: usize = 32;

/// One visible image file that should be served from the cache.
#[derive(Clone)]
pub(crate) struct VisibleFile {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) stamp: FileStamp,
}

/// Result of a cached preview becoming available.
pub(crate) struct ReadyPreview {
    pub(crate) path: PathBuf,
    pub(crate) directory: Arc<Path>,
    pub(crate) name: String,
    pub(crate) stamp: FileStamp,
    pub(crate) format: PreviewFormat,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) source_size: [u32; 2],
    pub(crate) crc32: u32,
    pub(crate) data: Arc<[u8]>,
}

impl ReadyPreview {
    /// Turns the stored preview into a Rune image handle for the current cache.
    pub(crate) fn into_image(self, cache: &ImageCache) -> Image {
        let key = preview_key(
            &self.directory,
            self.format,
            BUCKET_PX,
            &self.name,
            self.stamp,
            [self.width, self.height],
            self.crc32,
        );
        match self.format {
            PreviewFormat::Bc7 => cache.blocks(
                key,
                Blocks {
                    format: BlockFormat::Bc7,
                    size: [self.width, self.height],
                    levels: vec![self.data],
                    gamut: ColorGamut::Srgb,
                    srgb: true,
                    premultiplied: false,
                },
            ),
            PreviewFormat::Rgba8 => cache.rgba(self.width, self.height, self.data),
        }
    }
}

/// Events delivered from cache workers to the UI poll loop.
pub(crate) enum CacheEvent {
    Ready(ReadyPreview),
    /// The entry cannot be served from the cache; use Rune's regular decode path.
    Fallback {
        path: PathBuf,
        stamp: FileStamp,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestMode {
    ReadWrite,
    ReadOnly,
}

struct Request {
    name: String,
    path: PathBuf,
    stamp: FileStamp,
    directory: Arc<Path>,
    pack_slot: Arc<PackSlot>,
    mode: RequestMode,
}

struct Task {
    request: Request,
}

struct PackSlotState {
    loaded: bool,
    bc7: Option<Pack>,
    rgba8: Option<Pack>,
}

struct PackSlot {
    directory: PathBuf,
    state: Mutex<PackSlotState>,
}

impl PackSlot {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            state: Mutex::new(PackSlotState {
                loaded: false,
                bc7: None,
                rgba8: None,
            }),
        }
    }

    fn open(&self, store: &Store) -> (Option<Pack>, Option<Pack>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.loaded {
            state.bc7 = store
                .open(&self.directory, PreviewFormat::Bc7, BUCKET_PX)
                .ok()
                .flatten();
            state.rgba8 = store
                .open(&self.directory, PreviewFormat::Rgba8, BUCKET_PX)
                .ok()
                .flatten();
            state.loaded = true;
        }
        (state.bc7.clone(), state.rgba8.clone())
    }
}

struct QueueState {
    high: VecDeque<Task>,
    low: VecDeque<Task>,
    high_paths: HashSet<PathBuf>,
    low_paths: HashSet<PathBuf>,
    active: HashSet<PathBuf>,
    stopped: bool,
}

struct WorkQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
    stop: Arc<AtomicBool>,
}

impl WorkQueue {
    fn new(stop: Arc<AtomicBool>) -> Self {
        Self {
            state: Mutex::new(QueueState {
                high: VecDeque::new(),
                low: VecDeque::new(),
                high_paths: HashSet::new(),
                low_paths: HashSet::new(),
                active: HashSet::new(),
                stopped: false,
            }),
            ready: Condvar::new(),
            stop,
        }
    }

    fn push_high(&self, task: Task) -> bool {
        let path = task.request.path.clone();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stopped || self.stop.load(Ordering::Acquire) {
            return false;
        }
        if state.low_paths.remove(&path) {
            state.low.retain(|queued| queued.request.path != path);
        }
        if state.active.contains(&path) {
            return true;
        }
        if state.high_paths.contains(&path) {
            if let Some(queued) = state
                .high
                .iter_mut()
                .find(|queued| queued.request.path == path)
                && queued.request.mode != task.request.mode
            {
                *queued = task;
            }
            return true;
        }
        state.high_paths.insert(path);
        state.high.push_back(task);
        self.ready.notify_one();
        true
    }

    fn push_low(&self, task: Task) -> bool {
        let path = task.request.path.clone();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stopped || self.stop.load(Ordering::Acquire) {
            return false;
        }
        if state.active.contains(&path)
            || state.high_paths.contains(&path)
            || state.low_paths.contains(&path)
        {
            return true;
        }
        state.low_paths.insert(path);
        state.low.push_back(task);
        self.ready.notify_one();
        true
    }

    /// Moves queued high-priority tasks for directories other than `keep_directory` into the
    /// low-priority queue. Tasks for `keep_directory` stay in the high queue; active tasks are
    /// left untouched. This lets a newly visible folder be served immediately while a previously
    /// visible folder's cache keeps getting written in the background.
    fn demote_other_directories(&self, keep_directory: &Path) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let tasks: Vec<Task> = state.high.drain(..).collect();
        let mut demoted = VecDeque::new();
        let mut retained = VecDeque::new();
        for task in tasks {
            if &*task.request.directory == keep_directory {
                state.high_paths.insert(task.request.path.clone());
                retained.push_back(task);
            } else {
                state.high_paths.remove(&task.request.path);
                if !state.low_paths.contains(&task.request.path) {
                    state.low_paths.insert(task.request.path.clone());
                    demoted.push_back(task);
                }
            }
        }
        let has_demoted = !demoted.is_empty();
        state.high = retained;
        state.low.extend(demoted);
        if has_demoted {
            self.ready.notify_all();
        }
    }

    fn pop(&self) -> Option<Task> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.stopped || self.stop.load(Ordering::Acquire) {
                return None;
            }
            if let Some(task) = state.high.pop_front() {
                state.high_paths.remove(&task.request.path);
                state.active.insert(task.request.path.clone());
                return Some(task);
            }
            if let Some(task) = state.low.pop_front() {
                state.low_paths.remove(&task.request.path);
                state.active.insert(task.request.path.clone());
                return Some(task);
            }
            state = self.ready.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn finish(&self, path: &Path) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active.remove(path);
    }

    fn stop(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stopped = true;
        state.high.clear();
        state.low.clear();
        state.high_paths.clear();
        state.low_paths.clear();
        self.ready.notify_all();
    }
}

struct WriteTask {
    directory: Arc<Path>,
    format: PreviewFormat,
    entry: NewEntry,
}

enum WriterCommand {
    Write(WriteTask),
    Stop,
}

enum TaskOutcome {
    Hit(ReadyPreview),
    Miss {
        ready: ReadyPreview,
        write: WriteTask,
    },
    Fallback {
        stamp: FileStamp,
    },
}

/// Background service serving cached previews and persisting newly decoded ones.
pub(crate) struct Service {
    stop: Arc<AtomicBool>,
    queue: Arc<WorkQueue>,
    events_rx: Receiver<CacheEvent>,
    writer_tx: Option<Sender<WriterCommand>>,
    worker_handles: Vec<JoinHandle<()>>,
    writer_handle: Option<JoinHandle<()>>,
    recursive_active: Arc<AtomicBool>,
    recursive_generation: Arc<AtomicU64>,
    traversal_handles: Mutex<Vec<JoinHandle<()>>>,
    cache_root: PathBuf,
}

impl Service {
    pub(crate) fn new(root: PathBuf, waker: Waker) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(WorkQueue::new(Arc::clone(&stop)));
        let (events_tx, events_rx) = mpsc::channel();
        let (writer_tx, writer_rx) = mpsc::channel();
        let store = Store::new(root.clone());
        let writer_handle = {
            let stop = Arc::clone(&stop);
            let store = store.clone();
            thread::spawn(move || writer_loop(store, writer_rx, stop))
        };
        let workers = thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(2)
            .clamp(2, 4);
        let mut worker_handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let queue = Arc::clone(&queue);
            let stop = Arc::clone(&stop);
            let store = store.clone();
            let writer_tx = writer_tx.clone();
            let events_tx = events_tx.clone();
            let waker = waker.clone();
            worker_handles.push(thread::spawn(move || {
                worker_loop(queue, store, writer_tx, events_tx, waker, stop)
            }));
        }
        drop(events_tx);
        Self {
            stop,
            queue,
            events_rx,
            writer_tx: Some(writer_tx),
            worker_handles,
            writer_handle: Some(writer_handle),
            recursive_active: Arc::new(AtomicBool::new(false)),
            recursive_generation: Arc::new(AtomicU64::new(0)),
            traversal_handles: Mutex::new(Vec::new()),
            cache_root: root,
        }
    }

    /// Queues high-priority requests for the currently visible folder.
    ///
    /// Tasks for any previously visible folder that are still queued at high priority are demoted
    /// to low priority, so the newly visible folder is served immediately while the previous
    /// folder's cache keeps getting written in the background instead of being cancelled.
    pub(crate) fn request_visible(&self, directory: Arc<Path>, files: Vec<VisibleFile>) -> bool {
        self.queue.demote_other_directories(&directory);
        let pack_slot = Arc::new(PackSlot::new(directory.to_path_buf()));
        let mut accepted = true;
        for file in files {
            let task = Task {
                request: Request {
                    name: file.name,
                    path: file.path,
                    stamp: file.stamp,
                    directory: Arc::clone(&directory),
                    pack_slot: Arc::clone(&pack_slot),
                    mode: RequestMode::ReadWrite,
                },
            };
            accepted &= self.queue.push_high(task);
        }
        accepted
    }

    /// Queues read-only cache lookups for search results grouped by each file's parent directory.
    ///
    /// Returns the paths that were accepted for cache lookup. Files in directories beyond
    /// [`MAX_SEARCH_CACHE_DIRECTORIES`] or without a parent directory are omitted so the caller
    /// decodes them directly without probing packs.
    pub(crate) fn request_search(&self, files: Vec<VisibleFile>) -> HashSet<PathBuf> {
        let mut directories: Vec<Arc<Path>> = Vec::new();
        let mut group_indices: HashMap<PathBuf, usize> = HashMap::new();
        let mut groups: Vec<Vec<VisibleFile>> = Vec::new();
        for file in files {
            let Some(parent) = file.path.parent() else {
                continue;
            };
            if parent.as_os_str().is_empty() {
                continue;
            }
            let parent_key = parent.to_path_buf();
            let index = if let Some(&index) = group_indices.get(&parent_key) {
                index
            } else {
                if groups.len() >= MAX_SEARCH_CACHE_DIRECTORIES {
                    continue;
                }
                let index = groups.len();
                group_indices.insert(parent_key, index);
                directories.push(Arc::from(parent));
                groups.push(Vec::new());
                index
            };
            groups[index].push(file);
        }

        let mut accepted = HashSet::new();
        for (directory, files) in directories.into_iter().zip(groups) {
            let pack_slot = Arc::new(PackSlot::new(directory.to_path_buf()));
            for file in files {
                let path = file.path.clone();
                let task = Task {
                    request: Request {
                        name: file.name,
                        path: file.path,
                        stamp: file.stamp,
                        directory: Arc::clone(&directory),
                        pack_slot: Arc::clone(&pack_slot),
                        mode: RequestMode::ReadOnly,
                    },
                };
                if self.queue.push_high(task) {
                    accepted.insert(path);
                }
            }
        }
        accepted
    }

    /// Starts a low-priority recursive traversal from `root`.
    pub(crate) fn start_recursive(&self, root: PathBuf) {
        if self.stop.load(Ordering::Acquire) {
            return;
        }
        let generation = self.recursive_generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.recursive_active.store(true, Ordering::Release);
        let queue = Arc::clone(&self.queue);
        let stop = Arc::clone(&self.stop);
        let active = Arc::clone(&self.recursive_active);
        let generation_counter = Arc::clone(&self.recursive_generation);
        let cache_root = self.cache_root.clone();
        let handle = thread::spawn(move || {
            walk_recursive(
                root,
                cache_root,
                queue,
                stop,
                active,
                generation_counter,
                generation,
            );
        });
        let mut handles = self
            .traversal_handles
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        handles.retain(|handle| !handle.is_finished());
        handles.push(handle);
    }

    /// Stops the recursive traversal from starting new work.
    ///
    /// Only the recursive walk itself is cancelled (via the generation counter). Already queued
    /// low-priority cache writes - for example a previously visible folder that was demoted to
    /// the background - keep draining, so its cache is still written even after leaving the
    /// folder.
    pub(crate) fn cancel_recursive(&self) {
        self.recursive_active.store(false, Ordering::Release);
        self.recursive_generation.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn drain_events(&self) -> Vec<CacheEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events_rx.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.recursive_active.store(false, Ordering::Release);
        self.recursive_generation.fetch_add(1, Ordering::AcqRel);
        self.queue.stop();
        if let Some(writer_tx) = self.writer_tx.take() {
            let _ = writer_tx.send(WriterCommand::Stop);
        }
        let traversal = self
            .traversal_handles
            .lock()
            .map(|mut handles| std::mem::take(&mut *handles))
            .unwrap_or_default();
        for handle in traversal {
            let _ = handle.join();
        }
        for handle in self.worker_handles.drain(..) {
            let _ = handle.join();
        }
        if let Some(handle) = self.writer_handle.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(
    queue: Arc<WorkQueue>,
    store: Store,
    writer_tx: Sender<WriterCommand>,
    events_tx: Sender<CacheEvent>,
    waker: Waker,
    stop: Arc<AtomicBool>,
) {
    while let Some(task) = queue.pop() {
        if stop.load(Ordering::Acquire) {
            queue.finish(&task.request.path);
            break;
        }
        let path = task.request.path.clone();
        let outcome = process_task(task, &store);
        queue.finish(&path);
        if stop.load(Ordering::Acquire) {
            continue;
        }
        match outcome {
            TaskOutcome::Hit(ready) => {
                if events_tx.send(CacheEvent::Ready(ready)).is_ok() {
                    waker();
                }
            }
            TaskOutcome::Miss { ready, write } => {
                if events_tx.send(CacheEvent::Ready(ready)).is_ok() {
                    waker();
                }
                if !stop.load(Ordering::Acquire) {
                    let _ = writer_tx.send(WriterCommand::Write(write));
                }
            }
            TaskOutcome::Fallback { stamp } => {
                if events_tx.send(CacheEvent::Fallback { path, stamp }).is_ok() {
                    waker();
                }
            }
        }
    }
}

fn process_task(task: Task, store: &Store) -> TaskOutcome {
    let request = task.request;
    let directory = request.directory;
    let (bc7, rgba8) = request.pack_slot.open(store);
    if let Some(pack) = bc7.as_ref()
        && let Some(meta) = pack.lookup(&request.name, request.stamp)
        && let Ok(data) = store.read_entry(pack, meta)
    {
        return TaskOutcome::Hit(ReadyPreview {
            path: request.path,
            directory,
            name: request.name,
            stamp: request.stamp,
            format: PreviewFormat::Bc7,
            width: meta.width,
            height: meta.height,
            source_size: meta.source_size,
            crc32: meta.crc32,
            data: Arc::from(data.into_boxed_slice()),
        });
    }
    if let Some(pack) = rgba8.as_ref()
        && let Some(meta) = pack.lookup(&request.name, request.stamp)
        && let Ok(data) = store.read_entry(pack, meta)
    {
        return TaskOutcome::Hit(ReadyPreview {
            path: request.path,
            directory,
            name: request.name,
            stamp: request.stamp,
            format: PreviewFormat::Rgba8,
            width: meta.width,
            height: meta.height,
            source_size: meta.source_size,
            crc32: meta.crc32,
            data: Arc::from(data.into_boxed_slice()),
        });
    }

    let stamp = request.stamp;
    if request.mode == RequestMode::ReadOnly {
        return TaskOutcome::Fallback { stamp };
    }
    let Ok(bytes) = fs::read(&request.path) else {
        return TaskOutcome::Fallback { stamp };
    };
    let limits = ImageLimits::new();
    let Ok(info) = rune::probe_raster(&bytes, limits) else {
        return TaskOutcome::Fallback { stamp };
    };
    let source_size = info.upright_size.unwrap_or(info.encoded_size);
    let Ok((width, height, rgba)) = rune::raster_rgba_contain(&bytes, BUCKET_PX, BUCKET_PX, limits)
    else {
        return TaskOutcome::Fallback { stamp };
    };
    let (format, encoded) = match encode(PreviewFormat::Bc7, width, height, &rgba) {
        Ok(bytes) => (PreviewFormat::Bc7, bytes),
        Err(_) => match encode(PreviewFormat::Rgba8, width, height, &rgba) {
            Ok(bytes) => (PreviewFormat::Rgba8, bytes),
            Err(_) => return TaskOutcome::Fallback { stamp },
        },
    };
    let checksum = crc32(&encoded);
    let data: Arc<[u8]> = Arc::from(encoded.into_boxed_slice());
    let ready = ReadyPreview {
        path: request.path,
        directory: Arc::clone(&directory),
        name: request.name.clone(),
        stamp: request.stamp,
        format,
        width,
        height,
        source_size,
        crc32: checksum,
        data: Arc::clone(&data),
    };
    let write = WriteTask {
        directory,
        format,
        entry: NewEntry {
            name: request.name,
            stamp: request.stamp,
            source_size,
            width,
            height,
            data,
        },
    };
    TaskOutcome::Miss { ready, write }
}

fn writer_loop(store: Store, rx: Receiver<WriterCommand>, stop: Arc<AtomicBool>) {
    while let Ok(command) = rx.recv() {
        let WriterCommand::Write(first) = command else {
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut batch = Vec::with_capacity(8);
        batch.push(first);
        let mut stopped = false;
        while batch.len() < WRITE_BATCH_MAX {
            match rx.recv_timeout(WRITE_BATCH_WAIT) {
                Ok(WriterCommand::Write(task)) => batch.push(task),
                Ok(WriterCommand::Stop) => {
                    stopped = true;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    stopped = true;
                    break;
                }
            }
        }
        if stopped || stop.load(Ordering::Acquire) {
            break;
        }
        let mut groups: BTreeMap<(PathBuf, PreviewFormat), Vec<NewEntry>> = BTreeMap::new();
        for task in batch {
            groups
                .entry((task.directory.to_path_buf(), task.format))
                .or_default()
                .push(task.entry);
        }
        for ((directory, format), entries) in groups {
            if stop.load(Ordering::Acquire) {
                return;
            }
            let _ = store.upsert(&directory, format, BUCKET_PX, &entries);
        }
    }
}

fn walk_recursive(
    root: PathBuf,
    cache_root: PathBuf,
    queue: Arc<WorkQueue>,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    generation_counter: Arc<AtomicU64>,
    generation: u64,
) {
    if root.starts_with(&cache_root) {
        return;
    }
    let mut stack = vec![root];
    while let Some(directory) = stack.pop() {
        if !recursive_is_active(&stop, &active, &generation_counter, generation) {
            break;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        let pack_slot = Arc::new(PackSlot::new(directory.clone()));
        let shared_directory: Arc<Path> = Arc::from(directory.as_path());
        let mut subdirectories = Vec::new();
        for entry in entries.flatten() {
            if !recursive_is_active(&stop, &active, &generation_counter, generation) {
                return;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                if !path.starts_with(&cache_root) {
                    subdirectories.push(path);
                }
                continue;
            }
            if !file_type.is_file() || classify_path(&path) != Some(FileKind::Image) {
                continue;
            }
            if is_svg_path(&path) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let Some(stamp) = file_stamp(metadata.modified().ok(), metadata.len()) else {
                continue;
            };
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            queue.push_low(Task {
                request: Request {
                    name,
                    path,
                    stamp,
                    directory: Arc::clone(&shared_directory),
                    pack_slot: Arc::clone(&pack_slot),
                    mode: RequestMode::ReadWrite,
                },
            });
        }
        subdirectories.sort();
        for subdirectory in subdirectories.into_iter().rev() {
            stack.push(subdirectory);
        }
    }
}

fn recursive_is_active(
    stop: &AtomicBool,
    active: &AtomicBool,
    generation_counter: &AtomicU64,
    generation: u64,
) -> bool {
    !stop.load(Ordering::Acquire)
        && active.load(Ordering::Acquire)
        && generation_counter.load(Ordering::Acquire) == generation
}

pub(crate) fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("svg") || extension.eq_ignore_ascii_case("svgz")
        })
}

pub(super) fn set_root(state: &mut State, root: PathBuf) {
    state.preview_cache = None;
    state.preview_cache_root = Some(root);
    state.previews.clear();
    state.preview_source_sizes.clear();
    state.previews_synced = None;
    state.selected_image_size = None;
    state.preview_recursive_root = None;
    reconfigure(state);
}

/// Starts, stops, or reconfigures the cache service after a setting or root change.
pub(super) fn reconfigure(state: &mut State) {
    let active = state.session.settings.cache_previews && state.preview_cache_root.is_some();
    if !active {
        state.preview_cache = None;
        state.previews_synced = None;
        state.preview_recursive_root = None;
        return;
    }
    if state.preview_cache.is_none() {
        let Some(root) = state.preview_cache_root.clone() else {
            return;
        };
        state.preview_cache = Some(Service::new(root, state.waker.clone()));
        state.previews_synced = None;
    }
    let has_synced = state.previews_synced.is_some();
    state.preview_recursive_root = None;
    if let Some(service) = state.preview_cache.as_ref() {
        service.cancel_recursive();
        if has_synced
            && state.session.settings.recursive_cache_active()
            && !state.session.browser.showing_search_results()
            && let Some(root) = state.session.browser.selected.clone()
        {
            service.start_recursive(root.clone());
            state.preview_recursive_root = Some(root);
        }
    }
}
