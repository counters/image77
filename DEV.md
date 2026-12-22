# Image77 — Developer notes

## Requirements

- Rust 1.100.1+ (edition 2024).
- First build needs access to GitHub: Rune is a git dependency.
- Linux: a running XDG Desktop Portal service, which Rune uses to present the folder picker.
- Windows and macOS: no extra service is required; Rune uses the native system dialog
  (`IFileDialog` on Windows, `NSOpenPanel` on macOS).

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test
```

## Run

```sh
cargo run
```

## Project layout

- `src/lib.rs` — library root exporting `app` and `view`.
- `src/main.rs` — thin binary entrypoint calling `image77::app::start()`.
- `src/app.rs` — application state, folder-picker handlers, background loads, and startup wiring.
- `src/directory.rs` — one-level folder reading, file classification, and formatting helpers.
- `src/tree.rs` — directory tree model with load states and stale-result filtering.
- `src/exif.rs` — minimal EXIF parser for JPEG, PNG, WebP, and TIFF.
- `src/view.rs` — pure view function and screen composition.
- `src/view/toolbar.rs`, `src/view/directory_tree.rs`, `src/view/thumbnails.rs`,
  `src/view/status_bar.rs`, `src/view/viewer.rs` — presentational modules for the toolbar, tree,
  thumbnail grid, status bar, and fullscreen viewer.
- `tests/folder_picker.rs` — Runtime integration tests for the full folder-picker flow.

## Releases and install script

- `release.yml` builds the current platform archives and calls the reusable
  `release-legacy.yml` workflow for the legacy Linux builds:
  - `linux-x86_64-legacy-24.04` (built on Ubuntu 24.04, glibc 2.39);
  - `linux-x86_64-legacy` (built on Debian 11, glibc 2.31; built from the Debian archive
    repositories because bullseye is EOL).
- `generate_latest_json.py` computes the minimum glibc required by each Linux archive from its
  `GLIBC_*` symbol versions (`objdump -T`) and stores it as `platforms.<key>.glibc`.
- `install.sh` is uploaded as a release asset. It reads `latest.json`, picks the first Linux
  platform whose `glibc` requirement is satisfied (`linux-x86_64`, `linux-x86_64-legacy-24.04`,
  `linux-x86_64-legacy`), verifies SHA-256, and installs per-user.
- `install.sh` reads `latest.json` with `sed`; keep the manifest pretty-printed with two-space
  indentation and one scalar field per line.

## Rune dependency

The Rune version is pinned in `Cargo.toml` and `.rune-pin.json`:

- revision `8e8f9d427fcb6773800aa33d78c2b2c0b476b7f9` (`dev` branch, 2026-12-22);
- only the core `rune` crate with the `native-file-dialog` feature;
- no `[patch.crates-io]` is needed: Rune has no patches at this revision.

`Cargo.lock` is kept in the repository.

## Headless snapshot of a folder state

Debug builds include Rune's headless CLI (`--snap`, `--tree`, `--script`). A scripted folder open,
with the script answering the headless folder dialog:

```sh
# /tmp/image77/image77.json
[
  { "t": 0.05, "type": "tap", "key": "open-folder" },
  { "t": 0.20, "type": "file-dialog", "path": "/home/aleksey/image77" }
]

cargo run -- --script /tmp/image77/boginya.json --snap target/state.png --theme dark --at 1.5
cargo run -- --script /tmp/image77/boginya.json --tree target/tree.json --tree-at 1.5
```

Caveat: headless frames run faster than wall clock, so background decode threads usually do not
finish before the capture, and the snapshot shows pending "Loading…" tiles. `--until-idle SECS`
stops after continuous idle with no remaining events or scheduled wakes, but in-flight decodes are
not counted as scheduled wakes, so it can still stop with pending tiles. Headless capture is
deterministic only when the view attaches `pixels_fit` to the element, because the headless driver
waits for drawn images before advancing the scene; the pending-tile branch does not attach pixels.

## Live run with the inspect socket

For a screenshot after background decodes complete, run the real window and drive it through the
inspect socket (only when the user explicitly asks for UI interaction):

```sh
cargo run -- --inspect-socket /tmp/image77/image77.sock   # in the background

rune inspect --socket /tmp/image77/image77.sock windows   # window key, current revision
rune inspect --socket /tmp/image77/image77.sock --compact call tree '{"window":"main"}'
rune inspect --socket /tmp/image77/image77.sock action --revision <N> --key open-folder click
rune inspect --socket /tmp/image77/image77.sock input '[{"t":0,"type":"file-dialog","path":"…"}]'
# re-run `call tree` until no "Loading…" text remains (decodes finish in real time), then:
rune inspect --socket /tmp/image77/image77.sock snap target/live.png
```

Notes: the installed `rune` CLI may warn about a pin mismatch (`client rev … differs from server
rev 8e8f9d4…`); protocol v2 is still compatible. `snap` captures off the UI thread; show the result
to the user from a workspace path (e.g. `target/`, which is git-ignored).
