use std::fmt;
use std::path::PathBuf;

use acacia_core::AssetId;
use uuid::Uuid;

/// Opaque identity shared by an editor history command and any filesystem
/// operation committed as part of that command.
///
/// Labels remain presentation text and are deliberately not part of history
/// correlation. A fresh id is generated for every independently undoable
/// command, even when two neighboring commands have the same label.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct EditorTransactionId(Uuid);

impl EditorTransactionId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// Reuse the identity owned by a higher-level authoring transaction.
    /// Graph gestures use this to correlate their model commit, exact-byte file
    /// rewrite, and editor undo record without falling back to display labels.
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl Default for EditorTransactionId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for EditorTransactionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Metadata produced when an editor command is undone or redone.
///
/// Filesystem journals enrich the command-history result with the assets and
/// paths they replayed. Editor-owned document sessions can use this metadata to
/// reload exact restored bytes without coupling the history layer to a specific
/// document type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorHistoryReplay {
    pub transaction_id: EditorTransactionId,
    pub label: String,
    pub affected_asset_ids: Vec<AssetId>,
    pub affected_paths: Vec<PathBuf>,
}

impl EditorHistoryReplay {
    pub(crate) fn command(transaction_id: EditorTransactionId, label: impl Into<String>) -> Self {
        Self {
            transaction_id,
            label: label.into(),
            affected_asset_ids: Vec::new(),
            affected_paths: Vec::new(),
        }
    }

    pub(crate) fn add_asset(&mut self, asset_id: AssetId) {
        if !self.affected_asset_ids.contains(&asset_id) {
            self.affected_asset_ids.push(asset_id);
        }
    }

    pub(crate) fn add_path(&mut self, path: PathBuf) {
        if !self.affected_paths.contains(&path) {
            self.affected_paths.push(path);
        }
    }

    /// Take in what a filesystem journal replayed for this step: the step's
    /// own transaction, or one of those an undo operation scope grouped into
    /// it.
    pub(crate) fn absorb_filesystem(&mut self, filesystem: Self) {
        for asset_id in filesystem.affected_asset_ids {
            self.add_asset(asset_id);
        }
        for path in filesystem.affected_paths {
            self.add_path(path);
        }
    }
}
