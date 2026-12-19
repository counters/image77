//! Application state, folder-picker handlers, startup wiring, and unit tests.

use std::path::PathBuf;

use rune::{AppSpec, FileDialogOptions, FileDialogResult, Tx};

use crate::view;

const TITLE: &str = "image77";

/// Default window size in logical points.
pub const WINDOW_SIZE: (f32, f32) = (640.0, 420.0);

/// Application state derived from user actions and folder-picker results.
#[derive(Default)]
pub struct State {
    /// Last successfully selected folder, if any.
    pub selected: Option<PathBuf>,
    /// Error from the most recent picker presentation, if any.
    pub error: Option<String>,
    /// Whether a folder picker is currently pending.
    pub picking: bool,
}

/// Starts the Rune desktop application.
pub fn start() {
    rune::run(AppSpec::new(TITLE, WINDOW_SIZE, State::default, view::view));
}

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
            state.selected = Some(path);
            state.error = None;
        }
        Ok(None) => {}
        Err(error) => state.error = Some(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::FileDialogError;

    #[test]
    fn picker_errors_are_reported_without_losing_the_selection() {
        let mut state = State {
            picking: true,
            ..State::default()
        };
        let chosen = PathBuf::from("/tmp/photo-library");

        apply_folder_result(&mut state, Ok(Some(chosen.clone())));
        assert_eq!(state.selected, Some(chosen.clone()));
        assert!(!state.picking);

        state.picking = true;
        apply_folder_result(
            &mut state,
            Err(FileDialogError("portal unavailable".into())),
        );

        assert_eq!(state.selected, Some(chosen));
        assert_eq!(state.error.as_deref(), Some("portal unavailable"));
        assert!(!state.picking);
    }
}
