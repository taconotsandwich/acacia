use super::command_state::{EditorCommand, SelectionState};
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
    recorded_start: usize,
    selection: SelectionState,
    viewport_status: String,
}

/// Why an undo operation scope could not end.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum OperationScopeError {
    /// The scope is open, but a scope begun after it is still open.
    #[error("Undo operation scope {id} is not the innermost open scope; end scope {innermost} first.")]
    NotInnermost { id: u64, innermost: u64 },
    /// No open scope has this id: it was never begun, or it already ended.
    #[error("Undo operation scope {0} is not open: it was never begun, or it already ended.")]
    NotOpen(u64),
}

impl OperationScopes {
    pub(super) fn begin(&mut self, label: &str, selection: SelectionState, viewport_status: String) -> u64 {
        self.last_id += 1;
        self.open.push(OpenScope {
            id: self.last_id,
            label: label.to_string(),
            recorded_start: self.recorded.len(),
            selection,
            viewport_status,
        });
        self.last_id
    }

    pub(super) fn depth(&self) -> usize {
        self.open.len()
    }

    pub(super) fn outermost_label(&self) -> Option<&str> {
        self.open.first().map(|scope| scope.label.as_str())
    }

    pub(super) fn label_at(&self, depth: usize) -> Option<&str> {
        self.open.get(depth).map(|scope| scope.label.as_str())
    }

    pub(super) fn innermost_id(&self) -> Option<u64> {
        self.open.last().map(|scope| scope.id)
    }

    pub(super) fn innermost_recorded_start(&self) -> Option<usize> {
        self.open.last().map(|scope| scope.recorded_start)
    }

    pub(super) fn has_open(&self, id: u64) -> bool {
        self.open.iter().any(|scope| scope.id == id)
    }

