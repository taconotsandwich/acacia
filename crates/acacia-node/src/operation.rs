use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use acacia_loader::GroupHandle;
use uuid::Uuid;

/// State of a node loading operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NodeLoadOpState {
    Loading = 0,
    Ready = 1,
    Queued = 2,
    Complete = 3,
    Failed = 4,
    Cancelled = 5,
}

impl NodeLoadOpState {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => NodeLoadOpState::Loading,
            1 => NodeLoadOpState::Ready,
            2 => NodeLoadOpState::Queued,
            3 => NodeLoadOpState::Complete,
            4 => NodeLoadOpState::Failed,
            5 => NodeLoadOpState::Cancelled,
            _ => NodeLoadOpState::Loading,
        }
    }
}

struct NodeLoadOperationInner {
    state: AtomicU8,
    group: GroupHandle,
    node_path: String,
    node_id: Mutex<Option<Uuid>>,
}

/// Tracks an async node loading operation.
///
/// Progress semantics:
/// - 0.0 to 0.9: assets loading (maps from GroupHandle progress * 0.9)
/// - 0.9: ready, holding for activation
/// - 1.0: node activation complete
pub struct NodeLoadOperation {
    inner: Arc<NodeLoadOperationInner>,
}

impl NodeLoadOperation {
    /// Create a new operation tracking the given asset group.
    pub fn new(group: GroupHandle, node_path: String) -> Self {
        NodeLoadOperation {
            inner: Arc::new(NodeLoadOperationInner {
                state: AtomicU8::new(NodeLoadOpState::Loading as u8),
                group,
                node_path,
                node_id: Mutex::new(None),
            }),
        }
    }

    /// Current state of the operation.
    pub fn state(&self) -> NodeLoadOpState {
        NodeLoadOpState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// Loading progress from 0.0 to 1.0.
    ///
    /// - 0.0 to 0.9: asset loading in progress
    /// - 0.9: ready, awaiting activation
    /// - 1.0: complete
    pub fn progress(&self) -> f32 {
        match self.state() {
            NodeLoadOpState::Complete => 1.0,
            NodeLoadOpState::Ready | NodeLoadOpState::Queued => 0.9,
            NodeLoadOpState::Failed | NodeLoadOpState::Cancelled => {
                self.inner.group.progress() * 0.9
            }
            NodeLoadOpState::Loading => self.inner.group.progress() * 0.9,
        }
    }

    /// True when all assets are loaded and the operation is waiting
    /// for activation (state is Ready or later).
    pub fn is_ready(&self) -> bool {
        matches!(
            self.state(),
            NodeLoadOpState::Ready | NodeLoadOpState::Queued | NodeLoadOpState::Complete
        )
    }

    /// True when node activation has completed.
    pub fn is_complete(&self) -> bool {
        self.state() == NodeLoadOpState::Complete
    }

    /// True if the operation has failed.
    pub fn has_failed(&self) -> bool {
        self.state() == NodeLoadOpState::Failed
    }

    /// True if the operation was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.state() == NodeLoadOpState::Cancelled
    }

