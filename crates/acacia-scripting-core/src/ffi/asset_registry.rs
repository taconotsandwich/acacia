//! The process-global registry that maps a managed `u64` asset handle onto the
//! loader handle it stands for.
//!
//! Managed code never sees an `UntypedHandle`; it sees the `u64` this module
//! hands out and passes it back into whichever entry point wants the asset.
//! Those entry points live in the crates that define the assets, so the table
//! they all resolve against has to sit below them -- here, in the managed seam
//! crate every FFI domain already depends on.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use acacia_loader::handle::UntypedHandle;

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

/// A loader handle held on behalf of managed code, with its own reference count.
///
/// The count is the managed side's, tracked separately from the loader's so a
/// double release from managed code is rejected rather than dropping a loader
/// reference the handle never took.
pub struct FfiAssetHandle {
    handle: UntypedHandle,
    refs: AtomicU32,
}

impl FfiAssetHandle {
    fn new(handle: UntypedHandle) -> Self {
        handle.add_ref();
        Self {
            handle,
            refs: AtomicU32::new(1),
        }
    }

    pub fn handle(&self) -> &UntypedHandle {
        &self.handle
    }

    pub fn error_message(&self) -> Option<String> {
        self.handle.error().map(|error| error.to_string())
    }

    pub fn add_ref(&self) -> bool {
        if self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                if count == 0 {
                    None
                } else {
                    count.checked_add(1)
                }
            })
            .is_ok()
        {
            self.handle.add_ref();
            true
        } else {
            false
        }
    }

    pub fn release_ref(&self) -> Option<u32> {
        let previous = self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_sub(1)
            })
            .ok()?;
        self.handle.remove_ref();
        Some(previous - 1)
    }
}

static ASSET_HANDLES: OnceLock<DashMap<u64, Arc<FfiAssetHandle>>> = OnceLock::new();

pub fn asset_handles() -> &'static DashMap<u64, Arc<FfiAssetHandle>> {
    ASSET_HANDLES.get_or_init(DashMap::new)
}

pub fn alloc_asset_handle(handle: UntypedHandle) -> u64 {
    let ffi_handle = crate::ffi::async_ops::alloc_handle();
    asset_handles().insert(ffi_handle, Arc::new(FfiAssetHandle::new(handle)));
    ffi_handle
}

pub fn release_asset_handle(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    let remaining = match entry.release_ref() {
        Some(count) => count,
        None => {
            set_last_error("invalid asset handle");
            return StatusCode::InvalidArgument;
        }
    };
    drop(entry);

    if remaining == 0 {
        asset_handles().remove(&handle);
    }
    StatusCode::Ok
}

pub fn loaded_asset<T: acacia_core::Asset>(handle: u64) -> Option<Arc<T>> {
    let asset = asset_handles().get(&handle)?;
    let typed = asset.handle().typed::<T>()?;
    typed.get()
}

pub fn typed_asset_handle<T: acacia_core::Asset>(handle: u64) -> Option<acacia_loader::Handle<T>> {
    let asset = asset_handles().get(&handle)?;
    asset.handle().typed::<T>()
}
