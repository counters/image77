//! Menu layer: the hamburger menu control and its overlay layer.

mod menu;

use rune::El;

use crate::app::State;
use crate::view::style::Style;

/// Builds the hamburger menu control and returns its overlay layer.
pub(crate) fn menu_control(s: &State, style: &Style) -> (El, Vec<El>) {
    menu::build(s, style)
}
