//! Indexed EXIF metadata storage and search.
//!
//! Stoolap supports `INTEGER`, `FLOAT`, `TEXT`, `TIMESTAMP` and `BOOLEAN` column types, `UNIQUE`
//! constraints, composite primary keys and `ON CONFLICT ... DO UPDATE`, which this module relies
//! on. Dates are stored as native `TIMESTAMP` strings; the optional UTC offset is stored as
//! minutes. There is no `SET`/`ENUM`, so statuses and file kinds are small integers.

use std::path::{Component, Path, PathBuf};

use stoolap::Value;

use super::settings::DatabaseError;

/// Status values stored in `index_files.status`.
pub const INDEX_STATUS_INDEXED: u8 = 0;
/// Status for files without recognized metadata.
pub const INDEX_STATUS_NO_METADATA: u8 = 1;
/// Status for files that failed to read.
pub const INDEX_STATUS_ERROR: u8 = 2;

/// File kind values stored in `index_files.kind`.
pub const INDEX_KIND_IMAGE: u8 = 0;
/// File kind for RAW camera files.
pub const INDEX_KIND_RAW: u8 = 1;

/// A file record collected during indexing, ready to be stored.
#[derive(Clone, Debug)]
pub struct IndexedFile {
    /// Path relative to the owning root, using `/` separators.
    pub path: String,
    /// File name without its parent directory.
    pub name: String,
    /// [`INDEX_KIND_IMAGE`] or [`INDEX_KIND_RAW`].
    pub kind: u8,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time in nanoseconds since the Unix epoch, when available.
    pub modified_ns: Option<i64>,
    /// Camera make, when present.
    pub make: Option<String>,
    /// Camera model, when present.
    pub model: Option<String>,
    /// Capture date and time as `YYYY-MM-DD HH:MM:SS`, when present.
    pub taken_at: Option<String>,
    /// Known UTC offset from `OffsetTime*` tags, in minutes east of UTC, when present.
    pub taken_utc_offset_minutes: Option<i16>,
    /// Whether the file carries AI generation metadata.
    pub ai_generated: bool,
    /// Indexing status ([`INDEX_STATUS_INDEXED`], [`INDEX_STATUS_NO_METADATA`] or
    /// [`INDEX_STATUS_ERROR`]).
    pub status: u8,
    /// Read error message, when status is [`INDEX_STATUS_ERROR`].
    pub error: Option<String>,
}

/// Minimal stored metadata used to detect unchanged files during incremental indexing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedFileMeta {
    /// Path relative to the owning root, using `/` separators.
    pub path: String,
    /// Stored file kind.
    pub kind: u8,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time in nanoseconds since the Unix epoch, when known.
    pub modified_ns: Option<i64>,
}

/// An indexing root covering an opened folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoveringRoot {
    /// Root identifier.
    pub root_id: i64,
    /// Root path on disk.
    pub root_path: String,
    /// Opened folder relative to the root, using `/` separators (empty for the root itself).
    pub relative_prefix: String,
}

/// A row returned by [`Database::search_index`].
#[derive(Clone, Debug)]
pub struct IndexFileRow {
    /// Full path on disk, restored from the root path and the stored relative path.
    pub path: String,
    /// File name without its parent directory.
    pub name: String,
    /// Stored file kind ([`INDEX_KIND_IMAGE`] or [`INDEX_KIND_RAW`]).
    pub kind: u8,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time in nanoseconds since the Unix epoch, when known.
    pub modified_ns: Option<i64>,
    /// Camera make, when present.
    pub make: Option<String>,
    /// Camera model, when present.
    pub model: Option<String>,
    /// Capture time as Unix seconds, when present.
    pub taken_at_unix_secs: Option<i64>,
    /// Known UTC offset in minutes east of UTC, when present.
    pub taken_utc_offset_minutes: Option<i32>,
    /// Whether the file carries AI generation metadata.
    pub ai_generated: bool,
    /// Indexing status value.
    pub status: u8,
}

fn row_opt_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(|text| text.to_string())
}

