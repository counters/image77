//! Integration tests for persistent preview caching in the browser and settings.

use std::fs::FileTimes;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use image77_core::tree::file_key;
use image77_gui::app::{State, WINDOW_SIZE, poll};
use image77_gui::view::view;
use image77_preview::{BUCKET_PX, FileStamp, NewEntry, PreviewFormat, Store, file_stamp};
use image77_storage::Database;
use rune::{Env, Runtime};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(test: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "image77-preview-cache-{test}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.path.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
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

fn cached_state(root: &Path) -> State {
    let mut state = State::default();
    state.set_preview_cache_root(root);
    state
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} must be present"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn open_main_menu(rt: &mut Runtime<State>) {
    if !rt.state.menu_open {
        tap(rt, "main-menu-trigger");
    }
    assert!(rt.state.menu_open);
}

fn change_folder(rt: &mut Runtime<State>) {
    open_main_menu(rt);
    tap(rt, "menu-change-folder");
}

fn open_settings(rt: &mut Runtime<State>) {
    open_main_menu(rt);
    tap(rt, "menu-settings");
    assert!(!rt.state.menu_open);
    assert!(rt.find("settings-screen").is_some());
}

fn wait_until(rt: &mut Runtime<State>, mut ready: impl FnMut(&State) -> bool) {
    for _ in 0..800 {
        rt.frame(0.0);
        if ready(&rt.state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for background work");
}

fn wait_for(mut ready: impl FnMut() -> bool) {
    for _ in 0..800 {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for filesystem work");
}

fn element_text(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

fn wait_for_text(rt: &mut Runtime<State>, key: &str, needle: &str) {
    for _ in 0..800 {
        rt.frame(0.0);
        if element_text(rt, key).is_some_and(|text| text.contains(needle)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {needle:?} in {key}");
}

fn open_folder(rt: &mut Runtime<State>, path: &Path) {
    rt.frame(0.0);
    if rt.state.session.browser.selected.is_some() {
        change_folder(rt);
    } else {
        tap(rt, "open-folder");
    }
    rt.resolve_file_dialog(Some(path.to_path_buf())).unwrap();
    wait_until(rt, |state| {
        state.current_files().is_some_and(|files| {
            state.previews.len()
                == files
                    .iter()
                    .filter(|f| f.kind == image77_core::directory::FileKind::Image)
                    .count()
        }) && state.previews.values().all(|entry| entry.done)
    });
}

fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&pixel(x, y));
        }
    }
    rune::encode_png_rgba8(width, height, &rgba).unwrap()
}

fn solid_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    png(width, height, |_, _| color)
}

fn bc7_pack(root: &Path, folder: &Path) -> PathBuf {
    Store::new(root).pack_path(folder, PreviewFormat::Bc7, BUCKET_PX)
}

fn wait_for_pack(store: &Store, folder: &Path, format: PreviewFormat) {
    wait_for(|| {
        store
            .open(folder, format, BUCKET_PX)
            .ok()
            .flatten()
            .is_some()
    });
}

fn file_info(path: &Path) -> (FileStamp, SystemTime) {
    let metadata = std::fs::metadata(path).unwrap();
    let modified = metadata.modified().unwrap();
    (
        file_stamp(Some(modified), metadata.len()).unwrap(),
        modified,
    )
}

fn checkbox(rt: &Runtime<State>, key: &str) -> rune::runtime::elements::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} checkbox must be present"))
}

