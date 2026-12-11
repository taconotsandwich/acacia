use std::fmt;

use super::command_state::EditorCommand;
use crate::EditorTransactionId;

/// The undo operation scopes open on a command history, innermost last.
///
/// While any scope is open, every command the history records collects here
/// instead of on the undo stack. Ending the outermost scope turns what it
/// collected into one undo step under its label; inner labels are ignored.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct OperationScopes {
    open: Vec<OpenScope>,
    recorded: Vec<EditorCommand>,
    last_id: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct OpenScope {
    id: u64,
    label: String,
}

/// Why an undo operation scope could not end.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OperationScopeError {
    /// The scope is open, but a scope begun after it is still open.
    NotInnermost { id: u64, innermost: u64 },
    /// No open scope has this id: it was never begun, or it already ended.
    NotOpen(u64),
}

impl fmt::Display for OperationScopeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInnermost { id, innermost } => write!(
                formatter,
                "Undo operation scope {id} is not the innermost open scope; end scope {innermost} first."
            ),
            Self::NotOpen(id) => write!(
                formatter,
                "Undo operation scope {id} is not open: it was never begun, or it already ended."
            ),
        }
    }
}

impl std::error::Error for OperationScopeError {}

impl OperationScopes {
    pub(super) fn begin(&mut self, label: &str) -> u64 {
        self.last_id += 1;
        self.open.push(OpenScope {
            id: self.last_id,
            label: label.to_string(),
        });
        self.last_id
    }

    pub(super) fn depth(&self) -> usize {
        self.open.len()
    }

    pub(super) fn outermost_label(&self) -> Option<&str> {
        self.open.first().map(|scope| scope.label.as_str())
    }

    /// Keep `command` for the open scope, or hand it back when none is open.
    pub(super) fn collect(&mut self, command: EditorCommand) -> Option<EditorCommand> {
        if self.open.is_empty() {
            return Some(command);
        }
        self.recorded.push(command);
        None
    }

    /// End scope `id`. Ending the outermost scope returns the undo step its
    /// edits make, if it recorded any.
    pub(super) fn end(&mut self, id: u64) -> Result<Option<EditorCommand>, OperationScopeError> {
        let innermost = self.open.last().map(|scope| scope.id);
        if innermost != Some(id) {
            return Err(match innermost {
                Some(innermost) if self.open.iter().any(|scope| scope.id == id) => {
                    OperationScopeError::NotInnermost { id, innermost }
                }
                _ => OperationScopeError::NotOpen(id),
            });
        }
        let scope = self.open.pop().expect("the innermost scope was checked above");
        if !self.open.is_empty() || self.recorded.is_empty() {
            return Ok(None);
        }
        Ok(Some(EditorCommand::Group {
            transaction_id: EditorTransactionId::new(),
            label: scope.label,
            commands: std::mem::take(&mut self.recorded),
        }))
    }

    /// End every scope past `depth`, innermost first. Returns the label of
    /// the outermost scope ended and the undo step it made, if any.
    pub(super) fn end_past(&mut self, depth: usize) -> Option<(String, Option<EditorCommand>)> {
        let label = self.open.get(depth)?.label.clone();
        let mut step = None;
        while self.open.len() > depth {
            let id = self.open.last().expect("a scope is open past depth").id;
            step = self.end(id).expect("the innermost scope always ends");
        }
        Some((label, step))
    }

    /// Drop what the open scopes recorded, keeping the scopes open.
    pub(super) fn forget_recorded(&mut self) {
        self.recorded.clear();
    }

    pub(super) fn recorded_commands(&self) -> impl Iterator<Item = &EditorCommand> {
        self.recorded.iter()
    }

    pub(super) fn recorded_commands_mut(&mut self) -> impl Iterator<Item = &mut EditorCommand> {
        self.recorded.iter_mut()
    }

    pub(super) fn recorded_len(&self) -> usize {
        self.recorded.len()
    }

    pub(super) fn recorded_commands_from_mut(&mut self, start: usize) -> &mut [EditorCommand] {
        &mut self.recorded[start..]
    }

    /// Close scope `id` without emitting an undo step, returning every command
    /// recorded since `start` so the caller can roll them back.
    pub(super) fn abort(&mut self, id: u64, start: usize) -> Result<Vec<EditorCommand>, OperationScopeError> {
        let innermost = self.open.last().map(|scope| scope.id);
        if innermost != Some(id) {
            return Err(match innermost {
                Some(innermost) if self.open.iter().any(|scope| scope.id == id) => {
                    OperationScopeError::NotInnermost { id, innermost }
                }
                _ => OperationScopeError::NotOpen(id),
            });
        }
        self.open.pop().expect("the innermost scope was checked above");
        Ok(self.recorded.drain(start..).collect())
    }

    /// The open scopes without what they recorded, for a history that
    /// replaces this one.
    pub(super) fn carried_over(&self) -> Self {
        Self {
            open: self.open.clone(),
            recorded: Vec::new(),
            last_id: self.last_id,
        }
    }
}

#[cfg(test)]
#[path = "../tests/state/scoped_selection.rs"]
mod tests;
