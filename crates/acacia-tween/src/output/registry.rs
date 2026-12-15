use std::sync::{Arc, Weak, atomic::AtomicU32};

use acacia_ffi_abi::SyncHandleTable;
use acacia_value::ValueShape;

use super::{OutputState, TweenError};

static OUTPUTS: SyncHandleTable<Weak<OutputState>> = SyncHandleTable::new();

pub(super) fn alloc(kind: ValueShape, components: [AtomicU32; 4]) -> Result<Arc<OutputState>, TweenError> {
    let mut allocated = None;
    let state = Arc::new_cyclic(|weak| {
        let id = OUTPUTS.insert(weak.clone());
        allocated = id;
        OutputState {
            id: id.unwrap_or(0),
            kind,
            components,
        }
    });
    if allocated.is_none() {
        return Err(TweenError::CapacityExceeded);
    }
    Ok(state)
}

pub fn resolve(id: u64) -> Result<Arc<OutputState>, TweenError> {
    OUTPUTS
        .with(id, Weak::upgrade)
        .flatten()
        .ok_or(TweenError::MissingBinding)
}

impl Drop for OutputState {
    fn drop(&mut self) {
        if self.id != 0 {
            let _ = OUTPUTS.remove(self.id);
        }
    }
}