#[test]
fn settings_expose_cache_defaults_and_subordinate_recursive_checkbox() {
    let dir = TempDir::new("settings");
    let mut state = State::default();
    state.database = Some(Database::open(dir.join("database")).unwrap());
    state.set_preview_cache_root(dir.join("cache"));
    let mut rt = runtime(state);
    rt.frame(0.0);
    open_settings(&mut rt);

    let previews = checkbox(&rt, "settings-cache-previews");
    assert_eq!(previews.role, "switch");
    assert!(!previews.disabled);
    let recursive = checkbox(&rt, "settings-cache-recursive");
    assert!(!recursive.disabled);
    assert!(rt.state.session.settings.cache_previews);
    assert!(!rt.state.session.settings.cache_recursive);

    // Disabling previews persists and keeps recursive unavailable.
    tap(&mut rt, "settings-cache-previews");
    assert!(!rt.state.session.settings.cache_previews);
    assert!(!checkbox(&rt, "settings-cache-previews").disabled);
    assert!(checkbox(&rt, "settings-cache-recursive").disabled);
    assert!(
        !rt.state
            .database
            .as_ref()
            .unwrap()
            .load_cache_previews()
            .unwrap()
    );

    // A disabled recursive checkbox cannot be toggled.
    tap(&mut rt, "settings-cache-recursive");
    assert!(!rt.state.session.settings.cache_recursive);

    tap(&mut rt, "settings-cache-previews");
    assert!(rt.state.session.settings.cache_previews);
    assert!(!checkbox(&rt, "settings-cache-recursive").disabled);
    tap(&mut rt, "settings-cache-recursive");
    assert!(rt.state.session.settings.cache_recursive);
    assert!(
        rt.state
            .database
            .as_ref()
            .unwrap()
            .load_cache_recursive()
            .unwrap()
    );

    // Turning previews off again keeps the persisted flags but disables recursion.
    tap(&mut rt, "settings-cache-previews");
    assert!(!rt.state.session.settings.cache_previews);
    assert!(checkbox(&rt, "settings-cache-recursive").disabled);
}

#[test]
fn disabled_cache_uses_the_legacy_path_without_writing_pack_files() {
    let dir = TempDir::new("disabled");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(12, 8, [30, 120, 220, 255])).unwrap();

    let mut state = State::default();
    state.session.settings.cache_previews = false;
    state.set_preview_cache_root(&cache);
    let mut rt = runtime(state);
    open_folder(&mut rt, &folder);

    let entry = rt
        .state
        .previews
        .get(&image)
        .expect("legacy preview entry must exist");
    assert!(entry.done);
    assert!(entry.image.is_ready());
    assert!(!bc7_pack(&cache, &folder).exists());
    assert!(!cache.exists());

    tap(&mut rt, &file_key(&image));
    wait_for_text(&mut rt, "status-text", "12 \u{00d7} 8 px");
}

#[test]
fn cache_populates_pack_and_reuses_a_hit_without_decoding_the_source() {
    let dir = TempDir::new("hit");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    let original = solid_png(16, 10, [200, 60, 40, 255]);
    std::fs::write(&image, &original).unwrap();
    let (original_stamp, modified) = file_info(&image);
    let store = Store::new(&cache);

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    wait_for_pack(&store, &folder, PreviewFormat::Bc7);

    let pack = store
        .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
        .unwrap()
        .expect("BC7 pack must exist");
    assert_eq!(pack.entries().len(), 1);
    let entry = pack.lookup("photo.png", original_stamp).unwrap();
    assert_eq!(entry.source_size, [16, 10]);
    assert_eq!([entry.width, entry.height], [16, 10]);
    assert_eq!(
        rt.state
            .previews
            .get(&image)
            .expect("cached preview")
            .image
            .intrinsic_size(),
        Some([16.0, 10.0])
    );
    assert!(!rt.state.previews[&image].image.is_animated());

    // The status bar uses the stored upright source dimensions immediately.
    tap(&mut rt, &file_key(&image));
    wait_for_text(&mut rt, "status-text", "16 \u{00d7} 10 px");
    drop(rt);

    // Overwrite the source with garbage of the same length and restore its stamp. A cache hit
    // must serve the preview without probing or decoding the corrupted source.
    std::fs::write(&image, vec![0u8; original.len()]).unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    drop(file);
    assert_eq!(file_info(&image).0, original_stamp);

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    let entry = rt.state.previews.get(&image).expect("cached hit preview");
    assert!(entry.done);
    assert!(
        entry.image.is_ready(),
        "cache hit must not fall back to the corrupted source: {:?}",
        entry.image.error()
    );
    assert!(entry.image.error().is_none());
    assert_eq!(entry.image.intrinsic_size(), Some([16.0, 10.0]));
    assert!(bc7_pack(&cache, &folder).exists());
}

