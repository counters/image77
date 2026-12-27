//! Atomic persistent store of `.pack` files rooted at the preview cache directory.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::identity::{ALIGNMENT, FileStamp, PreviewFormat};
use crate::pack::{
    NewEntry, Pack, PendingEntry, PendingSource, crc32, pack_path, read_pack, validate_entry,
    write_pack,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors returned by cache storage operations.
#[derive(Debug)]
pub enum StoreError {
    /// Filesystem operation failed.
    Io(std::io::Error),
    /// An entry or pack failed validation.
    InvalidData(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::InvalidData(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidData(_) => None,
        }
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Persistent cache root holding directory packs.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Creates a store handle rooted at `root` without touching the filesystem.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the cache root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns the pack file path for a directory, format, and bucket.
    pub fn pack_path(&self, directory: &Path, format: PreviewFormat, bucket_px: u32) -> PathBuf {
        pack_path(&self.root, directory, format, bucket_px)
    }

    /// Opens and validates a directory pack.
    ///
    /// A missing, truncated, or corrupted pack is reported as `Ok(None)` so callers can treat it
    /// as an empty cache and recreate it on the next write.
    pub fn open(
        &self,
        directory: &Path,
        format: PreviewFormat,
        bucket_px: u32,
    ) -> Result<Option<Pack>, StoreError> {
        let path = self.pack_path(directory, format, bucket_px);
        Ok(read_pack(&path, format, bucket_px)?)
    }

    /// Reads and verifies one encoded preview block referenced by `pack`.
    pub fn read_entry(
        &self,
        pack: &Pack,
        entry: &crate::pack::EntryMeta,
    ) -> Result<Vec<u8>, StoreError> {
        validate_entry(pack.format(), entry.width, entry.height, entry.len as usize)
            .map_err(|message| StoreError::InvalidData(message.to_owned()))?;
        if entry.offset < ALIGNMENT || !entry.offset.is_multiple_of(ALIGNMENT) {
            return Err(StoreError::InvalidData(
                "preview entry offset is unaligned".into(),
            ));
        }
        let mut file = std::fs::File::open(pack.path())?;
        let file_len = file.metadata()?.len();
        let end = entry
            .offset
            .checked_add(entry.len)
            .ok_or_else(|| StoreError::InvalidData("preview entry range overflow".into()))?;
        if end > file_len {
            return Err(StoreError::InvalidData(
                "preview entry exceeds pack file length".into(),
            ));
        }
        file.seek(SeekFrom::Start(entry.offset))?;
        let len = usize::try_from(entry.len)
            .map_err(|_| StoreError::InvalidData("preview entry is too large".into()))?;
        let mut bytes = vec![0u8; len];
        file.read_exact(&mut bytes)?;
        if crc32(&bytes) != entry.crc32 {
            return Err(StoreError::InvalidData(
                "preview entry checksum mismatch".into(),
            ));
        }
        Ok(bytes)
    }

    /// Inserts or replaces entries in a directory pack and atomically replaces the old pack.
    ///
    /// Unrelated entries from an existing valid pack are preserved. A corrupted or truncated old
    /// pack is ignored and replaced with a fresh pack containing only `entries`.
    pub fn upsert(
        &self,
        directory: &Path,
        format: PreviewFormat,
        bucket_px: u32,
        entries: &[NewEntry],
    ) -> Result<Pack, StoreError> {
        for entry in entries {
            validate_entry(format, entry.width, entry.height, entry.data.len())
                .map_err(|message| StoreError::InvalidData(message.to_owned()))?;
        }
        let path = self.pack_path(directory, format, bucket_px);
        let old = self.open(directory, format, bucket_px)?;
        let mut merged: BTreeMap<String, PendingEntry> = BTreeMap::new();
        if let Some(old) = &old {
            for entry in old.entries() {
                merged.insert(
                    entry.name.clone(),
                    PendingEntry {
                        stamp: entry.stamp,
                        source_size: entry.source_size,
                        width: entry.width,
                        height: entry.height,
                        crc32: entry.crc32,
                        source: PendingSource::Existing {
                            offset: entry.offset,
                            len: entry.len,
                        },
                    },
                );
            }
        }
        for entry in entries {
            merged.insert(
                entry.name.clone(),
                PendingEntry {
                    stamp: entry.stamp,
                    source_size: entry.source_size,
                    width: entry.width,
                    height: entry.height,
                    crc32: crc32(&entry.data),
                    source: PendingSource::New(Arc::clone(&entry.data)),
                },
            );
        }
        if merged.is_empty() {
            return Ok(Pack {
                path,
                format,
                bucket_px,
                index: crate::pack::PackIndex::default(),
            });
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp_path = unique_temp_path(&path);
        let old_path = old.as_ref().map(Pack::path);
        Ok(write_pack(
            &path, format, bucket_px, &merged, old_path, &temp_path,
        )?)
    }

    /// Reads an encoded entry from the pack of `directory`, validating its checksum.
    pub fn read(
        &self,
        directory: &Path,
        format: PreviewFormat,
        bucket_px: u32,
        name: &str,
        stamp: FileStamp,
    ) -> Result<Option<(crate::pack::EntryMeta, Vec<u8>)>, StoreError> {
        let Some(pack) = self.open(directory, format, bucket_px)? else {
            return Ok(None);
        };
        let Some(entry) = pack.lookup(name, stamp).cloned() else {
            return Ok(None);
        };
        let bytes = self.read_entry(&pack, &entry)?;
        Ok(Some((entry, bytes)))
    }
}

fn unique_temp_path(pack_path: &Path) -> PathBuf {
    let parent = pack_path.parent().unwrap_or_else(|| Path::new("."));
    loop {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".tmp-{}-{id}", std::process::id()));
        if !candidate.exists() {
            return candidate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::EntryMeta;
    use std::sync::atomic::AtomicU64;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(test: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "image77-preview-{test}-{}-{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn stamp(mtime_ns: i64, size: u64) -> FileStamp {
        FileStamp { mtime_ns, size }
    }

    fn rgba_entry(name: &str, width: u32, height: u32, fill: u8) -> NewEntry {
        let len = PreviewFormat::Rgba8.encoded_len(width, height).unwrap();
        NewEntry {
            name: name.into(),
            stamp: stamp(10, 20),
            source_size: [640, 480],
            width,
            height,
            data: Arc::from(vec![fill; len].into_boxed_slice()),
        }
    }

    fn bc7_entry(name: &str, width: u32, height: u32) -> NewEntry {
        let len = PreviewFormat::Bc7.encoded_len(width, height).unwrap();
        NewEntry {
            name: name.into(),
            stamp: stamp(11, 21),
            source_size: [100, 200],
            width,
            height,
            data: Arc::from(vec![0u8; len].into_boxed_slice()),
        }
    }

    fn pack_files(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        found
    }

    #[test]
    fn round_trips_bc7_and_rgba8_packs_and_verifies_checksums() {
        for (format, make_entry) in [
            (
                PreviewFormat::Bc7,
                (|name| bc7_entry(name, 5, 3)) as fn(&str) -> NewEntry,
            ),
            (PreviewFormat::Rgba8, |name| rgba_entry(name, 3, 2, 7)),
        ] {
            let dir = TempDir::new("round-trip");
            let store = Store::new(dir.path.join("cache"));
            let folder = dir.path.join("photos");
            std::fs::create_dir_all(&folder).unwrap();
            let first = make_entry("a.png");
            let second = make_entry("b.png");
            let pack = store
                .upsert(&folder, format, 256, &[second.clone(), first.clone()])
                .unwrap();
            let names: Vec<&str> = pack
                .entries()
                .iter()
                .map(|entry| entry.name.as_str())
                .collect();
            assert_eq!(names, vec!["a.png", "b.png"]);
            assert!(pack.path().exists());
            assert!(
                pack.path()
                    .starts_with(dir.path.join("cache").join("blobs").join("256x256"))
            );
            for entry in [&first, &second] {
                let meta = pack.lookup(&entry.name, entry.stamp).unwrap();
                assert_eq!(meta.source_size, entry.source_size);
                assert!(meta.offset.is_multiple_of(ALIGNMENT));
                assert_eq!(meta.crc32, crc32(&entry.data));
                let bytes = store.read_entry(&pack, meta).unwrap();
                assert_eq!(bytes, entry.data.as_ref());
            }
            assert!(pack.lookup("a.png", stamp(999, 20)).is_none());
            assert!(pack.lookup("a.png", stamp(10, 999)).is_none());

            let reopened = store.open(&folder, format, 256).unwrap().unwrap();
            assert_eq!(reopened.entries(), pack.entries());
            let (meta, bytes) = store
                .read(&folder, format, 256, "a.png", first.stamp)
                .unwrap()
                .unwrap();
            assert_eq!(meta.name, "a.png");
            assert_eq!(bytes, first.data.as_ref());

            // A wrong format or bucket must not accept the pack.
            let other = if format == PreviewFormat::Bc7 {
                PreviewFormat::Rgba8
            } else {
                PreviewFormat::Bc7
            };
            assert!(store.open(&folder, other, 256).unwrap().is_none());
            assert!(store.open(&folder, format, 128).unwrap().is_none());

            let files = pack_files(&dir.path.join("cache"));
            assert!(
                files
                    .iter()
                    .all(|path| !path.to_string_lossy().contains(".tmp-"))
            );
        }
    }

    #[test]
    fn upsert_preserves_existing_entries_and_replaces_same_name() {
        let dir = TempDir::new("merge");
        let store = Store::new(&dir.path);
        let folder = dir.path.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let a = rgba_entry("a.png", 2, 2, 1);
        let b = rgba_entry("b.png", 2, 2, 2);
        let initial = store
            .upsert(&folder, PreviewFormat::Rgba8, 256, &[a.clone(), b.clone()])
            .unwrap();
        let old_b = initial.lookup("b.png", b.stamp).unwrap().clone();

        let mut changed = rgba_entry("a.png", 2, 2, 9);
        changed.stamp = stamp(99, 42);
        changed.source_size = [12, 34];
        let c = rgba_entry("c.png", 2, 2, 3);
        let updated = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                &[changed.clone(), c.clone()],
            )
            .unwrap();
        let names: Vec<&str> = updated
            .entries()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["a.png", "b.png", "c.png"]);
        assert!(updated.lookup("a.png", a.stamp).is_none());
        let meta_a = updated.lookup("a.png", changed.stamp).unwrap();
        assert_eq!(meta_a.source_size, [12, 34]);
        assert_eq!(
            store.read_entry(&updated, meta_a).unwrap(),
            changed.data.as_ref()
        );
        let meta_b = updated.lookup("b.png", b.stamp).unwrap();
        assert_eq!(meta_b.crc32, old_b.crc32);
        assert_eq!(store.read_entry(&updated, meta_b).unwrap(), b.data.as_ref());
        let meta_c = updated.lookup("c.png", c.stamp).unwrap();
        assert_eq!(store.read_entry(&updated, meta_c).unwrap(), c.data.as_ref());
        assert_eq!(updated.entries().len(), 3);
        for entry in updated.entries() {
            assert!(entry.offset.is_multiple_of(ALIGNMENT));
        }
        let files = pack_files(&dir.path);
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn corrupt_truncated_and_bad_index_packs_are_ignored_and_recreated() {
        let dir = TempDir::new("corrupt");
        let store = Store::new(&dir.path);
        let folder = dir.path.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let entry = rgba_entry("a.png", 2, 2, 5);
        let pack = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        let path = pack.path().to_path_buf();
        let original = std::fs::read(&path).unwrap();

        // Bad magic.
        let mut corrupt = original.clone();
        corrupt[0] ^= 0x55;
        std::fs::write(&path, &corrupt).unwrap();
        assert!(
            store
                .open(&folder, PreviewFormat::Rgba8, 256)
                .unwrap()
                .is_none()
        );
        let recreated = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        assert_eq!(recreated.entries().len(), 1);
        let original = std::fs::read(&path).unwrap();

        // Truncated file.
        std::fs::write(&path, &original[..original.len() / 2]).unwrap();
        assert!(
            store
                .open(&folder, PreviewFormat::Rgba8, 256)
                .unwrap()
                .is_none()
        );
        let recreated = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        assert!(
            store
                .read_entry(&recreated, &recreated.entries()[0])
                .is_ok()
        );
        let original = std::fs::read(&path).unwrap();

        // Corrupted index checksum.
        let header_len = crate::pack::HEADER_LEN as usize;
        let index_offset = u64::from_le_bytes(original[24..32].try_into().unwrap()) as usize;
        assert!(index_offset >= header_len);
        let mut bad_index = original.clone();
        bad_index[index_offset] ^= 1;
        std::fs::write(&path, &bad_index).unwrap();
        assert!(
            store
                .open(&folder, PreviewFormat::Rgba8, 256)
                .unwrap()
                .is_none()
        );

        // Restore and corrupt one block: opened pack reports a checksum error on read.
        std::fs::write(&path, &original).unwrap();
        let pack = store
            .open(&folder, PreviewFormat::Rgba8, 256)
            .unwrap()
            .unwrap();
        let meta = &pack.entries()[0];
        let mut bad_block = original;
        let offset = meta.offset as usize;
        bad_block[offset] ^= 1;
        std::fs::write(&path, &bad_block).unwrap();
        assert!(store.read_entry(&pack, meta).is_err());
        let replaced = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        assert_eq!(
            store.read_entry(&replaced, &replaced.entries()[0]).unwrap(),
            entry.data.as_ref()
        );
    }

    #[test]
    fn deleting_the_cache_root_clears_all_packs_and_allows_recreation() {
        let dir = TempDir::new("delete-root");
        let root = dir.path.join("cache");
        let folder = dir.path.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let store = Store::new(&root);
        let entry = rgba_entry("a.png", 2, 2, 1);
        let pack = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        assert!(pack.path().exists());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(
            store
                .open(&folder, PreviewFormat::Rgba8, 256)
                .unwrap()
                .is_none()
        );
        let recreated = store
            .upsert(&folder, PreviewFormat::Rgba8, 256, &[entry])
            .unwrap();
        assert!(recreated.path().exists());
    }

    #[test]
    fn invalid_new_entries_are_rejected_without_leaving_temp_files() {
        let dir = TempDir::new("invalid-entry");
        let store = Store::new(&dir.path);
        let folder = dir.path.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let bad = NewEntry {
            name: "bad.png".into(),
            stamp: stamp(1, 1),
            source_size: [1, 1],
            width: 4,
            height: 4,
            data: Arc::from(vec![0u8; 3].into_boxed_slice()),
        };
        assert!(
            store
                .upsert(&folder, PreviewFormat::Bc7, 256, &[bad])
                .is_err()
        );
        assert!(pack_files(&dir.path).is_empty());
    }

    #[test]
    fn index_entry_lookup_ignores_metadata_mismatch() {
        let dir = TempDir::new("stale");
        let store = Store::new(&dir.path);
        let folder = dir.path.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let entry = rgba_entry("a.png", 1, 1, 4);
        let pack = store
            .upsert(
                &folder,
                PreviewFormat::Rgba8,
                256,
                std::slice::from_ref(&entry),
            )
            .unwrap();
        let meta: &EntryMeta = pack.lookup("a.png", entry.stamp).unwrap();
        assert_eq!(meta.width, 1);
        assert!(
            pack.lookup("a.png", stamp(entry.stamp.mtime_ns + 1, entry.stamp.size))
                .is_none()
        );
        assert!(
            pack.lookup("a.png", stamp(entry.stamp.mtime_ns, entry.stamp.size + 1))
                .is_none()
        );
    }
}
