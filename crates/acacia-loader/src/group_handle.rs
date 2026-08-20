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

    /// Number of assets that have failed to load.
    pub fn failed_count(&self) -> usize {
        self.handles
            .iter()
            .filter(|(_, h)| h.state() == HandleState::Failed)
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
            .any(|(_, h)| h.state() == HandleState::Failed)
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
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::error::AssetError;
    use crate::handle::Handle;
    use acacia_core::{Asset, Resource};

    struct DummyAsset;
    impl Resource for DummyAsset {}
    impl Asset for DummyAsset {
        const TYPE_NAME: &'static str = "DummyAsset";
    }

    fn make_handle(state: HandleState) -> (AssetId, UntypedHandle) {
        let id = AssetId::new();
        let handle = Handle::<DummyAsset>::new(id);
        match state {
            HandleState::NotLoaded => {}
            HandleState::Loading => {
                handle.set_loading();
            }
            HandleState::Loaded => {
                handle.set_loading();
                handle.set_loaded(DummyAsset);
            }
            HandleState::Failed => {
                handle.set_loading();
                handle.set_failed(Arc::new(AssetError::NotFound("test failure".to_string())));
            }
            HandleState::Missing => {
                handle.set_missing();
            }
        }
        let untyped = UntypedHandle::from_typed(&handle);
        (id, untyped)
    }

    #[test]
    fn empty_group_is_complete() {
        let group = GroupHandle::new(vec![]);
        assert!(group.is_complete());
        assert_eq!(group.progress(), 1.0);
        assert_eq!(group.total_count(), 0);
        assert_eq!(group.loaded_count(), 0);
        assert_eq!(group.failed_count(), 0);
        assert!(!group.has_failed());
    }

    #[test]
    fn progress_tracking() {
        let h_loaded = make_handle(HandleState::Loaded);
        let h_loading = make_handle(HandleState::Loading);
        let h_failed = make_handle(HandleState::Failed);

        let group = GroupHandle::new(vec![h_loaded, h_loading, h_failed]);
        assert_eq!(group.total_count(), 3);
        assert_eq!(group.loaded_count(), 1);
        assert_eq!(group.failed_count(), 1);
        // 2 done out of 3
        let expected = 2.0 / 3.0;
        assert!((group.progress() - expected).abs() < f32::EPSILON);
    }

    #[test]
    fn has_failed_detection() {
        let h_loaded = make_handle(HandleState::Loaded);
        let h_failed = make_handle(HandleState::Failed);

        let group = GroupHandle::new(vec![h_loaded, h_failed]);
        assert!(group.has_failed());
        assert!(!group.is_complete());
    }

    #[test]
    fn all_loaded_is_complete() {
        let h1 = make_handle(HandleState::Loaded);
        let h2 = make_handle(HandleState::Loaded);
        let h3 = make_handle(HandleState::Loaded);

        let group = GroupHandle::new(vec![h1, h2, h3]);
        assert!(group.is_complete());
        assert!(!group.has_failed());
        assert_eq!(group.progress(), 1.0);
        assert_eq!(group.loaded_count(), 3);
        assert_eq!(group.total_count(), 3);
    }

    #[test]
    fn asset_ids_returns_all_ids() {
        let h1 = make_handle(HandleState::Loaded);
        let h2 = make_handle(HandleState::Loading);
        let id1 = h1.0;
        let id2 = h2.0;

        let group = GroupHandle::new(vec![h1, h2]);
        let ids = group.asset_ids();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&id1));
        assert!(ids.contains(&id2));
    }

    #[test]
    fn errors_return_failed_assets_with_messages() {
        let loaded = make_handle(HandleState::Loaded);
        let failed = make_handle(HandleState::Failed);
        let failed_id = failed.0;

        let group = GroupHandle::new(vec![loaded, failed]);
        let errors = group.errors();

        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, failed_id);
        assert!(errors[0].1.contains("test failure"));
    }
}