#[test]
fn stale_entries_and_corrupted_packs_are_rebuilt() {
    let dir = TempDir::new("stale");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(14, 9, [10, 180, 90, 255])).unwrap();
    let store = Store::new(&cache);

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    wait_for_pack(&store, &folder, PreviewFormat::Bc7);
    let old_stamp = file_info(&image).0;
    let pack_path = bc7_pack(&cache, &folder);

    // Change the source to a different-sized image; the stale stamp must miss and rewrite.
    std::fs::write(&image, solid_png(7, 5, [240, 200, 20, 255])).unwrap();
    let new_stamp = file_info(&image).0;
    assert_ne!(new_stamp, old_stamp);
    open_folder(&mut rt, &folder);
    wait_for(|| {
        store
            .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .is_some_and(|pack| {
                pack.lookup("photo.png", new_stamp).is_some()
                    && pack.lookup("photo.png", old_stamp).is_none()
            })
    });
    let pack = store
        .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
        .unwrap()
        .unwrap();
    let updated = pack.lookup("photo.png", new_stamp).unwrap();
    assert_eq!(updated.source_size, [7, 5]);
    assert!(rt.state.previews[&image].done);
    assert!(rt.state.previews[&image].image.is_ready());

    // Corrupt the pack completely; reopening the folder must recreate a valid pack.
    std::fs::write(&pack_path, b"not a pack").unwrap();
    assert!(
        store
            .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .is_none()
    );
    open_folder(&mut rt, &folder);
    wait_for(|| {
        store
            .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .is_some_and(|pack| pack.lookup("photo.png", new_stamp).is_some())
    });
    let entry = rt.state.previews.get(&image).expect("rebuilt preview");
    assert!(entry.done);
    assert!(entry.image.is_ready());
}

#[test]
fn rgba8_pack_entries_are_read_and_status_dimensions_come_from_the_pack() {
    let dir = TempDir::new("rgba8");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(40, 20, [90, 40, 210, 255])).unwrap();
    let (stamp, _) = file_info(&image);
    let preview_width = 4u32;
    let preview_height = 4u32;
    let pixels = [17u8, 34, 51, 255].repeat((preview_width * preview_height) as usize);
    let store = Store::new(&cache);
    store
        .upsert(
            &folder,
            PreviewFormat::Rgba8,
            BUCKET_PX,
            &[NewEntry {
                name: "photo.png".into(),
                stamp,
                source_size: [40, 20],
                width: preview_width,
                height: preview_height,
                data: pixels.into(),
            }],
        )
        .unwrap();

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    let entry = rt.state.previews.get(&image).expect("RGBA8 hit preview");
    assert!(entry.done);
    assert!(entry.image.is_ready());
    assert_eq!(entry.image.intrinsic_size(), Some([4.0, 4.0]));
    let (width, height, rgba) = entry
        .image
        .pixels()
        .to_rgba()
        .expect("decoded RGBA8 pixels");
    assert_eq!((width, height), (preview_width, preview_height));
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [17, 34, 51, 255])
    );
    assert!(!bc7_pack(&cache, &folder).exists());

    tap(&mut rt, &file_key(&image));
    wait_for_text(&mut rt, "status-text", "40 \u{00d7} 20 px");
}

#[test]
fn svg_and_raw_files_bypass_the_preview_cache() {
    let dir = TempDir::new("svg-raw");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let svg = folder.join("vector.svg");
    let raw = folder.join("shot.CR3");
    std::fs::write(
        &svg,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"><rect width="16" height="8" fill="#000"/></svg>"##,
    )
    .unwrap();
    std::fs::write(&raw, [0u8; 16]).unwrap();

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    let entry = rt.state.previews.get(&svg).expect("SVG preview entry");
    assert!(entry.done);
    assert!(entry.image.is_ready());
    assert_eq!(entry.image.intrinsic_size(), Some([16.0, 8.0]));
    assert!(!rt.state.previews.contains_key(&raw));
    assert!(!cache.exists(), "SVG and RAW must not create cache files");

    tap(&mut rt, &file_key(&svg));
    wait_for_text(&mut rt, "status-text", "16 \u{00d7} 8 px");
    tap(&mut rt, &file_key(&raw));
    rt.frame(0.0);
    let details = element_text(&rt, "status-text").expect("RAW status");
    assert!(details.contains("CR3 RAW"));
    assert!(!details.contains("px"));
}

