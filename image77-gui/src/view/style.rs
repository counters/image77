//! Shared visual palette for screens, controls, and overlays.

use rune::Color;
use rune::tok;
use rune_kit::{Kit, ScrollBarStyle};

/// Resolved theme and component kit for one frame.
pub(crate) struct Style {
    pub(crate) theme: tok::Theme,
    pub(crate) kit: Kit,
    pub(crate) dark: bool,
}

impl Style {
    /// Builds the palette shared by custom-drawn views and `rune-kit` controls.
    pub(crate) fn new(dark: bool) -> Self {
        Self {
            theme: tok::theme(dark),
            kit: Kit::neutral(dark),
            dark,
        }
    }

    /// Returns the styled always-visible scrollbar used by scrollable views.
    pub(crate) fn scroll_bar(&self) -> ScrollBarStyle {
        ScrollBarStyle::from_kit(&self.kit).always_visible()
    }

    /// Main page background from the shared `Kit` palette.
    pub(crate) fn page(&self) -> Color {
        self.kit.c.page
    }

    /// Raised surface used by sidebars, headers, and cards.
    pub(crate) fn surface(&self) -> Color {
        self.kit.c.surface_raised
    }

    /// Standard separator/border color.
    pub(crate) fn border(&self) -> Color {
        self.kit.c.border_base
    }

    /// Primary text color.
    pub(crate) fn text(&self) -> Color {
        self.kit.c.text_base
    }

    /// Secondary text color.
    pub(crate) fn muted(&self) -> Color {
        self.kit.c.text_muted
    }

    /// Accent color used for selection and active controls.
    pub(crate) fn accent(&self) -> Color {
        self.kit.c.bg_accent
    }

    /// Hover fill for interactive rows.
    pub(crate) fn hover(&self) -> Color {
        self.kit.c.hover
    }

    /// Pressed fill for interactive rows.
    pub(crate) fn pressed(&self) -> Color {
        self.kit.c.pressed
    }
}
