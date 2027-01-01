use alloc::string::String;
#[cfg(test)]
use alloc::string::ToString;
use alloc::sync::Arc;
#[cfg(test)]
use alloc::vec;
use core::sync::atomic::{AtomicU8, Ordering};

use acacia_core::__private::sync::Mutex;
use acacia_loader::GroupHandle;
use uuid::Uuid;

#[cfg(feature = "std")]
use crate::plugin::DecodedFile;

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
    #[cfg(feature = "std")]
    scene_assets: Mutex<Option<crate::plugin::readiness::SceneAssets>>,
    /// The file the operation waits on, held until it activates or ends.
    #[cfg(feature = "std")]
    decoded_file: Mutex<Option<DecodedFile>>,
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
                #[cfg(feature = "std")]
                scene_assets: Mutex::new(None),
                #[cfg(feature = "std")]
                decoded_file: Mutex::new(None),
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
            NodeLoadOpState::Failed | NodeLoadOpState::Cancelled => self.inner.group.progress() * 0.9,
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
                        #[cfg(feature = "std")]
                        drop(self.take_decoded_file());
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
        *self.inner.node_id.lock()
    }

    /// Set the node ID after parsing the node file header.
    #[cfg_attr(not(feature = "std"), allow(dead_code))]
    pub(crate) fn set_node_id(&self, id: Uuid) {
        *self.inner.node_id.lock() = Some(id);
    }

    /// Mark the operation as failed.
    #[cfg_attr(not(feature = "std"), allow(dead_code))]
    pub(crate) fn mark_failed(&self) {
        self.inner.state.store(NodeLoadOpState::Failed as u8, Ordering::Release);
        #[cfg(feature = "std")]
        drop(self.take_decoded_file());
    }

    #[cfg(feature = "std")]
    pub(crate) fn set_decoded_file(&self, file: DecodedFile) {
        *self.inner.decoded_file.lock() = Some(file);
    }

    #[cfg(feature = "std")]
    pub(crate) fn take_decoded_file(&self) -> Option<DecodedFile> {
        self.inner.decoded_file.lock().take()
    }

    // -- Internal methods used by the loaded-node system --

    /// Called by the node load tick system to advance state based on
    /// asset loading progress.
    pub(crate) fn tick(&self) {
        let current = self.inner.state.load(Ordering::Acquire);
        if current != NodeLoadOpState::Loading as u8 {
            return;
        }

        if self.inner.group.loaded_count() + self.inner.group.failed_count() == self.inner.group.total_count() {
            self.inner.state.store(NodeLoadOpState::Ready as u8, Ordering::Release);
        }
    }

    #[cfg(feature = "std")]
    pub(crate) fn set_scene_assets(&self, assets: crate::plugin::readiness::SceneAssets) {
        *self.inner.scene_assets.lock() = Some(assets);
    }

    #[cfg(feature = "std")]
    pub(crate) fn tick_in_world(&self, world: &mut acacia_ecs::World) {
        if self.state() != NodeLoadOpState::Loading {
            return;
        }
        let mut assets = self.inner.scene_assets.lock();
        match assets.as_mut() {
            Some(assets) => {
                match crate::plugin::with_removed_node_component_registry(world, |world, registry| {
                    Ok(assets.poll(world, registry))
                }) {
                    Ok(true) => self.inner.state.store(NodeLoadOpState::Ready as u8, Ordering::Release),
                    Ok(false) => {}
                    Err(error) => {
                        tracing::error!("scene activation failed: {error}");
                        self.mark_failed();
                    }
                }
            }
            None => self.tick(),
        }
    }

    /// Called by the loaded-node system after successfully activating the node.
    #[cfg(any(feature = "std", test))]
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
#[path = "tests/operation/mod.rs"]
mod tests;
