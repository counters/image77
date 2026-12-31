//! Integration tests for the Rune view, folder picker, and browser flow.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use image77_core::browser::SidebarTab;
use image77_core::directory::format_size;
use image77_core::index::IndexPhase;
use image77_core::tree::{LoadState, row_key as tree_row_key};
use image77_gui::app::{ExifState, State, WINDOW_SIZE, poll};
use image77_gui::view::view;
use image77_storage::Database;
use rune::{Env, FileDialogKind, Key, KeyEvent, Mods, Runtime};

const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5, 0x1c, 0x0c,
    0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00,
    0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

fn runtime(dark: bool) -> Runtime<State> {
    let mut rt = Runtime::new(
        State::default(),
        view,
        WINDOW_SIZE,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.poll = Some(poll);
    rt
}

fn tree_toggle_key(path: &std::path::Path) -> String {
    format!("{}:toggle", tree_row_key(path))
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} must be present"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn wait_until(rt: &mut Runtime<State>, mut ready: impl FnMut(&State) -> bool) {
    for _ in 0..400 {
        rt.frame(0.0);
        if ready(&rt.state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for background work");
}

fn element_text(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

fn wait_for_text(rt: &mut Runtime<State>, key: &str, needle: &str) {
    for _ in 0..400 {
        rt.frame(0.0);
        if element_text(rt, key).is_some_and(|text| text.contains(needle)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {needle:?} in {key}");
}

fn wait_for_element(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..400 {
        rt.frame(0.0);
        if rt.find(key).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for element {key}");
}

fn open_key_dialog(rt: &mut Runtime<State>, path: &std::path::Path) {
    rt.frame(0.0);
    tap(rt, "open-folder");
    rt.resolve_file_dialog(Some(path.to_path_buf())).unwrap();
    wait_until(rt, |state| state.current_files().is_some());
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

fn double_tap(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..2 {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("{key} must be present"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }
}

fn key_event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(key_event(key));
    rt.frame(0.0);
}

/// Moves the pointer to the center of `key` and lets the hover handlers settle.
fn hover_element(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} must be present"));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    let mut crc_input = Vec::from(*kind);
    crc_input.extend_from_slice(data);
    chunk.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    chunk
}

fn png_with_exif(tiff: &[u8]) -> Vec<u8> {
    let mut png = Vec::from(&PNG_1X1[..33]);
    png.extend_from_slice(&png_chunk(b"eXIf", tiff));
    png.extend_from_slice(&PNG_1X1[33..]);
    png
}

fn png_with_text(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(text.as_bytes());
    let mut png = Vec::from(&PNG_1X1[..33]);
    png.extend_from_slice(&png_chunk(b"tEXt", &data));
    png.extend_from_slice(&PNG_1X1[33..]);
    png
}

enum ExifValue {
    Short(u16),
    Long(u32),
    Ascii(&'static str),
    Rational(u32, u32),
}

fn append_ifd(bytes: &mut Vec<u8>, entries: &[(u16, ExifValue)], next_ifd: u32) -> usize {
    let start = bytes.len();
    let ifd_size = 2 + entries.len() * 12 + 4;
    let mut extra_cursor = start + ifd_size;
    let mut extra = Vec::new();
    bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, value) in entries {
        let (typ, count, inline, data): (u16, u32, Option<[u8; 4]>, Vec<u8>) = match value {
            ExifValue::Short(value) => {
                let mut inline = [0u8; 4];
                inline[..2].copy_from_slice(&value.to_le_bytes());
                (3, 1, Some(inline), Vec::new())
            }
            ExifValue::Long(value) => (4, 1, Some(value.to_le_bytes()), Vec::new()),
            ExifValue::Ascii(text) => {
                let mut data = text.as_bytes().to_vec();
                data.push(0);
                let count = data.len() as u32;
                (2, count, None, data)
            }
            ExifValue::Rational(num, den) => {
                let mut data = Vec::new();
                data.extend_from_slice(&num.to_le_bytes());
                data.extend_from_slice(&den.to_le_bytes());
                (5, 1, None, data)
            }
        };
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&typ.to_le_bytes());
        bytes.extend_from_slice(&count.to_le_bytes());
        if let Some(inline) = inline {
            bytes.extend_from_slice(&inline);
        } else {
            bytes.extend_from_slice(&(extra_cursor as u32).to_le_bytes());
            extra.extend_from_slice(&data);
            extra_cursor += data.len();
        }
    }
    bytes.extend_from_slice(&next_ifd.to_le_bytes());
    bytes.extend_from_slice(&extra);
    start
}

fn sample_exif_tiff() -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes());
    let ifd0 = append_ifd(
        &mut tiff,
        &[
            (0x010F, ExifValue::Ascii("Acme")),
            (0x0110, ExifValue::Ascii("Acme Camera X")),
            (0x8769, ExifValue::Long(0)),
        ],
        0,
    );
    let exif_ifd = tiff.len();
    tiff[ifd0 + 2 + 2 * 12 + 8..ifd0 + 2 + 2 * 12 + 12]
        .copy_from_slice(&(exif_ifd as u32).to_le_bytes());
    append_ifd(
        &mut tiff,
        &[
            (0x829A, ExifValue::Rational(1, 125)),
            (0x829D, ExifValue::Rational(28, 10)),
            (0x8827, ExifValue::Short(400)),
            (0x9003, ExifValue::Ascii("2024:05:06 07:08:09")),
            (0x920A, ExifValue::Rational(50, 1)),
            (0xA002, ExifValue::Long(1)),
            (0xA003, ExifValue::Long(1)),
            (0xA434, ExifValue::Ascii("Acme 50mm")),
        ],
        0,
    );
    tiff
}

struct TempFolder {
    path: PathBuf,
}

impl TempFolder {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("image77-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn button_opens_folder_dialog_and_shows_the_chosen_path() {
    let mut rt = runtime(true);
    rt.frame(0.0);
    assert!(rt.state.session.browser.selected.is_none());
    assert!(rt.find("selection").is_none());
    assert!(rt.find("change-folder").is_none());

    tap(&mut rt, "open-folder");

    let (kind, _) = rt.file_dialog().expect("button must request a file dialog");
    assert_eq!(kind, FileDialogKind::Folder);
    assert!(rt.state.picking);

    let chosen = PathBuf::from("/home/aleksey/Pictures/Reference Photos");
    rt.resolve_file_dialog(Some(chosen.clone()))
        .expect("dialog must accept the chosen path");
    rt.frame(0.0);

    assert_eq!(
        rt.state.session.browser.selected.as_deref(),
        Some(chosen.as_path())
    );
    assert!(rt.state.session.browser.error.is_none());
    assert!(!rt.state.picking);
    assert!(rt.file_dialog().is_none());
    assert!(rt.find("selected-path").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
    assert!(rt.find("change-folder").is_none());
    assert!(rt.find("open-folder").is_none());
}

#[test]
fn cancel_keeps_the_previous_selection() {
    let mut rt = runtime(false);
    rt.frame(0.0);

    tap(&mut rt, "open-folder");
    let chosen = PathBuf::from("/tmp/photo-library");
    rt.resolve_file_dialog(Some(chosen.clone())).unwrap();
    rt.frame(0.0);

    change_folder(&mut rt);
    assert!(!rt.state.menu_open);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.0);

    assert_eq!(rt.state.session.browser.selected, Some(chosen));
    assert!(rt.state.session.browser.error.is_none());
    assert!(!rt.state.picking);
    assert!(rt.file_dialog().is_none());
    assert!(rt.find("main-menu-trigger").is_some());
}

#[test]
fn cancel_keeps_the_previous_error() {
    let mut rt = runtime(false);
    rt.state.session.browser.error = Some("portal unavailable".into());
    rt.frame(0.0);
    assert!(rt.find("error").is_some());

    tap(&mut rt, "open-folder");
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.0);

    assert_eq!(
        rt.state.session.browser.error.as_deref(),
        Some("portal unavailable")
    );
    assert!(rt.state.session.browser.selected.is_none());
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
fn browsing_shows_tree_level_files_raw_placeholder_and_selection() {
    let folder = TempFolder::new("browser");
    let nested = folder.path.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let image = folder.path.join("a.png");
    let raw = folder.path.join("shot.CR3");
    std::fs::write(&image, PNG_1X1).unwrap();
    std::fs::write(&raw, [0u8; 8]).unwrap();
    std::fs::write(folder.path.join("notes.txt"), b"ignored").unwrap();
    let nested_image = nested.join("sub.png");
    std::fs::write(&nested_image, PNG_1X1).unwrap();

    let mut rt = runtime(true);
    rt.frame(0.0);
    tap(&mut rt, "open-folder");
    rt.resolve_file_dialog(Some(folder.path.clone())).unwrap();
    wait_until(&mut rt, |state| state.current_files().is_some());
    rt.frame(0.0);

    assert!(rt.find("main-menu-trigger").is_some());
    assert!(rt.find("change-folder").is_none());
    assert!(rt.find("selected-path").is_some());
    assert!(rt.find(&tree_row_key(&folder.path)).is_some());
    assert!(rt.find(&tree_row_key(&nested)).is_some());

    let labels: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.label)
        .collect();
    assert!(labels.iter().any(|label| label == "a.png, Image"));
    assert!(labels.iter().any(|label| label == "shot.CR3, RAW"));
    assert!(!labels.iter().any(|label| label.contains("notes.txt")));

    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect();
    assert!(texts.iter().any(|text| text == "RAW"));
    assert!(texts.iter().any(|text| text == "CR3"));

    tap(&mut rt, &tree_row_key(&nested));
    wait_until(&mut rt, |state| {
        state
            .current_files()
            .is_some_and(|files| files.len() == 1 && files[0].name == "sub.png")
    });
    rt.frame(0.0);
    assert!(element_text(&rt, "selected-path").is_some_and(|path| {
        std::path::Path::new(path.trim_start_matches('\u{2026}'))
            .file_name()
            .and_then(|name| name.to_str())
            == Some("nested")
    }));
    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.label.as_deref() == Some("sub.png, Image"))
    );

    tap(&mut rt, &tree_row_key(&folder.path));
    wait_until(&mut rt, |state| {
        state.current_files().is_some_and(|files| files.len() == 2)
    });
    rt.frame(0.0);
    assert!(element_text(&rt, "selected-path").is_some_and(|path| {
        std::path::Path::new(path.trim_start_matches('\u{2026}'))
            .file_name()
            .and_then(|name| name.to_str())
            == folder.path.file_name().and_then(|name| name.to_str())
    }));

    tap(&mut rt, &image77_core::tree::file_key(&image));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.browser.selected_file.as_deref(),
        Some(image.as_path())
    );

    tap(&mut rt, &image77_core::tree::file_key(&raw));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.browser.selected_file.as_deref(),
        Some(raw.as_path())
    );
}

