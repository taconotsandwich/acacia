#[derive(Clone, Debug, Default)]
pub struct EditCommandState {
    pub playing: bool,
    pub text_focused: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_name: String,
    pub redo_name: String,
    pub has_selection: bool,
    pub can_rename: bool,
    pub selection_count: usize,
    pub graph_focused: bool,
    pub graph_clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditCommands {
    pub undo: bool,
    pub redo: bool,
    pub undo_label: String,
    pub redo_label: String,
    pub copy: bool,
    pub paste: bool,
    pub duplicate: bool,
    pub delete: bool,
    pub rename: bool,
    pub clear_selection: bool,
}

impl EditCommandState {
    pub fn commands(&self) -> EditCommands {
        let editable = !self.playing && !self.text_focused;
        let world_selection = editable && self.has_selection;
        EditCommands {
            undo: editable && self.can_undo,
            redo: editable && self.can_redo,
            undo_label: label("Undo", &self.undo_name),
            redo_label: label("Redo", &self.redo_name),
            copy: editable && self.graph_focused,
            paste: editable && self.graph_focused && self.graph_clipboard,
            duplicate: editable && (self.graph_focused || self.has_selection),
            delete: world_selection,
            rename: editable && self.can_rename && self.selection_count == 1,
            clear_selection: world_selection,
        }
    }
}

fn label(action: &str, name: &str) -> String {
    if name.is_empty() {
        action.to_owned()
    } else {
        format!("{action} {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_text_or_playing_reserves_destructive_shortcuts() {
        for (playing, text_focused) in [(true, false), (false, true)] {
            let commands = EditCommandState {
                playing,
                text_focused,
                can_undo: true,
                can_redo: true,
                has_selection: true,
                can_rename: true,
                selection_count: 1,
                graph_focused: true,
                graph_clipboard: true,
                ..Default::default()
            }
            .commands();
            assert!(!commands.undo && !commands.redo && !commands.copy && !commands.paste);
            assert!(
                !commands.duplicate
                    && !commands.delete
                    && !commands.rename
                    && !commands.clear_selection
            );
        }
    }

    #[test]
    fn graph_clipboard_and_single_rename_target_control_availability() {
        let mut state = EditCommandState {
            graph_clipboard: true,
            can_rename: true,
            selection_count: 2,
            ..Default::default()
        };
        assert!(!state.commands().paste);
        assert!(!state.commands().rename);
        state.graph_focused = true;
        assert!(state.commands().copy && state.commands().paste && state.commands().duplicate);
        state.selection_count = 1;
        assert!(state.commands().rename);
        state.undo_name = "Rename Camera".into();
        assert_eq!(state.commands().undo_label, "Undo Rename Camera");
        assert_eq!(state.commands().redo_label, "Redo");
    }
}
