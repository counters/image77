//! Fullscreen viewer state and metadata load states.

use std::path::Path;
use std::rc::Rc;

use crate::directory::ImageFile;
use crate::exif::ExifData;

/// Background loading state of EXIF metadata for the fullscreen viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExifState {
    /// Metadata is being read in the background.
    Loading,
    /// Metadata was read; `None` means the file has no recognized metadata.
    Ready(Option<Box<ExifData<'static>>>),
    /// Reading metadata failed.
    Failed(String),
}

/// State of the fullscreen image viewer.
#[derive(Clone, Debug)]
pub struct Viewer {
    /// Image file shown fullscreen.
    pub file: ImageFile,
    /// Identifier of the background EXIF request.
    pub request_id: u64,
    /// Current EXIF loading state.
    pub exif: ExifState,
    /// Index of the file in the current folder, for O(1) navigation.
    pub file_index: usize,
    /// Shared file name reused by viewer elements without allocating.
    pub name_shared: Rc<str>,
}

impl Viewer {
    /// Returns the path of the image shown in the viewer.
    pub fn path(&self) -> &Path {
        &self.file.path
    }
}