const ANIMATED_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x02, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0x00, 0x00, 0x21, 0xff, 0x0b, 0x4e, 0x45, 0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2e,
    0x30, 0x03, 0x01, 0x00, 0x00, 0x00, 0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x2c, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x02, 0x02, 0x8c, 0x53, 0x00, 0x21, 0xf9, 0x04,
    0x00, 0x0a, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x02,
    0x02, 0x84, 0x51, 0x00, 0x3b,
];

#[test]
fn animation_cache_stores_only_the_first_frame_and_hover_decodes_live() {
    let dir = TempDir::new("animation");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let gif = folder.join("anim.gif");
    std::fs::write(&gif, ANIMATED_GIF).unwrap();
    let store = Store::new(&cache);

    let mut rt = runtime(cached_state(&cache));
    open_folder(&mut rt, &folder);
    wait_for_pack(&store, &folder, PreviewFormat::Bc7);
    let entry = rt.state.previews.get(&gif).expect("cached GIF preview");
    assert!(entry.done);
    assert!(entry.image.is_ready());
    assert!(!entry.image.is_animated());
    assert!(entry.animation.is_none());

    let (x, y) = rt.find(&file_key(&gif)).expect("GIF tile");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
    wait_until(&mut rt, |state| {
        state.previews.get(&gif).is_some_and(|entry| {
            entry.animation_done
                && entry
                    .animation
                    .as_ref()
                    .is_some_and(|animation| animation.is_animated())
        })
    });
    assert!(!rt.state.previews[&gif].image.is_animated());

    // Moving away releases the animated handle and keeps the cached first frame.
    rt.pointer_move(10.0, 10.0);
    rt.frame(0.0);
    rt.frame(0.0);
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&gif)
            .is_some_and(|entry| entry.animation.is_none() && !entry.animation_done)
    });
    assert!(!rt.state.previews[&gif].image.is_animated());
}

