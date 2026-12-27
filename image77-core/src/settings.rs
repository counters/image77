//! Application settings and language preference resolution.

/// Preferred application language as stored in settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LanguagePreference {
    /// Follow the operating system's preferred languages.
    #[default]
    System,
    /// Use English.
    English,
    /// Use Russian.
    Russian,
}

impl LanguagePreference {
    /// Returns the canonical code stored in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Russian => "ru",
        }
    }

    /// Parses a canonical code, returning `None` for unknown values.
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "system" => Some(Self::System),
            "en" => Some(Self::English),
            "ru" => Some(Self::Russian),
            _ => None,
        }
    }
}

/// Resolved UI language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// English UI.
    English,
    /// Russian UI.
    Russian,
}

/// Resolves the effective language from a preference and BCP 47 system language tags.
///
/// For [`LanguagePreference::System`], the first supported language in `system_languages` wins;
/// unsupported tags are skipped, and English is the fallback.
pub fn resolve(preference: LanguagePreference, system_languages: &[impl AsRef<str>]) -> Language {
    match preference {
        LanguagePreference::English => Language::English,
        LanguagePreference::Russian => Language::Russian,
        LanguagePreference::System => system_languages
            .iter()
            .find_map(|tag| language_from_tag(tag.as_ref()))
            .unwrap_or(Language::English),
    }
}

fn language_from_tag(tag: &str) -> Option<Language> {
    let primary = tag.split(['-', '_']).next()?;
    if primary.eq_ignore_ascii_case("ru") {
        Some(Language::Russian)
    } else if primary.eq_ignore_ascii_case("en") {
        Some(Language::English)
    } else {
        None
    }
}

/// Persisted application settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Preferred UI language.
    pub language: LanguagePreference,
    /// Whether grid and status-bar previews are cached on disk.
    pub cache_previews: bool,
    /// Whether previews are prepared recursively for folders below the open directory.
    pub cache_recursive: bool,
    /// Whether the open folder root is indexed for EXIF search after user consent.
    pub index_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePreference::System,
            cache_previews: true,
            cache_recursive: false,
            index_enabled: false,
        }
    }
}

impl Settings {
    /// Loads persisted settings from storage, converting raw values to domain types.
    pub fn load(
        database: &image77_storage::Database,
    ) -> Result<Self, image77_storage::DatabaseError> {
        let language = LanguagePreference::parse(&database.load_language_code()?)
            .unwrap_or(LanguagePreference::System);
        Ok(Self {
            language,
            cache_previews: database.load_cache_previews()?,
            cache_recursive: database.load_cache_recursive()?,
            index_enabled: database.load_index_enabled()?,
        })
    }

    /// Saves the language preference through the raw storage API.
    pub fn save_language(
        database: &image77_storage::Database,
        preference: LanguagePreference,
    ) -> Result<(), image77_storage::DatabaseError> {
        database.save_language_code(preference.as_str())
    }

    /// Returns whether recursive cache preparation is active.
    ///
    /// Recursive preparation is always subordinate to the master preview cache switch.
    pub const fn recursive_cache_active(self) -> bool {
        self.cache_previews && self.cache_recursive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_defaults_to_system() {
        assert_eq!(LanguagePreference::default(), LanguagePreference::System);
        assert_eq!(Settings::default().language, LanguagePreference::System);
    }

    #[test]
    fn cache_defaults_enable_previews_without_recursion() {
        let settings = Settings::default();
        assert!(settings.cache_previews);
        assert!(!settings.cache_recursive);
        assert!(!settings.recursive_cache_active());

        let recursive = Settings {
            cache_recursive: true,
            ..settings
        };
        assert!(recursive.recursive_cache_active());
        let disabled = Settings {
            cache_previews: false,
            cache_recursive: true,
            ..settings
        };
        assert!(!disabled.recursive_cache_active());
    }

    #[test]
    fn canonical_codes_round_trip() {
        for preference in [
            LanguagePreference::System,
            LanguagePreference::English,
            LanguagePreference::Russian,
        ] {
            assert_eq!(
                LanguagePreference::parse(preference.as_str()),
                Some(preference)
            );
        }
        assert_eq!(LanguagePreference::parse(""), None);
        assert_eq!(LanguagePreference::parse("de"), None);
    }

    #[test]
    fn system_preference_uses_first_supported_language() {
        assert_eq!(
            resolve(LanguagePreference::System, &["ru-RU", "en-US"]),
            Language::Russian
        );
        assert_eq!(
            resolve(LanguagePreference::System, &["de-DE", "en-GB"]),
            Language::English
        );
        assert_eq!(
            resolve(LanguagePreference::System, &["de-DE", "ru-RU"]),
            Language::Russian
        );
        assert_eq!(
            resolve(LanguagePreference::System, &[] as &[&str]),
            Language::English
        );
        assert_eq!(
            resolve(LanguagePreference::System, &["RU-ru"]),
            Language::Russian
        );
    }

    #[test]
    fn explicit_preference_overrides_system_languages() {
        assert_eq!(
            resolve(LanguagePreference::English, &["ru-RU"]),
            Language::English
        );
        assert_eq!(
            resolve(LanguagePreference::Russian, &["en-US"]),
            Language::Russian
        );
    }
}
