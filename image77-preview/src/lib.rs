//! Persistent preview cache primitives for Image77.
//!
//! The crate is independent of Rune and the GUI: it contains file and directory identities,
//! BC7/RGBA8 preview codecs, the single-file `.pack` format, and its atomic store.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod codec;
pub mod identity;
pub mod pack;
pub mod store;

pub use codec::{CodecError, decode, encode};
pub use identity::{
    ALIGNMENT, BUCKET_PX, FileStamp, PreviewFormat, directory_key, file_stamp, preview_key,
};
pub use pack::{EntryMeta, NewEntry, Pack, PackIndex, PackIndex as PreviewIndex, crc32};
pub use store::{Store, StoreError};
