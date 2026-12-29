//! Sidebar tabs, indexing consent, and EXIF search actions.

use image77_core::browser::SidebarTab;
use rune::Tx;

use super::state::State;

/// Switches the sidebar between the directory tree and EXIF search.
pub(crate) fn select_sidebar_tab(state: &mut State, tab: SidebarTab) {
    state.session.set_sidebar_tab(tab);
}

/// Toggles the AI-generated-only filter without running a query.
pub(crate) fn toggle_search_ai(state: &mut State) {
    state.session.search_form.ai_generated = !state.session.search_form.ai_generated;
}

/// Saves indexing consent and starts indexing the open root when a service is attached.
pub(crate) fn enable_indexing(state: &mut State) {
    let Some(database) = state.database.as_ref() else {
        state.session.search_error = Some("Cannot enable indexing: database is unavailable".into());
        return;
    };
    if let Err(error) = state.session.enable_indexing(database) {
        state.session.search_error = Some(error);
    }
}

/// Declines indexing consent and returns to the directory tree tab.
pub(crate) fn decline_indexing(state: &mut State) {
    state.session.decline_indexing();
}

/// Runs the current form against the index for the open folder root.
pub(crate) fn submit_search(state: &mut State, _tx: &mut Tx) {
    state.session.search_form.make = state.search_make.text.clone();
    state.session.search_form.model = state.search_model.text.clone();
    let Some(database) = state.database.as_ref() else {
        state.session.search_error = Some("Cannot search: database is unavailable".into());
        return;
    };
    let _ = state.session.submit_search(database);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image77_storage::Database;

    #[test]
    fn declining_consent_returns_to_the_tree_tab() {
        let mut state = State::default();
        state
            .session
            .choose_folder(std::path::PathBuf::from("/photos"));
        state.session.set_sidebar_tab(SidebarTab::Search);
        assert!(state.session.search_prompt_visible());

        decline_indexing(&mut state);

        assert_eq!(state.session.sidebar_tab, SidebarTab::Tree);
        assert!(!state.session.search_prompt_visible());
    }

    #[test]
    fn consent_adds_the_open_folder_to_index_roots_without_a_service() {
        let database = Database::open_in_memory().unwrap();
        let mut state = State {
            database: Some(database.clone()),
            ..State::default()
        };
        state
            .session
            .choose_folder(std::path::PathBuf::from("/photos"));
        state.session.set_sidebar_tab(SidebarTab::Search);

        enable_indexing(&mut state);

        assert!(state.session.search_form_visible());
        assert!(database.covering_index_root("/photos").unwrap().is_some());
    }

    #[test]
    fn search_copies_edit_values_into_the_form() {
        let database = Database::open_in_memory().unwrap();
        let mut state = State {
            database: Some(database),
            ..State::default()
        };
        state.search_make.text = " Canon ".into();
        state.search_model.text = "EOS R5".into();
        state.session.search_form.ai_generated = true;
        state
            .session
            .choose_folder(std::path::PathBuf::from("/photos"));
        let mut tx = Tx::default();

        submit_search(&mut state, &mut tx);

        assert_eq!(state.session.search_form.make, " Canon ");
        assert_eq!(state.session.search_form.model, "EOS R5");
        assert!(state.session.search_form.ai_generated);
    }
}
