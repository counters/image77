//! Indexing worker: recursive traversal, partial metadata reads, and storage upserts.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use image77_exif::ExifData;
use image77_storage::{
    Database, INDEX_KIND_IMAGE, INDEX_KIND_RAW, INDEX_STATUS_ERROR, INDEX_STATUS_INDEXED,
    INDEX_STATUS_NO_METADATA, IndexedFile, IndexedFileMeta,
};

use super::{IndexEvent, Wake};
use crate::directory::{FileKind, classify_path, system_time_to_unix_nanos};
use crate::exif::Reader;

pub(super) fn run_worker(
    database: Database,
    root: PathBuf,
    generation: u64,
    cancel: Arc<AtomicBool>,
    sender: Sender<IndexEvent>,
    wake: Wake,
) {
    let result = index_root(&database, &root, &cancel, &mut |processed| {
        let _ = sender.send(IndexEvent::Progress {
            generation,
            processed,
        });
        wake();
    });
    if cancel.load(Ordering::Acquire) {
        return;
    }
    match result {
        Ok(processed) => {
            let _ = sender.send(IndexEvent::Finished {
                generation,
                processed,
            });
        }
        Err(message) => {
            let _ = sender.send(IndexEvent::Failed {
                generation,
                message,
            });
        }
    }
    wake();
}

#[cfg(test)]
pub(super) fn index_root_sync(database: &Database, root: &Path) -> Result<u64, String> {
    let cancel = AtomicBool::new(false);
    let mut processed = 0u64;
    index_root(database, root, &cancel, &mut |count| processed = count)?;
    Ok(processed)
}

