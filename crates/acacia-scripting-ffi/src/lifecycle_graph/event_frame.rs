use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_ecs::Resource;
use acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ManagedLifecycleEventNode {
    pub(crate) wave: usize,
    pub(crate) control: ScriptDispatchControl,
    pub(crate) script_type_id: ScriptTypeId,
}

pub(crate) struct ManagedLifecycleEventFrame {
    callback: ManagedScriptDispatchPacketFn,
    storage_epoch: AtomicU64,
    entries: HashMap<ManagedLifecycleEventNode, Arc<[DispatchLifecycleEntry]>>,
    cancelled: AtomicBool,
}

impl ManagedLifecycleEventFrame {
    pub(crate) fn new(
        callback: ManagedScriptDispatchPacketFn,
        storage_epoch: u64,
        entries: HashMap<ManagedLifecycleEventNode, Arc<[DispatchLifecycleEntry]>>,
    ) -> Self {
        Self {
            callback,
            storage_epoch: AtomicU64::new(storage_epoch),
            entries,
            cancelled: AtomicBool::new(false),
        }
    }

    pub(crate) const fn callback(&self) -> ManagedScriptDispatchPacketFn {
        self.callback
    }

    pub(crate) fn storage_epoch(&self) -> u64 {
        self.storage_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn set_storage_epoch(&self, storage_epoch: u64) {
        self.storage_epoch.store(storage_epoch, Ordering::Release);
    }

    pub(crate) fn entries(
        &self,
        node: ManagedLifecycleEventNode,
    ) -> Option<&[DispatchLifecycleEntry]> {
        self.entries.get(&node).map(AsRef::as_ref)
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl Resource for ManagedLifecycleEventFrame {}
