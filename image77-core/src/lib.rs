//! Core domain types and logic shared by Image77 frontends and storage.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod browser;
pub mod directory;
pub mod exif;
pub mod index;
pub mod search;
pub mod session;
pub mod settings;
pub mod tree;
pub mod viewer;

pub use browser::{Browser, DisplayKey, SearchView, SidebarTab};
pub use index::{IndexPhase, IndexService, IndexStatus, Wake};
pub use search::{SearchForm, SearchQuery, SearchResults};
pub use session::{ExifRequest, LoadRequest, Selection, Session, TreeSelection, ViewerOpened};
pub use viewer::{ExifState, Viewer};