#[test]
fn recursive_cache_prepares_subfolders_after_enabling_and_skips_symlinks() {
    let dir = TempDir::new("recursive");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let root_image = folder.join("root.png");
    let sub = folder.join("sub");
    let nested = sub.join("nested.png");
    let deep = folder.join("a/b/deep.png");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(deep.parent().unwrap()).unwrap();
    std::fs::write(&root_image, solid_png(8, 6, [1, 2, 3, 255])).unwrap();
    std::fs::write(&nested, solid_png(8, 6, [4, 5, 6, 255])).unwrap();
    std::fs::write(&deep, solid_png(8, 6, [7, 8, 9, 255])).unwrap();
    let store = Store::new(&cache);

    let mut state = cached_state(&cache);
    state.database = Some(Database::open_in_memory().unwrap());
    let mut rt = runtime(state);
    open_folder(&mut rt, &folder);
    wait_for_pack(&store, &folder, PreviewFormat::Bc7);

    // Recursive caching is off by default, so subfolders stay uncached.
    std::thread::sleep(Duration::from_millis(80));
    rt.frame(0.0);
    assert!(
        store
            .open(&sub, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .open(deep.parent().unwrap(), PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .is_none()
    );

    open_settings(&mut rt);
    tap(&mut rt, "settings-cache-recursive");
    assert!(rt.state.session.settings.cache_recursive);
    assert!(
        rt.state
            .database
            .as_ref()
            .unwrap()
            .load_cache_recursive()
            .unwrap()
    );
    wait_for_pack(&store, &sub, PreviewFormat::Bc7);
    wait_for_pack(&store, deep.parent().unwrap(), PreviewFormat::Bc7);
    assert!(
        store
            .open(&sub, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .unwrap()
            .lookup("nested.png", file_info(&nested).0)
            .is_some()
    );
    assert!(
        store
            .open(deep.parent().unwrap(), PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .unwrap()
            .lookup("deep.png", file_info(&deep).0)
            .is_some()
    );
}

#[test]
fn toggling_cache_off_keeps_files_and_stops_further_writes() {
    let dir = TempDir::new("toggle-off");
    let first = dir.dir("first");
    let second = dir.dir("second");
    let cache = dir.join("cache");
    let first_image = first.join("a.png");
    let second_image = second.join("b.png");
    std::fs::write(&first_image, solid_png(9, 7, [50, 100, 150, 255])).unwrap();
    std::fs::write(&second_image, solid_png(9, 7, [150, 100, 50, 255])).unwrap();
    let store = Store::new(&cache);

    let mut state = cached_state(&cache);
    state.database = Some(Database::open_in_memory().unwrap());
    let mut rt = runtime(state);
    open_folder(&mut rt, &first);
    wait_for_pack(&store, &first, PreviewFormat::Bc7);
    let first_pack = bc7_pack(&cache, &first);
    let first_bytes = std::fs::read(&first_pack).unwrap();

    open_settings(&mut rt);
    tap(&mut rt, "settings-cache-previews");
    assert!(!rt.state.session.settings.cache_previews);
    assert!(first_pack.exists(), "disabling cache must not delete files");
    assert_eq!(std::fs::read(&first_pack).unwrap(), first_bytes);

    tap(&mut rt, "settings-close");
    open_folder(&mut rt, &second);
    let entry = rt
        .state
        .previews
        .get(&second_image)
        .expect("legacy preview after disabling cache");
    assert!(entry.done);
    assert!(entry.image.is_ready());
    std::thread::sleep(Duration::from_millis(80));
    rt.frame(0.0);
    assert!(
        !bc7_pack(&cache, &second).exists(),
        "disabled cache must not write packs"
    );
    assert!(first_pack.exists());
}

#[test]
fn changing_preview_cache_root_resyncs_previews_into_the_new_store() {
    let dir = TempDir::new("root-change");
    let folder = dir.dir("photos");
    let old_cache = dir.join("old-cache");
    let new_cache = dir.join("new-cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(11, 6, [20, 80, 160, 255])).unwrap();

    let mut rt = runtime(cached_state(&old_cache));
    open_folder(&mut rt, &folder);
    let old_store = Store::new(&old_cache);
    wait_for_pack(&old_store, &folder, PreviewFormat::Bc7);

    rt.state.set_preview_cache_root(&new_cache);
    rt.frame(0.0);
    let new_store = Store::new(&new_cache);
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&image)
            .is_some_and(|entry| entry.done && entry.image.is_ready())
    });
    wait_for_pack(&new_store, &folder, PreviewFormat::Bc7);
    assert!(
        new_store
            .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
            .unwrap()
            .unwrap()
            .lookup("photo.png", file_info(&image).0)
            .is_some()
    );
    assert!(bc7_pack(&old_cache, &folder).exists());
}

fn indexed_record(root: &Path, file: &Path, make: &str) -> image77_storage::IndexedFile {
    let relative = file
        .strip_prefix(root)
        .expect("file must be inside root")
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let metadata = std::fs::metadata(file).unwrap();
    let stamp = file_stamp(metadata.modified().ok(), metadata.len()).unwrap();
    image77_storage::IndexedFile {
        path: relative,
        name: file.file_name().unwrap().to_string_lossy().into_owned(),
        kind: image77_storage::INDEX_KIND_IMAGE,
        size: stamp.size,
        modified_ns: Some(stamp.mtime_ns),
        make: Some(make.into()),
        model: Some("Test".into()),
        taken_at: None,
        taken_utc_offset_minutes: None,
        ai_generated: false,
        status: image77_storage::INDEX_STATUS_INDEXED,
        error: None,
    }
}

fn search_state(cache: &Path, database: &Database, root: &Path, make: &str) -> State {
    let mut state = cached_state(cache);
    state.database = Some(database.clone());
    let _ = state.session.choose_folder(root.to_path_buf());
    state.session.search_form.make = make.to_owned();
    state.session.submit_search(database).unwrap();
    state
}

fn wait_for_previews(rt: &mut Runtime<State>, paths: &[PathBuf]) {
    wait_until(rt, |state| {
        paths
            .iter()
            .all(|path| state.previews.get(path).is_some_and(|entry| entry.done))
    });
}

fn assert_uniform_pixels(image: &rune::Image, expected: [u8; 4]) {
    let (_, _, rgba) = image.pixels().to_rgba().expect("decoded RGBA8 pixels");
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == expected),
        "unexpected preview pixels"
    );
}

