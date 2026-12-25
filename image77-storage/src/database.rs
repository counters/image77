//! Embedded Stoolap database storing application settings.

use std::fmt;
use std::path::{Path, PathBuf};

use image77_core::settings::LanguagePreference;
use stoolap::{Database as StoolapDatabase, Error as StoolapError, Value};

const CREATE_SETTINGS: &str =
    "CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY, language TEXT NOT NULL)";
const SELECT_LANGUAGE: &str = "SELECT language FROM settings WHERE id = 1";
const SAVE_LANGUAGE: &str = "INSERT INTO settings (id, language) VALUES (1, $1) \
    ON CONFLICT (id) DO UPDATE SET language = EXCLUDED.language";

/// Errors returned by the settings database.
#[derive(Debug)]
pub enum DatabaseError {
    /// The database path cannot be represented as a UTF-8 Stoolap DSN.
    InvalidPath(PathBuf),
    /// Stoolap reported an error while opening or querying the database.
    Stoolap(StoolapError),
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => {
                write!(f, "database path is not valid UTF-8: {}", path.display())
            }
            Self::Stoolap(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DatabaseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stoolap(error) => Some(error),
            Self::InvalidPath(_) => None,
        }
    }
}

impl From<StoolapError> for DatabaseError {
    fn from(error: StoolapError) -> Self {
        Self::Stoolap(error)
    }
}

/// Handle to the embedded settings database.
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
        inner.execute(CREATE_SETTINGS, ())?;
        Ok(Self { inner })
    }

    /// Loads the stored language preference, defaulting to [`LanguagePreference::System`].
    pub fn load_language(&self) -> Result<LanguagePreference, DatabaseError> {
        let mut rows = self.inner.query(SELECT_LANGUAGE, ())?;
        let Some(row) = rows.next() else {
            return Ok(LanguagePreference::System);
        };
        let row = row?;
        let language = row
            .get_value(0)
            .and_then(Value::as_str)
            .and_then(LanguagePreference::parse)
            .unwrap_or_default();
        Ok(language)
    }

    /// Stores the language preference.
    pub fn save_language(&self, language: LanguagePreference) -> Result<(), DatabaseError> {
        self.inner.execute(SAVE_LANGUAGE, (language.as_str(),))?;
        Ok(())
    }

    /// Closes the database and releases its file lock.
    pub fn close(&self) -> Result<(), DatabaseError> {
        self.inner.close()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(test: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "image77-storage-{test}-{}-{id}",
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
        assert_eq!(db.load_language().unwrap(), LanguagePreference::System);
    }

    #[test]
    fn saves_and_upserts_language_preferences() {
        let db = Database::open_in_memory().unwrap();
        for preference in [
            LanguagePreference::English,
            LanguagePreference::Russian,
            LanguagePreference::System,
            LanguagePreference::Russian,
        ] {
            db.save_language(preference).unwrap();
            assert_eq!(db.load_language().unwrap(), preference);
        }
    }

    #[test]
    fn persists_preference_across_reopen() {
        let dir = TempDir::new("reopen");
        let path = dir.path.join("database");

        let db = Database::open(&path).unwrap();
        db.save_language(LanguagePreference::Russian).unwrap();
        db.close().unwrap();
        drop(db);

        let reopened = Database::open(&path).unwrap();
        assert_eq!(
            reopened.load_language().unwrap(),
            LanguagePreference::Russian
        );
    }

    #[test]
    fn unknown_stored_code_falls_back_to_system() {
        let db = Database::open_in_memory().unwrap();
        db.inner
            .execute(
                "INSERT INTO settings (id, language) VALUES (1, $1)",
                ("de",),
            )
            .unwrap();
        assert_eq!(db.load_language().unwrap(), LanguagePreference::System);
    }

    #[test]
    fn opening_a_file_path_reports_an_error() {
        let dir = TempDir::new("file-path");
        let path = dir.path.join("not-a-directory");
        std::fs::write(&path, b"occupied").unwrap();

        assert!(Database::open(&path).is_err());
    }
}
