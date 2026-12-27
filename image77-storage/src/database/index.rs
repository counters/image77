//! Indexed EXIF metadata storage and search.
//!
//! Stoolap supports `INTEGER`, `FLOAT`, `TEXT`, `TIMESTAMP` and `BOOLEAN` column types, `UNIQUE`
//! constraints, composite primary keys and `ON CONFLICT ... DO UPDATE`, which this module relies
//! on. Dates are stored as native `TIMESTAMP` strings; the optional UTC offset is stored as
//! minutes. There is no `SET`/`ENUM`, so statuses and file kinds are small integers.

use stoolap::{FromRow, ResultRow, Value};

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
    /// Full file path.
    pub path: String,
    /// File name without its parent directory.
    pub name: String,
    /// [`INDEX_KIND_IMAGE`] or [`INDEX_KIND_RAW`].
    pub kind: u8,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time as UTC `YYYY-MM-DD HH:MM:SS`, when the filesystem reports one.
    pub modified_at: Option<String>,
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

/// A row returned by [`Database::search_index`].
#[derive(Clone, Debug)]
pub struct IndexFileRow {
    /// Full file path.
    pub path: String,
    /// File name without its parent directory.
    pub name: String,
    /// Stored file kind ([`INDEX_KIND_IMAGE`] or [`INDEX_KIND_RAW`]).
    pub kind: u8,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time as Unix seconds, when known.
    pub modified_unix_secs: Option<i64>,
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

impl FromRow for IndexFileRow {
    fn from_row(row: &ResultRow) -> stoolap::Result<Self> {
        Ok(Self {
            path: row.get::<String>(0)?,
            name: row.get::<String>(1)?,
            kind: row.get::<i64>(2)? as u8,
            size: row.get::<i64>(3)? as u64,
            modified_unix_secs: timestamp_to_unix(row.get_value(4)),
            make: row_opt_string(row.get_value(5)),
            model: row_opt_string(row.get_value(6)),
            taken_at_unix_secs: timestamp_to_unix(row.get_value(7)),
            taken_utc_offset_minutes: row
                .get_value(8)
                .and_then(Value::as_int64)
                .map(|value| value as i32),
            ai_generated: row
                .get_value(9)
                .and_then(Value::as_boolean)
                .unwrap_or(false),
            status: row.get::<i64>(10)? as u8,
        })
    }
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

use crate::database::Database;

impl Database {
    /// Registers (or re-registers) `root` as an indexing root and clears its previously linked
    /// files, returning the root id.
    pub fn start_root_index(&self, root: &str) -> Result<i64, DatabaseError> {
        let root_id: i64 = self.inner.query_one(
            "INSERT INTO index_roots (path) VALUES ($1) \
             ON CONFLICT (path) DO UPDATE SET path = EXCLUDED.path \
             RETURNING id",
            (root,),
        )?;
        self.inner.execute(
            "DELETE FROM index_root_files WHERE root_id = $1",
            (root_id,),
        )?;
        Ok(root_id)
    }

    /// Upserts one indexed file and links it to `root_id`.
    pub fn upsert_indexed_file(
        &self,
        root_id: i64,
        file: &IndexedFile,
    ) -> Result<(), DatabaseError> {
        let make_id = self.resolve_make_id(file.make.as_deref())?;
        let model_id = self.resolve_model_id(make_id, file.model.as_deref())?;
        let file_id: i64 = self.inner.query_one(
            "INSERT INTO index_files \
                 (path, name, kind, size, modified, make_id, model_id, taken_at, \
                  taken_utc_offset_minutes, ai_generated, status, error) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (path) DO UPDATE SET \
                 name = EXCLUDED.name, \
                 kind = EXCLUDED.kind, \
                 size = EXCLUDED.size, \
                 modified = EXCLUDED.modified, \
                 make_id = EXCLUDED.make_id, \
                 model_id = EXCLUDED.model_id, \
                 taken_at = EXCLUDED.taken_at, \
                 taken_utc_offset_minutes = EXCLUDED.taken_utc_offset_minutes, \
                 ai_generated = EXCLUDED.ai_generated, \
                 status = EXCLUDED.status, \
                 error = EXCLUDED.error \
             RETURNING id",
            (
                &file.path,
                &file.name,
                file.kind as i64,
                file.size as i64,
                file.modified_at.as_deref(),
                make_id,
                model_id,
                file.taken_at.as_deref(),
                file.taken_utc_offset_minutes.map(|value| value as i64),
                file.ai_generated,
                file.status as i64,
                file.error.as_deref(),
            ),
        )?;
        self.inner.execute(
            "INSERT INTO index_root_files (root_id, file_id) VALUES ($1, $2) \
             ON CONFLICT (root_id, file_id) DO NOTHING",
            (root_id, file_id),
        )?;
        Ok(())
    }

    /// Removes indexed files no longer linked to `root` after a re-index finishes.
    pub fn finish_root_index(&self, root_id: i64) -> Result<(), DatabaseError> {
        self.inner.execute(
            "DELETE FROM index_files \
             WHERE NOT EXISTS ( \
                 SELECT 1 FROM index_root_files rf \
                 WHERE rf.file_id = index_files.id AND rf.root_id = $1)",
            (root_id,),
        )?;
        Ok(())
    }

