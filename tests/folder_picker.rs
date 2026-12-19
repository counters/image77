//! Integration tests for the full Rune view and folder-picker flow.

use std::path::PathBuf;

use image77::app::{State, WINDOW_SIZE};
use image77::view::view;
use rune::{Env, FileDialogKind, Key, KeyEvent, Mods, Runtime};

fn runtime(dark: bool) -> Runtime<State> {
    Runtime::new(
        State::default(),
        view,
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