fn relative_slash_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn index_root(
    database: &Database,
    root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<u64, String> {
    if cancel.load(Ordering::Acquire) {
        return Ok(0);
    }
    let root_text = root.to_string_lossy().into_owned();
    let root_id = database
        .add_index_root(&root_text)
        .map_err(|error| error.to_string())?;
    let existing: HashMap<String, IndexedFileMeta> = database
        .indexed_file_meta(root_id)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|meta| (meta.path.clone(), meta))
        .collect();
    let mut seen = HashSet::new();
    let mut processed = 0u64;
    let mut reader = Reader::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Acquire) {
            return Ok(processed);
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if dir == root => {
                return Err(format!("Cannot read folder {}: {error}", root.display()));
            }
            Err(_) => continue,
        };
        let mut paths = Vec::new();
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                paths.push(entry.path());
            }
        }
        paths.sort_unstable();
        for path in paths {
            if cancel.load(Ordering::Acquire) {
                return Ok(processed);
            }
            let Some(kind) = classify_path(&path) else {
                continue;
            };
            let Some(relative_path) = relative_slash_path(root, &path) else {
                continue;
            };
            let kind_code = if kind == FileKind::Raw {
                INDEX_KIND_RAW
            } else {
                INDEX_KIND_IMAGE
            };
            let metadata = std::fs::metadata(&path).ok();
            let size = metadata.as_ref().map_or(0, std::fs::Metadata::len);
            let modified_ns = metadata
                .as_ref()
                .and_then(|metadata| metadata.modified().ok())
                .and_then(system_time_to_unix_nanos);
            seen.insert(relative_path.clone());
            let unchanged = modified_ns.is_some()
                && existing.get(&relative_path).is_some_and(|meta| {
                    meta.kind == kind_code && meta.size == size && meta.modified_ns == modified_ns
                });
            if !unchanged {
                if cancel.load(Ordering::Acquire) {
                    return Ok(processed);
                }
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut record = IndexedFile {
                    path: relative_path,
                    name,
                    kind: kind_code,
                    size,
                    modified_ns,
                    make: None,
                    model: None,
                    taken_at: None,
                    taken_utc_offset_minutes: None,
                    ai_generated: false,
                    status: INDEX_STATUS_NO_METADATA,
                    error: None,
                };
                match reader.read(&path) {
                    Ok(Some(ExifData::Photo(photo))) => {
                        record.status = INDEX_STATUS_INDEXED;
                        record.make = photo.make.map(|value| value.into_owned());
                        record.model = photo.model.map(|value| value.into_owned());
                        record.taken_at = photo.date_taken.map(|date| date.to_string());
                        record.taken_utc_offset_minutes = photo.taken_utc_offset_minutes;
                    }
                    Ok(Some(ExifData::AiGen(_))) => {
                        record.status = INDEX_STATUS_INDEXED;
                        record.ai_generated = true;
                    }
                    Ok(None) => {
                        record.status = INDEX_STATUS_NO_METADATA;
                    }
                    Err(error) => {
                        record.status = INDEX_STATUS_ERROR;
                        record.error = Some(error);
                    }
                }
                if cancel.load(Ordering::Acquire) {
                    return Ok(processed);
                }
                database
                    .upsert_indexed_file(root_id, &record)
                    .map_err(|error| error.to_string())?;
            }
            processed = processed.saturating_add(1);
            progress(processed);
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Ok(processed);
    }
    let mut absent: Vec<String> = existing
        .keys()
        .filter(|path| !seen.contains(*path))
        .cloned()
        .collect();
    absent.sort_unstable();
    for relative_path in absent {
        if cancel.load(Ordering::Acquire) {
            return Ok(processed);
        }
        database
            .delete_indexed_file(root_id, &relative_path)
            .map_err(|error| error.to_string())?;
    }
    Ok(processed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image77_storage::INDEX_STATUS_INDEXED;
    use std::io::{Seek, SeekFrom, Write};
    use std::time::{Duration, SystemTime};

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "image77-index-worker-{test}-{}-{}",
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

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn sample_tiff() -> Vec<u8> {
        // Minimal TIFF with make/model/date/offset.
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II\x2a\x00\x08\x00\x00\x00");
        tiff.extend_from_slice(&4u16.to_le_bytes());
        let value_offset: u32 = 8 + 2 + 4 * 12 + 4;
        let mut append = |tag: u16, typ: u16, count: u32, value: [u8; 4]| {
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&typ.to_le_bytes());
            tiff.extend_from_slice(&count.to_le_bytes());
            tiff.extend_from_slice(&value);
        };
        append(0x010F, 2, 6, value_offset.to_le_bytes());
        append(0x0110, 2, 12, (value_offset + 6).to_le_bytes());
        append(0x9003, 2, 20, (value_offset + 18).to_le_bytes());
        append(0x9011, 2, 7, (value_offset + 38).to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(b"Canon\0EOS R5 Mark\0");
        tiff.extend_from_slice(b"2024:05:07 08:09:10\0");
        tiff.extend_from_slice(b"+03:00\0");
        tiff
    }

    fn search_all(db: &Database, root: &Path, make: &str) -> Vec<image77_storage::IndexFileRow> {
        let root_id = db
            .covering_index_root(&root.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        db.search_index(root_id, "", Some(make), None, None)
            .unwrap()
    }

    #[test]
    fn indexes_recursive_folder_and_finds_metadata() {
        let root = TempRoot::new("recursive");
        std::fs::create_dir_all(root.path.join("sub")).unwrap();
        std::fs::write(root.path.join("sub/photo.tif"), sample_tiff()).unwrap();
        std::fs::write(root.path.join("plain.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let database = Database::open_in_memory().unwrap();
        let processed = index_root_sync(&database, &root.path).unwrap();
        assert_eq!(processed, 2);
        let results = search_all(&database, &root.path, "canon");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "photo.tif");
        assert_eq!(
            results[0].path,
            root.path.join("sub/photo.tif").to_string_lossy()
        );
        assert_eq!(results[0].model.as_deref(), Some("EOS R5 Mark"));
        assert_eq!(results[0].status, INDEX_STATUS_INDEXED);
        assert_eq!(results[0].taken_utc_offset_minutes, Some(180));
    }

    #[test]
    fn incremental_update_skips_unchanged_and_prunes_missing_files() {
        let root = TempRoot::new("incremental");
        let keep = root.path.join("keep.tif");
        let changed = root.path.join("changed.tif");
        let removed = root.path.join("removed.tif");
        std::fs::write(&keep, sample_tiff()).unwrap();
        std::fs::write(&changed, sample_tiff()).unwrap();
        std::fs::write(&removed, sample_tiff()).unwrap();

        let database = Database::open_in_memory().unwrap();
        assert_eq!(index_root_sync(&database, &root.path).unwrap(), 3);

        let root_id = database
            .covering_index_root(&root.path.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        let before = database.indexed_file_meta(root_id).unwrap();
        let keep_before = before
            .iter()
            .find(|meta| meta.path == "keep.tif")
            .unwrap()
            .clone();

        // Make the changed file differ in size and remove one file; add a new one.
        std::fs::write(&changed, b"changed content that is longer").unwrap();
        let later = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&changed)
            .unwrap()
            .set_modified(later)
            .unwrap();
        std::fs::remove_file(&removed).unwrap();
        let added = root.path.join("added.tif");
        std::fs::write(&added, sample_tiff()).unwrap();

        // Change `keep` without changing its size or modified time and replace its EXIF make.
        // If the worker re-read it, the stored make would become Nikon instead of Canon.
        let keep_modified = std::fs::metadata(&keep).unwrap().modified().unwrap();
        let mut keep_file = std::fs::File::options().write(true).open(&keep).unwrap();
        let offset = sample_tiff()
            .windows(5)
            .position(|window| window == b"Canon")
            .unwrap();
        keep_file.seek(SeekFrom::Start(offset as u64)).unwrap();
        keep_file.write_all(b"Nikon").unwrap();
        keep_file.set_modified(keep_modified).unwrap();
        drop(keep_file);

        let processed = index_root_sync(&database, &root.path).unwrap();
        assert_eq!(processed, 3);
        let after = database.indexed_file_meta(root_id).unwrap();
        let paths: Vec<&str> = after.iter().map(|meta| meta.path.as_str()).collect();
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&"added.tif"));
        assert!(paths.contains(&"changed.tif"));
        assert!(paths.contains(&"keep.tif"));
        assert!(!paths.contains(&"removed.tif"));

        // The unchanged file was not re-read: its indexed metadata is still present.
        let results = search_all(&database, &root.path, "canon");
        assert!(results.iter().any(|row| row.name == "keep.tif"));
        assert!(search_all(&database, &root.path, "nikon").is_empty());
        let keep_after = after.iter().find(|meta| meta.path == "keep.tif").unwrap();
        assert_eq!(keep_after, &keep_before);
    }

    #[test]
    fn cancelled_run_preserves_partial_progress_and_skips_pruning() {
        let root = TempRoot::new("cancel");
        for index in 0..4 {
            std::fs::write(root.path.join(format!("photo{index}.tif")), sample_tiff()).unwrap();
        }
        let database = Database::open_in_memory().unwrap();
        let cancel = AtomicBool::new(false);
        let mut processed = 0u64;
        let result = index_root(&database, &root.path, &cancel, &mut |count| {
            processed = count;
            if count == 1 {
                cancel.store(true, Ordering::Release);
            }
        });
        assert_eq!(result.unwrap(), 1);
        assert_eq!(processed, 1);
        let root_id = database
            .covering_index_root(&root.path.to_string_lossy())
            .unwrap()
            .unwrap()
            .root_id;
        let meta = database.indexed_file_meta(root_id).unwrap();
        assert_eq!(meta.len(), 1);

        // A subsequent full run resumes from the preserved record without deleting it.
        let processed = index_root_sync(&database, &root.path).unwrap();
        assert_eq!(processed, 4);
        assert_eq!(database.indexed_file_meta(root_id).unwrap().len(), 4);

        // Removing a file and cancelling before a full traversal finishes must not prune it.
        std::fs::remove_file(root.path.join("photo3.tif")).unwrap();
        let cancel = AtomicBool::new(false);
        let result = index_root(&database, &root.path, &cancel, &mut |count| {
            if count == 1 {
                cancel.store(true, Ordering::Release);
            }
        });
        assert!(result.is_ok());
        assert_eq!(database.indexed_file_meta(root_id).unwrap().len(), 4);

        // A completed traversal removes the missing record.
        let processed = index_root_sync(&database, &root.path).unwrap();
        assert_eq!(processed, 3);
        assert_eq!(database.indexed_file_meta(root_id).unwrap().len(), 3);
    }
}
