//! Embedded storage for Image77.
//!
//! This crate depends only on `image77-core` and Stoolap, keeping persistence out of the GUI and
//! future headless frontends.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod database;

pub use database::{Database, DatabaseError};