    /// When `id` is the innermost open scope and nested inside a parent scope,
    /// returns `(parent_recorded_start, inner_recorded_start)` for coalescing
    /// across the closing seam.
    pub(super) fn parent_and_innermost_starts(&self, id: u64) -> Option<(usize, usize)> {
        let inner = self.open.last().filter(|scope| scope.id == id)?;
        let parent = self.open.len().checked_sub(2).and_then(|index| self.open.get(index))?;
        Some((parent.recorded_start, inner.recorded_start))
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

    /// Drop what the open scopes recorded, keeping the scopes open.
    pub(super) fn forget_recorded(&mut self) {
        self.recorded.clear();
        for scope in &mut self.open {
            scope.recorded_start = 0;
        }
    }

    /// The transaction id of the latest asset command in `recorded[start..]`
    /// before the asset command stamped with `tx`.
    pub(super) fn last_assets_tx_before(&self, start: usize, tx: EditorTransactionId) -> Option<EditorTransactionId> {
        let start = start.min(self.recorded.len());
        let pos = self.recorded[start..].iter().rposition(
            |command| matches!(command, EditorCommand::Assets { transaction_id, .. } if *transaction_id == tx),
        )?;
        self.last_assets_tx_in(start, start + pos)
    }

    /// The transaction id of the latest asset command in `recorded[start..end]`.
    pub(super) fn last_assets_tx_in(&self, start: usize, end: usize) -> Option<EditorTransactionId> {
        let end = end.min(self.recorded.len());
        let start = start.min(end);
        self.recorded[start..end]
            .iter()
            .rev()
            .find_map(|command| match command {
                EditorCommand::Assets { transaction_id, .. } => Some(*transaction_id),
                _ => None,
            })
    }

    /// The transaction id of the first asset command in `recorded[start..]`.
    pub(super) fn first_assets_tx_from(&self, start: usize) -> Option<EditorTransactionId> {
        let start = start.min(self.recorded.len());
        self.recorded[start..].iter().find_map(|command| match command {
            EditorCommand::Assets { transaction_id, .. } => Some(*transaction_id),
            _ => None,
        })
    }

    /// Absorb `absorbed_tx`'s asset rows into `kept_tx` while keeping any
    /// interleaved non-asset commands' selection and status order intact.
    pub(super) fn merge_asset_command(
        &mut self,
        kept_tx: EditorTransactionId,
        absorbed_tx: EditorTransactionId,
    ) -> bool {
        let Some(kept_idx) = self.recorded.iter().position(
            |command| matches!(command, EditorCommand::Assets { transaction_id, .. } if *transaction_id == kept_tx),
        ) else {
            return false;
        };
        let Some(absorbed_idx) = self.recorded.iter().rposition(
            |command| matches!(command, EditorCommand::Assets { transaction_id, .. } if *transaction_id == absorbed_tx),
        ) else {
            return false;
        };
        if kept_idx >= absorbed_idx {
            return false;
        }
        let EditorCommand::Assets {
            label, before, after, ..
        } = self.recorded.remove(absorbed_idx)
        else {
            unreachable!("absorbed_idx matched EditorCommand::Assets");
        };
        let absorbed_assets = after.assets;
        if before.selection != after.selection || before.viewport_status != after.viewport_status {
            self.recorded.insert(
                absorbed_idx,
                EditorCommand::Selection {
                    transaction_id: EditorTransactionId::new(),
                    label,
                    before: before.selection,
                    before_status: before.viewport_status,
                    after: after.selection,
                    after_status: after.viewport_status,
                },
            );
        }
        if let EditorCommand::Assets { after, .. } = &mut self.recorded[kept_idx] {
            after.assets = absorbed_assets;
        }
        true
    }

    /// Drop the asset command `tx` after its coalesced filesystem operation
    /// became a no-op, preserving any selection change it recorded.
    pub(super) fn drop_asset_command(&mut self, tx: EditorTransactionId) -> bool {
        let Some(index) = self.recorded.iter().rposition(
            |command| matches!(command, EditorCommand::Assets { transaction_id, .. } if *transaction_id == tx),
        ) else {
            return false;
        };
        let EditorCommand::Assets {
            label, before, after, ..
        } = self.recorded.remove(index)
        else {
            unreachable!("index matched EditorCommand::Assets");
        };
        if before.selection != after.selection || before.viewport_status != after.viewport_status {
            self.recorded.insert(
                index,
                EditorCommand::Selection {
                    transaction_id: EditorTransactionId::new(),
                    label,
                    before: before.selection,
                    before_status: before.viewport_status,
                    after: after.selection,
                    after_status: after.viewport_status,
                },
            );
        }
        true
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

    /// Close scope `id` and any nested scopes opened inside it without emitting
    /// an undo step, returning every command recorded since `start` so the
    /// caller can roll them back.
    pub(super) fn abort(&mut self, id: u64, start: usize) -> Result<Vec<EditorCommand>, OperationScopeError> {
        let Some(position) = self.open.iter().position(|scope| scope.id == id) else {
            return Err(OperationScopeError::NotOpen(id));
        };
        self.open.truncate(position);
        Ok(self.recorded.drain(start.min(self.recorded.len())..).collect())
    }

    /// Close scope `id` when it is the innermost open scope without emitting
    /// an undo step, returning every command recorded since it began along with
    /// its pre-scope selection and viewport status.
    pub(super) fn abort_innermost(
        &mut self,
        id: u64,
    ) -> Result<(Vec<EditorCommand>, SelectionState, String), OperationScopeError> {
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
        let start = scope.recorded_start.min(self.recorded.len());
        Ok((
            self.recorded.drain(start..).collect(),
            scope.selection,
            scope.viewport_status,
        ))
    }

    /// The open scopes without what they recorded, for a history that
    /// replaces this one.
    pub(super) fn carried_over(&self) -> Self {
        Self {
            open: self
                .open
                .iter()
                .map(|scope| OpenScope {
                    id: scope.id,
                    label: scope.label.clone(),
                    recorded_start: 0,
                    selection: SelectionState::default(),
                    viewport_status: String::new(),
                })
                .collect(),
            recorded: Vec::new(),
            last_id: self.last_id,
        }
    }
}

#[cfg(test)]
#[path = "../tests/state/scoped_selection.rs"]
mod tests;
