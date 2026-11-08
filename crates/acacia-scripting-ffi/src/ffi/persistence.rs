use std::collections::BTreeMap;
use std::ffi::CStr;
use std::sync::{Mutex, OnceLock};

use acacia_ecs::World;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::{PersistenceError, PersistenceManager};

fn ensure_manager(world: &mut World) -> Result<&mut PersistenceManager, StatusCode> {
    world
        .get_resource_mut::<PersistenceManager>()
        .ok_or_else(|| {
            set_last_error(
                "PersistenceManager not configured for this runtime; install an explicit persistence backend before using save APIs",
            );
            StatusCode::MissingRequiredComponent
        })
}

fn clone_manager(world: &mut World) -> Result<PersistenceManager, StatusCode> {
    ensure_manager(world).map(|manager| manager.clone())
}

static MANAGER_CACHE: OnceLock<Mutex<Option<PersistenceManager>>> = OnceLock::new();

fn manager_cache() -> &'static Mutex<Option<PersistenceManager>> {
    MANAGER_CACHE.get_or_init(|| Mutex::new(None))
}

fn async_manager() -> Option<PersistenceManager> {
    if let Some(result) = with_world_mut(clone_manager) {
        let manager = result.ok()?;
        if let Ok(mut cache) = manager_cache().lock() {
            *cache = Some(manager.clone());
        }
        return Some(manager);
    }
    manager_cache().lock().ok()?.clone()
}

pub fn reset_administrative_state() -> Result<(), String> {
    async_ops::discard_all_save_async_ops()?;
    *manager_cache()
        .lock()
        .map_err(|_| "persistence manager cache poisoned".to_string())? = None;
    Ok(())
}

fn map_error(error: PersistenceError) -> StatusCode {
    map_error_ref(&error)
}

fn map_error_ref(error: &PersistenceError) -> StatusCode {
    let status = match &error {
        PersistenceError::InvalidKey(_)
        | PersistenceError::InvalidSlot { .. }
        | PersistenceError::UnsupportedSchema { .. }
        | PersistenceError::InvalidData(_) => StatusCode::InvalidArgument,
        PersistenceError::Io(_) => StatusCode::InternalError,
    };
    set_last_error(&error.to_string());
    status
}

unsafe fn read_data<'a>(data: *const u8, data_len: u32) -> Result<&'a [u8], StatusCode> {
    if data_len == 0 {
        return Ok(&[]);
    }
    if data.is_null() {
        set_last_error("null data pointer");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(unsafe { std::slice::from_raw_parts(data, data_len as usize) })
}

unsafe fn read_metadata(
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> Result<BTreeMap<String, String>, StatusCode> {
    let mut metadata = BTreeMap::new();
    if metadata_count == 0 {
        return Ok(metadata);
    }
    if metadata_keys.is_null() || metadata_values.is_null() {
        set_last_error("null metadata key or value array");
        return Err(StatusCode::InvalidArgument);
    }

    for index in 0..metadata_count as usize {
        let key_ptr = unsafe { *metadata_keys.add(index) };
        let value_ptr = unsafe { *metadata_values.add(index) };
        if key_ptr.is_null() || value_ptr.is_null() {
            set_last_error("null metadata key or value");
            return Err(StatusCode::InvalidArgument);
        }

        let key = unsafe { CStr::from_ptr(key_ptr.cast()) }
            .to_str()
            .map_err(|_| {
                set_last_error("metadata key is not valid UTF-8");
                StatusCode::InvalidArgument
            })?
            .to_string();
        let value = unsafe { CStr::from_ptr(value_ptr.cast()) }
            .to_str()
            .map_err(|_| {
                set_last_error("metadata value is not valid UTF-8");
                StatusCode::InvalidArgument
            })?
            .to_string();

        metadata.insert(key, value);
    }

    Ok(metadata)
}

/// # Safety
///
/// When non-null, `out_buf` must point to at least `buf_len` writable bytes.
unsafe fn write_output(
    bytes: &[u8],
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    let out_written = match required(out_written) {
        Ok(out) => out,
        Err(err) => return report("out_written", err),
    };
    out_written.write(bytes.len() as u32);
    if bytes.is_empty() {
        return StatusCode::Ok;
    }
    if out_buf.is_null() || buf_len < bytes.len() as u32 {
        return StatusCode::Ok;
    }
    // SAFETY: `out_buf` is non-null and holds `buf_len >= bytes.len()`
    // writable bytes by this function's contract.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    StatusCode::Ok
}

mod async_ops;
pub use async_ops::{
    acacia_save_async_dispose, acacia_save_async_is_complete, acacia_save_async_take,
    acacia_save_delete_async, acacia_save_exists_async, acacia_save_list_slots_async,
    acacia_save_read_async, acacia_save_write_async,
};

mod options;
pub use options::{acacia_options_load, acacia_options_reset, acacia_options_save};

mod slots;
pub use slots::{
    acacia_save_delete, acacia_save_exists, acacia_save_list_slots, acacia_save_read,
    acacia_save_write,
};

#[cfg(test)]
#[path = "../tests/ffi/persistence/mod.rs"]
mod tests;
