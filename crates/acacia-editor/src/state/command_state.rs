use std::collections::HashSet;

use acacia_node::NodeSettings;
use uuid::Uuid;

use crate::EditorTransactionId;

use super::revised::Revised;
use super::tool::EditorTool;
use super::{AssetEntry, EditorState, Node};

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
    pub(super) nodes: Revised<Vec<Node>>,
    pub(super) selection: SelectionState,
    pub(super) viewport_status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AssetState {
    pub(super) assets: Revised<Vec<AssetEntry>>,
    pub(super) selection: SelectionState,
    pub(super) viewport_status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CommandHistory {
    pub(super) undo_stack: Vec<EditorCommand>,
    pub(super) redo_stack: Vec<EditorCommand>,
}

impl CommandHistory {
    pub(super) fn push(&mut self, command: EditorCommand) {
        self.undo_stack.push(command);
        self.redo_stack.clear();
    }

    pub(super) fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Leave `nodes` out of every selection undo and redo restore.
    pub(super) fn forget_nodes(&mut self, nodes: &HashSet<String>) {
        let commands = self.undo_stack.iter_mut().chain(&mut self.redo_stack);
        for selection in commands.flat_map(EditorCommand::selections_mut) {
            if nodes.contains(&selection.node_id) {
                selection.node_id.clear();
            }
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub(super) fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(EditorCommand::label)
    }

    pub(super) fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(EditorCommand::label)
    }

    pub(super) fn undo_transaction_id(&self) -> Option<EditorTransactionId> {
        self.undo_stack.last().map(EditorCommand::transaction_id)
    }

    pub(super) fn redo_transaction_id(&self) -> Option<EditorTransactionId> {
        self.redo_stack.last().map(EditorCommand::transaction_id)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct SelectionState {
    pub(super) node_id: String,
    pub(super) asset_id: String,
}

impl SelectionState {
    pub(super) fn empty() -> Self {
        Self::default()
    }

    pub(super) fn node(node_id: String) -> Self {
        Self {
            node_id,
            asset_id: String::new(),
        }
    }

    pub(super) fn asset(asset_id: String) -> Self {
        Self {
            node_id: String::new(),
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
        before: EditorTool,
        after: EditorTool,
    },
    World {
        transaction_id: EditorTransactionId,
        label: String,
        before: WorldState,
        after: WorldState,
    },
    TagRename {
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
    /// A project-settings file edit. The undo/redo of the *file bytes* lives in
    /// the service's settings journal (keyed off this command's transaction id); the
    /// command itself carries no in-memory state because the settings inspector
    /// re-reads the file on every refresh. It exists to keep that transaction in
    /// the engine command history so undo/redo reach the file journal in order.
    Settings {
        transaction_id: EditorTransactionId,
        label: String,
    },
}

impl EditorCommand {
    pub(super) fn transaction_id(&self) -> EditorTransactionId {
        match self {
            Self::Selection { transaction_id, .. }
            | Self::Tool { transaction_id, .. }
            | Self::World { transaction_id, .. }
            | Self::TagRename { transaction_id, .. }
            | Self::Assets { transaction_id, .. }
            | Self::Settings { transaction_id, .. } => *transaction_id,
        }
    }

    pub(super) fn label(&self) -> &str {
        match self {
            Self::Selection { label, .. }
            | Self::Tool { label, .. }
            | Self::World { label, .. }
            | Self::TagRename { label, .. }
            | Self::Assets { label, .. }
            | Self::Settings { label, .. } => label,
        }
    }

    /// The selections undoing and redoing this command restore.
    fn selections_mut(&mut self) -> Vec<&mut SelectionState> {
        match self {
            Self::Selection { before, after, .. } => vec![before, after],
            Self::World { before, after, .. } | Self::TagRename { before, after, .. } => {
                vec![&mut before.selection, &mut after.selection]
            }
            Self::Assets { before, after, .. } => {
                vec![&mut before.selection, &mut after.selection]
            }
            Self::Tool { .. } | Self::Settings { .. } => Vec::new(),
        }
    }

    pub(super) fn undo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                before,
                before_status,
                ..
            } => state.apply_selection_state(before, before_status),
            Self::Tool { before, .. } => {
                state.active_tool = before.clone();
            }
            Self::World { before, .. } => {
                state.apply_world_state(before);
            }
            Self::TagRename {
                before,
                sources_before,
                ..
            } => {
                state.node_asset_sources = sources_before.clone();
                state.apply_world_state(before);
            }
            Self::Assets { before, .. } => {
                state.apply_asset_state(before);
            }
            // The file restore is the settings journal's job; the inspector
            // re-reads the file, so there is no in-memory state to roll back.
            Self::Settings { .. } => {}
        }
    }

    pub(super) fn redo(&self, state: &mut EditorState) {
        match self {
            Self::Selection {
                after,
                after_status,
                ..
            } => state.apply_selection_state(after, after_status),
            Self::Tool { after, .. } => {
                state.active_tool = after.clone();
            }
            Self::World { after, .. } => {
                state.apply_world_state(after);
            }
            Self::TagRename {
                after,
                sources_after,
                ..
            } => {
                state.node_asset_sources = sources_after.clone();
                state.apply_world_state(after);
            }
            Self::Assets { after, .. } => {
                state.apply_asset_state(after);
            }
            Self::Settings { .. } => {}
        }
    }
}
