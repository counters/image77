//! Full-window about screen with project description, license, and source link.

use rune::tok::{self, type_};
use rune::{El, Span, Tx, col, el, row, text, text_static};
use rune_kit::Button;

use crate::app::{State, close_about};
use crate::view::style::Style;

const PROJECT_URL: &str = "https://github.com/counters/image77";

/// Builds the about screen.
pub fn about_screen(_s: &State, style: &Style) -> El {
    let t = &style.theme;
    let kit = &style.kit;
    let back = el()
        .key("about-back")
        .child(Button::new("Back").on_press(close_about).build(kit));

    let description = "Image77 is a native desktop image browser for Windows, macOS, and Linux. It combines a folder tree, a grid of thumbnails, and a fullscreen viewer with file details and EXIF metadata. Browsing and metadata parsing happen locally: no account or network connection is needed.";
    let license = "License: GNU Affero General Public License v3.0 (AGPL-3.0)";

    let link = el().key("about-link").child(
        Button::new("github.com/counters/image77")
            .on_press(|_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(PROJECT_URL);
            })
            .build(kit),
    );

    col()
        .key("about-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(tok::space::S6)
        .gap(tok::space::S3)
        .fill(style.page())
        .on_escape(|s: &mut State, _| close_about(s))
        .child(
            row()
                .key("about-header")
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text_static("About")
                        .key("about-title")
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(back),
        )
        .child(
            col()
                .key("about-content")
                .w_full()
                .max_w(640.0)
                .gap(tok::space::S3)
                .child(
                    text(description)
                        .key("about-description")
                        .font(type_::BODY)
                        .color(t.text)
                        .wrap()
                        .spans([Span::new(0, 7).bold()]),
                )
                .child(
                    text(license)
                        .key("about-license")
                        .font(type_::BODY)
                        .color(t.text_secondary)
                        .wrap()
                        .spans([Span::new(0, 7).bold()]),
                )
                .child(
                    row()
                        .key("about-source")
                        .w_full()
                        .items_center()
                        .gap(tok::space::S2)
                        .child(
                            text_static("Source:")
                                .font(type_::BODY)
                                .color(t.text_secondary),
                        )
                        .child(link),
                ),
        )
}
