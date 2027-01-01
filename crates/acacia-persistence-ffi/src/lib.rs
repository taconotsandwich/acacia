use std::cell::RefCell;
use std::collections::BTreeMap;
use std::mem::MaybeUninit;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_core::engine::persistence_error_code;
use acacia_core::{PersistenceError, SavePayload, SaveSlotInfo, SaveThumbnail};
use acacia_ffi_abi::{ArgError, Out, c_str, copy_exact, slice, utf8};
use acacia_scripting_core::error_buffer::{peek_last_error, set_last_error};
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::{Options, SaveSystem};

/// The store a thread with no world bound reaches, which the runtime sets
/// through [`set_store`].
static RUNTIME_STORE: Mutex<Option<SaveSystem>> = Mutex::new(None);

/// Set the store the exports reach from a thread with no world bound, or
/// with `None` cut those threads off. The runtime sets its store when it
/// installs persistence and clears it in its persistence shutdown hook; an
/// administrative reset leaves it alone. A thread with a world bound always
/// reaches that world's store.
pub fn set_store(store: Option<SaveSystem>) {
    let previous = std::mem::replace(
        &mut *RUNTIME_STORE.lock().unwrap_or_else(PoisonError::into_inner),
        store,
    );
    drop(previous);
}

fn runtime_store() -> Option<SaveSystem> {
    RUNTIME_STORE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// What a lookup of the `what` resource that found nothing reports: the
/// bound world holds none, or no world is bound and the runtime set no store.
/// `apis` names the exports that need it.
fn missing_store(world_bound: bool, what: &str, apis: &str) -> StatusCode {
    let (error, message) = if world_bound {
        (
            PersistenceError::NotConfigured,
            format!(
                "{what} not configured for this runtime; install an explicit persistence backend before using {apis} \
                 APIs"
            ),
        )
    } else {
        (
            PersistenceError::Unavailable,
            format!("{what} unavailable: no world is bound on this thread and the runtime set no persistence store"),
        )
    };
    set_last_error(&message);
    REPORTED.set(Some((persistence_error_code(&error), message)));
    StatusCode::MissingRequiredComponent
}

/// The store a call works on: the bound world's `SaveSystem`, or on a
/// thread with no world bound, the store the runtime set.
fn save_system() -> Result<SaveSystem, StatusCode> {
    match read_world(|world| world.get_resource::<SaveSystem>().map(|saves| (*saves).clone())) {
        Some(Some(saves)) => Ok(saves),
        Some(None) => Err(missing_store(true, "SaveSystem", "save")),
        None => runtime_store().ok_or_else(|| missing_store(false, "SaveSystem", "save")),
    }
}

/// The options a call works on: the bound world's `Options`, or on a thread
/// with no world bound, those of the store the runtime set.
fn options() -> Result<Options, StatusCode> {
    match read_world(|world| world.get_resource::<Options>().map(|options| (*options).clone())) {
        Some(Some(options)) => Ok(options),
        Some(None) => Err(missing_store(true, "Options", "options")),
        None => runtime_store()
            .map(|saves| saves.options())
            .ok_or_else(|| missing_store(false, "Options", "options")),
    }
}

/// Drop every async operation handle, as leaving Play does. The store the
/// runtime set stays: its owner is the runtime's install and shutdown.
pub fn reset_administrative_state() {
    async_ops::discard_all_save_async_ops();
}

fn map_error(error: PersistenceError) -> StatusCode {
    map_error_ref(&error)
}

fn map_error_ref(error: &PersistenceError) -> StatusCode {
    let status = match &error {
        PersistenceError::Unavailable | PersistenceError::NotConfigured => StatusCode::MissingRequiredComponent,
        PersistenceError::InvalidKey(_)
        | PersistenceError::InvalidSlotName(_)
        | PersistenceError::SlotLimitReached { .. }
        | PersistenceError::InvalidData(_)
        | PersistenceError::InvalidArgument(_)
        | PersistenceError::Serialization { .. }
        | PersistenceError::NotRegistered(_)
        | PersistenceError::ProtectionUnsupported => StatusCode::InvalidArgument,
        _ => StatusCode::InternalError,
    };
    let message = error.to_string();
    set_last_error(&message);
    REPORTED.set(Some((persistence_error_code(error), message)));
    status
}

/// What [`acacia_persistence_last_error`] answers when the message in the
/// error buffer is not a persistence error's.
const NO_PERSISTENCE_ERROR: u8 = u8::MAX;

thread_local! {
    /// The variant of the last persistence error this thread reported, beside
    /// the message that error left in the error buffer.
    static REPORTED: RefCell<Option<(u8, String)>> = const { RefCell::new(None) };
}

/// The `PersistenceError` variant that the message in this thread's error
/// buffer was reported for, as the byte C# `PersistenceError` gives it, or 255
/// when a persistence error did not leave that message: another failure
/// replaced it, or the managed side took it. Reading the variant changes
/// nothing, so the managed side reads it before it takes the message.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_persistence_last_error() -> u8 {
    acacia_ffi_abi::guard_or(
        || NO_PERSISTENCE_ERROR,
        || {
            REPORTED.with_borrow(|reported| match reported {
                Some((code, message)) if !message.is_empty() && *message == peek_last_error() => *code,
                _ => NO_PERSISTENCE_ERROR,
            })
        },
    )
}

