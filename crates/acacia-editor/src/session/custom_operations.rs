//! Custom undo steps: edits of the editor extension code's own state, done
//! and undone by commands of that code. The session holds the commands the
//! loaded code runs them with and a journal of each step's commands, keyed
//! off the step's transaction id. When that code unloads its commands go
//! with it, so the history keeps no step that would need them: a barrier
//! goes behind the newest one.

use std::collections::{BTreeMap, HashSet};

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::EditorTransactionId;

/// The commands a custom undo step runs: `apply` does and redoes it,
/// `revert` undoes it, and both take `arguments`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CustomOperation {
    pub apply: String,
    pub revert: String,
    pub arguments: BTreeMap<String, String>,
}

impl CustomOperation {
    fn retained_bytes(&self) -> usize {
        let arguments: usize = self
            .arguments
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum();
        self.apply.len() + self.revert.len() + arguments
    }
}

/// Failure running a command of a custom undo step.
#[derive(Debug, thiserror::Error)]
pub enum CustomOperationError {
    #[error("No loaded editor extension code runs custom undo steps")]
    Unavailable,
    #[error("{0}")]
    Command(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Runs the commands of custom undo steps in the loaded editor extension
/// code. They run while the session is busy with the step, so a command
/// changes only the extension's own state.
pub trait CustomOperationCommands: std::fmt::Debug {
    fn run(&mut self, command_id: &str, arguments: &BTreeMap<String, String>) -> Result<(), CustomOperationError>;
}

/// The custom commands the loaded extension code installed, and the steps
/// the history holds of them.
#[derive(Debug, Default)]
pub(super) struct CustomOperationDomain {
    commands: Option<Box<dyn CustomOperationCommands + Send>>,
    undo: Vec<(EditorTransactionId, CustomOperation)>,
    redo: Vec<(EditorTransactionId, CustomOperation)>,
}

impl CustomOperationDomain {
    fn run(&mut self, command_id: &str, arguments: &BTreeMap<String, String>) -> Result<(), CustomOperationError> {
        self.commands
            .as_mut()
            .ok_or(CustomOperationError::Unavailable)?
            .run(command_id, arguments)
    }

    /// Undo, or redo, the custom steps of `ids` in that order, as a whole:
    /// when one fails, those already run go back the other way.
    pub(super) fn replay(&mut self, ids: &[EditorTransactionId], undo: bool) -> Result<(), CustomOperationError> {
        let mut replayed = Vec::new();
        for id in ids {
            if let Err(error) = self.replay_one(*id, undo) {
                for id in replayed.iter().rev() {
                    let _ = self.replay_one(*id, !undo);
                }
                return Err(error);
            }
            replayed.push(*id);
        }
        Ok(())
    }

    /// Revert and discard the custom steps of `ids` in order for an aborted
    /// scope without placing them onto the redo stack.
    pub(super) fn abort(&mut self, ids: &[EditorTransactionId]) -> Result<(), CustomOperationError> {
        for id in ids {
            let Some(index) = self.undo.iter().rposition(|(step, _)| step == id) else {
                continue;
            };
            let (_, operation) = self.undo.remove(index);
            self.run(&operation.revert, &operation.arguments)?;
        }
        Ok(())
    }

    /// Run the command that undoes, or redoes, step `id` when it is a custom
    /// step, and move it to the other side of the journal.
    fn replay_one(&mut self, id: EditorTransactionId, undo: bool) -> Result<(), CustomOperationError> {
        let from = if undo { &self.undo } else { &self.redo };
        let Some(index) = from.iter().rposition(|(step, _)| *step == id) else {
            return Ok(());
        };
        let operation = from[index].1.clone();
        let command = if undo { &operation.revert } else { &operation.apply };
        self.run(command, &operation.arguments)?;
        let (from, to) = if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        to.push(from.remove(index));
        Ok(())
    }
}

impl EditorSession {
    /// Install the commands the loaded editor extension code runs custom
    /// undo steps with, replacing what an earlier load installed. The steps
    /// the history holds needed the earlier code, so a barrier goes behind
    /// the newest of them.
    pub fn replace_custom_operation_commands(&mut self, commands: Option<Box<dyn CustomOperationCommands + Send>>) {
        let domain = self.extensions.custom_operations_mut();
        let unplayable: HashSet<EditorTransactionId> = domain
            .undo
            .drain(..)
            .chain(domain.redo.drain(..))
            .map(|(id, _)| id)
            .collect();
        domain.commands = commands;
        if !unplayable.is_empty() {
            self.workspace.state.drop_history_behind(&unplayable);
        }
    }

    /// Run `operation`'s apply command and record it as one undo step
    /// labelled `label`, whose undo runs its revert command.
    pub(crate) fn execute_custom_operation(&mut self, label: &str, operation: CustomOperation) -> EditorCommandResult {
        if let Err(error) = self
            .extensions
            .custom_operations_mut()
            .run(&operation.apply, &operation.arguments)
        {
            return custom_failed(label, &error);
        }
        self.record_custom_operation(label, operation)
    }

    /// Record `operation`, already applied, as one undo step labelled
    /// `label`, without running its apply command.
    pub(crate) fn record_custom_operation(&mut self, label: &str, operation: CustomOperation) -> EditorCommandResult {
        if self.extensions.custom_operations_mut().commands.is_none() {
            return custom_failed(label, &CustomOperationError::Unavailable);
        }
        let id = self.workspace.state.record_custom_edit(label.to_string());
        let bytes = operation.retained_bytes();
        self.workspace.state.count_journal_bytes(id, bytes);
        let held = self.workspace.state.history_transaction_ids();
        let domain = self.extensions.custom_operations_mut();
        domain.undo.push((id, operation));
        domain.undo.retain(|(id, _)| held.contains(id));
        domain.redo.clear();
        EditorCommandResult::succeeded(
            format!("Recorded {label}."),
            "history",
            vec![EditorRefreshHint::History],
        )
    }
}

impl EditorSession {
    /// Report that the undo or redo `prefix` names left everything as it
    /// was, since a custom step's command failed.
    pub(super) fn report_history_failure(&mut self, prefix: &str, error: &CustomOperationError) -> EditorCommandResult {
        let message = format!("{prefix}: {error}");
        self.workspace.state.report_error(&message, "history");
        EditorCommandResult::failed(
            message,
            "history",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console],
        )
    }
}

fn custom_failed(label: &str, error: &CustomOperationError) -> EditorCommandResult {
    EditorCommandResult::failed(
        format!("{label} failed: {error}"),
        "history",
        EditorCommandErrorKind::State,
        vec![EditorRefreshHint::Console],
    )
}
