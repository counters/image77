//! Embedded storage for Image77.
//!
//! This crate is raw persistence on top of Stoolap and has no dependency on `image77-core`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod database;

pub use database::{
    CoveringRoot, Database, DatabaseError, INDEX_KIND_IMAGE, INDEX_KIND_RAW, INDEX_STATUS_ERROR,
    INDEX_STATUS_INDEXED, INDEX_STATUS_NO_METADATA, IndexFileRow, IndexedFile, IndexedFileMeta,
};
