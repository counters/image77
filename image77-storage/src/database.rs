//! Embedded Stoolap database for Image77 persistence.
//!
//! This crate is raw persistence on Stoolap and has no dependency on `image77-core`: it works
//! with raw settings values only (for example the language code), while domain types such as
//! `LanguagePreference` and `Settings` live in `image77-core`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod index;
pub mod schema;
pub mod settings;

pub use index::{
    CoveringRoot, INDEX_KIND_IMAGE, INDEX_KIND_RAW, INDEX_STATUS_ERROR, INDEX_STATUS_INDEXED,
    INDEX_STATUS_NO_METADATA, IndexFileRow, IndexedFile, IndexedFileMeta,
};
pub use settings::DatabaseError;

use std::path::Path;

use stoolap::Database as StoolapDatabase;

use settings::{
    load_cache_previews, load_cache_recursive, load_language_code, save_cache_settings,
    save_language_code,
};

/// Handle to the embedded settings/indexing database.
#[derive(Clone)]
pub struct Database {
    inner: StoolapDatabase,
}

impl Database {
    /// Opens or creates the database directory at `path` and ensures the schema exists.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DatabaseError> {
        let path = path.as_ref();
        let path_str = path
            .to_str()
            .ok_or_else(|| DatabaseError::InvalidPath(path.to_path_buf()))?;
        let dsn = format!("file://{path_str}");
        let inner = StoolapDatabase::open(&dsn)?;
        Self::from_inner(inner)
    }

    /// Opens an isolated in-memory database and ensures the schema exists.
    pub fn open_in_memory() -> Result<Self, DatabaseError> {
        let inner = StoolapDatabase::open_in_memory()?;
        Self::from_inner(inner)
    }

    fn from_inner(inner: StoolapDatabase) -> Result<Self, DatabaseError> {
        schema::ensure_schema(&inner).map_err(DatabaseError::Stoolap)?;
        Ok(Self { inner })
    }

    /// Closes the database and releases its file lock.
    pub fn close(&self) -> Result<(), DatabaseError> {
        self.inner.close()?;
        Ok(())
    }

    /// Loads the stored language code, defaulting to `"system"`.
    pub fn load_language_code(&self) -> Result<String, DatabaseError> {
        load_language_code(&self.inner)
    }

    /// Stores the language code.
    pub fn save_language_code(&self, code: &str) -> Result<(), DatabaseError> {
        save_language_code(&self.inner, code)
    }

    /// Loads whether preview caching is enabled, defaulting to `true`.
    pub fn load_cache_previews(&self) -> Result<bool, DatabaseError> {
        load_cache_previews(&self.inner)
    }

    /// Loads whether recursive preview caching is enabled, defaulting to `false`.
    pub fn load_cache_recursive(&self) -> Result<bool, DatabaseError> {
        load_cache_recursive(&self.inner)
    }

    /// Stores both preview cache switches in the dedicated cache settings table.
    pub fn save_cache_settings(
        &self,
        previews: bool,
        recursive: bool,
    ) -> Result<(), DatabaseError> {
        save_cache_settings(&self.inner, previews, recursive)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(test: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "image77-storage-db-{test}-{}-{id}",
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

    #[test]
    fn defaults_to_system_when_table_is_empty() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.load_language_code().unwrap(), "system");
    }

    #[test]
    fn saves_and_upserts_language_preferences() {
        let db = Database::open_in_memory().unwrap();
        for code in ["en", "ru", "system", "ru"] {
            db.save_language_code(code).unwrap();
            assert_eq!(db.load_language_code().unwrap(), code);
        }
    }

    #[test]
    fn persists_preference_across_reopen() {
        let dir = TempDir::new("reopen");
        let path = dir.path.join("database");

        let db = Database::open(&path).unwrap();
        db.save_language_code("ru").unwrap();
        db.close().unwrap();
        drop(db);

        let reopened = Database::open(&path).unwrap();
        assert_eq!(reopened.load_language_code().unwrap(), "ru");
    }

    #[test]
    fn cache_settings_default_enabled_previews_without_recursion() {
        let db = Database::open_in_memory().unwrap();
        assert!(db.load_cache_previews().unwrap());
        assert!(!db.load_cache_recursive().unwrap());
    }

    #[test]
    fn saves_and_upserts_cache_settings_across_reopen() {
        let dir = TempDir::new("cache-settings");
        let path = dir.path.join("database");

        let db = Database::open(&path).unwrap();
        db.save_cache_settings(false, true).unwrap();
        assert!(!db.load_cache_previews().unwrap());
        assert!(db.load_cache_recursive().unwrap());
        db.save_cache_settings(true, true).unwrap();
        assert!(db.load_cache_previews().unwrap());
        assert!(db.load_cache_recursive().unwrap());
        db.close().unwrap();
        drop(db);

        let reopened = Database::open(&path).unwrap();
        assert!(reopened.load_cache_previews().unwrap());
        assert!(reopened.load_cache_recursive().unwrap());
    }

    #[test]
    fn opening_an_older_database_adds_cache_settings_and_keeps_language() {
        let dir = TempDir::new("old-schema");
        let path = dir.path.join("database");
        let dsn = format!("file://{}", path.to_str().unwrap());
        let raw = StoolapDatabase::open(&dsn).unwrap();
        raw.execute(schema::CREATE_SETTINGS, ()).unwrap();
        raw.execute(
            "INSERT INTO settings (id, language) VALUES (1, $1)",
            ("ru",),
        )
        .unwrap();
        raw.close().unwrap();

        let db = Database::open(&path).unwrap();
        assert_eq!(db.load_language_code().unwrap(), "ru");
        assert!(db.load_cache_previews().unwrap());
        assert!(!db.load_cache_recursive().unwrap());
    }

    #[test]
    fn opening_an_old_index_schema_resets_index_tables_and_keeps_settings() {
        let dir = TempDir::new("old-index-schema");
        let path = dir.path.join("database");
        let dsn = format!("file://{}", path.to_str().unwrap());
        let raw = StoolapDatabase::open(&dsn).unwrap();
        raw.execute(schema::CREATE_SETTINGS, ()).unwrap();
        raw.execute(schema::CREATE_CACHE_SETTINGS, ()).unwrap();
        raw.execute(
            "INSERT INTO settings (id, language) VALUES (1, $1)",
            ("ru",),
        )
        .unwrap();
        raw.execute(
            "INSERT INTO cache_settings (id, previews, recursive_folders) VALUES (1, $1, $2)",
            (false, true),
        )
        .unwrap();
        raw.execute(
            "CREATE TABLE index_settings (id INTEGER PRIMARY KEY, enabled BOOLEAN NOT NULL)",
            (),
        )
        .unwrap();
        raw.execute(
            "CREATE TABLE index_files (\
                id INTEGER PRIMARY KEY AUTO_INCREMENT, path TEXT NOT NULL UNIQUE)",
            (),
        )
        .unwrap();
        raw.execute(
            "CREATE TABLE index_root_files (\
                root_id INTEGER NOT NULL, file_id INTEGER NOT NULL, PRIMARY KEY (root_id, file_id))",
            (),
        )
        .unwrap();
        raw.close().unwrap();

        let db = Database::open(&path).unwrap();
        assert_eq!(db.load_language_code().unwrap(), "ru");
        assert!(!db.load_cache_previews().unwrap());
        assert!(db.load_cache_recursive().unwrap());
        let root_id = db.add_index_root("/photos").unwrap();
        let file = IndexedFile {
            path: "trip/a.jpg".into(),
            name: "a.jpg".into(),
            kind: INDEX_KIND_IMAGE,
            size: 1,
            modified_ns: Some(1),
            make: None,
            model: None,
            taken_at: None,
            taken_utc_offset_minutes: None,
            ai_generated: false,
            status: INDEX_STATUS_NO_METADATA,
            error: None,
        };
        db.upsert_indexed_file(root_id, &file).unwrap();
        assert!(db.inner.query("SELECT * FROM index_settings", ()).is_err());
        assert!(
            db.inner
                .query("SELECT * FROM index_root_files", ())
                .is_err()
        );
    }

    #[test]
    fn unknown_stored_code_is_returned_as_is() {
        let db = Database::open_in_memory().unwrap();
        db.inner
            .execute(
                "INSERT INTO settings (id, language) VALUES (1, $1)",
                ("de",),
            )
            .unwrap();
        assert_eq!(db.load_language_code().unwrap(), "de");
    }

    #[test]
    fn opening_a_file_path_reports_an_error() {
        let dir = TempDir::new("file-path");
        let path = dir.path.join("not-a-directory");
        std::fs::write(&path, b"occupied").unwrap();

        assert!(Database::open(&path).is_err());
    }

    #[test]
    fn database_handle_is_cloneable() {
        let db = Database::open_in_memory().unwrap();
        let clone = db.clone();
        assert_eq!(clone.load_language_code().unwrap(), "system");
        assert_eq!(db.load_language_code().unwrap(), "system");
    }
}