#[test]
fn clicking_a_directory_opens_it_without_toggling_children() {
    let folder = TempFolder::new("tree-open");
    let nested = folder.path.join("nested");
    let deep = nested.join("deep");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(folder.path.join("root.png"), PNG_1X1).unwrap();
    std::fs::write(nested.join("inside.png"), PNG_1X1).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&nested)).is_some());
    assert!(rt.find(&tree_row_key(&deep)).is_none());

    tap(&mut rt, &tree_row_key(&nested));
    wait_until(&mut rt, |state| {
        state.tree().is_some_and(|tree| {
            tree.node(&nested)
                .is_some_and(|node| !node.expanded && node.state == LoadState::Loaded)
        })
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );
    assert!(rt.find(&tree_row_key(&deep)).is_none());
    assert!(
        rt.state
            .current_files()
            .is_some_and(|files| files.len() == 1 && files[0].name == "inside.png")
    );

    rt.frame(1.0);
    tap(&mut rt, &tree_row_key(&nested));
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_none());

    tap(&mut rt, &tree_row_key(&folder.path));
    wait_until(&mut rt, |state| {
        state
            .current_files()
            .is_some_and(|files| files.len() == 1 && files[0].name == "root.png")
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );
    assert!(rt.find(&tree_row_key(&nested)).is_some());
    assert!(
        rt.state
            .tree()
            .is_some_and(|tree| tree.node(&nested).is_some_and(|node| !node.expanded))
    );
}

