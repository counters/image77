//! Pure view function and screen composition.

pub(crate) mod browser;
mod components;
mod settings;
mod start;
mod viewer;

use rune::tok;
use rune::{Cx, El, col};

use crate::app::State;

/// Renders the application screen from the current state.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let screen = match (&s.session.browser.selected, &s.session.viewer) {
        (Some(_), Some(_)) => {
            let window_size = cx.window_size();
            viewer::viewer(s, &t, dark, window_size)
        }
        (Some(root), None) => {
            let scale = cx.env().scale;
            browser::browser(s, root, &t, dark, scale)
        }
        (None, _) => start::start_screen(s, &t, dark),
    };
    if s.settings_open {
        col()
            .key("app-root")
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(screen)
            .child(settings::settings_dialog(s, &t, dark))
    } else {
        screen
    }
}
