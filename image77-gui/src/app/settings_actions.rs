//! Settings dialog actions and persistence.

use image77_core::settings::{LanguagePreference, Settings};

use super::cache;
use super::state::State;

/// Opens the settings screen.
pub(crate) fn open_settings(state: &mut State) {
    state.menu_open = false;
    state.aux_screen = Some(super::state::AuxScreen::Settings);
}

/// Closes the settings screen and returns to the previous screen.
pub(crate) fn close_settings(state: &mut State) {
    state.aux_screen = None;
}

/// Opens the about screen.
pub(crate) fn open_about(state: &mut State) {
    state.menu_open = false;
    state.aux_screen = Some(super::state::AuxScreen::About);
}

/// Closes the about screen and returns to the previous screen.
pub(crate) fn close_about(state: &mut State) {
    state.aux_screen = None;
}

/// Selects a language preference, saving it before updating state.
pub(crate) fn select_language(state: &mut State, preference: LanguagePreference) {
    if state.session.settings.language == preference {
        return;
    }
    let Some(database) = state.database.as_ref() else {
        state.settings_error = Some("Cannot save settings: database is unavailable".into());
        return;
    };
    match Settings::save_language(database, preference) {
        Ok(()) => {
            state.session.settings.language = preference;
            state.settings_error = None;
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot save settings: {error}"));
        }
    }
}

/// Enables or disables persistent preview caching, saving it before updating state.
pub(crate) fn set_cache_previews(state: &mut State, enabled: bool) {
    if state.session.settings.cache_previews == enabled {
        return;
    }
    let next = Settings {
        cache_previews: enabled,
        ..state.session.settings
    };
    let Some(database) = state.database.as_ref() else {
        state.settings_error = Some("Cannot save settings: database is unavailable".into());
        return;
    };
    match database.save_cache_settings(next.cache_previews, next.cache_recursive) {
        Ok(()) => {
            state.session.settings = next;
            state.settings_error = None;
            if enabled {
                state.previews.clear();
                state.preview_source_sizes.clear();
                state.previews_synced = None;
            }
            cache::reconfigure(state);
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot save settings: {error}"));
        }
    }
}

/// Enables or disables recursive cache preparation while preview caching is active.
pub(crate) fn set_cache_recursive(state: &mut State, enabled: bool) {
    if state.session.settings.cache_recursive == enabled {
        return;
    }
    if enabled && !state.session.settings.cache_previews {
        return;
    }
    let next = Settings {
        cache_recursive: enabled,
        ..state.session.settings
    };
    let Some(database) = state.database.as_ref() else {
        state.settings_error = Some("Cannot save settings: database is unavailable".into());
        return;
    };
    match database.save_cache_settings(next.cache_previews, next.cache_recursive) {
        Ok(()) => {
            state.session.settings = next;
            state.settings_error = None;
            cache::reconfigure(state);
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot save settings: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image77_storage::Database;

    #[test]
    fn open_and_close_toggle_the_settings_screen() {
        let mut state = State::default();
        assert_eq!(state.aux_screen, None);
        open_settings(&mut state);
        assert_eq!(
            state.aux_screen,
            Some(super::super::state::AuxScreen::Settings)
        );
        close_settings(&mut state);
        assert_eq!(state.aux_screen, None);
    }

    #[test]
    fn open_and_close_toggle_the_about_screen() {
        let mut state = State::default();
        assert_eq!(state.aux_screen, None);
        open_about(&mut state);
        assert_eq!(
            state.aux_screen,
            Some(super::super::state::AuxScreen::About)
        );
        close_about(&mut state);
        assert_eq!(state.aux_screen, None);
    }

    #[test]
    fn select_language_persists_and_updates_state() {
        let database = Database::open_in_memory().unwrap();
        let mut state = State {
            database: Some(database),
            ..State::default()
        };

        select_language(&mut state, LanguagePreference::Russian);
        assert_eq!(state.session.settings.language, LanguagePreference::Russian);
        assert!(state.settings_error.is_none());
        assert_eq!(
            Settings::load(state.database.as_ref().unwrap())
                .unwrap()
                .language,
            LanguagePreference::Russian
        );

        select_language(&mut state, LanguagePreference::System);
        assert_eq!(state.session.settings.language, LanguagePreference::System);
        assert_eq!(
            Settings::load(state.database.as_ref().unwrap())
                .unwrap()
                .language,
            LanguagePreference::System
        );
    }

    #[test]
    fn selecting_the_current_preference_does_not_write_to_the_database() {
        let database = Database::open_in_memory().unwrap();
        let mut state = State {
            database: Some(database),
            ..State::default()
        };
        state.session.settings = Settings {
            language: LanguagePreference::English,
            ..Settings::default()
        };

        select_language(&mut state, LanguagePreference::English);

        assert_eq!(state.session.settings.language, LanguagePreference::English);
        assert!(state.settings_error.is_none());
        assert_eq!(
            Settings::load(state.database.as_ref().unwrap())
                .unwrap()
                .language,
            LanguagePreference::System
        );
    }

    #[test]
    fn database_error_keeps_the_previous_preference() {
        let mut state = State::default();
        state.session.settings = Settings {
            language: LanguagePreference::Russian,
            ..Settings::default()
        };

        select_language(&mut state, LanguagePreference::English);

        assert_eq!(state.session.settings.language, LanguagePreference::Russian);
        assert!(state.settings_error.is_some());
    }
}