#[test]
fn selecting_a_unicode_tree_directory_keeps_the_tree_layout_stable() {
    let folder = TempFolder::new("tree-bold-layout");
    let nested = folder.path.join("фото-с-длинным-названием");
    std::fs::create_dir_all(&nested).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.frame(0.0);
    let row_before = rt
        .find(&tree_row_key(&nested))
        .expect("tree row is visible");
    let tree_before = rt.find("directory-tree").expect("tree is visible");
    let tabs_before = rt.find("sidebar-tabs").expect("tabs are visible");

    tap(&mut rt, &tree_row_key(&nested));
    wait_until(&mut rt, |state| {
        state
            .tree()
            .and_then(|tree| tree.node(&nested))
            .is_some_and(|node| node.state == LoadState::Loaded)
    });
    rt.frame(0.0);

    assert_eq!(rt.find(&tree_row_key(&nested)), Some(row_before));
    assert_eq!(rt.find("directory-tree"), Some(tree_before));
    assert_eq!(rt.find("sidebar-tabs"), Some(tabs_before));
}

#[test]
fn double_clicking_a_directory_toggles_its_children() {
    let folder = TempFolder::new("tree-toggle");
    let nested = folder.path.join("nested");
    let deep = nested.join("deep");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(folder.path.join("root.png"), PNG_1X1).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&nested)).is_some());
    assert!(rt.find(&tree_row_key(&deep)).is_none());

    double_tap(&mut rt, &tree_row_key(&nested));
    wait_until(&mut rt, |state| {
        state.tree().is_some_and(|tree| {
            tree.node(&nested)
                .is_some_and(|node| node.expanded && node.state == LoadState::Loaded)
        })
    });
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_some());
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );

    double_tap(&mut rt, &tree_row_key(&nested));
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_none());
    assert!(
        rt.state
            .tree()
            .is_some_and(|tree| tree.node(&nested).is_some_and(|node| !node.expanded))
    );
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );

    double_tap(&mut rt, &tree_row_key(&nested));
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_some());
}

