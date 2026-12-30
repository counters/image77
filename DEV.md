# Image77 — Developer notes

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked --all-targets
```

## Run

```sh
cargo run
cargo run --  --theme dark
cargo run -p image77-gui --bin image77
```

## Testing a single crate

```sh
cargo test -p image77-exif --locked --all-targets
cargo test -p image77-exif --test ai parses_a1111_parameters_text --locked
```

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
reference and caveats (scroll direction, `FileDialog` replay limits, pin-mismatch warnings): Rune (anomalyco/rune).
