//! Integration tests for animated GIF playback in the thumbnail grid and the fullscreen viewer.

use std::path::PathBuf;
use std::time::Duration;

use image77_gui::app::{State, WINDOW_SIZE, poll};
use image77_gui::view::view;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

/// Two-frame 2x2 animated GIF: a red frame followed by a black frame, looping forever.
const ANIMATED_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x02, 0x00, 0x02, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0x00, 0x00, 0x21, 0xff, 0x0b, 0x4e, 0x45, 0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2e,
    0x30, 0x03, 0x01, 0x00, 0x00, 0x00, 0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x2c, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x02, 0x02, 0x8c, 0x53, 0x00, 0x21, 0xf9, 0x04,
    0x00, 0x0a, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x02,
    0x02, 0x84, 0x51, 0x00, 0x3b,
];

fn runtime() -> Runtime<State> {
    let mut rt = Runtime::new(
        State::default(),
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

fn press_enter(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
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

fn open_folder(rt: &mut Runtime<State>, path: &std::path::Path) {
    rt.frame(0.0);
    tap(rt, "open-folder");
    rt.resolve_file_dialog(Some(path.to_path_buf())).unwrap();
    wait_until(rt, |state| state.current_files().is_some());
    rt.frame(0.0);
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

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn gif_thumbnails_animate_only_when_selected_or_hovered_and_the_viewer_always_animates() {
    let folder = TempFolder::new("gif-animation");
    let first = folder.write("first.gif", ANIMATED_GIF);
    let second = folder.write("second.gif", ANIMATED_GIF);

    let mut rt = runtime();
    open_folder(&mut rt, &folder.path);
    wait_until(&mut rt, |state| {
        state.previews.len() == 2
            && state
                .previews
                .values()
                .all(|entry| entry.done && entry.image.is_ready())
    });

    // Static grid previews stay on the first frame and no animated handles exist yet.
    for entry in rt.state.previews.values() {
        assert!(!entry.image.is_animated());
        assert!(entry.animation.is_none());
    }

    // Hovering a GIF thumbnail starts its animation; the other tile stays static.
    hover_element(&mut rt, &image77_core::tree::file_key(&first));
    wait_until(&mut rt, |state| {
        state.previews.get(&first).is_some_and(|entry| {
            entry.animation_done
                && entry
                    .animation
                    .as_ref()
                    .is_some_and(|animation| animation.is_animated())
        })
    });
    assert!(
        rt.state
            .previews
            .get(&second)
            .is_some_and(|entry| entry.animation.is_none())
    );

    // Leaving the tile clears the hover and releases the animated handle, stopping playback.
    hover_element(&mut rt, "status-bar");
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&first)
            .is_some_and(|entry| entry.animation.is_none() && !entry.animation_done)
    });

    // Selecting a tile starts its animation; selecting another tile releases the previous one,
    // so an unselected image never keeps animating.
    tap(&mut rt, &image77_core::tree::file_key(&first));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.browser.selected_file.as_deref(),
        Some(first.as_path())
    );
    wait_until(&mut rt, |state| {
        state.previews.get(&first).is_some_and(|entry| {
            entry.animation_done
                && entry
                    .animation
                    .as_ref()
                    .is_some_and(|animation| animation.is_animated())
        })
    });
    tap(&mut rt, &image77_core::tree::file_key(&second));
    rt.frame(0.0);
    assert_eq!(
        rt.state.session.browser.selected_file.as_deref(),
        Some(second.as_path())
    );
    wait_until(&mut rt, |state| {
        state
            .previews
            .get(&first)
            .is_some_and(|entry| entry.animation.is_none() && !entry.animation_done)
            && state.previews.get(&second).is_some_and(|entry| {
                entry.animation_done
                    && entry
                        .animation
                        .as_ref()
                        .is_some_and(|animation| animation.is_animated())
            })
    });

    // The fullscreen viewer always decodes the selected GIF with animation enabled, and the
    // hidden grid releases its animated thumbnail handles while the viewer is open.
    rt.update(|_, tx| {
        tx.focus(image77_core::tree::file_key(&second), true);
    });
    rt.frame(0.0);
    press_enter(&mut rt);
    wait_until(&mut rt, |state| {
        state
            .viewer_image
            .as_ref()
            .is_some_and(|image| image.is_ready())
    });
    assert!(rt.state.session.viewer.is_some(), "viewer must be open");
    let image = rt
        .state
        .viewer_image
        .as_ref()
        .expect("viewer must decode the GIF");
    assert!(image.is_animated());
    wait_until(&mut rt, |state| {
        state
            .previews
            .values()
            .all(|entry| entry.animation.is_none() && !entry.animation_done)
    });
}
