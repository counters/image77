# Image77

[![Release](https://github.com/counters/image77/actions/workflows/release.yml/badge.svg)](https://github.com/counters/image77/actions/workflows/release.yml)
[![Build](https://github.com/counters/image77/actions/workflows/build.yml/badge.svg)](https://github.com/counters/image77/actions/workflows/build.yml)
[![Latest release](https://img.shields.io/github/v/release/counters/image77)](https://github.com/counters/image77/releases/latest)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)

Image77 is a native desktop image browser for Windows, macOS, and Linux. It combines a folder
tree, a grid of thumbnails, and a fullscreen viewer with file details and EXIF metadata. All
browsing and metadata parsing happen locally: no account or network connection is needed.

## Features

- Open any folder with the system folder picker using **Open folder** on the start screen or
  **Change folder** in the main menu. **Start screen** in the main menu returns to the start
  screen.
- Browse a directory tree on the left and a grid of thumbnails on the right. The current
  directory path is shown in the sidebar menu layer next to the hamburger button.
- Select a file to see its name, size, modification date, type, and image dimensions in the
  status bar.
- Double-click a thumbnail (or press `Enter` on it) to open the fullscreen viewer, with a
  scrollable panel showing file parameters and EXIF metadata. The viewer hides the application
  menu.
- Move between the folder's images in the fullscreen viewer with the arrows over the image or the
  `Left` / `Right` arrow keys; use the back button over the image or `Escape` / `Backspace` to
  return to the folder browser.
- Animated GIF, WebP, and APNG files play in the fullscreen viewer; in the thumbnail grid, the
  selected and hovered tiles animate while the rest stay on the first frame.
- Open **Settings** or **About** from the main menu or from the buttons on the start screen.
  Settings choose the language preference (system default, English, or Russian) and preview cache
  behavior; choices are stored locally in an embedded database.
- Reads EXIF metadata from JPEG, PNG, WebP, TIFF, HEIC, AVIF, and Canon CR3 files.
- Lists camera RAW files (CR2/CR3, NEF, ARW, DNG, RAF, and others) with a **RAW** placeholder;
  RAW preview is not supported yet.
- Resizing the window rescales the layout without re-decoding images.

## Keyboard shortcuts

| Where | Keys | Action |
| --- | --- | --- |
| Start screen | `Tab` | Focus the **Open folder** button |
| Start screen | `Space` or `Enter` | Open the folder picker |
| Directory tree | `Up` / `Down` | Move between visible folders |
| Directory tree | `Right` / `Left` | Expand / collapse or move to the parent folder |
| Thumbnail grid | `Enter` | Open the focused file in the fullscreen viewer |
| Fullscreen viewer | `Left` / `Right` | Previous / next image |
| Fullscreen viewer | `Escape` or `Backspace` | Return to the folder browser |

## Install

### Windows

Go to [Releases](https://github.com/counters/image77/releases/latest), download
`image77-windows-x86_64.zip` from the **Assets** section, extract `image77.exe`, and run it. No
installer or administrator rights are required. The build is not code-signed, so Windows
SmartScreen may ask you to confirm before running it.

Uninstall: delete `image77.exe`.

### Linux and macOS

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

## Notes

- Image77 is free software licensed under the
  [GNU Affero General Public License v3.0](LICENSE).

Developer notes (requirements, checks, project layout, pinned Rune revision, headless and live
inspection) are in [DEV.md](DEV.md).
