//! Folder picker requests and result handling.

use rune::{FileDialogOptions, FileDialogResult, Tx};

use super::loading::start_load;
use super::state::State;

pub(crate) fn request_folder(state: &mut State, tx: &mut Tx) {
    if state.picking {
        return;
    }
    state.picking = true;
    tx.open_folder(
        FileDialogOptions {
            title: "Open folder".into(),
            ..Default::default()
        },
        |state: &mut State, result, _| apply_folder_result(state, result),
    );
}

fn apply_folder_result(state: &mut State, result: FileDialogResult) {
    state.picking = false;
    match result {
        Ok(Some(path)) => {
            let request = state.session.choose_folder(path);
            state.selected_image = None;
            state.selected_image_ready = true;
            state.viewer_image = None;
            state.viewer_image_ready = true;
            state.exif_rows.clear();
            state.previews.clear();
            state.previews_synced = None;
            state.viewer_nav_hover = false;
            if let Some(request) = request {
                start_load(state, request);
            }
        }
        Ok(None) => {}
        Err(error) => state.session.browser.error = Some(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::FileDialogError;
    use std::path::PathBuf;

    #[test]
    fn picker_errors_are_reported_without_losing_the_selection() {
        let mut state = State {
            picking: true,
            ..State::default()
        };
        let chosen = PathBuf::from("/tmp/photo-library");

        apply_folder_result(&mut state, Ok(Some(chosen.clone())));
        assert_eq!(state.session.browser.selected, Some(chosen.clone()));
        assert!(!state.picking);
        assert!(state.tree().is_some());

        state.picking = true;
        apply_folder_result(
            &mut state,
            Err(FileDialogError("portal unavailable".into())),
        );

        assert_eq!(state.session.browser.selected, Some(chosen));
        assert_eq!(
            state.session.browser.error.as_deref(),
            Some("portal unavailable")
        );
        assert!(!state.picking);
    }
}