fn timestamp_to_unix(value: Option<&Value>) -> Option<i64> {
    value
        .and_then(Value::as_timestamp)
        .map(|stamp| stamp.timestamp())
}

/// Normalizes a user-facing string into a dictionary match key: lowercase, whitespace
/// collapsed to single spaces, trimmed.
pub(crate) fn normalize_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = true;
    for ch in text.chars() {
        if ch.is_whitespace() {
            prev_space = true;
        } else {
            if prev_space && !out.is_empty() {
                out.push(' ');
            }
            out.extend(ch.to_lowercase());
            prev_space = false;
        }
    }
    out
}

fn slash_relative_path(base: &Path, target: &Path) -> Option<String> {
    let relative = target.strip_prefix(base).ok()?;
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

/// Joins a stored root path with a `/`-separated relative path using native separators.
fn join_root_path(root: &str, relative: &str) -> String {
    let mut path = PathBuf::from(root);
    for component in relative.split('/').filter(|part| !part.is_empty()) {
        path.push(component);
    }
    path.to_string_lossy().into_owned()
}

/// Checks that `relative` is inside the folder `prefix` on a component boundary.
fn matches_relative_prefix(relative: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || relative
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

use crate::database::Database;

impl Database {
    /// Registers `root` as an indexing root without touching its files, returning the root id.
    pub fn ensure_index_root(&self, root: &str) -> Result<i64, DatabaseError> {
        let root_id: i64 = self.inner.query_one(
            "INSERT INTO index_roots (path) VALUES ($1) \
             ON CONFLICT (path) DO UPDATE SET path = EXCLUDED.path \
             RETURNING id",
            (root,),
        )?;
        Ok(root_id)
    }

    /// Registers `root` and imports previously indexed nested roots into it.
    pub fn add_index_root(&self, root: &str) -> Result<i64, DatabaseError> {
        let root_id = self.ensure_index_root(root)?;
        self.adopt_nested_roots(root_id, Path::new(root))?;
        Ok(root_id)
    }

    fn adopt_nested_roots(&self, root_id: i64, root: &Path) -> Result<(), DatabaseError> {
        let mut nested = Vec::new();
        {
            let mut rows = self.inner.query("SELECT id, path FROM index_roots", ())?;
            while let Some(row) = rows.next() {
                let row = row?;
                let id = row.get::<i64>(0)?;
                let path = row.get::<String>(1)?;
                if id == root_id {
                    continue;
                }
                let nested_path = Path::new(&path);
                if nested_path != root && nested_path.starts_with(root) {
                    nested.push((id, path));
                }
            }
        }
        for (nested_id, nested_path) in nested {
            let Some(prefix) = slash_relative_path(root, Path::new(&nested_path)) else {
                continue;
            };
            if prefix.is_empty() {
                continue;
            }
            let mut files = Vec::new();
            {
                let mut rows = self.inner.query(
                    "SELECT id, path FROM index_files WHERE root_id = $1",
                    (nested_id,),
                )?;
                while let Some(row) = rows.next() {
                    let row = row?;
                    files.push((row.get::<i64>(0)?, row.get::<String>(1)?));
                }
            }
            for (file_id, old_path) in files {
                let new_path = format!("{prefix}/{old_path}");
                self.inner.execute(
                    "UPDATE index_files SET root_id = $1, path = $2 WHERE id = $3",
                    (root_id, new_path.as_str(), file_id),
                )?;
            }
            self.inner
                .execute("DELETE FROM index_files WHERE root_id = $1", (nested_id,))?;
            self.inner
                .execute("DELETE FROM index_roots WHERE id = $1", (nested_id,))?;
        }
        Ok(())
    }

    /// Finds the deepest indexing root that is an ancestor of or equal to `path`.
    pub fn covering_index_root(&self, path: &str) -> Result<Option<CoveringRoot>, DatabaseError> {
        let target = Path::new(path);
        let mut best: Option<(usize, CoveringRoot)> = None;
        {
            let mut rows = self.inner.query("SELECT id, path FROM index_roots", ())?;
            while let Some(row) = rows.next() {
                let row = row?;
                let id = row.get::<i64>(0)?;
                let root_path = row.get::<String>(1)?;
                let root = Path::new(&root_path);
                if !target.starts_with(root) {
                    continue;
                }
                let Some(relative_prefix) = slash_relative_path(root, target) else {
                    continue;
                };
                let depth = root.components().count();
                let candidate = CoveringRoot {
                    root_id: id,
                    root_path,
                    relative_prefix,
                };
                if best
                    .as_ref()
                    .is_none_or(|(best_depth, _)| depth > *best_depth)
                {
                    best = Some((depth, candidate));
                }
            }
        }
        Ok(best.map(|(_, root)| root))
    }

    /// Lists stored file metadata for incremental comparison of one root.
    pub fn indexed_file_meta(&self, root_id: i64) -> Result<Vec<IndexedFileMeta>, DatabaseError> {
        let mut rows = self.inner.query(
            "SELECT path, kind, size, modified_ns FROM index_files WHERE root_id = $1",
            (root_id,),
        )?;
        let mut files = Vec::new();
        while let Some(row) = rows.next() {
            let row = row?;
            files.push(IndexedFileMeta {
                path: row.get::<String>(0)?,
                kind: row.get::<i64>(1)? as u8,
                size: row.get::<i64>(2)? as u64,
                modified_ns: row.get_value(3).and_then(Value::as_int64),
            });
        }
        Ok(files)
    }

    /// Upserts one indexed file under `root_id`.
    pub fn upsert_indexed_file(
        &self,
        root_id: i64,
        file: &IndexedFile,
    ) -> Result<(), DatabaseError> {
        let make_id = self.resolve_make_id(file.make.as_deref())?;
        let model_id = self.resolve_model_id(make_id, file.model.as_deref())?;
        // Stoolap implements `Params` only for tuples up to arity 12, so `error` is stored by a
        // separate update after the main upsert.
        self.inner.execute(
            "INSERT INTO index_files \
                 (root_id, path, name, kind, size, modified_ns, make_id, model_id, taken_at, \
                  taken_utc_offset_minutes, ai_generated, status) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (root_id, path) DO UPDATE SET \
                 name = EXCLUDED.name, \
                 kind = EXCLUDED.kind, \
                 size = EXCLUDED.size, \
                 modified_ns = EXCLUDED.modified_ns, \
                 make_id = EXCLUDED.make_id, \
                 model_id = EXCLUDED.model_id, \
                 taken_at = EXCLUDED.taken_at, \
                 taken_utc_offset_minutes = EXCLUDED.taken_utc_offset_minutes, \
                 ai_generated = EXCLUDED.ai_generated, \
                 status = EXCLUDED.status, \
                 error = NULL",
            (
                root_id,
                &file.path,
                &file.name,
                file.kind as i64,
                file.size as i64,
                file.modified_ns,
                make_id,
                model_id,
                file.taken_at.as_deref(),
                file.taken_utc_offset_minutes.map(|value| value as i64),
                file.ai_generated,
                file.status as i64,
            ),
        )?;
        if let Some(error) = file.error.as_deref() {
            self.inner.execute(
                "UPDATE index_files SET error = $3 WHERE root_id = $1 AND path = $2",
                (root_id, &file.path, error),
            )?;
        }
        Ok(())
    }

    /// Deletes one file of `root_id` by its relative path.
    pub fn delete_indexed_file(
        &self,
        root_id: i64,
        relative_path: &str,
    ) -> Result<(), DatabaseError> {
        self.inner.execute(
            "DELETE FROM index_files WHERE root_id = $1 AND path = $2",
            (root_id, relative_path),
        )?;
        Ok(())
    }

    /// Searches indexed files of `root_id` inside `prefix` by search criteria.
    ///
    /// An empty query (no criteria) returns no rows. `make`/`model` are matched against
    /// normalized dictionary keys, so `Canon EOS R5` matches `canon eos r5`; unknown values
    /// return no rows instead of ignoring the filter. `prefix` is a component-wise relative
    /// folder prefix.
    pub fn search_index(
        &self,
        root_id: i64,
        prefix: &str,
        make: Option<&str>,
        model: Option<&str>,
        ai_generated: Option<bool>,
    ) -> Result<Vec<IndexFileRow>, DatabaseError> {
        if make.is_none() && model.is_none() && ai_generated.is_none() {
            return Ok(Vec::new());
        }
        let make_id = match make {
            Some(text) => match self.find_make_id(text)? {
                Some(id) => Some(id),
                None => return Ok(Vec::new()),
            },
            None => None,
        };
        let model_id = match model {
            Some(text) => match self.find_model_id(text)? {
                Some(id) => Some(id),
                None => return Ok(Vec::new()),
            },
            None => None,
        };

        let rows = self.inner.query(
            "SELECT r.path, f.path, f.name, f.kind, f.size, f.modified_ns, m.name, mo.name, \
                 f.taken_at, f.taken_utc_offset_minutes, f.ai_generated, f.status \
             FROM index_files f \
             JOIN index_roots r ON r.id = f.root_id \
             LEFT JOIN index_makes m ON m.id = f.make_id \
             LEFT JOIN index_models mo ON mo.id = f.model_id \
             WHERE f.root_id = $1 \
               AND ($2 IS NULL OR f.make_id = $2) \
               AND ($3 IS NULL OR f.model_id = $3) \
               AND ($4 IS NULL OR f.ai_generated = $4) \
             ORDER BY f.name, f.path",
            (root_id, make_id, model_id, ai_generated),
        )?;
        let prefix = prefix.trim_matches('/');
        let mut results = Vec::new();
        for row in rows {
            let row = row?;
            let root_path: String = row.get(0)?;
            let relative_path: String = row.get(1)?;
            if !matches_relative_prefix(&relative_path, prefix) {
                continue;
            }
            results.push(IndexFileRow {
                path: join_root_path(&root_path, &relative_path),
                name: row.get::<String>(2)?,
                kind: row.get::<i64>(3)? as u8,
                size: row.get::<i64>(4)? as u64,
                modified_ns: row.get_value(5).and_then(Value::as_int64),
                make: row_opt_string(row.get_value(6)),
                model: row_opt_string(row.get_value(7)),
                taken_at_unix_secs: timestamp_to_unix(row.get_value(8)),
                taken_utc_offset_minutes: row
                    .get_value(9)
                    .and_then(Value::as_int64)
                    .map(|value| value as i32),
                ai_generated: row
                    .get_value(10)
                    .and_then(Value::as_boolean)
                    .unwrap_or(false),
                status: row.get::<i64>(11)? as u8,
            });
        }
        Ok(results)
    }

    /// Resolves a make name to its dictionary id without inserting anything.
    fn find_make_id(&self, make: &str) -> Result<Option<i64>, DatabaseError> {
        let mut rows = self.inner.query(
            "SELECT id FROM index_makes WHERE match_key = $1 LIMIT 1",
            (normalize_key(make),),
        )?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let row = row?;
        Ok(row.get_value(0).and_then(Value::as_int64))
    }

    /// Resolves a model name to its dictionary id without inserting anything.
    fn find_model_id(&self, model: &str) -> Result<Option<i64>, DatabaseError> {
        let mut rows = self.inner.query(
            "SELECT id FROM index_models WHERE match_key = $1 LIMIT 1",
            (normalize_key(model),),
        )?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let row = row?;
        Ok(row.get_value(0).and_then(Value::as_int64))
    }

    /// Upserts a make into the dictionary and returns its id.
    fn resolve_make_id(&self, make: Option<&str>) -> Result<Option<i64>, DatabaseError> {
        let Some(make) = make.filter(|text| !text.is_empty()) else {
            return Ok(None);
        };
        let key = normalize_key(make);
        let id: i64 = self.inner.query_one(
            "INSERT INTO index_makes (name, match_key) VALUES ($1, $2) \
             ON CONFLICT (match_key) DO UPDATE SET name = EXCLUDED.name \
             RETURNING id",
            (make, key),
        )?;
        Ok(Some(id))
    }

    /// Upserts a model into the dictionary and returns its id.
    fn resolve_model_id(
        &self,
        make_id: Option<i64>,
        model: Option<&str>,
    ) -> Result<Option<i64>, DatabaseError> {
        let Some(model) = model.filter(|text| !text.is_empty()) else {
            return Ok(None);
        };
        let make_id = make_id.unwrap_or(0);
        let key = normalize_key(model);
        let id: i64 = self.inner.query_one(
            "INSERT INTO index_models (make_id, name, match_key) VALUES ($1, $2, $3) \
             ON CONFLICT (make_id, match_key) DO UPDATE SET name = EXCLUDED.name \
             RETURNING id",
            (make_id, model, key),
        )?;
        Ok(Some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().unwrap()
    }

    fn full(root: &str, relative: &str) -> String {
        let mut path = PathBuf::from(root);
        for component in relative.split('/') {
            path.push(component);
        }
        path.to_string_lossy().into_owned()
    }

    fn indexed_file(relative_path: &str) -> IndexedFile {
        IndexedFile {
            path: relative_path.to_string(),
            name: relative_path
                .rsplit('/')
                .next()
                .unwrap_or(relative_path)
                .to_string(),
            kind: INDEX_KIND_IMAGE,
            size: 1234,
            modified_ns: Some(1_704_067_200_000_000_000),
            make: Some("Canon".to_string()),
            model: Some("EOS R5".to_string()),
            taken_at: Some("2024-05-07 08:09:10".to_string()),
            taken_utc_offset_minutes: Some(180),
            ai_generated: false,
            status: INDEX_STATUS_INDEXED,
            error: None,
        }
    }

    #[test]
    fn root_lifecycle_and_upsert() {
        let db = db();
        let root_id = db.ensure_index_root("/photos").unwrap();
        assert!(root_id > 0);
        assert_eq!(db.add_index_root("/photos").unwrap(), root_id);

        let mut file = indexed_file("sub/a.jpg");
        db.upsert_indexed_file(root_id, &file).unwrap();

        // Same relative path upsert replaces the record.
        file.status = INDEX_STATUS_NO_METADATA;
        db.upsert_indexed_file(root_id, &file).unwrap();

        let results = db
            .search_index(root_id, "", Some("canon"), None, None)
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].path, full("/photos", "sub/a.jpg"));
        assert_eq!(results[0].name, "a.jpg");
        assert_eq!(results[0].status, INDEX_STATUS_NO_METADATA);
        assert_eq!(results[0].make.as_deref(), Some("Canon"));
        assert_eq!(results[0].model.as_deref(), Some("EOS R5"));
        assert_eq!(results[0].taken_at_unix_secs, Some(1_715_069_350));
        assert_eq!(results[0].taken_utc_offset_minutes, Some(180));
        assert_eq!(results[0].modified_ns, Some(1_704_067_200_000_000_000));
    }

    #[test]
    fn delete_and_search_are_scoped_to_root_and_prefix() {
        let db = db();
        let root_id = db.ensure_index_root("/photos").unwrap();
        for path in ["a/x.jpg", "a/z.jpg", "ab/y.jpg", "b.jpg"] {
            db.upsert_indexed_file(root_id, &indexed_file(path))
                .unwrap();
        }
        db.delete_indexed_file(root_id, "b.jpg").unwrap();

        let all = db
            .search_index(root_id, "", Some("canon"), None, None)
            .unwrap();
        assert_eq!(all.len(), 3);

        let scoped = db
            .search_index(root_id, "a", Some("canon"), None, None)
            .unwrap();
        let paths: Vec<&str> = scoped.iter().map(|row| row.path.as_str()).collect();
        assert_eq!(
            paths,
            [full("/photos", "a/x.jpg"), full("/photos", "a/z.jpg")]
        );

        let other_root = db.ensure_index_root("/other").unwrap();
        db.upsert_indexed_file(other_root, &indexed_file("b.jpg"))
            .unwrap();
        db.delete_indexed_file(root_id, "a/x.jpg").unwrap();
        let other = db
            .search_index(other_root, "", Some("canon"), None, None)
            .unwrap();
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].path, full("/other", "b.jpg"));
    }

    #[test]
    fn search_filters_and_empty_criteria() {
        let db = db();
        let root_id = db.ensure_index_root("/photos").unwrap();
        let canon = indexed_file("canon.jpg");
        let nikon = IndexedFile {
            make: Some("Nikon".to_string()),
            model: Some("Z9".to_string()),
            ai_generated: true,
            status: INDEX_STATUS_INDEXED,
            ..indexed_file("nikon.jpg")
        };
        let nomake = IndexedFile {
            make: None,
            model: None,
            ..indexed_file("none.jpg")
        };
        db.upsert_indexed_file(root_id, &canon).unwrap();
        db.upsert_indexed_file(root_id, &nikon).unwrap();
        db.upsert_indexed_file(root_id, &nomake).unwrap();

        assert!(
            db.search_index(root_id, "", None, None, None)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.search_index(root_id, "", Some("Nikon"), None, None)
                .unwrap()
                .len()
                == 1
        );
        assert!(
            db.search_index(root_id, "", Some("can"), None, None)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.search_index(root_id, "", Some(""), None, None)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.search_index(root_id, "", None, Some("unknown"), None)
                .unwrap()
                .is_empty()
        );

        let by_make = db
            .search_index(root_id, "", Some("canon"), None, None)
            .unwrap();
        assert_eq!(by_make.len(), 1);
        assert_eq!(by_make[0].name, "canon.jpg");

        let by_model = db
            .search_index(root_id, "", None, Some("z9"), None)
            .unwrap();
        assert_eq!(by_model.len(), 1);
        assert_eq!(by_model[0].name, "nikon.jpg");

        let by_ai = db
            .search_index(root_id, "", None, None, Some(true))
            .unwrap();
        assert_eq!(by_ai.len(), 1);
        assert_eq!(by_ai[0].name, "nikon.jpg");
    }

    #[test]
    fn add_root_imports_nested_roots_and_covering_lookup() {
        let db = db();
        let nested_id = db.ensure_index_root("/photos/trip").unwrap();
        db.upsert_indexed_file(nested_id, &indexed_file("day/a.jpg"))
            .unwrap();

        let parent_id = db.add_index_root("/photos").unwrap();
        assert_ne!(parent_id, nested_id);
        let rows = db
            .search_index(parent_id, "", Some("canon"), None, None)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, full("/photos", "trip/day/a.jpg"));

        let exact = db.covering_index_root("/photos").unwrap().unwrap();
        assert_eq!(exact.root_id, parent_id);
        assert_eq!(exact.relative_prefix, "");

        let sub = db.covering_index_root("/photos/trip").unwrap().unwrap();
        assert_eq!(sub.root_id, parent_id);
        assert_eq!(sub.relative_prefix, "trip");

        let deep = db.covering_index_root("/photos/trip/day").unwrap().unwrap();
        assert_eq!(deep.relative_prefix, "trip/day");

        assert!(db.covering_index_root("/photos2").unwrap().is_none());

        // Re-registering the same root keeps files intact.
        assert_eq!(db.add_index_root("/photos").unwrap(), parent_id);
        let rows = db
            .search_index(parent_id, "trip", Some("canon"), None, None)
            .unwrap();
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn indexed_file_meta_lists_incremental_fields() {
        let db = db();
        let root_id = db.ensure_index_root("/photos").unwrap();
        db.upsert_indexed_file(root_id, &indexed_file("a.jpg"))
            .unwrap();
        let meta = db.indexed_file_meta(root_id).unwrap();
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].path, "a.jpg");
        assert_eq!(meta[0].size, 1234);
        assert_eq!(meta[0].modified_ns, Some(1_704_067_200_000_000_000));
    }

    #[test]
    fn normalize_key_collapses_whitespace_and_cases() {
        assert_eq!(normalize_key("  Canon   EOS   R5  "), "canon eos r5");
        assert_eq!(normalize_key("Canon"), "canon");
        assert_eq!(normalize_key(""), "");
    }
}
