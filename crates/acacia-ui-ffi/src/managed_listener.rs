//! Managed UI listeners: the GC handle of a C# `UIListener` delegate, owned by
//! the listener slot on its element, and the release of handles whose slots
//! dropped.

use std::sync::{Arc, Mutex, PoisonError};

use acacia_ecs::World;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, dispatch_controls};
use acacia_scripting_core::script_packet::MAX_PHASE_ENTRIES;
use acacia_scripting_ffi::package_hooks::AdministrativeResetError;
use acacia_ui_api::{AbiType, UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind};

/// GC handles of managed listeners whose slots dropped, waiting for C# to
/// free them. Process-wide, as the handles C# allocates are.
static RELEASED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn released() -> std::sync::MutexGuard<'static, Vec<u64>> {
    RELEASED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A managed listener, as the slot on its element owns it.
pub(crate) struct ManagedListener {
    handle: u64,
}

impl ManagedListener {
    /// The callable for the GC handle an `AddEventListener` names. The slot
    /// owns the handle from here, and its release hands the handle back.
    pub(crate) fn resolve(handle: u64) -> Option<Arc<dyn UIListenerCallback>> {
        (handle != 0).then(|| Arc::new(Self { handle }) as Arc<dyn UIListenerCallback>)
    }
}

impl UIListenerCallback for ManagedListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let word = u32::from(outcome.default_prevented)
            | (u32::from(outcome.propagation_stopped) << 1)
            | (u32::from(outcome.immediate_propagation_stopped) << 2);
        let mut payload = Vec::new();
        payload.extend_from_slice(&word.to_le_bytes());
        payload.extend_from_slice(&1_u32.to_le_bytes());
        payload.extend_from_slice(&self.handle.to_le_bytes());
        payload.extend_from_slice(&u32::from(call.options.passive.get()).to_le_bytes());
        payload.extend_from_slice(&u32::from(call.options.once.get()).to_le_bytes());
        let record = payload.len();
        payload.resize(record + <acacia_ui_api::UIEventRecord as AbiType>::ABI_SIZE as usize, 0);
        call.action.abi_write(&mut payload[record..]);
        payload.extend_from_slice(call.arena);
        if let Some(word) = acacia_scripting_ffi::systems::dispatch_ui_event(world, payload) {
            outcome.default_prevented |= word & 1 != 0;
            outcome.propagation_stopped |= word & 2 != 0;
            outcome.immediate_propagation_stopped |= word & 4 != 0;
        }
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Managed
    }
}

impl Drop for ManagedListener {
    fn drop(&mut self) {
        released().push(self.handle);
    }
}

/// Send C# the handles released so far to free. What no managed dispatch can
/// take now (none is installed, or it is poisoned) waits for a later frame.
pub(crate) fn release_handles(world: &mut World) {
    let handles = std::mem::take(&mut *released());
    for (index, chunk) in handles.chunks(MAX_PHASE_ENTRIES).enumerate() {
        let release = DispatchControlBatch::ReleaseGCHandles {
            handles: chunk.to_vec(),
        };
        if !dispatch_controls(world, &[release]) {
            released().extend_from_slice(&handles[index * MAX_PHASE_ENTRIES..]);
            return;
        }
    }
}

/// Forget the handles still waiting: administrative play exit frees every
/// handle C# holds, and one sent after it could name a handle allocated anew.
pub(crate) fn forget_released_handles() -> Result<(), AdministrativeResetError> {
    released().clear();
    Ok(())
}

#[cfg(test)]
#[path = "tests/managed_listener.rs"]
mod tests;
