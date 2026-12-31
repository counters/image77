//! Fixed sidebar header with the hamburger menu and current directory path.

use rune::tok::{self, type_};
use rune::{Align, El, row, text};

use crate::app::State;
use crate::view::style::Style;

/// Maximum characters kept from the end of a long directory path.
const MAX_PATH_CHARS: usize = 26;

/// Builds the menu row pinned above the sidebar tabs.
pub(super) fn header(s: &State, style: &Style, menu: El) -> El {
    row()
        .key("menu-layer")
        .w_full()
        .h(34.0)
        .items_center()
        .gap(8.0)
        .px(tok::space::S3)
        .fill(style.surface())
        .border_sides([0.0, 0.0, 1.0, 0.0], style.border())
        .child(menu)
        .child(current_path(s, style))
}

fn current_path(s: &State, style: &Style) -> El {
    let mut display = s
        .session
        .browser
        .current_node()
        .map(|node| node.path.as_path())
        .or(s.session.browser.selected.as_deref())
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    shorten_path(&mut display);

    row()
        .key("current-path")
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .child(
            text(display)
                .key("selected-path")
                .w_full()
                .min_w(0.0)
                .align(Align::End)
                .font(type_::LABEL)
                .color(style.muted())
                .truncate_middle()
                .selectable(true),
        )
}

/// Shortens a long path in place from the start so its trailing directory stays visible.
fn shorten_path(path: &mut String) {
    let count = path.chars().count();
    if count <= MAX_PATH_CHARS {
        return;
    }
    let skip = count - (MAX_PATH_CHARS - 1);
    if let Some((index, _)) = path.char_indices().nth(skip) {
        path.replace_range(..index, "\u{2026}");
    }
}

#[cfg(test)]
mod tests {
    use super::shorten_path;

    #[test]
    fn long_paths_keep_their_trailing_directory() {
        let mut path = String::from("/very/long/directory/tree/with/many/nested/folders/images");
        shorten_path(&mut path);
        assert!(path.starts_with('\u{2026}'));
        assert_eq!(path.chars().count(), 26);
        assert!(path.ends_with("folders/images"));
    }
}
