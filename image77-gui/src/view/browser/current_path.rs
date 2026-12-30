//! Current directory path bar shown at the top of the browser sidebar.

use rune::tok::{self, type_};
use rune::{Align, El, row, text};

use crate::app::State;

/// Maximum characters kept from the end of a long directory path.
const MAX_PATH_CHARS: usize = 32;

/// Builds the right-aligned current directory path row.
pub(super) fn current_path(s: &State, t: &tok::Theme) -> El {
    let path = s
        .session
        .browser
        .current_node()
        .map(|node| node.path.as_path())
        .or(s.session.browser.selected.as_deref())
        .map(|path| path.display().to_string())
        .unwrap_or_default();

    row()
        .key("current-path")
        .w_full()
        .h(34.0)
        .items_center()
        .px(tok::space::S3)
        .fill(t.card)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.separator)
        .child(
            text(shorten_path(&path))
                .key("selected-path")
                .grow(1.0)
                .min_w(0.0)
                .align(Align::End)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .truncate_middle()
                .selectable(true),
        )
}

/// Shortens a long path from the start so its trailing directory stays visible.
fn shorten_path(path: &str) -> String {
    let count = path.chars().count();
    if count <= MAX_PATH_CHARS {
        return path.to_owned();
    }
    let skip = count - (MAX_PATH_CHARS - 1);
    let tail: String = path.chars().skip(skip).collect();
    format!("\u{2026}{tail}")
}

#[cfg(test)]
mod tests {
    use super::shorten_path;

    #[test]
    fn short_paths_stay_unchanged() {
        assert_eq!(shorten_path("/photos"), "/photos");
    }

    #[test]
    fn long_paths_keep_their_trailing_directory() {
        let path = "/very/long/directory/tree/with/many/nested/folders/images";
        let shortened = shorten_path(path);
        assert!(shortened.starts_with('\u{2026}'));
        assert_eq!(shortened.chars().count(), 32);
        assert!(shortened.ends_with("folders/images"));
    }
}
