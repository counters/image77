//! Settings dialog actions and persistence.

use image77_core::settings::LanguagePreference;

use super::state::State;

/// Opens the settings dialog.
pub(crate) fn open_settings(state: &mut State) {
    state.settings_open = true;
}

/// Closes the settings dialog.
pub(crate) fn close_settings(state: &mut State) {
    state.settings_open = false;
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
    match database.save_language(preference) {
        Ok(()) => {
            state.session.settings.language = preference;
            state.settings_error = None;
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot save settings: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image77_core::settings::Settings;
    use image77_storage::Database;

    #[test]
    fn open_and_close_toggle_the_dialog() {
        let mut state = State::default();
        assert!(!state.settings_open);
        open_settings(&mut state);
        assert!(state.settings_open);
        close_settings(&mut state);
        assert!(!state.settings_open);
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
            state.database.as_ref().unwrap().load_language().unwrap(),
            LanguagePreference::Russian
        );

        select_language(&mut state, LanguagePreference::System);
        assert_eq!(state.session.settings.language, LanguagePreference::System);
        assert_eq!(
            state.database.as_ref().unwrap().load_language().unwrap(),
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
        };

        select_language(&mut state, LanguagePreference::English);

        assert_eq!(state.session.settings.language, LanguagePreference::English);
        assert!(state.settings_error.is_none());
        assert_eq!(
            state.database.as_ref().unwrap().load_language().unwrap(),
            LanguagePreference::System
        );
    }

    #[test]
    fn database_error_keeps_the_previous_preference() {
        let mut state = State::default();
        state.session.settings = Settings {
            language: LanguagePreference::Russian,
        };

        select_language(&mut state, LanguagePreference::English);

        assert_eq!(state.session.settings.language, LanguagePreference::Russian);
        assert!(state.settings_error.is_some());
    }
}
