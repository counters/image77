# image77

A minimal native cross-platform desktop app built with [Rune](https://github.com/anomalyco/rune) for Windows, macOS, and Linux: an empty screen with an **Open folder** button. The button opens the system folder picker, and the selected path or an error message appears below it. Cancelling leaves the screen unchanged.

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
- `src/app.rs` — application state, folder-picker handlers, startup wiring, and unit tests.
- `src/view.rs` — pure view function and presentational helpers.
- `tests/folder_picker.rs` — Runtime integration tests for the full folder-picker flow.

## Rune dependency

The Rune version is pinned in `Cargo.toml` and `.rune-pin.json`:

- revision `47f3650542e1af633b1dba6a31fd75ee0bf7401a` (`dev` branch, 2026-12-19);
- only the core `rune` crate with the `native-file-dialog` feature;
- no `[patch.crates-io]` is needed: Rune has no patches at this revision.

`Cargo.lock` is kept in the repository.
