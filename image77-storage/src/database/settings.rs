//! Raw settings persistence: language, preview cache, and the indexing enable flag.

use std::path::PathBuf;

use stoolap::{Database as StoolapDatabase, Error as StoolapError, Value};

const SAVE_LANGUAGE: &str = "INSERT INTO settings (id, language) VALUES (1, $1) \
    ON CONFLICT (id) DO UPDATE SET language = EXCLUDED.language";
const SELECT_LANGUAGE: &str = "SELECT language FROM settings WHERE id = 1";
const SAVE_CACHE_SETTINGS: &str = "INSERT INTO cache_settings \
    (id, previews, recursive_folders) VALUES (1, $1, $2) ON CONFLICT (id) DO UPDATE SET \
    previews = EXCLUDED.previews, recursive_folders = EXCLUDED.recursive_folders";
const SELECT_CACHE_SETTINGS: &str =
    "SELECT previews, recursive_folders FROM cache_settings WHERE id = 1";
const SAVE_INDEX_ENABLED: &str = "INSERT INTO index_settings (id, enabled) VALUES (1, $1) \
    ON CONFLICT (id) DO UPDATE SET enabled = EXCLUDED.enabled";
const SELECT_INDEX_ENABLED: &str = "SELECT enabled FROM index_settings WHERE id = 1";

/// Errors returned by the settings database.
#[derive(Debug)]
pub enum DatabaseError {
    /// The database path cannot be represented as a UTF-8 Stoolap DSN.
    InvalidPath(PathBuf),
    /// Stoolap reported an error while opening or querying the database.
    Stoolap(StoolapError),
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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

/// Loads the stored language code, defaulting to `"system"`.
pub fn load_language_code(inner: &StoolapDatabase) -> Result<String, DatabaseError> {
    let mut rows = inner.query(SELECT_LANGUAGE, ())?;
    let Some(row) = rows.next() else {
        return Ok("system".to_string());
    };
    let row = row?;
    Ok(row
        .get_value(0)
        .and_then(Value::as_str)
        .unwrap_or("system")
        .to_string())
}

/// Stores the language code.
pub fn save_language_code(inner: &StoolapDatabase, code: &str) -> Result<(), DatabaseError> {
    inner.execute(SAVE_LANGUAGE, (code,))?;
    Ok(())
}

/// Loads whether preview caching is enabled, defaulting to `true`.
pub fn load_cache_previews(inner: &StoolapDatabase) -> Result<bool, DatabaseError> {
    Ok(load_cache_row(inner)?.is_none_or(|(previews, _)| previews))
}

/// Loads whether recursive preview caching is enabled, defaulting to `false`.
pub fn load_cache_recursive(inner: &StoolapDatabase) -> Result<bool, DatabaseError> {
    Ok(load_cache_row(inner)?.is_some_and(|(_, recursive)| recursive))
}

/// Stores both preview cache switches in the dedicated cache settings table.
pub fn save_cache_settings(
    inner: &StoolapDatabase,
    previews: bool,
    recursive: bool,
) -> Result<(), DatabaseError> {
    inner.execute(SAVE_CACHE_SETTINGS, (previews, recursive))?;
    Ok(())
}

/// Loads the indexing enable flag, defaulting to `false`.
pub fn load_index_enabled(inner: &StoolapDatabase) -> Result<bool, DatabaseError> {
    let mut rows = inner.query(SELECT_INDEX_ENABLED, ())?;
    let Some(row) = rows.next() else {
        return Ok(false);
    };
    let row = row?;
    Ok(row
        .get_value(0)
        .and_then(Value::as_boolean)
        .unwrap_or(false))
}

/// Stores the indexing enable flag.
pub fn save_index_enabled(inner: &StoolapDatabase, enabled: bool) -> Result<(), DatabaseError> {
    inner.execute(SAVE_INDEX_ENABLED, (enabled,))?;
    Ok(())
}

fn load_cache_row(inner: &StoolapDatabase) -> Result<Option<(bool, bool)>, DatabaseError> {
    let mut rows = inner.query(SELECT_CACHE_SETTINGS, ())?;
    let Some(row) = rows.next() else {
        return Ok(None);
    };
    let row = row?;
    let previews = row.get_value(0).and_then(Value::as_boolean).unwrap_or(true);
    let recursive = row
        .get_value(1)
        .and_then(Value::as_boolean)
        .unwrap_or(false);
    Ok(Some((previews, recursive)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_defaults_to_system() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        assert_eq!(load_language_code(&inner).unwrap(), "system");
    }

    #[test]
    fn language_saves_and_round_trips() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        for code in ["en", "ru", "system", "ru"] {
            save_language_code(&inner, code).unwrap();
            assert_eq!(load_language_code(&inner).unwrap(), code);
        }
    }

    #[test]
    fn unknown_language_code_is_returned_as_is() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        save_language_code(&inner, "de").unwrap();
        assert_eq!(load_language_code(&inner).unwrap(), "de");
    }

    #[test]
    fn cache_settings_default_enabled_previews_without_recursion() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        assert!(load_cache_previews(&inner).unwrap());
        assert!(!load_cache_recursive(&inner).unwrap());
    }

    #[test]
    fn cache_settings_saves_and_round_trips() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        save_cache_settings(&inner, false, true).unwrap();
        assert!(!load_cache_previews(&inner).unwrap());
        assert!(load_cache_recursive(&inner).unwrap());
        save_cache_settings(&inner, true, true).unwrap();
        assert!(load_cache_previews(&inner).unwrap());
        assert!(load_cache_recursive(&inner).unwrap());
    }

    #[test]
    fn index_enabled_defaults_false_and_round_trips() {
        let inner = StoolapDatabase::open_in_memory().unwrap();
        crate::database::schema::ensure_schema(&inner).unwrap();
        assert!(!load_index_enabled(&inner).unwrap());
        save_index_enabled(&inner, true).unwrap();
        assert!(load_index_enabled(&inner).unwrap());
        save_index_enabled(&inner, false).unwrap();
        assert!(!load_index_enabled(&inner).unwrap());
    }
}