#[test]
fn clicking_the_tree_arrow_toggles_and_opens_the_directory() {
    let folder = TempFolder::new("tree-arrow");
    let nested = folder.path.join("nested");
    let deep = nested.join("deep");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(folder.path.join("root.png"), PNG_1X1).unwrap();
    std::fs::write(nested.join("inside.png"), PNG_1X1).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.frame(0.0);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );

    tap(&mut rt, &tree_toggle_key(&nested));
    wait_until(&mut rt, |state| {
        state.tree().is_some_and(|tree| {
            tree.node(&nested)
                .is_some_and(|node| node.expanded && node.state == LoadState::Loaded)
        })
    });
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_some());
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );
    assert!(
        rt.state
            .current_files()
            .is_some_and(|files| files.len() == 1 && files[0].name == "inside.png")
    );

    tap(&mut rt, &tree_toggle_key(&nested));
    rt.frame(0.0);
    assert!(rt.find(&tree_row_key(&deep)).is_none());
    assert!(
        rt.state
            .tree()
            .is_some_and(|tree| tree.node(&nested).is_some_and(|node| !node.expanded))
    );
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );
}

#[test]
fn enter_opens_the_focused_tree_directory_without_expanding_it() {
    let folder = TempFolder::new("tree-enter");
    let nested = folder.path.join("nested");
    let deep = nested.join("deep");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(nested.join("inside.png"), PNG_1X1).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.update(|_, tx| tx.focus(tree_row_key(&nested), true));
    rt.frame(0.0);

    press_key(&mut rt, Key::Enter);
    wait_until(&mut rt, |state| {
        state.tree().is_some_and(|tree| {
            tree.node(&nested)
                .is_some_and(|node| !node.expanded && node.state == LoadState::Loaded)
        })
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );
    assert!(rt.find(&tree_row_key(&deep)).is_none());
}

#[test]
fn arrow_keys_navigate_expand_and_collapse_tree_directories() {
    let folder = TempFolder::new("tree-keys");
    let alpha = folder.path.join("alpha");
    let deep = alpha.join("deep");
    let beta = folder.path.join("beta");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::create_dir_all(&beta).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    let root_key = tree_row_key(&folder.path);
    rt.update(|_, tx| tx.focus(root_key, true));
    rt.frame(0.0);

    // Navigation expectations come from the tree state, so the test stays
    // independent of how the application orders its children.
    let children: Vec<PathBuf> = rt
        .state
        .tree()
        .and_then(|tree| tree.node(&folder.path))
        .expect("the loaded root must expose its children")
        .children
        .iter()
        .map(|child| child.path.clone())
        .collect();
    assert_eq!(children.len(), 2);
    let first = children[0].as_path();
    let second = children[1].as_path();

    press_key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(first)
    );
    press_key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(second)
    );
    press_key(&mut rt, Key::Up);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(first)
    );
    press_key(&mut rt, Key::Up);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );
    press_key(&mut rt, Key::Up);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );

    press_key(&mut rt, Key::Down);
    press_key(&mut rt, Key::Right);
    wait_until(&mut rt, |state| {
        state.tree().is_some_and(|tree| {
            tree.node(first)
                .is_some_and(|node| node.expanded && node.state == LoadState::Loaded)
        })
    });
    rt.frame(0.0);
    let nested = rt
        .state
        .tree()
        .and_then(|tree| tree.node(first))
        .and_then(|node| node.children.first())
        .expect("the expanded directory must contain a child row")
        .path
        .clone();
    assert!(rt.find(&tree_row_key(&nested)).is_some());

    press_key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(nested.as_path())
    );
    press_key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(second)
    );
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Up);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(first)
    );

    press_key(&mut rt, Key::Left);
    assert!(rt.find(&tree_row_key(&nested)).is_none());
    assert!(
        rt.state
            .tree()
            .is_some_and(|tree| tree.node(first).is_some_and(|node| !node.expanded))
    );
    press_key(&mut rt, Key::Right);
    assert!(rt.find(&tree_row_key(&nested)).is_some());

    press_key(&mut rt, Key::Left);
    press_key(&mut rt, Key::Left);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );
    press_key(&mut rt, Key::Left);
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(folder.path.as_path())
    );
}

#[test]
fn tall_directory_tree_scrolls_and_keeps_keyboard_selection_visible() {
    let folder = TempFolder::new("tree-scroll");
    for index in 0..80 {
        std::fs::create_dir_all(folder.path.join(format!("dir-{index:02}"))).unwrap();
    }

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    rt.frame(0.0);
    assert!(
        rt.scroll_max_f64("sidebar-tree-scroll")
            .is_some_and(|(_, max_y)| max_y > 0.0)
    );
    assert!(rt.scroll_max_f64("sidebar").is_none());
    let menu_before = rt.find("menu-layer").expect("menu row must be visible");
    let tabs_before = rt.find("sidebar-tabs").expect("tabs must be visible");

    let expected = rt
        .state
        .tree()
        .and_then(|tree| tree.visible_rows().get(60).map(|row| row.path.clone()))
        .expect("folder must contain 80 visible child rows");
    rt.update(|_, tx| tx.focus(tree_row_key(&folder.path), true));
    rt.frame(0.0);
    for _ in 0..60 {
        press_key(&mut rt, Key::Down);
    }
    for _ in 0..60 {
        if rt
            .scroll_offset_f64("sidebar-tree-scroll")
            .is_some_and(|(_, offset_y)| offset_y > 0.0)
        {
            break;
        }
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.tree().and_then(|tree| tree.selected()),
        Some(expected.as_path())
    );
    assert!(
        rt.scroll_offset_f64("sidebar-tree-scroll")
            .is_some_and(|(_, offset_y)| offset_y > 0.0)
    );
    assert_eq!(rt.find("menu-layer"), Some(menu_before));
    assert_eq!(rt.find("sidebar-tabs"), Some(tabs_before));
}

