//! SQL schema statements for the embedded Image77 storage.
//!
//! Stoolap supports `INTEGER`, `FLOAT`, `TEXT`, `TIMESTAMP` and `BOOLEAN` column types, single
//! and composite primary keys, `UNIQUE` table constraints and `ON CONFLICT ... DO UPDATE`.

/// Application settings (language preference).
pub const CREATE_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS settings (\
    id INTEGER PRIMARY KEY, language TEXT NOT NULL)";

/// Persistent preview cache switches.
pub const CREATE_CACHE_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS cache_settings (\
    id INTEGER PRIMARY KEY, previews BOOLEAN NOT NULL, recursive_folders BOOLEAN NOT NULL)";

/// Indexing enable flag (no settings-dialog toggle; persisted on user consent).
pub const CREATE_INDEX_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS index_settings (\
    id INTEGER PRIMARY KEY, enabled BOOLEAN NOT NULL)";

/// Normalized camera makes dictionary.
pub const CREATE_INDEX_MAKES: &str = "CREATE TABLE IF NOT EXISTS index_makes (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    name TEXT NOT NULL,\
    match_key TEXT NOT NULL,\
    UNIQUE (match_key))";

/// Normalized camera models dictionary, scoped to a make (0 means unknown make).
pub const CREATE_INDEX_MODELS: &str = "CREATE TABLE IF NOT EXISTS index_models (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    make_id INTEGER NOT NULL,\
    name TEXT NOT NULL,\
    match_key TEXT NOT NULL,\
    UNIQUE (make_id, match_key))";

/// Typed indexed file records.
pub const CREATE_INDEX_FILES: &str = "CREATE TABLE IF NOT EXISTS index_files (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    path TEXT NOT NULL UNIQUE,\
    name TEXT NOT NULL,\
    kind INTEGER NOT NULL,\
    size INTEGER NOT NULL,\
    modified TIMESTAMP,\
    make_id INTEGER,\
    model_id INTEGER,\
    taken_at TIMESTAMP,\
    taken_utc_offset_minutes INTEGER,\
    ai_generated BOOLEAN NOT NULL,\
    status INTEGER NOT NULL,\
    error TEXT)";

/// Roots that have been indexed.
pub const CREATE_INDEX_ROOTS: &str = "CREATE TABLE IF NOT EXISTS index_roots (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    path TEXT NOT NULL UNIQUE)";

/// Many-to-many link between an indexing root and its files.
pub const CREATE_INDEX_ROOT_FILES: &str = "CREATE TABLE IF NOT EXISTS index_root_files (\
    root_id INTEGER NOT NULL,\
    file_id INTEGER NOT NULL,\
    PRIMARY KEY (root_id, file_id))";

/// Generic attribute dictionary reserve for future parameters.
pub const CREATE_INDEX_ATTRIBUTES: &str = "CREATE TABLE IF NOT EXISTS index_attributes (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    attr_key TEXT NOT NULL UNIQUE,\
    value_type INTEGER NOT NULL)";

/// Generic attribute values reserve.
pub const CREATE_INDEX_VALUES: &str = "CREATE TABLE IF NOT EXISTS index_values (\
    id INTEGER PRIMARY KEY AUTO_INCREMENT,\
    attribute_id INTEGER NOT NULL,\
    value_text TEXT,\
    value_integer INTEGER,\
    value_float FLOAT,\
    value_timestamp TIMESTAMP,\
    value_boolean BOOLEAN)";

/// Links files to generic attribute values.
pub const CREATE_INDEX_FILE_ATTRIBUTES: &str = "CREATE TABLE IF NOT EXISTS index_file_attributes (\
    file_id INTEGER NOT NULL,\
    attribute_id INTEGER NOT NULL,\
    value_id INTEGER NOT NULL,\
    PRIMARY KEY (file_id, attribute_id))";

/// Indexes for fast base-field search.
pub const CREATE_INDEX_FILES_MAKE_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_files_make ON index_files (make_id)";
/// SQL statement executed during schema initialization.
pub const CREATE_INDEX_FILES_MODEL_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_files_model ON index_files (model_id)";
/// SQL statement executed during schema initialization.
pub const CREATE_INDEX_FILES_TAKEN_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_files_taken ON index_files (taken_at)";
/// SQL statement executed during schema initialization.
pub const CREATE_INDEX_FILES_AI_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_files_ai ON index_files (ai_generated)";
/// SQL statement executed during schema initialization.
pub const CREATE_INDEX_FILES_STATUS_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_files_status ON index_files (status)";
/// SQL statement executed during schema initialization.
pub const CREATE_INDEX_ROOT_FILES_FILE_IDX: &str =
    "CREATE INDEX IF NOT EXISTS idx_index_root_files_file ON index_root_files (file_id)";

/// Executes every `CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS` statement so
/// reopening an existing database is a no-op for already present objects.
pub fn ensure_schema(inner: &stoolap::Database) -> Result<(), stoolap::Error> {
    for statement in [
        CREATE_SETTINGS,
        CREATE_CACHE_SETTINGS,
        CREATE_INDEX_SETTINGS,
        CREATE_INDEX_MAKES,
        CREATE_INDEX_MODELS,
        CREATE_INDEX_FILES,
        CREATE_INDEX_ROOTS,
        CREATE_INDEX_ROOT_FILES,
        CREATE_INDEX_ATTRIBUTES,
        CREATE_INDEX_VALUES,
        CREATE_INDEX_FILE_ATTRIBUTES,
        CREATE_INDEX_FILES_MAKE_IDX,
        CREATE_INDEX_FILES_MODEL_IDX,
        CREATE_INDEX_FILES_TAKEN_IDX,
        CREATE_INDEX_FILES_AI_IDX,
        CREATE_INDEX_FILES_STATUS_IDX,
        CREATE_INDEX_ROOT_FILES_FILE_IDX,
    ] {
        inner.execute(statement, ())?;
    }
    Ok(())
}
