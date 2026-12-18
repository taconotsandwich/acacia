use std::collections::BTreeMap;
use std::fmt;
use std::mem::MaybeUninit;
use std::sync::{Mutex, OnceLock};

use acacia_core::PersistenceError;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, c_str, copy_exact};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::{Options, SaveSystem};

fn ensure_save_system(world: &mut World) -> Result<&mut SaveSystem, StatusCode> {
    world.get_resource_mut::<SaveSystem>().ok_or_else(|| {
        set_last_error(
            "SaveSystem not configured for this runtime; install an explicit persistence backend before using save APIs",
        );
        StatusCode::MissingRequiredComponent
    })
}

fn ensure_options(world: &mut World) -> Result<&mut Options, StatusCode> {
    world.get_resource_mut::<Options>().ok_or_else(|| {
        set_last_error(
            "Options not configured for this runtime; \
             install an explicit persistence backend before using options APIs",
        );
        StatusCode::MissingRequiredComponent
    })
}

fn clone_save_system(world: &mut World) -> Result<SaveSystem, StatusCode> {
    ensure_save_system(world).map(|system| system.clone())
}

static SAVE_SYSTEM_CACHE: OnceLock<Mutex<Option<SaveSystem>>> = OnceLock::new();

fn save_system_cache() -> &'static Mutex<Option<SaveSystem>> {
    SAVE_SYSTEM_CACHE.get_or_init(|| Mutex::new(None))
}

fn async_save_system() -> Option<SaveSystem> {
    if let Some(result) = with_world_mut(clone_save_system) {
        let system = result.ok()?;
        if let Ok(mut cache) = save_system_cache().lock() {
            *cache = Some(system.clone());
        }
        return Some(system);
    }
    save_system_cache().lock().ok()?.clone()
}

/// Failure returned by [`reset_administrative_state`].
#[derive(Debug)]
pub enum PersistenceResetError {
    /// The save async operation table lock was poisoned.
    AsyncOpTablePoisoned { detail: String },
    /// The cached `SaveSystem` lock was poisoned.
    SaveSystemCachePoisoned,
}

impl fmt::Display for PersistenceResetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AsyncOpTablePoisoned { detail } => f.write_str(detail),
            Self::SaveSystemCachePoisoned => f.write_str("persistence save system cache poisoned"),
        }
    }
}

impl std::error::Error for PersistenceResetError {}

pub fn reset_administrative_state() -> Result<(), PersistenceResetError> {
    async_ops::discard_all_save_async_ops().map_err(|detail| PersistenceResetError::AsyncOpTablePoisoned { detail })?;
    *save_system_cache()
        .lock()
        .map_err(|_| PersistenceResetError::SaveSystemCachePoisoned)? = None;
    Ok(())
}

fn map_error(error: PersistenceError) -> StatusCode {
    map_error_ref(&error)
}

fn map_error_ref(error: &PersistenceError) -> StatusCode {
    let status = match &error {
        PersistenceError::Unavailable | PersistenceError::NotConfigured => StatusCode::MissingRequiredComponent,
        PersistenceError::InvalidKey(_)
        | PersistenceError::InvalidSlot { .. }
        | PersistenceError::UnsupportedSchema { .. }
        | PersistenceError::InvalidData(_)
        | PersistenceError::InvalidArgument(_)
        | PersistenceError::Serialization { .. }
        | PersistenceError::NotRegistered(_)
        | PersistenceError::ProtectionUnsupported => StatusCode::InvalidArgument,
        PersistenceError::IO(_) | PersistenceError::FlushTimedOut { .. } | PersistenceError::WorkerPanicked(_) => {
            StatusCode::InternalError
        }
    };
    set_last_error(&error.to_string());
    status
}

/// Pairs each metadata key with the value at the same index.
///
/// # Safety
///
/// Every non-null pointer in `keys` and `values` points to a NUL-terminated
/// string that stays valid and unmutated for the call.
unsafe fn read_metadata(keys: &[*const u8], values: &[*const u8]) -> Result<BTreeMap<String, String>, StatusCode> {
    let mut metadata = BTreeMap::new();
    for (&key_ptr, &value_ptr) in keys.iter().zip(values) {
        // SAFETY: C# passes each metadata key as null or a NUL-terminated
        // string that outlives this call.
        let key = unsafe { c_str(key_ptr.cast()) }.map_err(|err| report("key", err))?;
        // SAFETY: C# passes each metadata value as null or a NUL-terminated
        // string that outlives this call.
        let value = unsafe { c_str(value_ptr.cast()) }.map_err(|err| report("value", err))?;
        metadata.insert(key.to_owned(), value.to_owned());
    }

    Ok(metadata)
}

/// Reports the length of `bytes` through `out_written` and copies them into
/// `out` when they all fit. A shorter `out` is a size query and gets nothing.
fn write_output(bytes: &[u8], out: &mut [MaybeUninit<u8>], out_written: Out<'_, u32>) -> StatusCode {
    if out_written.is_null() {
        return report("out_written", ArgError::Null { len: None });
    }
    out_written.write(copy_exact(out, bytes).required as u32);
    StatusCode::Ok
}

mod async_ops;
pub use async_ops::{
    acacia_save_async_dispose, acacia_save_async_is_complete, acacia_save_async_take, acacia_save_delete_slot_async,
    acacia_save_exists_async, acacia_save_list_slots_async, acacia_save_read_async, acacia_save_write_async,
};

mod options;
pub use options::{acacia_options_load, acacia_options_poll_changes, acacia_options_save};

mod slots;
pub use slots::{
    acacia_save_delete_slot, acacia_save_exists, acacia_save_list_slots, acacia_save_read, acacia_save_write,
};

#[cfg(feature = "test-fixtures")]
mod test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{
    acacia_test_persistence_flush, acacia_test_persistence_world_install, acacia_test_persistence_world_uninstall,
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

acacia_scripting_core::domain_ffi_exports! {
    domain: "persistence",
    exports: [
        acacia_save_write_async,
        acacia_save_read_async,
        acacia_save_list_slots_async,
        acacia_save_delete_slot_async,
        acacia_save_exists_async,
        acacia_save_async_is_complete,
        acacia_save_async_dispose,
        acacia_save_async_take,
        acacia_options_load,
        acacia_options_save,
        acacia_options_poll_changes,
        acacia_save_write,
        acacia_save_read,
        acacia_save_list_slots,
        acacia_save_delete_slot,
        acacia_save_exists,
        #[cfg(feature = "test-fixtures")]
        acacia_test_persistence_world_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_persistence_flush,
        #[cfg(feature = "test-fixtures")]
        acacia_test_persistence_world_uninstall,
    ],
}

pub fn register() {
    struct Persistence;
    acacia_scripting_ffi::package_hooks::register_administrative_reset_hook::<Persistence>(|| {
        reset_administrative_state().map_err(|error| {
            acacia_scripting_ffi::package_hooks::AdministrativeResetError::Hook {
                source: Box::new(error),
            }
        })
    });
    retain_domain_ffi_exports();
}