#[test]
fn failed_folder_read_is_shown_without_overwriting_the_selection() {
    let missing = PathBuf::from("/tmp/image77-folder-that-does-not-exist");
    let mut rt = runtime(false);
    rt.frame(0.0);
    tap(&mut rt, "open-folder");
    rt.resolve_file_dialog(Some(missing.clone())).unwrap();
    wait_until(&mut rt, |state| {
        matches!(
            state.current_state(),
            Some(image77_core::tree::LoadState::Failed(_))
        )
    });
    rt.frame(0.0);

    assert_eq!(
        rt.state.session.browser.selected.as_deref(),
        Some(missing.as_path())
    );
    assert!(rt.state.session.browser.error.is_none());
    assert!(rt.find("thumb-error").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
}

#[test]
fn thumbnail_previews_are_retained_until_decoded() {
    let folder = TempFolder::new("thumbnail-retained");
    let image = folder.path.join("a.png");
    std::fs::write(&image, PNG_1X1).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    wait_until(&mut rt, |state| state.current_files().is_some());
    rt.frame(0.0);

    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&image)
            .is_some_and(|entry| entry.done && entry.image.is_ready())
    });

    let entry = rt
        .state
        .previews
        .get(&image)
        .expect("preview entry must exist");
    assert!(entry.done);
    assert!(entry.image.is_ready());
}

#[test]
fn thumbnail_grid_scrolls_only_when_files_overflow() {
    let many = TempFolder::new("thumbnail-scroll-many");
    for index in 0..80 {
        std::fs::write(many.path.join(format!("img-{index:03}.png")), PNG_1X1).unwrap();
    }

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &many.path);
    wait_until(&mut rt, |state| state.current_files().is_some());
    rt.frame(0.0);
    assert!(
        rt.scroll_max_f64("thumb-scroll")
            .is_some_and(|(_, max_y)| max_y > 0.0),
        "the thumbnail viewport must scroll when files overflow"
    );

    let few = TempFolder::new("thumbnail-scroll-few");
    std::fs::write(few.path.join("single.png"), PNG_1X1).unwrap();
    change_folder(&mut rt);
    rt.resolve_file_dialog(Some(few.path.clone())).unwrap();
    wait_until(&mut rt, |state| {
        state.current_files().is_some_and(|files| files.len() == 1)
    });
    rt.frame(0.0);
    assert!(
        rt.scroll_max_f64("thumb-scroll")
            .is_some_and(|(_, max_y)| max_y == 0.0),
        "the thumbnail viewport must not scroll when files fit"
    );
}

#[test]
fn single_click_shows_image_details_in_the_status_bar() {
    let folder = TempFolder::new("status-bar");
    let image = folder.path.join("a.png");
    let raw = folder.path.join("shot.CR3");
    std::fs::write(&image, PNG_1X1).unwrap();
    std::fs::write(&raw, [0u8; 8]).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    assert_eq!(element_text(&rt, "status-text").as_deref(), Some("2 items"));

    tap(&mut rt, &image77_core::tree::file_key(&image));
    rt.frame(0.0);
    let details = element_text(&rt, "status-text").expect("status details must be shown");
    assert!(details.contains("a.png"), "{details}");
    assert!(
        details.contains(&format_size(PNG_1X1.len() as u64)),
        "{details}"
    );
    assert!(details.contains("PNG image"), "{details}");
    wait_for_text(&mut rt, "status-text", "1 \u{00d7} 1 px");
    let details = element_text(&rt, "status-text").unwrap();
    assert!(details.contains("1 \u{00d7} 1 px"), "{details}");
    let status = rt
        .elements()
        .into_iter()
        .find(|element| element.role == "status")
        .expect("status bar must have an accessible status role");
    assert_eq!(status.label.as_deref(), Some(details.as_str()));

    tap(&mut rt, &image77_core::tree::file_key(&raw));
    rt.frame(0.0);
    let details = element_text(&rt, "status-text").expect("RAW details must be shown");
    assert!(details.contains("shot.CR3"), "{details}");
    assert!(details.contains(&format_size(8)), "{details}");
    assert!(details.contains("CR3 RAW"), "{details}");
    assert!(!details.contains("px"), "{details}");
    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("RAW"))
    );
}

