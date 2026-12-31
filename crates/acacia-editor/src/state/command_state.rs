use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_node::NodeSettings;
use uuid::Uuid;

use crate::EditorTransactionId;

use super::heap_bytes::{HeapBytes, changed_node_bytes};
use super::operation_scopes::{OperationScopeError, OperationScopes};
use super::tool::ToolId;
use super::{AssetEntry, EditorState, Node, Revised};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WorldDocumentMetadata {
    pub(super) relative_path: String,
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) format_version: u32,
    pub(super) settings: NodeSettings,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WorldState {
    pub(super) nodes: Revised<Vec<Arc<Node>>>,
    pub(super) selection: SelectionState,
    pub(super) viewport_status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AssetState {
    pub(super) assets: Revised<Vec<AssetEntry>>,
    pub(super) selection: SelectionState,
    pub(super) viewport_status: String,
}

/// What the undo history may hold, by the estimate of
/// [`EditorCommand::held_bytes`]. An edit of a node takes a few kilobytes and
/// an edit of the asset list a copy of the list, so this keeps thousands of
/// the first and dozens of the second in a project of ten thousand assets.
const HISTORY_BYTES: usize = 256 * 1024 * 1024;

/// One step undo and redo take, and the bytes it holds.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HistoryStep {
    pub(super) command: EditorCommand,
    held_bytes: usize,
}

impl std::ops::Deref for HistoryStep {
    type Target = EditorCommand;

    fn deref(&self) -> &EditorCommand {
        &self.command
    }
}

impl std::ops::DerefMut for HistoryStep {
    fn deref_mut(&mut self) -> &mut EditorCommand {
        &mut self.command
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CommandHistory {
    pub(super) undo_stack: Vec<HistoryStep>,
    pub(super) redo_stack: Vec<HistoryStep>,
    pub(super) scopes: OperationScopes,
    pub(super) hold: super::held_world_command::WorldHold,
    /// Bytes the session journals hold for commands the open scopes
    /// recorded, which join the step those become.
    scoped_journal_bytes: HashMap<EditorTransactionId, usize>,
    /// The bytes the undo stack may hold.
    pub(super) limit: usize,
}

impl Default for CommandHistory {
    fn default() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            scopes: OperationScopes::default(),
            hold: super::held_world_command::WorldHold::default(),
            scoped_journal_bytes: HashMap::new(),
            limit: HISTORY_BYTES,
        }
    }
}

impl CommandHistory {
    pub(super) fn push(&mut self, command: EditorCommand) {
        self.redo_stack.clear();
        if let Some(command) = self.scopes.collect(command) {
            self.push_step(command, 0);
        }
    }

    fn push_step(&mut self, command: EditorCommand, journal_bytes: usize) {
        self.undo_stack.push(HistoryStep {
            held_bytes: command.held_bytes() + journal_bytes,
            command,
        });
        self.drop_oldest();
    }

    /// Let go of the oldest undo steps until the rest are within the limit.
    /// The newest step stays, however much it holds, so the last edit can
    /// always be undone. Whether the document is saved is judged by its
    /// contents and not by a place in the history, so it does not change.
    fn drop_oldest(&mut self) {
        let mut held: usize = self.undo_stack.iter().map(|step| step.held_bytes).sum();
        let mut dropped = 0;
        while held > self.limit && dropped + 1 < self.undo_stack.len() {
            held -= self.undo_stack[dropped].held_bytes;
            dropped += 1;
        }
        self.undo_stack.drain(..dropped);
    }

    /// Count the `bytes` a session journal holds for the command
    /// `transaction_id`, in place of what was counted for it before while a
    /// scope is open.
    pub(super) fn count_journal_bytes(&mut self, transaction_id: EditorTransactionId, bytes: usize) {
        if self.scopes.depth() > 0 {
            self.scoped_journal_bytes.insert(transaction_id, bytes);
        } else if let Some(step) = self.undo_stack.last_mut()
            && step.transaction_id() == transaction_id
        {
            step.held_bytes += bytes;
            self.drop_oldest();
        }
    }

