//! Modal settings dialog with the language preference selector.

use image77_core::settings::LanguagePreference;
use rune::tok::{self, type_};
use rune::{Color, Cursor, El, col, el, row, text, text_static};

use crate::app::{State, close_settings, select_language};
use crate::view::components::error_color;

const DIALOG_W: f32 = 360.0;

/// Builds the modal settings dialog.
pub fn settings_dialog(s: &State, t: &tok::Theme, dark: bool) -> El {
    let accent = tok::accent(0, dark);
    let close_button = el()
        .key("settings-close")
        .role("button")
        .label_static("Close")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center()
        .px(14.0)
        .py(7.0)
        .radius(tok::radius::MD)
        .fill(t.control_track)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .focus_ring(3.0, 3.0, accent.alpha(0.45))
        .on_press(close_settings)
        .child(
            text_static("Close")
                .a11y_hidden()
                .font(type_::LABEL)
                .color(t.text),
        );

    let mut dialog = col()
        .key("settings-dialog")
        .role("dialog")
        .label_static("Settings")
        .modal(true, close_settings)
        .w(DIALOG_W)
        .padding(tok::space::S6)
        .gap(tok::space::S3)
        .fill(t.card)
        .radius(tok::radius::LG)
        .border(1.0, t.card_border)
        .shadow(8.0, 28.0, t.shadow)
        .child(
            text_static("Settings")
                .key("settings-title")
                .font(type_::TITLE)
                .color(t.text),
        )
        .child(
            col()
                .key("settings-language")
                .w_full()
                .gap(tok::space::S2)
                .child(
                    text_static("Language")
                        .key("settings-language-label")
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                )
                .child(language_options(s, t, accent)),
        );

    if let Some(error) = &s.settings_error {
        dialog = dialog.child(
            text(error.as_str())
                .key("settings-error")
                .w_full()
                .font(type_::LABEL)
                .color(error_color(dark))
                .wrap(),
        );
    }

    dialog = dialog.child(
        row()
            .key("settings-actions")
            .w_full()
            .justify_end()
            .child(close_button),
    );

    el().key("settings-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.32))
        .child(dialog)
}

fn language_options(s: &State, t: &tok::Theme, accent: Color) -> El {
    const OPTIONS: [(LanguagePreference, &str, &str); 3] = [
        (
            LanguagePreference::System,
            "settings-language-system",
            "System",
        ),
        (
            LanguagePreference::English,
            "settings-language-en",
            "English",
        ),
        (
            LanguagePreference::Russian,
            "settings-language-ru",
            "Русский",
        ),
    ];
    let mut group = col()
        .key("settings-language-options")
        .role("radiogroup")
        .label_static("Language")
        .w_full()
        .gap(tok::space::S1);
    for (preference, key, label) in OPTIONS {
        let selected = s.session.settings.language == preference;
        let indicator = el()
            .size(16.0, 16.0)
            .radius(8.0)
            .border(1.5, if selected { accent } else { t.control_off })
            .center()
            .a11y_hidden()
            .children(selected.then(|| el().size(8.0, 8.0).radius(4.0).fill(accent).a11y_hidden()));
        group = group.child(
            el().key(key)
                .role("radio")
                .label_static(label)
                .checked(selected)
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .w_full()
                .gap(tok::space::S2)
                .px(tok::space::S3)
                .py(tok::space::S2)
                .center_y()
                .radius(tok::radius::MD)
                .fill(if selected {
                    accent.alpha(0.16)
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(t.hover)
                .press_fill(t.press)
                .focus_ring(3.0, 3.0, accent.alpha(0.45))
                .on_press(move |s: &mut State| select_language(s, preference))
                .child(indicator)
                .child(
                    text_static(label)
                        .font(type_::BODY)
                        .color(if selected { t.text } else { t.text_secondary })
                        .a11y_hidden(),
                ),
        );
    }
    group
}