#[test]
fn double_click_opens_fullscreen_viewer_with_exif_and_keyboard_closes_it() {
    let folder = TempFolder::new("viewer");
    let image = folder.path.join("photo.png");
    let raw = folder.path.join("shot.CR3");
    std::fs::write(&image, png_with_exif(&sample_exif_tiff())).unwrap();
    std::fs::write(&raw, [0u8; 8]).unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);

    let image_key = image77_core::tree::file_key(&image);
    double_tap(&mut rt, &image_key);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(image.as_path())
    );
    assert!(rt.find("viewer").is_some());
    assert!(rt.find("app-header").is_none());
    assert!(rt.find("main-menu-trigger").is_none());
    assert!(rt.find("current-path").is_none());
    assert!(rt.find("viewer-toolbar").is_none());
    assert!(rt.find("viewer-back").is_none());
    assert!(rt.find("viewer-panel").is_some());
    assert!(rt.find("viewer-exif").is_some());
    assert!(rt.find("status-bar").is_none());
    assert!(rt.find("change-folder").is_none());
    hover_element(&mut rt, "viewer-image-frame");
    assert!(rt.find("viewer-back").is_some());

    wait_until(&mut rt, |state| {
        matches!(
            state.session.viewer.as_ref().map(|viewer| &viewer.exif),
            Some(ExifState::Ready(_))
        )
    });
    wait_for_text(&mut rt, "exif-camera", "Acme Camera X");
    assert_eq!(element_text(&rt, "exif-lens").as_deref(), Some("Acme 50mm"));
    assert_eq!(
        element_text(&rt, "exif-date").as_deref(),
        Some("2024-05-06 07:08:09")
    );
    assert_eq!(
        element_text(&rt, "exif-exposure").as_deref(),
        Some("1/125 s")
    );
    assert_eq!(element_text(&rt, "exif-aperture").as_deref(), Some("f/2.8"));
    assert_eq!(element_text(&rt, "exif-iso").as_deref(), Some("ISO 400"));
    assert_eq!(element_text(&rt, "exif-focal").as_deref(), Some("50 mm"));
    wait_for_text(&mut rt, "viewer-dimensions", "1 \u{00d7} 1 px");
    wait_for_element(&mut rt, "viewer-image");

    tap(&mut rt, "viewer-back");
    assert!(rt.state.session.viewer.is_none());
    assert!(rt.find("status-bar").is_some());
    assert!(rt.find("app-header").is_none());
    assert!(rt.find("menu-layer").is_some());
    assert!(rt.find("main-menu-trigger").is_some());
    assert!(rt.find("current-path").is_some());
    assert!(rt.find("change-folder").is_none());

    rt.update(|_, tx| tx.focus(image_key.clone(), true));
    rt.frame(0.0);
    rt.key(key_event(Key::Enter));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(image.as_path())
    );
    rt.key(key_event(Key::Backspace));
    rt.frame(0.0);
    assert!(rt.state.session.viewer.is_none());

    rt.update(|_, tx| tx.focus(image_key, true));
    rt.frame(0.0);
    rt.key(key_event(Key::Enter));
    rt.frame(0.0);
    assert!(rt.state.session.viewer.is_some());
    rt.key(key_event(Key::Escape));
    rt.frame(0.0);
    assert!(rt.state.session.viewer.is_none());

    let raw_key = image77_core::tree::file_key(&raw);
    rt.update(|_, tx| tx.focus(raw_key, true));
    rt.frame(0.0);
    rt.key(key_event(Key::Enter));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(raw.as_path())
    );
    wait_until(&mut rt, |state| {
        matches!(
            state.session.viewer.as_ref().map(|viewer| &viewer.exif),
            Some(ExifState::Ready(_))
        )
    });
    rt.frame(0.0);
    assert!(rt.find("viewer-image").is_none());
    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("Preview is not supported yet"))
    );
    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("No metadata"))
    );
    rt.key(key_event(Key::Escape));
    rt.frame(0.0);
    assert!(rt.state.session.viewer.is_none());
}

#[test]
fn viewer_shows_ai_generation_metadata() {
    let folder = TempFolder::new("viewer-ai");
    let image = folder.path.join("ai.png");
    std::fs::write(
        &image,
        png_with_text(
            "parameters",
            "a porcelain whale in a meadow\nNegative prompt: \nSteps: 20, Model: dir/sample_ui_model.safetensors",
        ),
    )
    .unwrap();

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    double_tap(&mut rt, &image77_core::tree::file_key(&image));
    wait_until(&mut rt, |state| {
        matches!(
            state.session.viewer.as_ref().map(|viewer| &viewer.exif),
            Some(ExifState::Ready(_))
        )
    });
    rt.frame(0.0);

    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some("Metadata"))
    );
    assert_eq!(
        element_text(&rt, "exif-prompt").as_deref(),
        Some("a porcelain whale in a meadow")
    );
    assert_eq!(
        element_text(&rt, "exif-negative-prompt").as_deref(),
        Some("\u{2014}")
    );
    assert_eq!(
        element_text(&rt, "exif-model").as_deref(),
        Some("sample_ui_model")
    );
    assert!(rt.find("exif-camera").is_none());

    press_key(&mut rt, Key::Escape);
    assert!(rt.state.session.viewer.is_none());
}

