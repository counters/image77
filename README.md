# Image77

A minimal native cross-platform desktop app built with [Rune](https://github.com/anomalyco/rune)
for Windows, macOS, and Linux. It starts with an empty screen and an **Open folder** button; the
button opens the system folder picker and the selected path or an error message appears below it.
Cancelling leaves the screen unchanged.

After a folder is chosen, the app shows a browser: a directory tree on the left and a grid of
thumbnails on the right. Clicking a file shows its details in the status bar (name, size,
modification date, type, and image dimensions once decoded). Double-clicking (or pressing `Enter`
on a focused thumbnail) opens the image fullscreen, with file parameters and EXIF metadata in a
scrollable panel; `Escape` or `Backspace` closes it. Unsupported RAW files show a placeholder with
the **RAW** label instead of being passed to the image decoder. Changing the window size rescales
the layout without re-decoding images.

## Install (Linux and macOS)

```sh
curl -fsSL --connect-timeout 15 --max-time 120 https://github.com/counters/image77/releases/latest/download/install.sh -o install.sh && sh install.sh
```

The installer reads the latest release manifest, picks the newest build compatible with the
system glibc on Linux (or the matching macOS build), verifies the archive's SHA-256 checksum, and
installs into the user's home directory without `sudo`:

- **Linux x86_64** (Ubuntu 22.04–26.04, Debian 11 and newer): `~/.local/bin/image77`, plus an
  application menu entry at `~/.local/share/applications/image77.desktop`.
- **macOS** (Intel and Apple Silicon): `~/Applications/Image77.app`.

Uninstall:

```sh
rm -f ~/.local/bin/image77 ~/.local/share/applications/image77.desktop   # Linux
rm -rf ~/Applications/Image77.app                                        # macOS
```

## Run

```sh
cargo run
```

The button also works from the keyboard: `Tab` focuses it, and `Space` or `Enter` opens the dialog.
On Linux a running XDG Desktop Portal service is required for the folder picker.

Developer notes (requirements, checks, project layout, pinned Rune revision, headless and live
inspection) are in [DEV.md](DEV.md).