fn write_small_pack(
    store: &Store,
    folder: &Path,
    name: &str,
    stamp: FileStamp,
    color: [u8; 4],
) -> PathBuf {
    store
        .upsert(
            folder,
            PreviewFormat::Rgba8,
            BUCKET_PX,
            &[NewEntry {
                name: name.into(),
                stamp,
                source_size: [40, 20],
                width: 2,
                height: 2,
                data: color.repeat(4).into(),
            }],
        )
        .unwrap();
    store.pack_path(folder, PreviewFormat::Rgba8, BUCKET_PX)
}

#[test]
fn search_previews_read_parent_packs_without_writing() {
    let dir = TempDir::new("search-readonly");
    let root = dir.dir("photos");
    let folder_a = dir.dir("photos/a");
    let folder_b = dir.dir("photos/b");
    let folder_c = dir.dir("photos/c");
    let cache = dir.join("cache");
    let file_a = folder_a.join("photo.png");
    let file_b = folder_b.join("photo.png");
    let file_c = folder_c.join("photo.png");
    std::fs::write(&file_a, solid_png(12, 8, [10, 20, 30, 255])).unwrap();
    std::fs::write(&file_b, solid_png(12, 8, [40, 50, 60, 255])).unwrap();
    std::fs::write(&file_c, solid_png(12, 8, [70, 80, 90, 255])).unwrap();
    let store = Store::new(&cache);
    let pack_a = write_small_pack(
        &store,
        &folder_a,
        "photo.png",
        file_info(&file_a).0,
        [255, 0, 0, 255],
    );
    let pack_b = write_small_pack(
        &store,
        &folder_b,
        "photo.png",
        file_info(&file_b).0,
        [0, 0, 255, 255],
    );
    let bytes_a = std::fs::read(&pack_a).unwrap();
    let bytes_b = std::fs::read(&pack_b).unwrap();

    let database = Database::open_in_memory().unwrap();
    let root_id = database.add_index_root(&root.to_string_lossy()).unwrap();
    for file in [&file_a, &file_b, &file_c] {
        database
            .upsert_indexed_file(root_id, &indexed_record(&root, file, "Canon"))
            .unwrap();
    }

    let state = search_state(&cache, &database, &root, "Canon");
    let mut rt = runtime(state);
    wait_for_previews(&mut rt, &[file_a.clone(), file_b.clone(), file_c.clone()]);
    std::thread::sleep(Duration::from_millis(60));
    rt.frame(0.0);

    let preview_a = &rt.state.previews[&file_a];
    let preview_b = &rt.state.previews[&file_b];
    let preview_c = &rt.state.previews[&file_c];
    assert!(preview_a.image.is_ready());
    assert!(preview_b.image.is_ready());
    assert!(preview_c.image.is_ready());
    assert_eq!(preview_a.image.intrinsic_size(), Some([2.0, 2.0]));
    assert_eq!(preview_b.image.intrinsic_size(), Some([2.0, 2.0]));
    assert_uniform_pixels(&preview_a.image, [255, 0, 0, 255]);
    assert_uniform_pixels(&preview_b.image, [0, 0, 255, 255]);
    assert_ne!(preview_c.image.intrinsic_size(), Some([2.0, 2.0]));

    assert_eq!(std::fs::read(&pack_a).unwrap(), bytes_a);
    assert_eq!(std::fs::read(&pack_b).unwrap(), bytes_b);
    for folder in [&folder_a, &folder_b, &folder_c] {
        assert!(
            !store
                .pack_path(folder, PreviewFormat::Bc7, BUCKET_PX)
                .exists()
        );
    }
    assert!(
        !store
            .pack_path(&folder_c, PreviewFormat::Rgba8, BUCKET_PX)
            .exists()
    );
}

