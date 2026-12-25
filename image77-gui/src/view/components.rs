//! Shared presentational helpers used by multiple screens.

use rune::Color;

/// Error text color adapted to the active theme.
pub(crate) fn error_color(dark: bool) -> Color {
    if dark {
        Color::srgb_u8(255, 138, 138)
    } else {
        Color::srgb_u8(180, 35, 24)
    }
}
