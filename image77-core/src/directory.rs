//! Single-level directory reading, image classification, and metadata formatting.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Kind of a file shown in the image browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// An image format that can be decoded for a thumbnail.
    Image,
    /// A camera RAW file shown as a placeholder until a decoder is added.
    Raw,
}

/// An image file found directly inside a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFile {
    /// File name without its parent directory.
    pub name: String,
    /// Full path to the file.
    pub path: PathBuf,
    /// Whether the file is decoded or shown as a RAW placeholder.
    pub kind: FileKind,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time, when the filesystem reports one.
    pub modified: Option<SystemTime>,
}

/// One level of a folder: subdirectories and image files sorted by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderContents {
    /// Subdirectory paths sorted by file name.
    pub directories: Vec<PathBuf>,
    /// Image and RAW files sorted by file name.
    pub files: Vec<ImageFile>,
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "exr", "gif", "heic", "heif", "ico", "jpeg", "jpg", "jxl", "png", "svg", "svgz",
    "tif", "tiff", "webp",
];

const RAW_EXTENSIONS: &[&str] = &[
    "3fr", "ari", "arw", "bay", "cr2", "cr3", "crw", "dcs", "dcr", "dng", "drf", "eip", "erf",
    "fff", "gpr", "iiq", "k25", "kdc", "mdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "pef",
    "ptx", "pxn", "r3d", "raf", "raw", "rw2", "rwl", "rwz", "sr2", "srf", "srw", "x3f",
];

/// Classifies a file by its extension, ignoring ASCII case.
///
/// Returns `None` for files that are neither supported images nor RAW files.
pub fn classify_path(path: &Path) -> Option<FileKind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if RAW_EXTENSIONS.contains(&extension.as_str()) {
        Some(FileKind::Raw)
    } else if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        Some(FileKind::Image)
    } else {
        None
    }
}

/// Returns the extension label used by RAW placeholders, or an empty string.
pub fn extension_label(path: &Path) -> String {
    path.extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_uppercase)
        .unwrap_or_default()
}

/// Reads one level of `path` without descending into subdirectories or following symlinks.
///
/// Directories and files are sorted by name so the listing does not depend on
/// the order the filesystem reports entries in.
pub fn read_folder(path: &Path) -> Result<FolderContents, String> {
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("Cannot read folder: {error}"))?;
    let mut contents = FolderContents::default();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let entry_path = entry.path();
        if file_type.is_dir() {
            contents.directories.push(entry_path);
        } else if file_type.is_file()
            && let Some(kind) = classify_path(&entry_path)
        {
            let metadata = entry.metadata().ok();
            let name = entry.file_name().to_string_lossy().into_owned();
            contents.files.push(ImageFile {
                name,
                path: entry_path,
                kind,
                size: metadata.as_ref().map_or(0, std::fs::Metadata::len),
                modified: metadata.and_then(|metadata| metadata.modified().ok()),
            });
        }
    }
    contents
        .directories
        .sort_unstable_by(|left, right| left.file_name().cmp(&right.file_name()));
    contents
        .files
        .sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(contents)
}

/// Formats a byte count as a short human-readable size.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats a modification time as UTC `YYYY-MM-DD HH:MM UTC`.
pub fn format_modified(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return "Unknown".into();
    };
    let (seconds, _) = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs() as i64, duration.subsec_nanos()),
        Err(error) => {
            let duration: Duration = error.duration();
            (-(duration.as_secs() as i64), 0)
        }
    };
    let days = seconds.div_euclid(86_400);
    let time_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = time_of_day / 3600;
    let minute = (time_of_day % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// Converts days since 1970-01-01 to a proleptic Gregorian calendar date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_images_and_raw_case_insensitively() {
        assert_eq!(classify_path(Path::new("photo.JPG")), Some(FileKind::Image));
        assert_eq!(classify_path(Path::new("scan.png")), Some(FileKind::Image));
        assert_eq!(
            classify_path(Path::new("IMG_0001.CR2")),
            Some(FileKind::Raw)
        );
        assert_eq!(classify_path(Path::new("shot.NeF")), Some(FileKind::Raw));
        assert_eq!(classify_path(Path::new("notes.txt")), None);
        assert_eq!(classify_path(Path::new("noextension")), None);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn formats_utc_dates() {
        assert_eq!(format_modified(None), "Unknown");
        assert_eq!(
            format_modified(Some(UNIX_EPOCH + Duration::from_secs(0))),
            "1970-01-01 00:00 UTC"
        );
        assert_eq!(
            format_modified(Some(UNIX_EPOCH + Duration::from_secs(1_704_067_200))),
            "2024-01-01 00:00 UTC"
        );
    }

    #[test]
    fn reads_one_level_sorted_by_name() {
        let root =
            std::env::temp_dir().join(format!("image77-directory-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Entries are created out of alphabetical order so the assertions
        // below can only pass when the listing is sorted by name.
        std::fs::create_dir_all(root.join("zeta")).unwrap();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("b.CR3"), [0u8; 2]).unwrap();
        std::fs::write(root.join("a.png"), [0u8; 4]).unwrap();
        std::fs::write(root.join("ignore.txt"), b"text").unwrap();

        let contents = read_folder(&root).unwrap();
        assert_eq!(
            contents.directories,
            vec![root.join("nested"), root.join("zeta")]
        );
        let names: Vec<&str> = contents.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["a.png", "b.CR3"]);
        let raw = contents.files.iter().find(|f| f.name == "b.CR3").unwrap();
        assert_eq!(raw.kind, FileKind::Raw);
        assert_eq!(raw.size, 2);
        assert!(raw.modified.is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_folder_reports_an_error() {
        let missing = std::env::temp_dir().join("image77-missing-folder-does-not-exist");
        assert!(read_folder(&missing).is_err());
    }
}
