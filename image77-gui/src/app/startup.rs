//! Application startup, window configuration, and settings database loading.

use std::sync::OnceLock;

use image77_core::settings::Settings;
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

const HD_SIZE: (f32, f32) = (1280.0, 720.0);
const FULL_HD_SIZE: (f32, f32) = (1920.0, 1080.0);
/// Conservative reserve for window chrome, taskbars, menu bars, and docks.
const OS_RESERVE: (f32, f32) = (96.0, 128.0);
/// Maximize the window when it would occupy most of the available work area.
const MAXIMIZE_AREA_RATIO: f32 = 0.85;

/// Default window size in logical points for a Full HD screen with OS reserve.
pub const WINDOW_SIZE: (f32, f32) = safe_size(FULL_HD_SIZE);

/// Minimum window size in logical points for an HD screen with OS reserve.
const MIN_WINDOW_SIZE: (f32, f32) = safe_size(HD_SIZE);

const fn safe_size(screen: (f32, f32)) -> (f32, f32) {
    (screen.0 - OS_RESERVE.0, screen.1 - OS_RESERVE.1)
}

/// Returns the cached initial window size and whether it should start maximized.
fn initial_window() -> ((f32, f32), bool) {
    static INITIAL: OnceLock<((f32, f32), bool)> = OnceLock::new();
    *INITIAL.get_or_init(compute_initial_window)
}

/// Computes the initial window size and whether it should start maximized.
fn compute_initial_window() -> ((f32, f32), bool) {
    let displays = rune::displays();
    let Some(display) = displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
    else {
        return (WINDOW_SIZE, false);
    };
    let ((_, _), (width, height)) = display.work_area();
    let scale = if display.scale > 0.0 {
        display.scale as f32
    } else {
        1.0
    };
    let work = (width as f32, height as f32);
    let screen = (display.size.0 as f32, display.size.1 as f32);
    let (available_w, available_h) = if work.0 >= screen.0 && work.1 >= screen.1 {
        // Platforms without a work-area query fall back to the full display size.
        (work.0 / scale - OS_RESERVE.0, work.1 / scale - OS_RESERVE.1)
    } else {
        (work.0 / scale, work.1 / scale)
    };
    if available_w <= 0.0 || available_h <= 0.0 {
        return (WINDOW_SIZE, false);
    }
    let size = (
        WINDOW_SIZE.0.min(available_w),
        WINDOW_SIZE.1.min(available_h),
    );
    let maximize = (size.0 * size.1) / (available_w * available_h) >= MAXIMIZE_AREA_RATIO;
    (size, maximize)
}

fn initial_state() -> State {
    State {
        maximize_on_start: initial_window().1,
        ..State::default()
    }
}

/// Starts the Rune desktop application.
pub fn start() {
    let (size, _) = initial_window();
    let mut spec = AppSpec::new(TITLE, size, initial_state, view::view);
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
            match Settings::load(&database) {
                Ok(settings) => {
                    state.session.settings = settings;
                    state.settings_error = None;
                }
                Err(error) => {
                    state.settings_error = Some(format!("Cannot load settings: {error}"));
                }
            }
            let wake = state.waker.clone();
            state.session.attach_index(&database, wake);
            state.database = Some(database);
        }
        Err(error) => {
            state.settings_error = Some(format!("Cannot open settings database: {error}"));
        }
    }
    state.preview_cache_root = Some(dirs.cache().join(PREVIEW_CACHE_DIR));
    cache::reconfigure(state);
}