#[test]
fn viewer_arrows_and_buttons_navigate_without_wrapping() {
    let folder = TempFolder::new("viewer-navigation");
    for name in ["a.png", "b.png", "c.png"] {
        std::fs::write(folder.path.join(name), PNG_1X1).unwrap();
    }

    let mut rt = runtime(true);
    open_key_dialog(&mut rt, &folder.path);
    let files = rt
        .state
        .current_files()
        .expect("folder must be loaded")
        .to_vec();
    assert_eq!(files.len(), 3);
    let first = files[0].clone();
    let middle = files[1].clone();
    let last = files[2].clone();

    double_tap(&mut rt, &image77_core::tree::file_key(&middle.path));
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(middle.path.as_path())
    );

    // The viewer hides the application header and menu entirely.
    assert!(rt.find("app-header").is_none());
    assert!(rt.find("main-menu-trigger").is_none());

    // The navigation and back buttons stay hidden until the pointer hovers the image frame.
    assert!(rt.find("viewer-previous").is_none());
    assert!(rt.find("viewer-next").is_none());
    assert!(rt.find("viewer-back").is_none());

    // Arrow keys work while the buttons are hidden and do not wrap at the edges.
    press_key(&mut rt, Key::Right);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(last.path.as_path())
    );
    press_key(&mut rt, Key::Right);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(last.path.as_path())
    );

    // Hovering reveals the back button and only the directions with a neighbor file.
    hover_element(&mut rt, "viewer-image-frame");
    assert!(rt.find("viewer-back").is_some());
    assert!(rt.find("viewer-previous").is_some());
    assert!(rt.find("viewer-next").is_none());

    tap(&mut rt, "viewer-previous");
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(middle.path.as_path())
    );
    assert!(rt.find("viewer-previous").is_some());
    assert!(rt.find("viewer-next").is_some());

    press_key(&mut rt, Key::Left);
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(first.path.as_path())
    );
    assert!(rt.find("viewer-previous").is_none());
    assert!(rt.find("viewer-next").is_some());

    tap(&mut rt, "viewer-next");
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(middle.path.as_path())
    );
    tap(&mut rt, "viewer-next");
    assert_eq!(
        rt.state.session.viewer.as_ref().map(|viewer| viewer.path()),
        Some(last.path.as_path())
    );
    assert!(rt.find("viewer-next").is_none());

    // Moving the pointer away from the image frame hides the buttons again.
    hover_element(&mut rt, "viewer-panel");
    assert!(rt.find("viewer-previous").is_none());
    assert!(rt.find("viewer-next").is_none());
    assert!(rt.find("viewer-back").is_none());
}

#[test]
fn search_consent_can_be_declined_or_enabled_and_is_persisted() {
    let folder = TempFolder::new("search-consent");
    std::fs::write(folder.path.join("photo.png"), PNG_1X1).unwrap();
    let database = Database::open_in_memory().unwrap();
    let mut rt = runtime(true);
    rt.state.database = Some(database.clone());
    rt.state.session.attach_index(&database, Arc::new(|| {}));
    open_key_dialog(&mut rt, &folder.path);

    tap(&mut rt, "sidebar-tab-search");
    assert_eq!(rt.state.session.sidebar_tab, SidebarTab::Search);
    assert!(rt.find("sidebar-search-scroll").is_some());
    assert!(rt.find("sidebar-tree-scroll").is_none());
    assert!(rt.find("indexing-consent-dialog").is_some());
    assert!(rt.find("search-form").is_none());
    assert!(rt.elements().iter().any(|element| {
        element.text.as_deref().is_some_and(|text| {
            text.contains(&folder.path.to_string_lossy().into_owned())
                && text.contains("indexed folders")
                && text.contains("Settings")
        })
    }));

    rt.pointer_down(4.0, 4.0);
    rt.pointer_up(4.0, 4.0);
    rt.frame(0.0);
    assert!(rt.find("indexing-consent-dialog").is_some());
    assert_eq!(rt.state.session.sidebar_tab, SidebarTab::Search);

    press_key(&mut rt, Key::Escape);
    assert!(rt.find("indexing-consent-dialog").is_some());
    assert_eq!(rt.state.session.sidebar_tab, SidebarTab::Search);

    tap(&mut rt, "close");
    assert_eq!(rt.state.session.sidebar_tab, SidebarTab::Tree);
    assert!(rt.find("directory-tree").is_some());
    assert!(rt.find("indexing-consent-dialog").is_none());
    assert!(
        database
            .covering_index_root(&folder.path.to_string_lossy())
            .unwrap()
            .is_none()
    );

    tap(&mut rt, "sidebar-tab-search");
    assert!(rt.find("indexing-consent-dialog").is_some());
    tap(&mut rt, "indexing-decline");
    assert_eq!(rt.state.session.sidebar_tab, SidebarTab::Tree);
    assert!(rt.find("directory-tree").is_some());
    assert!(rt.find("indexing-consent-dialog").is_none());
    assert!(
        database
            .covering_index_root(&folder.path.to_string_lossy())
            .unwrap()
            .is_none()
    );

    tap(&mut rt, "sidebar-tab-search");
    tap(&mut rt, "indexing-enable");
    assert!(
        database
            .covering_index_root(&folder.path.to_string_lossy())
            .unwrap()
            .is_some()
    );
    assert!(rt.find("search-form").is_some());
    assert!(rt.find("indexing-consent-dialog").is_none());
    wait_until(&mut rt, |state| {
        state
            .session
            .index_status()
            .is_some_and(|status| status.phase == IndexPhase::Finished)
    });
    rt.frame(0.0);
    assert!(rt.find("indexing-status").is_none());
}