    /// Clear both stacks. Open scopes stay open; what they recorded goes.
    pub(super) fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.scoped_journal_bytes.clear();
        self.scopes.forget_recorded();
    }

    pub(super) fn end_scope(&mut self, id: u64) -> Result<(), OperationScopeError> {
        let step = self.scopes.end(id)?;
        if self.scopes.depth() == 0 {
            let journaled = std::mem::take(&mut self.scoped_journal_bytes);
            if let Some(step) = step {
                let bytes = step.transaction_ids().iter().filter_map(|id| journaled.get(id)).sum();
                self.push_step(step, bytes);
            }
        }
        Ok(())
    }

    /// Leave `nodes` out of every selection undo and redo restore. A restore
    /// whose active node is left out makes the first node it keeps active,
    /// as the live selection does.
    pub(super) fn forget_nodes(&mut self, nodes: &HashSet<String>) {
        let commands = self
            .undo_stack
            .iter_mut()
            .chain(&mut self.redo_stack)
            .map(|step| &mut step.command)
            .chain(self.scopes.recorded_commands_mut());
        for selection in commands.flat_map(EditorCommand::selections_mut) {
            selection.node_ids.retain(|id| !nodes.contains(id));
            if nodes.contains(&selection.node_id) {
                selection.node_id = selection.node_ids.first().cloned().unwrap_or_default();
            }
        }
    }

    /// Undo and redo are refused while an undo operation scope is open.
    pub(super) fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty() && self.scopes.depth() == 0
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty() && self.scopes.depth() == 0
    }

    pub(super) fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|step| step.label())
    }

    pub(super) fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|step| step.label())
    }

    /// The transactions the next undo reverts, newest first.
    pub(super) fn undo_transaction_ids(&self) -> Vec<EditorTransactionId> {
        let mut ids = self
            .undo_stack
            .last()
            .map(|step| step.transaction_ids())
            .unwrap_or_default();
        ids.reverse();
        ids
    }

    /// The transactions the next redo replays, in the order they were made.
    pub(super) fn redo_transaction_ids(&self) -> Vec<EditorTransactionId> {
        self.redo_stack
            .last()
            .map(|step| step.transaction_ids())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct SelectionState {
    pub(super) node_id: String,
    pub(super) node_ids: Vec<String>,
    pub(super) asset_id: String,
}

impl SelectionState {
    pub(super) fn empty() -> Self {
        Self::default()
    }

    pub(super) fn node(node_id: String) -> Self {
        Self {
            node_ids: vec![node_id.clone()],
            node_id,
            asset_id: String::new(),
        }
    }

    pub(super) fn asset(asset_id: String) -> Self {
        Self {
            node_id: String::new(),
            node_ids: Vec::new(),
            asset_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum EditorCommand {
    Selection {
        transaction_id: EditorTransactionId,
        label: String,
        before: SelectionState,
        before_status: String,
        after: SelectionState,
        after_status: String,
    },
    Tool {
        transaction_id: EditorTransactionId,
        label: String,
        before: ToolId,
        after: ToolId,
    },
    World {
        transaction_id: EditorTransactionId,
        label: String,
        before: WorldState,
        after: WorldState,
    },
    /// A world edit that also changes the node asset sources the world
    /// expands from: a tag rename rewrites the tags they hold, and an Apply
    /// writes an instance's overrides into one.
    WorldAndSources {
        transaction_id: EditorTransactionId,
        label: String,
        before: WorldState,
        after: WorldState,
        sources_before: std::collections::HashMap<String, acacia_node::NodeFile>,
        sources_after: std::collections::HashMap<String, acacia_node::NodeFile>,
    },
    Assets {
        transaction_id: EditorTransactionId,
        label: String,
        before: AssetState,
        after: AssetState,
    },
    /// An edit whose undo and redo live in a session journal keyed off this
    /// command's transaction id: a project-settings file rewrite, whose bytes
    /// the settings journal restores, or a custom step, whose commands the
    /// editor extension code runs. The command carries no in-memory state,
    /// since the settings inspector re-reads the file on every refresh and a
    /// custom step changes only the extension's own state. It keeps the
    /// transaction in the command history so undo and redo reach the journal
    /// in order.
    Journaled {
        transaction_id: EditorTransactionId,
        label: String,
    },
    /// Every command recorded inside one undo operation scope, as one step:
    /// undone newest first and redone in the order they were made.
    Group {
        transaction_id: EditorTransactionId,
        label: String,
        commands: Vec<EditorCommand>,
    },
}

impl EditorCommand {
    pub(super) fn transaction_id(&self) -> EditorTransactionId {
        match self {
            Self::Selection { transaction_id, .. }
            | Self::Tool { transaction_id, .. }
            | Self::World { transaction_id, .. }
            | Self::WorldAndSources { transaction_id, .. }
            | Self::Assets { transaction_id, .. }
            | Self::Journaled { transaction_id, .. }
            | Self::Group { transaction_id, .. } => *transaction_id,
        }
    }

    /// The transactions this command made: a group's are its commands', in
    /// the order they were made.
    pub(super) fn transaction_ids(&self) -> Vec<EditorTransactionId> {
        match self {
            Self::Group { commands, .. } => commands.iter().flat_map(Self::transaction_ids).collect(),
            _ => vec![self.transaction_id()],
        }
    }

    pub(super) fn label(&self) -> &str {
        match self {
            Self::Selection { label, .. }
            | Self::Tool { label, .. }
            | Self::World { label, .. }
            | Self::WorldAndSources { label, .. }
            | Self::Assets { label, .. }
            | Self::Journaled { label, .. }
            | Self::Group { label, .. } => label,
        }
    }

    /// About how many bytes this command alone keeps in memory: what it holds
    /// that neither its neighbours nor the live state shares.
    ///
    /// Steps chain, since the state one leaves is the state the next finds,
    /// so a world or asset edit adds one state and not two. Of its two sides
    /// the larger counts, because after an undo it is the later one that
    /// nothing else holds. Node lists share the nodes an edit left alone.
    pub(super) fn held_bytes(&self) -> usize {
        size_of::<HistoryStep>()
            + match self {
                Self::Selection {
                    label,
                    before,
                    before_status,
                    after,
                    after_status,
                    ..
                } => {
                    label.heap_bytes()
                        + before.heap_bytes()
                        + before_status.heap_bytes()
                        + after.heap_bytes()
                        + after_status.heap_bytes()
                }
                Self::World {
                    label, before, after, ..
                } => label.heap_bytes() + changed_node_bytes(before, after),
                Self::WorldAndSources {
                    label,
                    before,
                    after,
                    sources_before,
                    sources_after,
                    ..
                } => {
                    label.heap_bytes()
                        + changed_node_bytes(before, after)
                        + sources_before.heap_bytes()
                        + sources_after.heap_bytes()
                }
                Self::Assets {
                    label, before, after, ..
                } => {
                    let assets = if before.assets.revision() == after.assets.revision() {
                        0
                    } else {
                        before.assets.heap_bytes().max(after.assets.heap_bytes())
                    };
                    label.heap_bytes() + assets
                }
                Self::Tool { label, .. } | Self::Journaled { label, .. } => label.heap_bytes(),
                Self::Group { label, commands, .. } => {
                    label.heap_bytes() + commands.iter().map(Self::held_bytes).sum::<usize>()
                }
            }
    }

    /// The selections undoing and redoing this command restore.
    pub(super) fn selections_mut(&mut self) -> Vec<&mut SelectionState> {
        match self {
            Self::Selection { before, after, .. } => vec![before, after],
            Self::World { before, after, .. } | Self::WorldAndSources { before, after, .. } => {
                vec![&mut before.selection, &mut after.selection]
            }
            Self::Assets { before, after, .. } => {
                vec![&mut before.selection, &mut after.selection]
            }
            Self::Group { commands, .. } => commands.iter_mut().flat_map(Self::selections_mut).collect(),
            Self::Tool { .. } | Self::Journaled { .. } => Vec::new(),
        }
    }

    pub(super) fn undo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                before, before_status, ..
            } => state.apply_selection_state(before, before_status),
            Self::Tool { before, .. } => {
                state.active_tool = state.tools.known(before);
            }
            Self::World { before, .. } => {
                state.apply_world_state(before);
            }
            Self::WorldAndSources {
                before, sources_before, ..
            } => {
                state.node_asset_sources = sources_before.clone();
                state.apply_world_state(before);
            }
            Self::Assets { before, .. } => {
                state.apply_asset_state(before);
            }
            // The restore is the session journal's job; there is no
            // in-memory state to roll back.
            Self::Journaled { .. } => {}
            Self::Group { commands, .. } => {
                for command in commands.iter().rev() {
                    command.undo(state);
                }
            }
        }
    }

    pub(super) fn redo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                after, after_status, ..
            } => state.apply_selection_state(after, after_status),
            Self::Tool { after, .. } => {
                state.active_tool = state.tools.known(after);
            }
            Self::World { after, .. } => {
                state.apply_world_state(after);
            }
            Self::WorldAndSources {
                after, sources_after, ..
            } => {
                state.node_asset_sources = sources_after.clone();
                state.apply_world_state(after);
            }
            Self::Assets { after, .. } => {
                state.apply_asset_state(after);
            }
            Self::Journaled { .. } => {}
            Self::Group { commands, .. } => {
                for command in commands {
                    command.redo(state);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/state/history_limit.rs"]
mod tests;
