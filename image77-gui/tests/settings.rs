//! Integration tests for the settings dialog and language persistence.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use image77_core::settings::{LanguagePreference, Settings};
use image77_gui::app::{State, WINDOW_SIZE, poll};
use image77_gui::view::view;
use image77_storage::Database;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(test: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "image77-settings-{test}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        state,
        view,
        WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.poll = Some(poll);
    rt
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} must be present"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.0);
}

fn element_text(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

#[test]
fn settings_button_opens_modal_and_escape_closes_it() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    assert!(rt.find("settings-dialog").is_none());

    tap(&mut rt, "open-settings");
    assert!(rt.state.settings_open);
    assert!(rt.find("settings-dialog").is_some());
    assert!(rt.find("settings-close").is_some());

    press_key(&mut rt, Key::Escape);
    assert!(!rt.state.settings_open);
    assert!(rt.find("settings-dialog").is_none());
}

#[test]
fn close_button_dismisses_the_settings_dialog() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    tap(&mut rt, "open-settings");
    tap(&mut rt, "settings-close");
    assert!(!rt.state.settings_open);
    assert!(rt.find("settings-dialog").is_none());
}

#[test]
fn settings_button_is_available_on_the_start_screen_and_in_the_toolbar() {
    let dir = TempDir::new("toolbar");
    std::fs::write(dir.path.join("photo.png"), b"not decoded here").unwrap();

    let mut rt = runtime(State::default());
    rt.frame(0.0);
    assert!(rt.find("open-settings").is_some());

    tap(&mut rt, "open-folder");
    rt.resolve_file_dialog(Some(dir.path.clone())).unwrap();
    rt.frame(0.0);
    for _ in 0..400 {
        rt.frame(0.0);
        if rt.state.current_files().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(rt.find("change-folder").is_some());
    assert!(rt.find("open-settings").is_some());

    tap(&mut rt, "open-settings");
    assert!(rt.state.settings_open);
    assert!(rt.find("settings-dialog").is_some());
}

#[test]
fn selecting_language_persists_it_and_updates_state() {
    let dir = TempDir::new("select");
    let database = Database::open(dir.path.join("database")).unwrap();
    let mut state = State::default();
    state.database = Some(database);
    let mut rt = runtime(state);
    rt.frame(0.0);
    tap(&mut rt, "open-settings");

    for (key, expected) in [
        ("settings-language-en", LanguagePreference::English),
        ("settings-language-ru", LanguagePreference::Russian),
        ("settings-language-system", LanguagePreference::System),
    ] {
        tap(&mut rt, key);
        assert_eq!(rt.state.session.settings.language, expected);
        assert!(rt.state.settings_error.is_none());
        assert_eq!(
            Settings::load(rt.state.database.as_ref().unwrap())
                .unwrap()
                .language,
            expected
        );
    }

    // The saved choice survives reopening the database.
    rt.state.database.take().unwrap().close().unwrap();
    let reopened = Database::open(dir.path.join("database")).unwrap();
    assert_eq!(
        Settings::load(&reopened).unwrap().language,
        LanguagePreference::System
    );
}

#[test]
fn saving_errors_are_shown_and_keep_the_previous_selection() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    tap(&mut rt, "open-settings");
    tap(&mut rt, "settings-language-en");

    assert_eq!(
        rt.state.session.settings.language,
        LanguagePreference::System,
        "preference must not change when saving fails"
    );
    assert!(rt.state.settings_error.is_some());
    assert!(element_text(&rt, "settings-error").is_some());
}

#[test]
fn database_open_errors_are_shown_in_the_dialog() {
    let mut state = State::default();
    state.settings_error = Some("Cannot open settings database: locked".into());
    let mut rt = runtime(state);
    rt.frame(0.0);
    tap(&mut rt, "open-settings");

    assert!(
        element_text(&rt, "settings-error")
            .is_some_and(|text| text.contains("Cannot open settings database"))
    );
}
