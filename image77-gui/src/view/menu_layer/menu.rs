//! Main hamburger menu construction shared by the header and browser menu layer.

use rune::{El, Icon, Tx};
use rune_kit::{Button, Menu, MenuItem};

use crate::app::{State, open_about, open_settings, open_start, request_folder};
use crate::view::style::Style;

const MENU_ICON: Icon = Icon {
    name: "menu",
    view: 24.0,
    body: "<path fill=\"currentColor\" d=\"M3 5h18v2H3zM3 11h18v2H3zM3 17h18v2H3z\"/>",
};

/// Builds the main menu control and returns its overlay layer.
pub(super) fn build(s: &State, style: &Style) -> (El, Vec<El>) {
    let kit = &style.kit;
    let mut layer = Vec::new();
    let trigger = Button::new("")
        .icon(&MENU_ICON)
        .help("Menu")
        .build(kit)
        .label_static("Menu");
    let menu = Menu::new("main-menu")
        .trigger(trigger)
        .item(
            MenuItem::new("Start screen")
                .key("menu-start-screen")
                .on_select(open_start),
        )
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
        .build(kit, &mut layer);
    (menu, layer)
}
