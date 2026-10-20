use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::handle::{HandleState, UntypedHandle};
use acacia_core::AssetId;

/// Tracks a group of asset handles for bulk loading operations.
/// Provides progress tracking and completion status.
pub struct GroupHandle {
    handles: Vec<(AssetId, UntypedHandle)>,
}

impl GroupHandle {
    pub fn new(handles: Vec<(AssetId, UntypedHandle)>) -> Self {
        GroupHandle { handles }
    }

    /// Number of assets in this group.
    pub fn total_count(&self) -> usize {
        self.handles.len()
    }

    /// Number of assets that have finished loading successfully.
    pub fn loaded_count(&self) -> usize {
        self.handles
            .iter()
            .filter(|(_, h)| h.state() == HandleState::Loaded)
            .count()
    }

    /// Number of failed or missing assets.
    pub fn failed_count(&self) -> usize {
        self.handles
            .iter()
            .filter(|(_, h)| matches!(h.state(), HandleState::Failed | HandleState::Missing))
            .count()
    }

    /// Loading progress from 0.0 to 1.0.
    /// Returns 1.0 if the group is empty.
    pub fn progress(&self) -> f32 {
        if self.handles.is_empty() {
            return 1.0;
        }
        let done = self.loaded_count() + self.failed_count();
        done as f32 / self.handles.len() as f32
    }

    /// True when all assets are loaded (or group is empty).
    pub fn is_complete(&self) -> bool {
        self.handles
            .iter()
            .all(|(_, h)| h.state() == HandleState::Loaded)
    }

    /// True if any asset in the group has failed.
    pub fn has_failed(&self) -> bool {
        self.handles
            .iter()
            .any(|(_, h)| matches!(h.state(), HandleState::Failed | HandleState::Missing))
    }

    /// Failed assets and their current error messages.
    pub fn errors(&self) -> Vec<(AssetId, String)> {
        self.handles
            .iter()
            .filter_map(|(id, h)| h.error().map(|error| (*id, error.to_string())))
            .collect()
    }

    /// Returns the asset IDs in this group.
    pub fn asset_ids(&self) -> Vec<AssetId> {
        self.handles.iter().map(|(id, _)| *id).collect()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/group_handle/mod.rs"]
mod tests;