#[test]
fn search_form_filters_results_and_reports_database_errors() {
    let folder = TempFolder::new("search-results");
    let photo = folder.path.join("photo.png");
    std::fs::write(&photo, png_with_exif(&sample_exif_tiff())).unwrap();
    std::fs::write(folder.path.join("plain.png"), PNG_1X1).unwrap();
    let database = Database::open_in_memory().unwrap();
    database
        .add_index_root(&folder.path.to_string_lossy())
        .unwrap();
    let mut rt = runtime(true);
    rt.state.database = Some(database.clone());
    rt.state.session.attach_index(&database, Arc::new(|| {}));
    open_key_dialog(&mut rt, &folder.path);
    wait_until(&mut rt, |state| {
        state
            .session
            .index_status()
            .is_some_and(|status| status.phase == IndexPhase::Finished)
    });

    tap(&mut rt, "sidebar-tab-search");
    rt.state.search_make.text = "acme".into();
    rt.state.search_model.text = "Acme Camera X".into();
    rt.frame(0.0);
    tap(&mut rt, "search-ai");
    assert!(rt.state.session.search_form.ai_generated);
    tap(&mut rt, "search-submit");
    assert!(rt.state.session.search_form.ai_generated);
    assert!(
        rt.state
            .current_files()
            .is_some_and(|files| files.is_empty())
    );

    tap(&mut rt, "search-ai");
    tap(&mut rt, "search-submit");
    assert!(rt.state.current_files().is_some_and(|files| {
        files.len() == 1 && files[0].path == photo && files[0].name == "photo.png"
    }));

    rt.state.database = None;
    tap(&mut rt, "search-submit");
    assert_eq!(
        element_text(&rt, "search-error").as_deref(),
        Some("Cannot search: database is unavailable")
    );
}

#[test]
fn indexing_progress_shows_status_and_spinner_until_the_worker_finishes() {
    let folder = TempFolder::new("indexing-status");
    std::fs::write(folder.path.join("photo.png"), PNG_1X1).unwrap();
    let database = Database::open_in_memory().unwrap();
    let first_wake = Arc::new(AtomicBool::new(true));
    let gate = Arc::new(Barrier::new(2));
    let wake = {
        let first_wake = Arc::clone(&first_wake);
        let gate = Arc::clone(&gate);
        Arc::new(move || {
            if first_wake.swap(false, Ordering::AcqRel) {
                gate.wait();
            }
        })
    };
    let mut rt = runtime(true);
    rt.state.database = Some(database.clone());
    rt.state.session.attach_index(&database, wake);
    open_key_dialog(&mut rt, &folder.path);
    tap(&mut rt, "sidebar-tab-search");
    tap(&mut rt, "indexing-enable");

    assert!(rt.find("indexing-spinner").is_some());
    wait_until(&mut rt, |state| {
        state
            .session
            .index_status()
            .is_some_and(|status| status.phase == IndexPhase::Running && status.processed == 1)
    });
    assert_eq!(
        element_text(&rt, "indexing-status-text").as_deref(),
        Some("Indexing: 1 files")
    );

    gate.wait();
    wait_until(&mut rt, |state| {
        state
            .session
            .index_status()
            .is_some_and(|status| status.phase == IndexPhase::Finished)
    });
    rt.frame(0.0);
    assert!(rt.find("indexing-spinner").is_none());
    assert!(rt.find("indexing-status").is_none());
}

#[test]
fn indexing_failure_is_shown_in_the_status_bar() {
    let folder = TempFolder::new("indexing-failure");
    let missing = folder.path.join("missing");
    let database = Database::open_in_memory().unwrap();
    let mut rt = runtime(true);
    rt.state.database = Some(database.clone());
    rt.state.session.attach_index(&database, Arc::new(|| {}));
    rt.state.session.choose_folder(missing.clone());
    rt.state.session.enable_indexing(&database).unwrap();
    wait_until(&mut rt, |state| {
        state
            .session
            .index_status()
            .is_some_and(|status| matches!(status.phase, IndexPhase::Failed(_)))
    });
    rt.frame(0.0);

    assert!(rt.find("indexing-spinner").is_none());
    let status = element_text(&rt, "indexing-status-text").expect("failure text");
    assert!(
        status.contains("Cannot read folder"),
        "unexpected text: {status}"
    );
}
