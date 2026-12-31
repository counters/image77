//! EXIF search tab, including indexing consent and the search form.

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Tx, col, el, row, text, text_input, text_static};

use crate::app::{State, decline_indexing, enable_indexing, submit_search, toggle_search_ai};
use crate::view::components::error_color;
use crate::view::style::Style;

/// Builds the search tab content from the current session state.
pub(super) fn search(s: &State, style: &Style) -> El {
    let accent = style.accent();
    let mut panel = col().key("search-panel").w_full().padding(10.0).gap(10.0);

    if s.session.search_prompt_visible() {
        panel = panel
            .key("indexing-consent")
            .child(
                text_static("Enable EXIF indexing?")
                    .key("indexing-consent-title")
                    .font(type_::SECTION)
                    .color(style.text()),
            )
            .child(
                text_static(
                    "Allow Image77 to read metadata in the background and index this folder recursively.",
                )
                .key("indexing-consent-description")
                .font(type_::BODY)
                .color(style.muted())
                .wrap(),
            )
            .child(
                row()
                    .key("indexing-consent-actions")
                    .w_full()
                    .gap(8.0)
                    .child(action_button(
                        "indexing-enable",
                        "Enable indexing",
                        enable_indexing,
                        style,
                    ))
                    .child(action_button(
                        "indexing-decline",
                        "Not now",
                        decline_indexing,
                        style,
                    )),
            );
        return panel;
    }

    if !s.session.search_form_visible() {
        return panel;
    }

    let make = text_input(&s.search_make, type_::BODY.lh(22.0))
        .key("search-make")
        .label_static("Camera make")
        .single_line()
        .w_full()
        .color(style.text())
        .placeholder("Camera make", style.muted())
        .on_edit(|state: &mut State| &mut state.search_make)
        .on_submit(submit_search);
    let model = text_input(&s.search_model, type_::BODY.lh(22.0))
        .key("search-model")
        .label_static("Camera model")
        .single_line()
        .w_full()
        .color(style.text())
        .placeholder("Camera model", style.muted())
        .on_edit(|state: &mut State| &mut state.search_model)
        .on_submit(submit_search);

    panel = panel
        .key("search-form")
        .child(
            text_static("Search indexed EXIF metadata")
                .key("search-form-title")
                .font(type_::SECTION)
                .color(style.text()),
        )
        .child(make)
        .child(model)
        .child(ai_filter(s.session.search_form.ai_generated, style, accent))
        .child(
            el().key("search-submit")
                .role("button")
                .label_static("Search")
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .center()
                .px(14.0)
                .py(7.0)
                .radius(tok::radius::MD)
                .fill(accent)
                .hover_fill(accent.mix(Color::WHITE, 0.14))
                .press_fill(accent.mix(Color::BLACK, 0.12))
                .focus_ring(3.0, 3.0, accent.alpha(0.45))
                .on_press(|state: &mut State, tx: &mut Tx| submit_search(state, tx))
                .child(
                    text_static("Search")
                        .a11y_hidden()
                        .font(type_::LABEL)
                        .color(Color::WHITE),
                ),
        );

    if let Some(error) = &s.session.search_error {
        panel = panel.child(
            text(error.as_str())
                .key("search-error")
                .w_full()
                .font(type_::LABEL)
                .color(error_color(style.dark))
                .wrap(),
        );
    }
    panel
}

fn action_button(
    key: &'static str,
    label: &'static str,
    handler: impl Fn(&mut State) + 'static,
    style: &Style,
) -> El {
    let accent = style.accent();
    el().key(key)
        .role("button")
        .label_static(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(12.0)
        .py(7.0)
        .radius(tok::radius::MD)
        .fill(style.kit.c.bg_button_neutral)
        .hover_fill(style.hover())
        .press_fill(style.pressed())
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(handler)
        .child(
            text_static(label)
                .a11y_hidden()
                .font(type_::LABEL)
                .color(style.text()),
        )
}

fn ai_filter(checked: bool, style: &Style, accent: Color) -> El {
    let indicator = el()
        .size(16.0, 16.0)
        .radius(4.0)
        .fill(if checked { accent } else { Color::TRANSPARENT })
        .border(
            1.5,
            if checked {
                accent
            } else {
                style.kit.c.border_strong
            },
        )
        .center()
        .a11y_hidden()
        .children(checked.then(|| {
            text_static("\u{2713}")
                .font(type_::LABEL)
                .color(Color::WHITE)
                .a11y_hidden()
        }));
    el().key("search-ai")
        .role("checkbox")
        .label_static("AI-generated only")
        .checked(checked)
        .w_full()
        .gap(8.0)
        .center_y()
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(toggle_search_ai)
        .child(indicator)
        .child(
            text_static("AI-generated only")
                .a11y_hidden()
                .font(type_::BODY)
                .color(style.text()),
        )
}
