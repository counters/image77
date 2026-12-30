//! Pure view function and screen composition.

mod about;
pub(crate) mod browser;
mod components;
mod header;
mod menu_layer;
mod settings;
mod start;
mod viewer;

use rune::tok;
use rune::{Cx, El, col};

use crate::app::{AuxScreen, State};

/// Renders the application screen from the current state.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    if s.aux_screen.is_none() && s.session.browser.selected.is_some() && s.session.viewer.is_some()
    {
        let window_size = cx.window_size();
        return col()
            .key("app-root")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(t.bg)
            .child(viewer::viewer(s, &t, dark, window_size));
    }

    if s.aux_screen.is_none() && s.session.browser.selected.is_some() {
        let content = menu_layer::current_path(s, &t);
        let (menu_layer, layer) = menu_layer::menu_layer(s, &t, dark, content);
        let scale = cx.env().scale;
        let mut root = col()
            .key("app-root")
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(t.bg)
            .child(browser::browser(s, &t, dark, scale, menu_layer));
        for overlay in layer {
            root = root.child(overlay);
        }
        return root;
    }

    let (header, layer) = header::header(s, &t, dark);
    let screen = match s.aux_screen {
        Some(AuxScreen::Settings) => settings::settings_screen(s, &t, dark),
        Some(AuxScreen::About) => about::about_screen(s, &t, dark),
        None => start::start_screen(s, &t, dark),
    };
    let mut root = col()
        .key("app-root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.bg)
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