    /// Request node activation. Only valid when state is Ready.
    /// Transitions to Queued, which the loaded-node system will process.
    pub fn allow_activation(&self) -> bool {
        let result = self.inner.state.compare_exchange(
            NodeLoadOpState::Ready as u8,
            NodeLoadOpState::Queued as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        result.is_ok()
    }

    /// Cancel the operation. Only valid before Complete.
    /// Returns true if successfully cancelled.
    pub fn cancel(&self) -> bool {
        loop {
            let current = self.inner.state.load(Ordering::Acquire);
            let state = NodeLoadOpState::from_u8(current);
            match state {
                NodeLoadOpState::Complete | NodeLoadOpState::Cancelled => return false,
                _ => {
                    if self
                        .inner
                        .state
                        .compare_exchange(
                            current,
                            NodeLoadOpState::Cancelled as u8,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        )
                        .is_ok()
                    {
                        return true;
                    }
                }
            }
        }
    }

    /// The path of the node being loaded.
    pub fn node_path(&self) -> &str {
        &self.inner.node_path
    }

    /// Reference to the underlying asset group.
    pub fn group(&self) -> &GroupHandle {
        &self.inner.group
    }

    /// The node ID assigned after the node file header is parsed.
    pub fn node_id(&self) -> Option<Uuid> {
        *self.inner.node_id.lock().unwrap()
    }

    /// Set the node ID after parsing the node file header.
    pub(crate) fn set_node_id(&self, id: Uuid) {
        *self.inner.node_id.lock().unwrap() = Some(id);
    }

    /// Mark the operation as failed.
    pub(crate) fn mark_failed(&self) {
        self.inner
            .state
            .store(NodeLoadOpState::Failed as u8, Ordering::Release);
    }

    // -- Internal methods used by the loaded-node system --

    /// Called by the node load tick system to advance state based on
    /// asset loading progress.
    #[allow(dead_code)]
    pub(crate) fn tick(&self) {
        let current = self.inner.state.load(Ordering::Acquire);
        if current != NodeLoadOpState::Loading as u8 {
            return;
        }

        if self.inner.group.has_failed() {
            self.inner
                .state
                .store(NodeLoadOpState::Failed as u8, Ordering::Release);
        } else if self.inner.group.is_complete() {
            self.inner
                .state
                .store(NodeLoadOpState::Ready as u8, Ordering::Release);
        }
    }

    /// Called by the loaded-node system after successfully activating the node.
    #[allow(dead_code)]
    pub(crate) fn mark_complete(&self) {
        self.inner
            .state
            .store(NodeLoadOpState::Complete as u8, Ordering::Release);
    }
}

impl Clone for NodeLoadOperation {
    fn clone(&self) -> Self {
        NodeLoadOperation {
            inner: Arc::clone(&self.inner),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::{Asset, AssetId, Resource};
    use acacia_loader::error::AssetError;
    use acacia_loader::handle::{Handle, UntypedHandle};

    struct DummyAsset;
    impl Resource for DummyAsset {}
    impl Asset for DummyAsset {
        const TYPE_NAME: &'static str = "DummyAsset";
    }

    fn make_loaded_handle() -> (AssetId, UntypedHandle) {
        let id = AssetId::new();
        let handle = Handle::<DummyAsset>::new(id);
        handle.set_loading();
        handle.set_loaded(DummyAsset);
        (id, UntypedHandle::from_typed(&handle))
    }

    fn make_loading_handle() -> (AssetId, UntypedHandle) {
        let id = AssetId::new();
        let handle = Handle::<DummyAsset>::new(id);
        handle.set_loading();
        (id, UntypedHandle::from_typed(&handle))
    }

    fn make_failed_handle() -> (AssetId, UntypedHandle) {
        let id = AssetId::new();
        let handle = Handle::<DummyAsset>::new(id);
        handle.set_loading();
        handle.set_failed(std::sync::Arc::new(AssetError::NotFound(
            "test".to_string(),
        )));
        (id, UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn initial_state_is_loading() {
        let group = GroupHandle::new(vec![make_loading_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());
        assert_eq!(op.state(), NodeLoadOpState::Loading);
        assert!(!op.is_ready());
        assert!(!op.is_complete());
    }

    #[test]
    fn tick_transitions_to_ready_when_assets_loaded() {
        let group = GroupHandle::new(vec![make_loaded_handle(), make_loaded_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        op.tick();

        assert_eq!(op.state(), NodeLoadOpState::Ready);
        assert!(op.is_ready());
        assert_eq!(op.progress(), 0.9);
    }

    #[test]
    fn tick_transitions_to_failed_when_asset_fails() {
        let group = GroupHandle::new(vec![make_loaded_handle(), make_failed_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        op.tick();

        assert_eq!(op.state(), NodeLoadOpState::Failed);
        assert!(op.has_failed());
    }

    #[test]
    fn allow_activation_from_ready() {
        let group = GroupHandle::new(vec![make_loaded_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        op.tick();
        assert!(op.allow_activation());
        assert_eq!(op.state(), NodeLoadOpState::Queued);
        assert_eq!(op.progress(), 0.9);
    }

    #[test]
    fn allow_activation_from_loading_fails() {
        let group = GroupHandle::new(vec![make_loading_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        assert!(!op.allow_activation());
        assert_eq!(op.state(), NodeLoadOpState::Loading);
    }

    #[test]
    fn mark_complete_sets_progress_to_one() {
        let group = GroupHandle::new(vec![make_loaded_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        op.tick();
        op.allow_activation();
        op.mark_complete();

        assert!(op.is_complete());
        assert_eq!(op.progress(), 1.0);
    }

    #[test]
    fn cancel_from_loading() {
        let group = GroupHandle::new(vec![make_loading_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        assert!(op.cancel());
        assert!(op.is_cancelled());
    }

    #[test]
    fn cancel_from_complete_fails() {
        let group = GroupHandle::new(vec![make_loaded_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        op.tick();
        op.allow_activation();
        op.mark_complete();

        assert!(!op.cancel());
        assert!(op.is_complete());
    }

    #[test]
    fn progress_during_loading() {
        let group = GroupHandle::new(vec![make_loaded_handle(), make_loading_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());

        let progress = op.progress();
        assert!(progress > 0.0 && progress < 0.9);
    }

    #[test]
    fn empty_group_immediately_ready() {
        let group = GroupHandle::new(vec![]);
        let op = NodeLoadOperation::new(group, "empty.acacia".to_string());

        op.tick();

        assert_eq!(op.state(), NodeLoadOpState::Ready);
    }

    #[test]
    fn clone_shares_state() {
        let group = GroupHandle::new(vec![make_loaded_handle()]);
        let op1 = NodeLoadOperation::new(group, "test.acacia".to_string());
        let op2 = op1.clone();

        op1.tick();
        assert_eq!(op2.state(), NodeLoadOpState::Ready);
    }

    #[test]
    fn node_id_initially_none() {
        let group = GroupHandle::new(vec![]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());
        assert!(op.node_id().is_none());
    }

    #[test]
    fn set_node_id_and_read_back() {
        let group = GroupHandle::new(vec![]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());
        let id = Uuid::new_v4();
        op.set_node_id(id);
        assert_eq!(op.node_id(), Some(id));
    }

    #[test]
    fn mark_failed_sets_failed_state() {
        let group = GroupHandle::new(vec![make_loading_handle()]);
        let op = NodeLoadOperation::new(group, "test.acacia".to_string());
        assert_eq!(op.state(), NodeLoadOpState::Loading);
        op.mark_failed();
        assert!(op.has_failed());
        assert_eq!(op.state(), NodeLoadOpState::Failed);
    }
}