/// The slot name C# passes as `len` UTF-8 bytes. The store checks the name.
///
/// # Safety
///
/// `ptr` is null or points to `len` readable bytes that stay valid and
/// unmutated for `'a`.
unsafe fn read_slot<'a>(ptr: *const u8, len: u32) -> Result<&'a str, StatusCode> {
    // SAFETY: the caller passes `ptr` as `len` readable bytes.
    unsafe { utf8(ptr, len) }.map_err(|err| report("slot", err))
}

/// What a slot write from C# carries, as the exports take it apart.
struct WriteArgs {
    data: *const u8,
    data_len: u32,
    data_version: i32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
    thumbnail_width: u32,
    thumbnail_height: u32,
    thumbnail_pixels: *const u8,
    thumbnail_len: u32,
}

impl WriteArgs {
    /// The payload these arguments describe. A thumbnail of zero width and
    /// height is none.
    ///
    /// # Safety
    ///
    /// `data` and `thumbnail_pixels` are null or point to `data_len` and
    /// `thumbnail_len` readable bytes. `metadata_keys` and `metadata_values`
    /// are each null or point to `metadata_count` pointers, each null or to a
    /// NUL-terminated UTF-8 string. All of them outlive the call.
    unsafe fn payload(&self) -> Result<SavePayload, StatusCode> {
        if self.data_version < 0 {
            return Err(map_error(PersistenceError::InvalidArgument(format!(
                "a save data version must not be negative, found {}",
                self.data_version
            ))));
        }
        // SAFETY: C# passes `data` as `data_len` readable bytes.
        let data = unsafe { slice(self.data, self.data_len) }.map_err(|err| report("data", err))?;
        // SAFETY: C# passes `metadata_keys` as `metadata_count` readable
        // string pointers.
        let keys =
            unsafe { slice(self.metadata_keys, self.metadata_count) }.map_err(|err| report("metadata_keys", err))?;
        // SAFETY: C# passes `metadata_values` as `metadata_count` readable
        // string pointers.
        let values = unsafe { slice(self.metadata_values, self.metadata_count) }
            .map_err(|err| report("metadata_values", err))?;
        // SAFETY: C# passes every metadata key and value as null or as a
        // NUL-terminated string that outlives this call.
        let metadata = unsafe { read_metadata(keys, values) }?;
        // SAFETY: C# passes `thumbnail_pixels` as `thumbnail_len` readable bytes.
        let pixels = unsafe { slice(self.thumbnail_pixels, self.thumbnail_len) }
            .map_err(|err| report("thumbnail_pixels", err))?;
        let thumbnail = if self.thumbnail_width == 0 && self.thumbnail_height == 0 && pixels.is_empty() {
            None
        } else {
            Some(SaveThumbnail::new(self.thumbnail_width, self.thumbnail_height, pixels.to_vec()).map_err(map_error)?)
        };
        Ok(SavePayload {
            data: data.to_vec(),
            data_version: self.data_version,
            metadata,
            thumbnail,
        })
    }
}

/// The slot list as C# reads it, little-endian: the count, then for each
/// slot its name, data version, timestamp, play time (a presence byte, then
/// an `f64`), metadata pairs (a count, then each key and value) and thumbnail
/// (a presence byte, then width, height and the RGBA8 pixels). A string is
/// its `u32` byte length, then its UTF-8 bytes.
fn encode_slots(slots: &[SaveSlotInfo]) -> Vec<u8> {
    fn put_str(out: &mut Vec<u8>, value: &str) {
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(slots.len() as u32).to_le_bytes());
    for slot in slots {
        put_str(&mut out, &slot.name);
        out.extend_from_slice(&slot.data_version.to_le_bytes());
        out.extend_from_slice(&unix_seconds(slot.timestamp).to_le_bytes());
        match slot.playtime_seconds {
            None => out.push(0),
            Some(playtime) => {
                out.push(1);
                out.extend_from_slice(&playtime.to_le_bytes());
            }
        }
        out.extend_from_slice(&(slot.custom_metadata.len() as u32).to_le_bytes());
        for (key, value) in &slot.custom_metadata {
            put_str(&mut out, key);
            put_str(&mut out, value);
        }
        match &slot.thumbnail {
            None => out.push(0),
            Some(thumbnail) => {
                out.push(1);
                out.extend_from_slice(&thumbnail.width().to_le_bytes());
                out.extend_from_slice(&thumbnail.height().to_le_bytes());
                out.extend_from_slice(thumbnail.pixels());
            }
        }
    }
    out
}

/// The seconds from the Unix epoch to `time`, negative before it.
fn unix_seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_secs()).map_or(i64::MIN, |seconds| -seconds),
    }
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
        acacia_persistence_last_error,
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
        reset_administrative_state();
        Ok(())
    });
    retain_domain_ffi_exports();
}
