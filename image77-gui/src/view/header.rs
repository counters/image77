//! Application header with the main hamburger menu and current folder path.

use rune::tok::{self, type_};
use rune::{El, Icon, Tx, row, text, text_static};
use rune_kit::{Button, Kit, Menu, MenuItem};

use crate::app::{HEADER_H, State, open_about, open_settings, request_folder};
use crate::view::components::error_color;

const MENU_ICON: Icon = Icon {
    name: "menu",
    view: 24.0,
    body: "<path fill=\"currentColor\" d=\"M3 5h18v2H3zM3 11h18v2H3zM3 17h18v2H3z\"/>",
};

/// Builds the persistent application header and returns its overlay layer.
pub(crate) fn header(s: &State, t: &tok::Theme, dark: bool) -> (El, Vec<El>) {
    let kit = Kit::neutral(dark);
    let mut layer = Vec::new();
    let trigger = Button::new("")
        .icon(&MENU_ICON)
        .help("Menu")
        .build(&kit)
        .label_static("Menu");
    let menu = Menu::new("main-menu")
        .trigger(trigger)
        .item(
            MenuItem::new("Change folder")
                .key("menu-change-folder")
                .on_select_tx(|state: &mut State, tx: &mut Tx| {
                    state.menu_open = false;
                    request_folder(state, tx);
                }),
        )
        .item(
            MenuItem::new("Settings")
                .key("menu-settings")
                .on_select(open_settings),
        )
        .item(
            MenuItem::new("About")
                .key("menu-about")
                .on_select(open_about),
        )
        .open(s.menu_open)
        .on_toggle(|state: &mut State| state.menu_open = !state.menu_open)
        .on_close(|state: &mut State| state.menu_open = false)
        .build(&kit, &mut layer);

    let current_dir = s
        .session
        .browser
        .current_node()
        .map(|node| node.path.as_path())
        .or(s.session.browser.selected.as_deref());
    let path = match current_dir {
        Some(root) => text(format_args!("{}", root.display()))
            .key("selected-path")
            .grow(1.0)
            .min_w(0.0)
            .font(type_::BODY)
            .color(t.text_secondary)
            .truncate_middle()
            .selectable(true),
        None => text_static("Image77")
            .key("selected-path")
            .grow(1.0)
            .min_w(0.0)
            .font(type_::TITLE)
            .color(t.text),
    };

    let mut bar = row()
        .key("app-header")
        .role("banner")
        .w_full()
        .h(HEADER_H)
        .items_center()
        .gap(12.0)
        .px(12.0)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(menu)
        .child(path);

    if let Some(error) = &s.session.browser.error {
        bar = bar.child(
            text(error.as_str())
                .key("error")
                .font(type_::LABEL)
                .color(error_color(dark))
                .max_w(240.0)
                .truncate(),
        );
    }

    (bar, layer)
}
