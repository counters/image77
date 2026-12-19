//! Application state, folder-picker handlers, startup wiring, and tests.

use std::path::PathBuf;

use rune::{AppSpec, FileDialogOptions, FileDialogResult, Tx};

use crate::view;

const TITLE: &str = "image77";
const WINDOW_SIZE: (f32, f32) = (640.0, 420.0);

#[derive(Default)]
pub(crate) struct State {
    pub(crate) selected: Option<PathBuf>,
    pub(crate) error: Option<String>,
    pub(crate) picking: bool,
}

pub(crate) fn start() {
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
    use rune::{Env, FileDialogError, FileDialogKind, Key, KeyEvent, Mods, Runtime};

    fn runtime(dark: bool) -> Runtime<State> {
        Runtime::new(
            State::default(),
            crate::view::view,
            WINDOW_SIZE,
            Env {
                system_dark: dark,
                scale: 1.0,
            },
        )
    }

    fn tap_open_folder(rt: &mut Runtime<State>) {
        let (x, y) = rt
            .find("open-folder")
            .expect("Open folder button must be present");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    #[test]
    fn button_opens_folder_dialog_and_shows_the_chosen_path() {
        let mut rt = runtime(true);
        rt.frame(0.0);
        assert!(rt.state.selected.is_none());
        assert!(rt.find("selection").is_none());

        tap_open_folder(&mut rt);

        let (kind, _) = rt.file_dialog().expect("button must request a file dialog");
        assert_eq!(kind, FileDialogKind::Folder);
        assert!(rt.state.picking);

        let chosen = PathBuf::from("/home/aleksey/Pictures/Reference Photos");
        rt.resolve_file_dialog(Some(chosen.clone()))
            .expect("dialog must accept the chosen path");
        rt.frame(0.0);

        assert_eq!(rt.state.selected.as_deref(), Some(chosen.as_path()));
        assert!(rt.state.error.is_none());
        assert!(!rt.state.picking);
        assert!(rt.file_dialog().is_none());
        assert!(rt.find("selected-path").is_some());
    }

    #[test]
    fn cancel_keeps_the_previous_selection() {
        let mut rt = runtime(false);
        rt.frame(0.0);

        tap_open_folder(&mut rt);
        let chosen = PathBuf::from("/tmp/photo-library");
        rt.resolve_file_dialog(Some(chosen.clone())).unwrap();
        rt.frame(0.0);

        tap_open_folder(&mut rt);
        assert!(rt.file_dialog().is_some());
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.0);

        assert_eq!(rt.state.selected, Some(chosen));
        assert!(rt.state.error.is_none());
        assert!(!rt.state.picking);
        assert!(rt.file_dialog().is_none());
    }

    #[test]
    fn cancel_keeps_the_previous_error() {
        let mut rt = runtime(false);
        rt.state.error = Some("portal unavailable".into());
        rt.frame(0.0);
        assert!(rt.find("error").is_some());

        tap_open_folder(&mut rt);
        assert!(rt.file_dialog().is_some());
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.0);

        assert_eq!(rt.state.error.as_deref(), Some("portal unavailable"));
        assert!(rt.state.selected.is_none());
        assert!(!rt.state.picking);
        assert!(rt.find("error").is_some());
    }

    #[test]
    fn focused_button_opens_the_dialog_with_return() {
        let mut rt = runtime(true);
        rt.frame(0.0);
        rt.update(|_, tx| tx.focus("open-folder", true));
        rt.frame(0.0);

        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);

        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(FileDialogKind::Folder)
        );
        assert!(rt.state.picking);
    }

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