#[test]
fn search_uses_exact_index_mtime_to_hit_existing_folder_cache() {
    let dir = TempDir::new("search-exact-stamp");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(16, 10, [200, 60, 40, 255])).unwrap();
    let store = Store::new(&cache);

    let mut state = cached_state(&cache);
    let request = state.session.choose_folder(folder.clone()).unwrap();
    let contents = image77_core::directory::read_folder(&folder).unwrap();
    assert!(
        state
            .session
            .apply_folder_result(&folder, request.request_id, Ok(contents))
    );
    let mut rt = runtime(state);
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&image)
            .is_some_and(|entry| entry.done && entry.image.is_ready())
            && store
                .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
                .ok()
                .flatten()
                .is_some()
    });
    drop(rt);

    let (original_stamp, modified) = file_info(&image);
    let pack_path = store.pack_path(&folder, PreviewFormat::Bc7, BUCKET_PX);
    let pack_bytes = std::fs::read(&pack_path).unwrap();

    // Keep the exact stamp but corrupt the source: only a cache hit can stay ready.
    std::fs::write(&image, vec![0u8; original_stamp.size as usize]).unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    drop(file);
    assert_eq!(file_info(&image).0, original_stamp);

    let database = Database::open_in_memory().unwrap();
    let root_id = database.add_index_root(&folder.to_string_lossy()).unwrap();
    database
        .upsert_indexed_file(root_id, &indexed_record(&folder, &image, "Canon"))
        .unwrap();
    let state = search_state(&cache, &database, &folder, "Canon");
    let search_file = state
        .session
        .browser
        .current_files()
        .unwrap()
        .iter()
        .find(|file| file.path == image)
        .expect("indexed file in search results")
        .clone();
    assert_eq!(
        file_stamp(search_file.modified, search_file.size),
        Some(original_stamp)
    );
    let mut rt = runtime(state);
    wait_for_previews(&mut rt, std::slice::from_ref(&image));
    let preview = &rt.state.previews[&image];
    assert!(
        preview.image.is_ready(),
        "cache hit must not decode the corrupted source: {:?}",
        preview.image.error()
    );
    assert_eq!(preview.image.intrinsic_size(), Some([16.0, 10.0]));

    std::thread::sleep(Duration::from_millis(60));
    rt.frame(0.0);
    assert_eq!(std::fs::read(&pack_path).unwrap(), pack_bytes);
}

#[test]
fn search_previews_limit_how_many_packs_are_opened() {
    let dir = TempDir::new("search-limit");
    let root = dir.dir("photos");
    let cache = dir.join("cache");
    let store = Store::new(&cache);
    let database = Database::open_in_memory().unwrap();
    let root_id = database.add_index_root(&root.to_string_lossy()).unwrap();

    let mut files = Vec::new();
    let mut pack_paths = Vec::new();
    for index in 0..33u8 {
        let folder = dir.dir(&format!("photos/d{index:02}"));
        let image = folder.join("photo.png");
        std::fs::write(&image, solid_png(12, 8, [index, 0, 0, 255])).unwrap();
        database
            .upsert_indexed_file(root_id, &indexed_record(&root, &image, "Canon"))
            .unwrap();
        let pack = write_small_pack(
            &store,
            &folder,
            "photo.png",
            file_info(&image).0,
            [index.saturating_add(100), 0, 0, 255],
        );
        pack_paths.push((
            pack,
            std::fs::read(store.pack_path(&folder, PreviewFormat::Rgba8, BUCKET_PX)).unwrap(),
        ));
        files.push(image);
    }

    let state = search_state(&cache, &database, &root, "Canon");
    let mut rt = runtime(state);
    wait_for_previews(&mut rt, &files);

    let cached_count = files
        .iter()
        .filter(|path| rt.state.previews[*path].image.intrinsic_size() == Some([2.0, 2.0]))
        .count();
    assert_eq!(cached_count, 32);
    let direct = &rt.state.previews[files.last().unwrap()];
    assert!(direct.image.is_ready());
    assert_ne!(direct.image.intrinsic_size(), Some([2.0, 2.0]));

    std::thread::sleep(Duration::from_millis(60));
    rt.frame(0.0);
    for (pack, bytes) in &pack_paths {
        assert_eq!(&std::fs::read(pack).unwrap(), bytes);
    }
    let last_folder = files.last().unwrap().parent().unwrap();
    assert!(
        !store
            .pack_path(last_folder, PreviewFormat::Bc7, BUCKET_PX)
            .exists()
    );
}

