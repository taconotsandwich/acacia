use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::any::Any;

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

#[derive(Default)]
pub(crate) struct ResidencyLedger(Mutex<Vec<Allocation>>);

impl ResidencyLedger {
    pub(crate) fn record<T: Send + Sync + 'static>(
        &self,
        id: AssetId,
        payload: &Arc<T>,
        footprint: ResidentFootprint,
    ) {
        let erased: Arc<dyn Any + Send + Sync> = payload.clone();
        self.0.lock().push(Allocation {
            id,
            payload: Arc::downgrade(&erased),
            footprint,
        });
    }

    pub(crate) fn snapshot(
        &self,
        classify: impl Fn(AssetId, usize) -> Option<ResidencyClass>,
    ) -> ResidentMemorySnapshot {
        let mut snapshot = ResidentMemorySnapshot::default();
        let mut allocations = self.0.lock();
        allocations.retain(|allocation| {
            if allocation.payload.strong_count() == 0 {
                return false;
            }
            let address = allocation.payload.as_ptr() as *const () as usize;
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
        self.0
            .lock()
            .iter()
            .find(|entry| entry.payload.as_ptr() as *const () as usize == address)
            .map(|entry| entry.footprint)
    }
}
