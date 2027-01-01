use alloc::sync::{Arc, Weak};
use core::any::Any;
use std::collections::HashMap;

use acacia_core::__private::sync::Mutex;
use acacia_core::AssetId;

use super::{ResidentFootprint, ResidentMemorySnapshot};

#[derive(Clone, Copy)]
pub(crate) enum ResidencyClass {
    Referenced,
    Unreferenced,
    Pinned,
}

struct Allocation {
    id: AssetId,
    payload: Weak<dyn Any + Send + Sync>,
    footprint: ResidentFootprint,
}

/// The recorded allocations by the address of their payload. The weak
/// reference of a record keeps its address from being given out again.
#[derive(Default)]
pub(crate) struct ResidencyLedger(Mutex<HashMap<usize, Allocation>>);

impl ResidencyLedger {
    pub(crate) fn record<T: Send + Sync + 'static>(&self, id: AssetId, payload: &Arc<T>, footprint: ResidentFootprint) {
        let erased: Arc<dyn Any + Send + Sync> = payload.clone();
        let allocation = Allocation {
            id,
            payload: Arc::downgrade(&erased),
            footprint,
        };
        self.0.lock().insert(Arc::as_ptr(payload) as usize, allocation);
    }

    pub(crate) fn snapshot(
        &self,
        classify: impl Fn(AssetId, usize) -> Option<ResidencyClass>,
    ) -> ResidentMemorySnapshot {
        let mut snapshot = ResidentMemorySnapshot::default();
        let mut allocations = self.0.lock();
        allocations.retain(|&address, allocation| {
            if allocation.payload.strong_count() == 0 {
                return false;
            }
            let memory = match classify(allocation.id, address) {
                Some(ResidencyClass::Referenced) => &mut snapshot.referenced,
                Some(ResidencyClass::Unreferenced) => &mut snapshot.unreferenced,
                Some(ResidencyClass::Pinned) => &mut snapshot.pinned,
                None => &mut snapshot.retained_revisions,
            };
            memory.add(allocation.footprint);
            true
        });
        snapshot
    }

    pub(crate) fn footprint_for(&self, address: usize) -> Option<ResidentFootprint> {
        self.0.lock().get(&address).map(|allocation| allocation.footprint)
    }
}

#[cfg(test)]
#[path = "../tests/ledger.rs"]
mod tests;