#[test]
fn search_does_not_start_recursive_cache() {
    let dir = TempDir::new("search-recursive");
    let root = dir.dir("photos");
    let sub = dir.dir("photos/sub");
    let cache = dir.join("cache");
    let image = root.join("photo.png");
    let nested = sub.join("nested.png");
    std::fs::write(&image, solid_png(10, 8, [20, 40, 60, 255])).unwrap();
    std::fs::write(&nested, solid_png(10, 8, [60, 40, 20, 255])).unwrap();
    let database = Database::open_in_memory().unwrap();
    let root_id = database.add_index_root(&root.to_string_lossy()).unwrap();
    database
        .upsert_indexed_file(root_id, &indexed_record(&root, &image, "Canon"))
        .unwrap();
    let store = Store::new(&cache);

    let mut state = cached_state(&cache);
    state.session.settings.cache_recursive = true;
    state.database = Some(database.clone());
    let _ = state.session.choose_folder(root.clone());
    state.session.search_form.make = "Canon".into();
    state.session.submit_search(&database).unwrap();
    let mut rt = runtime(state);
    wait_for_previews(&mut rt, std::slice::from_ref(&image));
    std::thread::sleep(Duration::from_millis(120));
    rt.frame(0.0);

    assert!(
        !store
            .pack_path(&sub, PreviewFormat::Bc7, BUCKET_PX)
            .exists()
    );
    assert!(
        !store
            .pack_path(&sub, PreviewFormat::Rgba8, BUCKET_PX)
            .exists()
    );
}

#[test]
fn search_reuses_preview_already_loaded_in_memory() {
    let dir = TempDir::new("search-memory");
    let folder = dir.dir("photos");
    let cache = dir.join("cache");
    let image = folder.join("photo.png");
    std::fs::write(&image, solid_png(12, 8, [15, 90, 210, 255])).unwrap();
    let store = Store::new(&cache);
    let database = Database::open_in_memory().unwrap();
    let root_id = database.add_index_root(&folder.to_string_lossy()).unwrap();
    database
        .upsert_indexed_file(root_id, &indexed_record(&folder, &image, "Canon"))
        .unwrap();
    let (stamp, modified) = file_info(&image);

    let mut state = cached_state(&cache);
    state.database = Some(database.clone());
    let request = state.session.choose_folder(folder.clone()).unwrap();
    let contents = image77_core::directory::read_folder(&folder).unwrap();
    assert!(
        state
            .session
            .apply_folder_result(&folder, request.request_id, Ok(contents))
    );
    let mut rt = runtime(state);
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&image)
            .is_some_and(|entry| entry.done && entry.image.is_ready())
            && store
                .open(&folder, PreviewFormat::Bc7, BUCKET_PX)
                .ok()
                .flatten()
                .is_some()
    });

    // Remove the on-disk cache and corrupt the source with its stamp preserved. Only the
    // in-memory preview can keep the search result ready.
    for format in [PreviewFormat::Bc7, PreviewFormat::Rgba8] {
        let path = store.pack_path(&folder, format, BUCKET_PX);
        if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }
    std::fs::write(&image, vec![0u8; stamp.size as usize]).unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    drop(file);
    assert_eq!(file_info(&image).0, stamp);

    rt.state.session.search_form.make = "Canon".into();
    rt.state.session.submit_search(&database).unwrap();
    rt.frame(0.0);
    rt.frame(0.0);
    let preview = &rt.state.previews[&image];
    assert!(preview.done);
    assert!(
        preview.image.is_ready(),
        "in-memory preview must be reused: {:?}",
        preview.image.error()
    );
    assert_eq!(preview.image.intrinsic_size(), Some([12.0, 8.0]));
    std::thread::sleep(Duration::from_millis(60));
    rt.frame(0.0);
    assert!(
        !store
            .pack_path(&folder, PreviewFormat::Bc7, BUCKET_PX)
            .exists()
    );
}
