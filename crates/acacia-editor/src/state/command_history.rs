use super::command_state::EditorCommand;
use super::console::ConsoleEntry;
use super::EditorState;

impl EditorState {
    pub fn undo(&mut self) -> Option<String> {
        let Some(command) = self.history.undo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to undo.", "history"));
            return None;
        };

        let label = command.label().to_string();
        command.undo(self);
        self.history.redo_stack.push(command);
        self.console_entries
            .push(ConsoleEntry::info(format!("Undid {label}"), "history"));
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let Some(command) = self.history.redo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to redo.", "history"));
            return None;
        };

        let label = command.label().to_string();
        command.redo(self);
        self.history.undo_stack.push(command);
        self.console_entries
            .push(ConsoleEntry::info(format!("Redid {label}"), "history"));
        Some(label)
    }

    pub fn next_undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn next_redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    pub(super) fn execute_command(&mut self, command: EditorCommand) {
        let label = command.label().to_string();
        command.redo(self);
        self.history.push(command);
        self.console_entries
            .push(ConsoleEntry::info(label, "command"));
    }
}