    /// Searches indexed files belonging to `root` by base parameters.
    ///
    /// A `None` parameter means unconstrained. `make`/`model` are matched against normalized
    /// dictionary keys, so `Canon EOS R5` matches `canon eos r5`.
    pub fn search_index(
        &self,
        root: &str,
        make: Option<&str>,
        model: Option<&str>,
        ai_generated: Option<bool>,
    ) -> Result<Vec<IndexFileRow>, DatabaseError> {
        let make_id = make.map(|text| self.find_make_id(text)).transpose()?;
        let model_id = model.map(|text| self.find_model_id(text)).transpose()?;

        let rows = self.inner.query(
            "SELECT f.path, f.name, f.kind, f.size, f.modified, m.name, mo.name, \
                 f.taken_at, f.taken_utc_offset_minutes, f.ai_generated, f.status \
             FROM index_files f \
             JOIN index_root_files rf ON rf.file_id = f.id \
             JOIN index_roots r ON r.id = rf.root_id \
             LEFT JOIN index_makes m ON m.id = f.make_id \
             LEFT JOIN index_models mo ON mo.id = f.model_id \
             WHERE r.path = $1 \
               AND ($2 IS NULL OR f.make_id = $2) \
               AND ($3 IS NULL OR f.model_id = $3) \
               AND ($4 IS NULL OR f.ai_generated = $4) \
             ORDER BY f.name, f.path",
            (root, make_id, model_id, ai_generated),
        )?;
        let mut results = Vec::new();
        for row in rows {
            let row = row?;
            results.push(IndexFileRow::from_row(&row)?);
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

    fn indexed_file(path: &str) -> IndexedFile {
        IndexedFile {
            path: path.to_string(),
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            kind: INDEX_KIND_IMAGE,
            size: 1234,
            modified_at: Some("2024-01-01 00:00:00".to_string()),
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
        let root_id = db.start_root_index("/photos").unwrap();
        assert!(root_id > 0);
        // Re-registering the same root keeps the same id.
        assert_eq!(db.start_root_index("/photos").unwrap(), root_id);

        let mut file = indexed_file("/photos/a.jpg");
        db.upsert_indexed_file(root_id, &file).unwrap();

        // Same path upsert replaces the record.
        file.status = INDEX_STATUS_NO_METADATA;
        db.upsert_indexed_file(root_id, &file).unwrap();

        let results = db.search_index("/photos", None, None, None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, INDEX_STATUS_NO_METADATA);
        assert_eq!(results[0].make.as_deref(), Some("Canon"));
        assert_eq!(results[0].model.as_deref(), Some("EOS R5"));
        assert_eq!(results[0].taken_at_unix_secs, Some(1_715_069_350));
        assert_eq!(results[0].taken_utc_offset_minutes, Some(180));
    }

    #[test]
    fn reindex_replaces_root_files() {
        let db = db();
        let root_id = db.start_root_index("/photos").unwrap();
        db.upsert_indexed_file(root_id, &indexed_file("/photos/a.jpg"))
            .unwrap();
        db.upsert_indexed_file(root_id, &indexed_file("/photos/b.jpg"))
            .unwrap();

        let same_root = db.start_root_index("/photos").unwrap();
        assert_eq!(same_root, root_id);
        db.upsert_indexed_file(root_id, &indexed_file("/photos/a.jpg"))
            .unwrap();
        db.finish_root_index(root_id).unwrap();

        let results = db.search_index("/photos", None, None, None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "a.jpg");
    }

    #[test]
    fn search_filters_by_make_model_and_ai() {
        let db = db();
        let root_id = db.start_root_index("/photos").unwrap();
        let canon = indexed_file("/photos/canon.jpg");
        let nikon = IndexedFile {
            make: Some("Nikon".to_string()),
            model: Some("Z9".to_string()),
            ai_generated: true,
            status: INDEX_STATUS_INDEXED,
            ..indexed_file("/photos/nikon.jpg")
        };
        let nomake = IndexedFile {
            make: None,
            model: None,
            ..indexed_file("/photos/none.jpg")
        };
        db.upsert_indexed_file(root_id, &canon).unwrap();
        db.upsert_indexed_file(root_id, &nikon).unwrap();
        db.upsert_indexed_file(root_id, &nomake).unwrap();

        let by_make = db
            .search_index("/photos", Some("canon"), None, None)
            .unwrap();
        assert_eq!(by_make.len(), 1);
        assert_eq!(by_make[0].name, "canon.jpg");

        let by_model = db.search_index("/photos", None, Some("z9"), None).unwrap();
        assert_eq!(by_model.len(), 1);
        assert_eq!(by_model[0].name, "nikon.jpg");

        let by_ai = db.search_index("/photos", None, None, Some(true)).unwrap();
        assert_eq!(by_ai.len(), 1);
        assert_eq!(by_ai[0].name, "nikon.jpg");

        let empty_make = db.search_index("/photos", Some(""), None, None).unwrap();
        assert_eq!(empty_make.len(), 3);

        let all = db.search_index("/photos", None, None, None).unwrap();
        assert_eq!(all.len(), 3);

        let other_root = db.start_root_index("/other").unwrap();
        db.upsert_indexed_file(other_root, &indexed_file("/other/x.jpg"))
            .unwrap();
        let scoped = db.search_index("/photos", None, None, None).unwrap();
        assert_eq!(scoped.len(), 3);
    }

    #[test]
    fn normalize_key_collapses_whitespace_and_cases() {
        assert_eq!(normalize_key("  Canon   EOS   R5  "), "canon eos r5");
        assert_eq!(normalize_key("Canon"), "canon");
        assert_eq!(normalize_key(""), "");
    }
}
