use super::command_state::EditorCommand;
use super::console::ConsoleEntry;
use super::EditorState;
use crate::{EditorHistoryReplay, EditorTransactionId};

impl EditorState {
    pub fn undo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.undo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to undo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.undo(self);
        self.history.redo_stack.push(command);
        self.console_entries.push(ConsoleEntry::info(
            format!("Undid {}", replay.label),
            "history",
        ));
        Some(replay)
    }

    pub fn redo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.redo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to redo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.redo(self);
        self.history.undo_stack.push(command);
        self.console_entries.push(ConsoleEntry::info(
            format!("Redid {}", replay.label),
            "history",
        ));
        Some(replay)
    }

    pub fn next_undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn next_redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    pub fn next_undo_transaction_id(&self) -> Option<EditorTransactionId> {
        self.history.undo_transaction_id()
    }

    pub fn next_redo_transaction_id(&self) -> Option<EditorTransactionId> {
        self.history.redo_transaction_id()
    }

    pub(super) fn execute_command(&mut self, command: EditorCommand) {
        if let Some(command) = self.hold_world_command(command) {
            self.run_command(command);
        }
    }

    pub(super) fn run_command(&mut self, command: EditorCommand) {
        let label = command.label().to_string();
        command.redo(self);
        self.history.push(command);
        self.console_entries
            .push(ConsoleEntry::info(label, "command"));
    }
}
