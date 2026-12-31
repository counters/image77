//! Full-window settings screen with language and preview cache controls.

use image77_core::settings::LanguagePreference;
use rune::tok::{self, type_};
use rune::{El, col, el, row, text, text_static};
use rune_kit::{Button, Kit, RadioGroup, RadioItem, Switch};

use crate::app::{State, close_settings, select_language, set_cache_previews, set_cache_recursive};
use crate::view::components::error_color;
use crate::view::style::Style;

/// Builds the settings screen.
pub fn settings_screen(s: &State, style: &Style) -> El {
    let t = &style.theme;
    let kit = &style.kit;
    let back = el()
        .key("settings-close")
        .child(Button::new("Back").on_press(close_settings).build(kit));

    let mut screen = col()
        .key("settings-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(tok::space::S6)
        .gap(tok::space::S3)
        .fill(style.page())
        .on_escape(|s: &mut State, _| close_settings(s))
        .child(
            row()
                .key("settings-header")
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text_static("Settings")
                        .key("settings-title")
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(back),
        )
        .child(language_section(s, kit, t))
        .child(cache_section(s, kit, t));

    if let Some(error) = &s.settings_error {
        screen = screen.child(
            text(error.as_str())
                .key("settings-error")
                .w_full()
                .font(type_::LABEL)
                .color(error_color(style.dark))
                .wrap(),
        );
    }

    screen
}

fn section_title(label: &'static str, key: &'static str, t: &tok::Theme) -> El {
    text_static(label)
        .key(key)
        .font(type_::SECTION)
        .color(t.text_secondary)
}

fn cache_section(s: &State, kit: &Kit, t: &tok::Theme) -> El {
    let previews = s.session.settings.cache_previews;
    let recursive = s.session.settings.cache_recursive;
    col()
        .key("settings-cache")
        .w_full()
        .gap(tok::space::S2)
        .child(section_title("Cache", "settings-cache-label", t))
        .child(
            Switch::new(previews)
                .key("settings-cache-previews")
                .label("Cache previews")
                .on_toggle(move |state: &mut State| set_cache_previews(state, !previews))
                .build(kit),
        )
        .child(
            Switch::new(recursive)
                .key("settings-cache-recursive")
                .label("Cache folders recursively")
                .disabled(!previews)
                .on_toggle(move |state: &mut State| set_cache_recursive(state, !recursive))
                .build(kit),
        )
}

fn language_section(s: &State, kit: &Kit, t: &tok::Theme) -> El {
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
    let mut group = RadioGroup::new();
    for (preference, key, label) in OPTIONS {
        let selected = s.session.settings.language == preference;
        group = group.item(
            RadioItem::new(label, selected)
                .key(key)
                .on_select(move |state: &mut State| select_language(state, preference)),
        );
    }
    col()
        .key("settings-language")
        .w_full()
        .gap(tok::space::S2)
        .child(section_title("Language", "settings-language-label", t))
        .child(group.build(kit))
}
