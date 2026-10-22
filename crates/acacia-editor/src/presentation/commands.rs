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
#[path = "../tests/presentation/commands/mod.rs"]
mod tests;
