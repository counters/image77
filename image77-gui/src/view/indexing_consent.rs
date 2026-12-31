//! Modal confirmation for adding the opened folder to the search index.

use rune::{El, Key, el, row};
use rune_kit::{Button, ButtonVariant, Dialog};

use crate::app::{State, decline_indexing, enable_indexing};
use crate::view::style::Style;

/// Appends the indexing consent dialog to the overlay layer when it should be shown.
pub(super) fn dialog(s: &State, style: &Style, layer: &mut Vec<El>) {
    if !s.session.search_prompt_visible() {
        return;
    }
    let Some(folder) = s.tree().map(|tree| tree.root_path().to_string_lossy()) else {
        return;
    };
    let description = format!(
        "Image77 will add “{folder}” to indexed folders and read metadata in the background. \
         You can remove this folder later in Settings."
    );
    let actions = row()
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(
            el().key("indexing-decline").child(
                Button::new("Not now")
                    .variant(ButtonVariant::Ghost)
                    .on_press(decline_indexing)
                    .build(&style.kit),
            ),
        )
        .child(
            el().key("indexing-enable").child(
                Button::new("Enable indexing")
                    .on_press(enable_indexing)
                    .build(&style.kit),
            ),
        );

    Dialog::new("indexing-consent", "Enable EXIF indexing?")
        .description(description)
        .width(400.0)
        .fit()
        .open(true)
        .click_outside(false)
        .on_key(|_: &mut State, ev, _| matches!(ev.key, Key::Escape))
        .on_close(decline_indexing)
        .footer(actions)
        .build(&style.kit, layer);
}
