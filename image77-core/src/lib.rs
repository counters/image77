//! Core domain types and logic shared by Image77 frontends and storage.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod browser;
pub mod directory;
pub mod exif;
pub mod session;
pub mod settings;
pub mod tree;
pub mod viewer;

pub use browser::Browser;
pub use session::{ExifRequest, LoadRequest, Selection, Session, TreeSelection, ViewerOpened};
pub use viewer::{ExifState, Viewer};
