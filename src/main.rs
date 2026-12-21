//! Minimal Rune desktop app binary entrypoint.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    image77::app::start();
}
