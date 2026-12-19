//! Minimal Rune desktop app: an "Open folder" button backed by the native folder picker.

#![forbid(unsafe_code)]

mod app;
mod view;

fn main() {
    app::start();
}
