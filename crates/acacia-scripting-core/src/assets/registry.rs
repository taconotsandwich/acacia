//! The process-global registry that maps a `u64` asset handle onto the loader
//! handle it stands for.
//!
//! A script never sees an `UntypedHandle`; it sees the `u64` this module hands
//! out and passes it back into whichever operation wants the asset. Those
//! operations live both here and in the crates that define their own assets, so
//! the table they all resolve against has to sit below them -- here, in the
//! crate every scripting host already depends on.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use acacia_loader::handle::UntypedHandle;

use super::error::AssetOpError;
use crate::handle_ids::alloc_handle;

/// A loader handle held on behalf of a script, with its own reference count.
///
/// The count is the script's, tracked separately from the loader's so a double
/// release from script code is rejected rather than dropping a loader reference
/// the handle never took.
pub struct AssetHandleEntry {
    handle: UntypedHandle,
    refs: AtomicU32,
}

impl AssetHandleEntry {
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
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                if count == 0 { None } else { count.checked_add(1) }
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
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| count.checked_sub(1))
            .ok()?;
        self.handle.remove_ref();
        Some(previous - 1)
    }
}

static ASSET_HANDLES: OnceLock<DashMap<u64, Arc<AssetHandleEntry>>> = OnceLock::new();

pub fn asset_handles() -> &'static DashMap<u64, Arc<AssetHandleEntry>> {
    ASSET_HANDLES.get_or_init(DashMap::new)
}

pub fn alloc_asset_handle(handle: UntypedHandle) -> u64 {
    let script_handle = alloc_handle();
    asset_handles().insert(script_handle, Arc::new(AssetHandleEntry::new(handle)));
    script_handle
}

/// Take one more reference to an asset handle on the script's behalf.
pub fn add_asset_ref(handle: u64) -> Result<(), AssetOpError> {
    let entry = asset_handles().get(&handle).ok_or(AssetOpError::InvalidHandle)?;

    if entry.add_ref() {
        Ok(())
    } else {
        Err(AssetOpError::HandleReleased)
    }
}

/// Drop one script reference to an asset handle, forgetting it at zero.
pub fn release_asset_handle(handle: u64) -> Result<(), AssetOpError> {
    let entry = asset_handles().get(&handle).ok_or(AssetOpError::InvalidHandle)?;

    let remaining = entry.release_ref().ok_or(AssetOpError::InvalidHandle)?;
    drop(entry);

    if remaining == 0 {
        asset_handles().remove(&handle);
    }
    Ok(())
}

pub fn loaded_asset<T: acacia_core::Asset>(handle: u64) -> Option<Arc<T>> {
    let asset = asset_handles().get(&handle)?;
    let typed = asset.handle().typed::<T>()?;
    typed.get()
}

pub fn with_loaded_asset(handle: u64, visit: &mut dyn FnMut(&dyn std::any::Any)) -> Result<(), AssetOpError> {
    let asset = asset_handles().get(&handle).ok_or(AssetOpError::InvalidHandle)?.clone();
    if asset.handle().with_loaded(visit) {
        Ok(())
    } else {
        Err(AssetOpError::NotLoaded("asset"))
    }
}

/// Overwrite `slot`, a caller's `Handle<T>`, with the loader handle the script
/// handle `handle` stands for, answering whether `slot` was of its asset type.
///
/// The typed handle is made, and the one in `slot` dropped, in this image, the
/// one that owns the table. That is what lets a Rust script plugin bind a host
/// loader handle into a component without touching `Handle<T>` itself.
pub fn store_loader_handle(handle: u64, slot: &mut dyn std::any::Any) -> Result<bool, AssetOpError> {
    let asset = asset_handles().get(&handle).ok_or(AssetOpError::InvalidHandle)?.clone();
    Ok(asset.handle().store_into(slot))
}

pub fn typed_asset_handle<T: acacia_core::Asset>(handle: u64) -> Option<acacia_loader::Handle<T>> {
    let asset = asset_handles().get(&handle)?;
    asset.handle().typed::<T>()
}
