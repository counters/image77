//! EXIF metadata search queries and the conversion of storage rows to browser files.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use image77_storage::{Database, INDEX_KIND_RAW};

use crate::directory::{FileKind, ImageFile};

/// Search form values as edited by a frontend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchForm {
    /// Camera make filter text.
    pub make: String,
    /// Camera model filter text.
    pub model: String,
    /// Whether the AI-generated filter is selected.
    pub ai_generated: bool,
}

/// A normalized search query over indexed metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Camera make, when constrained.
    pub make: Option<String>,
    /// Camera model, when constrained.
    pub model: Option<String>,
    /// `Some(true)` restricts results to AI-generated files.
    pub ai_generated: Option<bool>,
}

impl SearchForm {
    /// Converts the form into a normalized query, trimming blank filters away.
    pub fn query(&self) -> SearchQuery {
        let normalize = |value: &str| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };
        SearchQuery {
            make: normalize(&self.make),
            model: normalize(&self.model),
            ai_generated: self.ai_generated.then_some(true),
        }
    }
}

/// Files matching a metadata search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResults {
    /// Matching files in display order.
    pub files: Vec<ImageFile>,
}

/// Runs `query` against the index for `root`.
pub fn execute(
    database: &Database,
    root: &std::path::Path,
    query: &SearchQuery,
) -> Result<SearchResults, String> {
    let root_text = root.to_string_lossy();
    let rows = database
        .search_index(
            &root_text,
            query.make.as_deref(),
            query.model.as_deref(),
            query.ai_generated,
        )
        .map_err(|error| error.to_string())?;
    let files = rows
        .into_iter()
        .map(|row| ImageFile {
            name: row.name,
            path: PathBuf::from(row.path),
            kind: if row.kind == INDEX_KIND_RAW {
                FileKind::Raw
            } else {
                FileKind::Image
            },
            size: row.size,
            modified: row.modified_unix_secs.and_then(system_time_from_unix),
        })
        .collect();
    Ok(SearchResults { files })
}

/// Converts Unix seconds into a `SystemTime`, ignoring out-of-range values.
pub(crate) fn system_time_from_unix(seconds: i64) -> Option<SystemTime> {
    if seconds >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
    }
}

/// Formats Unix seconds as a UTC `YYYY-MM-DD HH:MM:SS` timestamp.
pub(crate) fn format_unix_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let time_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = time_of_day / 3600;
    let minute = (time_of_day % 3600) / 60;
    let second = time_of_day % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Formats a `SystemTime` as a UTC `YYYY-MM-DD HH:MM:SS` timestamp.
pub(crate) fn format_system_time_utc(time: SystemTime) -> Option<String> {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_secs()).ok()?,
        Err(error) => {
            let duration = error.duration();
            let magnitude = i64::try_from(duration.as_secs()).ok()?;
            if duration.subsec_nanos() > 0 {
                -magnitude - 1
            } else {
                -magnitude
            }
        }
    };
    Some(format_unix_utc(seconds))
}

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
    use image77_storage::{INDEX_STATUS_INDEXED, IndexedFile};

    #[test]
    fn form_query_trims_and_maps_ai_filter() {
        let form = SearchForm {
            make: "  Canon  ".into(),
            model: "   ".into(),
            ai_generated: true,
        };
        assert_eq!(
            form.query(),
            SearchQuery {
                make: Some("Canon".into()),
                model: None,
                ai_generated: Some(true),
            }
        );
        assert_eq!(
            SearchForm::default().query(),
            SearchQuery {
                make: None,
                model: None,
                ai_generated: None,
            }
        );
    }

    #[test]
    fn search_executes_against_storage_index() {
        let database = Database::open_in_memory().unwrap();
        let root = std::path::Path::new("/photos");
        let root_id = database.start_root_index("/photos").unwrap();
        database
            .upsert_indexed_file(
                root_id,
                &IndexedFile {
                    path: "/photos/a.jpg".into(),
                    name: "a.jpg".into(),
                    kind: 0,
                    size: 42,
                    modified_at: Some("2024-05-07 08:09:10".into()),
                    make: Some("Canon".into()),
                    model: Some("EOS R5".into()),
                    taken_at: Some("2024-05-07 08:09:10".into()),
                    taken_utc_offset_minutes: Some(180),
                    ai_generated: false,
                    status: INDEX_STATUS_INDEXED,
                    error: None,
                },
            )
            .unwrap();
        let results = execute(
            &database,
            root,
            &SearchQuery {
                make: Some("canon".into()),
                ..SearchQuery::default()
            },
        )
        .unwrap();
        assert_eq!(results.files.len(), 1);
        assert_eq!(results.files[0].name, "a.jpg");
        assert_eq!(results.files[0].size, 42);
        assert!(results.files[0].modified.is_some());
    }

    #[test]
    fn formats_utc_timestamps() {
        assert_eq!(format_unix_utc(0), "1970-01-01 00:00:00");
        assert_eq!(format_unix_utc(1_715_069_350), "2024-05-07 08:09:10");
    }
}
