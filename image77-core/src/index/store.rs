//! Indexing worker: recursive traversal, partial metadata reads, and storage upserts.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use image77_exif::ExifData;
use image77_storage::{
    Database, IndexedFile, INDEX_KIND_IMAGE, INDEX_KIND_RAW, INDEX_STATUS_ERROR,
    INDEX_STATUS_INDEXED, INDEX_STATUS_NO_METADATA,
};

use super::{IndexEvent, Wake};
use crate::directory::{FileKind, classify_path};
use crate::exif::Reader;
use crate::search::{format_system_time_utc, format_unix_utc};

pub(super) fn run_worker(
    database: Database,
    root: PathBuf,
    generation: u64,
    cancel: Arc<AtomicBool>,
    sender: Sender<IndexEvent>,
    wake: Wake,
) {
    let result = index_root(
        &database,
        &root,
        &cancel,
        &mut |processed| {
            let _ = sender.send(IndexEvent::Progress {
                generation,
                processed,
            });
            wake();
        },
    );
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
            let _ = sender.send(IndexEvent::Failed { generation, message });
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

fn index_root(
    database: &Database,
    root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<u64, String> {
    let root_text = root.to_string_lossy().into_owned();
    let root_id = database
        .start_root_index(&root_text)
        .map_err(|error| error.to_string())?;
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
            let metadata = std::fs::metadata(&path).ok();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size = metadata.as_ref().map_or(0, std::fs::Metadata::len);
            let modified_at = metadata
                .as_ref()
                .and_then(|metadata| metadata.modified().ok())
                .and_then(format_system_time_utc);
            let mut record = IndexedFile {
                path: path.to_string_lossy().into_owned(),
                name,
                kind: if kind == FileKind::Raw {
                    INDEX_KIND_RAW
                } else {
                    INDEX_KIND_IMAGE
                },
                size,
                modified_at,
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
            database
                .upsert_indexed_file(root_id, &record)
                .map_err(|error| error.to_string())?;
            processed = processed.saturating_add(1);
            progress(processed);
        }
    }
    database
        .finish_root_index(root_id)
        .map_err(|error| error.to_string())?;
    Ok(processed)
}

#[allow(dead_code)]
fn timestamp_from_unix(seconds: i64) -> String {
    format_unix_utc(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image77_storage::INDEX_STATUS_INDEXED;

    #[test]
    fn indexes_recursive_folder_and_finds_metadata() {
        let root = std::env::temp_dir().join(format!(
            "image77-index-worker-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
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
        std::fs::write(root.join("sub/photo.tif"), tiff).unwrap();
        std::fs::write(root.join("plain.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let database = Database::open_in_memory().unwrap();
        let processed = index_root_sync(&database, &root).unwrap();
        assert_eq!(processed, 2);
        let results = database
            .search_index(&root.to_string_lossy(), Some("canon"), None, None)
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "photo.tif");
        assert_eq!(results[0].model.as_deref(), Some("EOS R5 Mark"));
        assert_eq!(results[0].status, INDEX_STATUS_INDEXED);
        assert_eq!(results[0].taken_utc_offset_minutes, Some(180));
        let _ = std::fs::remove_dir_all(&root);
    }
}
