# image77

A minimal native cross-platform desktop app built with [Rune](https://github.com/anomalyco/rune) for Windows, macOS, and Linux. It starts with an empty screen and an **Open folder** button; the button opens the system folder picker and the selected path or an error message appears below it. Cancelling leaves the screen unchanged.

After a folder is chosen, the app shows a browser: a directory tree on the left and a grid of thumbnails on the right. Clicking a file shows its details in the status bar (name, size, modification date, type, and image dimensions once decoded). Double-clicking (or pressing `Enter` on a focused thumbnail) opens the image fullscreen, with file parameters and EXIF metadata in a scrollable panel; `Escape` or `Backspace` closes it. Unsupported RAW files show a placeholder with the **RAW** label instead of being passed to the image decoder. Changing the window size rescales the layout without re-decoding images.

## Requirements

- Rust 1.100.1+ (edition 2024).
- First build needs access to GitHub: Rune is a git dependency.
- Linux: a running XDG Desktop Portal service, which Rune uses to present the folder picker.
- Windows and macOS: no extra service is required; Rune uses the native system dialog (`IFileDialog` on Windows, `NSOpenPanel` on macOS).

## Run

```sh
cargo run
```

The button also works from the keyboard: `Tab` focuses it, and `Space` or `Enter` opens the dialog.

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test
```

## Project layout

- `src/lib.rs` — library root exporting `app` and `view`.
- `src/main.rs` — thin binary entrypoint calling `image77::app::start()`.
- `src/app.rs` — application state, folder-picker handlers, background loads, and startup wiring.
- `src/directory.rs` — one-level folder reading, file classification, and formatting helpers.
- `src/tree.rs` — directory tree model with load states and stale-result filtering.
- `src/exif.rs` — minimal EXIF parser for JPEG, PNG, WebP, and TIFF.
- `src/view.rs` — pure view function and screen composition.
- `src/view/toolbar.rs`, `src/view/directory_tree.rs`, `src/view/thumbnails.rs`, `src/view/status_bar.rs`, `src/view/viewer.rs` — presentational modules for the toolbar, tree, thumbnail grid, status bar, and fullscreen viewer.
- `tests/folder_picker.rs` — Runtime integration tests for the full folder-picker flow.

## Rune dependency

The Rune version is pinned in `Cargo.toml` and `.rune-pin.json`:

- revision `47f3650542e1af633b1dba6a31fd75ee0bf7401a` (`dev` branch, 2026-12-19);
- only the core `rune` crate with the `native-file-dialog` feature;
- no `[patch.crates-io]` is needed: Rune has no patches at this revision.

`Cargo.lock` is kept in the repository.
