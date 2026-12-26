//! Application startup, window configuration, and settings database loading.

use image77_storage::Database;
use rune::{AppSpec, ImageCache, Waker};

use crate::view;

use super::cache;
use super::loading::poll;
use super::state::State;

const TITLE: &str = "Image77";
const APP_ID: &str = "image77";
const DATABASE_DIR: &str = "database";
const PREVIEW_CACHE_DIR: &str = "preview-cache";

/// Default window size in logical points.
pub const WINDOW_SIZE: (f32, f32) = (960.0, 640.0);

/// Minimum window size in logical points.
const MIN_WINDOW_SIZE: (f32, f32) = (640.0, 420.0);

/// Starts the Rune desktop application.
pub fn start() {
    let mut spec = AppSpec::new(TITLE, WINDOW_SIZE, State::default, view::view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.min_size = Some(MIN_WINDOW_SIZE);
    rune::run(spec);
}

/// Installs the UI waker so decoded thumbnails repaint when they become ready.
pub fn setup(state: &mut State, waker: Waker) {
    state.cache = ImageCache::new(waker.clone());
    state.waker = waker;
    load_settings(state);
}

fn load_settings(state: &mut State) {
    let Some(dirs) = rune::dirs::AppDirs::new(APP_ID) else {
        state.settings_error = Some("Cannot locate the application data directory".into());
        cache::reconfigure(state);
        return;
    };
    let path = dirs.data().join(DATABASE_DIR);
    match Database::open(&path) {
        Ok(database) => {
            match database.load_language() {
                Ok(language) => {
                    state.session.settings.language = language;
                    state.settings_error = None;
                }
                Err(error) => {
                    state.settings_error = Some(format!("Cannot load settings: {error}"));
                }
            }
            if let Ok(previews) = database.load_cache_previews() {
                state.session.settings.cache_previews = previews;
            }
            if let Ok(recursive) = database.load_cache_recursive() {
                state.session.settings.cache_recursive = recursive;
            }
            state.database = Some(database);
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot open settings database: {error}"));
        }
    }
    state.preview_cache_root = Some(dirs.cache().join(PREVIEW_CACHE_DIR));
    cache::reconfigure(state);
}
