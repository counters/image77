//! Folder picker requests and result handling.

use rune::{FileDialogOptions, FileDialogResult, Tx};

use image77_core::tree::Tree;

use super::loading::start_load;
use super::state::State;

pub(crate) fn request_folder(state: &mut State, tx: &mut Tx) {
    if state.picking {
        return;
    }
    state.picking = true;
    tx.open_folder(
        FileDialogOptions {
            title: "Open folder".into(),
            ..Default::default()
        },
        |state: &mut State, result, _| apply_folder_result(state, result),
    );
}

fn apply_folder_result(state: &mut State, result: FileDialogResult) {
    state.picking = false;
    match result {
        Ok(Some(path)) => {
            let tree = Tree::new(path);
            state.selected = Some(tree.root_path().to_path_buf());
            state.error = None;
            state.selected_file = None;
            state.selected_file_index = None;
            state.selected_image = None;
            state.previews.clear();
            state.previews_synced = None;
            state.viewer = None;
            state.viewer_nav_hover = false;
            let root_path = std::sync::Arc::clone(tree.root_node().shared_path());
            state.tree = Some(tree);
            start_load(state, root_path);
        }
        Ok(None) => {}
        Err(error) => state.error = Some(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::FileDialogError;
    use std::path::PathBuf;

    #[test]
    fn picker_errors_are_reported_without_losing_the_selection() {
        let mut state = State {
            picking: true,
            ..State::default()
        };
        let chosen = PathBuf::from("/tmp/photo-library");

        apply_folder_result(&mut state, Ok(Some(chosen.clone())));
        assert_eq!(state.selected, Some(chosen.clone()));
        assert!(!state.picking);
        assert!(state.tree.is_some());

        state.picking = true;
        apply_folder_result(
            &mut state,
            Err(FileDialogError("portal unavailable".into())),
        );

        assert_eq!(state.selected, Some(chosen));
        assert_eq!(state.error.as_deref(), Some("portal unavailable"));
        assert!(!state.picking);
    }
}
