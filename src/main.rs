//! Minimal Rune desktop app: an "Open folder" button backed by the native folder picker.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use rune::tok::{self, type_};
use rune::{
    Align, AppSpec, Color, Cursor, Cx, El, FileDialogOptions, FileDialogResult, Tx, col, el, text,
};

const WINDOW_SIZE: (f32, f32) = (640.0, 420.0);

#[derive(Default)]
struct State {
    selected: Option<PathBuf>,
    error: Option<String>,
    picking: bool,
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    let button_fill = if s.picking {
        accent.alpha(0.55)
    } else {
        accent
    };
    let button_fill_hover = if s.picking {
        button_fill
    } else {
        accent.mix(Color::WHITE, 0.14)
    };
    let button_fill_press = if s.picking {
        button_fill
    } else {
        accent.mix(Color::BLACK, 0.12)
    };
    let button_text = if s.picking {
        Color::WHITE.alpha(0.75)
    } else {
        Color::WHITE
    };

    let button = el()
        .key("open-folder")
        .role("button")
        .label("Open folder")
        .focusable(true)
        .disabled(s.picking)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(22.0)
        .py(11.0)
        .min_w(140.0)
        .radius(tok::radius::LG)
        .fill(button_fill)
        .hover_fill(button_fill_hover)
        .press_fill(button_fill_press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(request_folder)
        .child(
            text("Open folder")
                .a11y_hidden()
                .font(type_::TITLE)
                .color(button_text),
        );

    let mut screen = col()
        .w_full()
        .h_full()
        .center()
        .gap(18.0)
        .fill(t.bg)
        .child(button);

    if let Some(error) = &s.error {
        screen = screen.child(
            text(error.as_str())
                .key("error")
                .font(type_::BODY)
                .color(error_color(dark))
                .align(Align::Center)
                .max_w(520.0)
                .wrap(),
        );
    } else if let Some(path) = &s.selected {
        screen = screen.child(
            col()
                .key("selection")
                .items_center()
                .gap(4.0)
                .child(
                    text("Selected folder")
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                )
                .child(
                    text(path.display().to_string())
                        .key("selected-path")
                        .font(type_::BODY)
                        .color(t.text)
                        .align(Align::Center)
                        .max_w(520.0)
                        .truncate_middle()
                        .selectable(true),
                ),
        );
    }

    screen
}

fn request_folder(state: &mut State, tx: &mut Tx) {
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

fn error_color(dark: bool) -> Color {
    if dark {
        Color::srgb_u8(255, 138, 138)
    } else {
        Color::srgb_u8(180, 35, 24)
    }
}

fn main() {
    rune::run(AppSpec::new("image77", WINDOW_SIZE, State::default, view));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, FileDialogError, FileDialogKind, Key, KeyEvent, Mods, Runtime};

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
