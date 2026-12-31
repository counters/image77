//! Pure view function and screen composition.

mod about;
pub(crate) mod browser;
mod components;
mod header;
mod indexing_consent;
mod menu_layer;
mod settings;
mod start;
mod style;
mod viewer;

use rune::{Cx, El, col};

use crate::app::{AuxScreen, State};
use crate::view::style::Style;

/// Renders the application screen from the current state.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let style = Style::new(dark);
    if s.aux_screen.is_none() && s.session.browser.selected.is_some() && s.session.viewer.is_some()
    {
        let window_size = cx.window_size();
        return col()
            .key("app-root")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(style.page())
            .child(viewer::viewer(s, &style, window_size));
    }

    if s.aux_screen.is_none() && s.session.browser.selected.is_some() {
        let (menu, mut layer) = menu_layer::menu_control(s, &style);
        let scale = cx.env().scale;
        let mut root = col()
            .key("app-root")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(style.page())
            .child(browser::browser(s, &style, scale, menu));
        indexing_consent::dialog(s, &style, &mut layer);
        for overlay in layer {
            root = root.child(overlay);
        }
        return root;
    }

    let (header, layer) = header::header(s, &style);
    let screen = match s.aux_screen {
        Some(AuxScreen::Settings) => settings::settings_screen(s, &style),
        Some(AuxScreen::About) => about::about_screen(s, &style),
        None => start::start_screen(s, &style),
    };
    let mut root = col()
        .key("app-root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(style.page())
        .child(header)
        .child(
            col()
                .key("app-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(screen),
        );
    for overlay in layer {
        root = root.child(overlay);
    }
    root
}
