//! Integration tests for the settings screen and language persistence.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use image77_core::settings::{LanguagePreference, Settings};
use image77_gui::app::{AuxScreen, State, WINDOW_SIZE, poll};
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

fn open_menu(rt: &mut Runtime<State>) {
    if !rt.state.menu_open {
        tap(rt, "main-menu-trigger");
    }
    assert!(rt.state.menu_open);
    assert!(rt.find("menu-start-screen").is_some());
    assert!(rt.find("menu-change-folder").is_some());
    assert!(rt.find("menu-settings").is_some());
    assert!(rt.find("menu-about").is_some());
}

fn open_settings(rt: &mut Runtime<State>) {
    open_menu(rt);
    tap(rt, "menu-settings");
    assert!(!rt.state.menu_open);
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
fn settings_screen_opens_from_the_menu_and_escape_closes_it() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    assert!(rt.find("settings-screen").is_none());

    open_settings(&mut rt);
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::Settings));
    assert!(rt.find("settings-screen").is_some());
    assert!(rt.find("settings-close").is_some());
    assert!(rt.find("open-folder").is_none());

    press_key(&mut rt, Key::Escape);
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("settings-screen").is_none());
    assert!(rt.find("open-folder").is_some());
}

#[test]
fn back_button_dismisses_the_settings_screen() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    open_settings(&mut rt);
    tap(&mut rt, "settings-close");
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("settings-screen").is_none());
}

#[test]
fn header_menu_is_available_on_the_start_screen_and_in_the_browser() {
    let dir = TempDir::new("header");
    std::fs::write(dir.path.join("photo.png"), b"not decoded here").unwrap();

    let mut rt = runtime(State::default());
    rt.frame(0.0);
    assert!(rt.find("app-header").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
    assert!(rt.find("app-title").is_none());
    assert!(rt.find("selected-path").is_none());
    assert!(rt.find("open-settings").is_some());
    assert!(rt.find("open-about").is_some());
    assert!(rt.find("change-folder").is_none());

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
    assert!(rt.find("app-header").is_none());
    assert!(rt.find("menu-layer").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
    assert!(rt.find("current-path").is_some());
    let display = dir.path.display().to_string();
    let tail: String = display
        .chars()
        .rev()
        .take(16)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    assert!(
        element_text(&rt, "selected-path").is_some_and(|path| path.ends_with(&tail)),
        "current directory path must show its trailing part"
    );
    assert!(rt.find("change-folder").is_none());
    assert!(rt.find("open-settings").is_none());
    assert!(rt.find("open-about").is_none());

    open_settings(&mut rt);
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::Settings));
    assert!(rt.find("settings-screen").is_some());
    // The application header stays visible above the settings screen.
    assert!(rt.find("app-header").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
}

#[test]
fn start_screen_buttons_open_settings_and_about() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);

    tap(&mut rt, "open-settings");
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::Settings));
    assert!(rt.find("settings-screen").is_some());
    tap(&mut rt, "settings-close");
    assert_eq!(rt.state.aux_screen, None);

    tap(&mut rt, "open-about");
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::About));
    assert!(rt.find("about-screen").is_some());
    tap(&mut rt, "about-back");
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("open-folder").is_some());
}

#[test]
fn start_screen_menu_item_returns_from_browser_and_auxiliary_screens() {
    let dir = TempDir::new("start-menu");
    std::fs::write(dir.path.join("photo.png"), b"not decoded here").unwrap();
    let mut rt = runtime(State::default());
    rt.frame(0.0);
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

    open_menu(&mut rt);
    tap(&mut rt, "menu-start-screen");
    assert!(!rt.state.menu_open);
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.state.session.browser.selected.is_none());
    assert!(rt.state.session.viewer.is_none());
    assert!(rt.state.current_files().is_none());
    assert!(rt.find("selected-path").is_none());
    assert!(rt.find("open-folder").is_some());

    open_menu(&mut rt);
    tap(&mut rt, "menu-settings");
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::Settings));
    open_menu(&mut rt);
    tap(&mut rt, "menu-start-screen");
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("settings-screen").is_none());
    assert!(rt.find("open-folder").is_some());
}

#[test]
fn about_screen_shows_project_license_and_link() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    open_menu(&mut rt);
    tap(&mut rt, "menu-about");

    assert_eq!(rt.state.aux_screen, Some(AuxScreen::About));
    assert!(!rt.state.menu_open);
    assert!(rt.find("about-screen").is_some());
    assert!(rt.find("app-header").is_some());
    assert!(element_text(&rt, "about-description").is_some_and(|text| text.contains("Image77")));
    assert!(
        element_text(&rt, "about-license")
            .is_some_and(|text| text.contains("GNU Affero General Public License v3.0"))
    );
    assert!(rt.find("about-link").is_some());

    tap(&mut rt, "about-link");
    let requests = rt.take_url_requests();
    assert!(
        requests
            .iter()
            .any(|request| request == "https://github.com/counters/image77"),
        "expected project URL request, got {requests:?}"
    );

    tap(&mut rt, "about-back");
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("about-screen").is_none());
    assert!(rt.find("open-folder").is_some());
}

#[test]
fn about_screen_closes_with_escape() {
    let mut rt = runtime(State::default());
    rt.frame(0.0);
    open_menu(&mut rt);
    tap(&mut rt, "menu-about");
    assert_eq!(rt.state.aux_screen, Some(AuxScreen::About));

    press_key(&mut rt, Key::Escape);
    assert_eq!(rt.state.aux_screen, None);
    assert!(rt.find("about-screen").is_none());
}

#[test]
fn selecting_language_persists_it_and_updates_state() {
    let dir = TempDir::new("select");
    let database = Database::open(dir.path.join("database")).unwrap();
    let mut state = State::default();
    state.database = Some(database);
    let mut rt = runtime(state);
    rt.frame(0.0);
    open_settings(&mut rt);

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
    open_settings(&mut rt);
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
fn database_open_errors_are_shown_in_the_settings_screen() {
    let mut state = State::default();
    state.settings_error = Some("Cannot open settings database: locked".into());
    let mut rt = runtime(state);
    rt.frame(0.0);
    open_settings(&mut rt);

    assert!(
        element_text(&rt, "settings-error")
            .is_some_and(|text| text.contains("Cannot open settings database"))
    );
}
