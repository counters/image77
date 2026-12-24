# Image77 — Developer notes

## Requirements

- Rust 1.100.1+ (edition 2024).
- First build needs access to GitHub: Rune is a git dependency.
- Linux: a running XDG Desktop Portal service, which Rune uses to present the folder picker.
- Windows and macOS: no extra service is required; Rune uses the native system dialog
  (`IFileDialog` on Windows, `NSOpenPanel` on macOS).

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked --all-targets
```

## Run

```sh
cargo run
```

`image77-gui` is the default workspace member, so `cargo run` starts the GUI binary. To name it
explicitly, use `cargo run -p image77-gui --bin image77`.

## Project layout

The repository is a root-flat Cargo workspace with three packages:

- `image77-core` — std-only domain types and logic shared by frontends and storage:
  - `src/directory.rs` — one-level folder reading, file classification, and formatting helpers.
  - `src/tree.rs` — directory tree model with load states and stale-result filtering.
  - `src/exif.rs` — minimal EXIF parser for JPEG, PNG, WebP, and TIFF.
  - `src/settings.rs` — `LanguagePreference`, `Language`, effective-language resolution, and
    `Settings`.
- `image77-storage` — embedded persistence, depending only on `image77-core` and Stoolap:
  - `src/database.rs` — opens the database directory, creates the `settings` table, and loads or
    saves the language preference.
- `image77-gui` — the Rune desktop frontend:
  - `src/lib.rs` — library root exporting `app` and `view`.
  - `src/main.rs` — thin binary entrypoint calling `image77_gui::app::start()`.
  - `src/app.rs` and `src/app/` — application state, folder-picker and settings handlers,
    background loads, and startup wiring. `startup::setup` opens the database at
    `AppDirs::new("image77").data().join("database")` and loads settings; `State::default()`
    performs no I/O.
  - `src/view.rs` and `src/view/` — pure view function and presentational modules for the start
    screen, toolbar, directory tree, thumbnails, status bar, fullscreen viewer, and modal
    settings dialog (`settings.rs`).
  - `tests/folder_picker.rs`, `tests/settings.rs` — Runtime integration tests for the folder
    picker and settings dialog flows.

A future `image77-server` package will depend on `image77-core` and `image77-storage` without
depending on Rune or the GUI crate.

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

The Rune version is pinned in the root workspace `Cargo.toml` and `.rune-pin.json`:

- revision `fe9b5cfd5409a32d66958d3ecad4645197ae2c75` (`dev` branch, 2026-12-23);
- only the core `rune` crate with the `native-file-dialog` feature;
- no `[patch.crates-io]` is needed: Rune has no patches at this revision.

`Cargo.lock` is kept in the repository.

## Headless and inspect-socket control

Debug builds include Rune's headless CLI (`--snap`, `--tree`, `--script`); a script can answer the
folder dialog:

```sh
# /tmp/image77/open-folder.json
[
  { "t": 0.05, "type": "tap", "key": "open-folder" },
  { "t": 0.20, "type": "file-dialog", "path": "~/photos/samples" }
]

cargo run -- --script /tmp/image77/open-folder.json --snap target/state.png --theme dark --at 1.5
```

For the real window (real-time decodes, UI interaction — only when the user explicitly asks),
drive it through the inspect socket:

```sh
cargo run -- --inspect-socket /tmp/image77/app.sock &   # in the background

rune inspect --socket /tmp/image77/app.sock --compact call tree '{"window":"main"}'   # revision N
rune inspect --socket /tmp/image77/app.sock action --revision N --key open-folder click
rune inspect --socket /tmp/image77/app.sock input '[{"t":0,"type":"file-dialog","path":"~/photos/samples"}]'
rune inspect --socket /tmp/image77/app.sock snap target/live.png
```

Headless frames run faster than wall clock, so snapshots may show pending "Loading…" tiles; on a
live window re-run `call tree` until no "Loading…" text remains before `snap`. Full command
reference and caveats (scroll direction, `FileDialog` replay limits, pin-mismatch warnings):
`.agents/skills/build-rune-apps/references/verification.md`.
