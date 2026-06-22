use std::collections::{BTreeMap, HashMap};
use std::ffi::CStr;
use std::sync::{Mutex, OnceLock};

use acacia_asset::persistence::{
    decode_fields, encode_fields, PersistenceError, PersistenceManager, SaveDocument, SaveSlotInfo,
};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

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

fn map_error(error: PersistenceError) -> StatusCode {
    map_error_ref(&error)
}

fn map_error_ref(error: &PersistenceError) -> StatusCode {
    let status = match &error {
        PersistenceError::InvalidKey(_)
        | PersistenceError::InvalidSlot { .. }
        | PersistenceError::InvalidData(_)
        | PersistenceError::Utf8(_) => StatusCode::InvalidArgument,
        PersistenceError::Io(_) | PersistenceError::Toml(_) | PersistenceError::TomlSer(_) => {
            StatusCode::InternalError
        }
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

unsafe fn write_output(
    bytes: &[u8],
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
) -> StatusCode {
    if out_written.is_null() {
        set_last_error("null out_written pointer");
        return StatusCode::InvalidArgument;
    }
    unsafe {
        *out_written = bytes.len() as u32;
    }
    if bytes.is_empty() {
        return StatusCode::Ok;
    }
    if out_buf.is_null() || buf_len < bytes.len() as u32 {
        return StatusCode::Ok;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    StatusCode::Ok
}

enum SaveAsyncResult {
    Write(Result<(), PersistenceError>),
    Read(Result<Option<SaveDocument>, PersistenceError>),
    List(Result<Vec<SaveSlotInfo>, PersistenceError>),
    Delete(Result<(), PersistenceError>),
    Exists(Result<bool, PersistenceError>),
}

struct SaveAsyncOperation {
    result: Option<SaveAsyncResult>,
}

fn save_async_ops() -> &'static Mutex<HashMap<u64, SaveAsyncOperation>> {
    static OPS: OnceLock<Mutex<HashMap<u64, SaveAsyncOperation>>> = OnceLock::new();
    OPS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn insert_pending_save_async_op() -> u64 {
    let handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
    save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .insert(handle, SaveAsyncOperation { result: None });
    handle
}

fn complete_save_async_op(handle: u64, result: SaveAsyncResult) {
    if let Some(operation) = save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .get_mut(&handle)
    {
        operation.result = Some(result);
    }
}

fn start_save_async_op(work: impl FnOnce() -> SaveAsyncResult + Send + 'static) -> u64 {
    let handle = insert_pending_save_async_op();

    rayon::spawn(move || {
        let result = work();
        complete_save_async_op(handle, result);
    });

    handle
}

#[no_mangle]
pub unsafe extern "C" fn acacia_options_load(
    type_id: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let fields = match manager.read_options(type_id) {
            Ok(Some(fields)) => fields,
            Ok(None) => {
                set_last_error("options type is not persisted");
                return StatusCode::ComponentNotFound;
            }
            Err(error) => return map_error(error),
        };
        let encoded = match encode_fields(&fields) {
            Ok(encoded) => encoded,
            Err(error) => return map_error(error),
        };
        unsafe { write_output(&encoded, out_buf, buf_len, out_written) }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_options_save(
    type_id: u32,
    data: *const u8,
    data_len: u32,
) -> StatusCode {
    let data = match unsafe { read_data(data, data_len) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let fields = match decode_fields(data) {
        Ok(fields) => fields,
        Err(error) => return map_error(error),
    };

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.write_options(type_id, fields) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_options_reset(type_id: u32) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.reset_options(type_id) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_write(
    slot_index: u32,
    schema_version: u32,
    data: *const u8,
    data_len: u32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> StatusCode {
    let data = match unsafe { read_data(data, data_len) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let fields = match decode_fields(data) {
        Ok(fields) => fields,
        Err(error) => return map_error(error),
    };
    let metadata = match unsafe { read_metadata(metadata_keys, metadata_values, metadata_count) } {
        Ok(metadata) => metadata,
        Err(status) => return status,
    };

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.write_save(slot_index, schema_version, fields, metadata) {
            Ok(_) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_read(
    slot_index: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
    out_schema_version: *mut u32,
) -> StatusCode {
    if out_schema_version.is_null() {
        set_last_error("null out_schema_version pointer");
        return StatusCode::InvalidArgument;
    }

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let document = match manager.read_save(slot_index) {
            Ok(Some(document)) => document,
            Ok(None) => {
                set_last_error("save slot is empty");
                return StatusCode::ComponentNotFound;
            }
            Err(error) => return map_error(error),
        };

        let encoded = match encode_fields(&document.data) {
            Ok(encoded) => encoded,
            Err(error) => return map_error(error),
        };
        unsafe {
            *out_schema_version = document.schema_version;
            write_output(&encoded, out_buf, buf_len, out_written)
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_list_slots(
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let slots = match manager.list_save_slots() {
            Ok(slots) => slots,
            Err(error) => return map_error(error),
        };
        let encoded = match serde_json::to_vec(&slots) {
            Ok(encoded) => encoded,
            Err(error) => {
                set_last_error(&format!("failed to serialize save slot list: {error}"));
                return StatusCode::InternalError;
            }
        };
        unsafe { write_output(&encoded, out_buf, buf_len, out_written) }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_delete(slot_index: u32) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.delete_save(slot_index) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_exists(slot_index: u32, out_exists: *mut u8) -> StatusCode {
    if out_exists.is_null() {
        set_last_error("null out_exists pointer");
        return StatusCode::InvalidArgument;
    }

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let exists = match manager.save_exists(slot_index) {
            Ok(exists) => exists,
            Err(error) => return map_error(error),
        };
        unsafe {
            *out_exists = u8::from(exists);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_write_async(
    slot_index: u32,
    schema_version: u32,
    data: *const u8,
    data_len: u32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> u64 {
    let data = match unsafe { read_data(data, data_len) } {
        Ok(data) => data,
        Err(_) => return 0,
    };
    let fields = match decode_fields(data) {
        Ok(fields) => fields,
        Err(error) => {
            map_error(error);
            return 0;
        }
    };
    let metadata = match unsafe { read_metadata(metadata_keys, metadata_values, metadata_count) } {
        Ok(metadata) => metadata,
        Err(_) => return 0,
    };

    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || {
        SaveAsyncResult::Write(
            manager
                .write_save(slot_index, schema_version, fields, metadata)
                .map(|_| ()),
        )
    })
}

#[no_mangle]
pub extern "C" fn acacia_save_read_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Read(manager.read_save(slot_index)))
}

#[no_mangle]
pub extern "C" fn acacia_save_list_slots_async() -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::List(manager.list_save_slots()))
}

#[no_mangle]
pub extern "C" fn acacia_save_delete_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Delete(manager.delete_save(slot_index)))
}

#[no_mangle]
pub extern "C" fn acacia_save_exists_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Exists(manager.save_exists(slot_index)))
}

#[no_mangle]
pub extern "C" fn acacia_save_async_is_complete(handle: u64) -> u8 {
    if handle == 0 {
        return 0;
    }

    save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .get(&handle)
        .and_then(|operation| operation.result.as_ref())
        .is_some()
        .into()
}

#[no_mangle]
pub extern "C" fn acacia_save_async_dispose(handle: u64) -> StatusCode {
    if save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .remove(&handle)
        .is_some()
    {
        StatusCode::Ok
    } else {
        set_last_error("invalid save async operation handle");
        StatusCode::InvalidHandle
    }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_save_async_take(
    handle: u64,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
    out_schema_version: *mut u32,
    out_bool: *mut u8,
) -> StatusCode {
    if out_written.is_null() || out_schema_version.is_null() || out_bool.is_null() {
        set_last_error("null save async output pointer");
        return StatusCode::InvalidArgument;
    }

    let mut ops = save_async_ops()
        .lock()
        .expect("save async operation table poisoned");

    let Some(operation) = ops.get(&handle) else {
        set_last_error("invalid save async operation handle");
        return StatusCode::InvalidHandle;
    };
    let Some(result) = operation.result.as_ref() else {
        set_last_error("save async operation is still pending");
        return StatusCode::InvalidArgument;
    };

    let mut schema_version = 0;
    let mut bool_value = 0;
    let bytes = match result {
        SaveAsyncResult::Write(Ok(())) | SaveAsyncResult::Delete(Ok(())) => Vec::new(),
        SaveAsyncResult::Write(Err(error))
        | SaveAsyncResult::List(Err(error))
        | SaveAsyncResult::Delete(Err(error))
        | SaveAsyncResult::Exists(Err(error))
        | SaveAsyncResult::Read(Err(error)) => {
            let status = map_error_ref(error);
            ops.remove(&handle);
            return status;
        }
        SaveAsyncResult::Read(Ok(None)) => {
            set_last_error("save slot is empty");
            ops.remove(&handle);
            return StatusCode::ComponentNotFound;
        }
        SaveAsyncResult::Read(Ok(Some(document))) => {
            schema_version = document.schema_version;
            match encode_fields(&document.data) {
                Ok(encoded) => encoded,
                Err(error) => {
                    let status = map_error(error);
                    ops.remove(&handle);
                    return status;
                }
            }
        }
        SaveAsyncResult::List(Ok(slots)) => match serde_json::to_vec(slots) {
            Ok(encoded) => encoded,
            Err(error) => {
                set_last_error(&format!("failed to serialize save slot list: {error}"));
                ops.remove(&handle);
                return StatusCode::InternalError;
            }
        },
        SaveAsyncResult::Exists(Ok(exists)) => {
            bool_value = u8::from(*exists);
            Vec::new()
        }
    };

    unsafe {
        *out_written = bytes.len() as u32;
        *out_schema_version = schema_version;
        *out_bool = bool_value;
    }

    if !bytes.is_empty() {
        if out_buf.is_null() || buf_len < bytes.len() as u32 {
            return StatusCode::Ok;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
    }

    ops.remove(&handle);
    StatusCode::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
    use std::ffi::CString;

    fn with_temp_manager<T>(f: impl FnOnce(&mut World) -> T) -> T {
        let dir = tempfile::tempdir().unwrap();
        let mut world = World::new();
        world.insert_resource(PersistenceManager::filesystem(dir.path(), 3));
        let _guard = enter_world_ptr(&mut world as *mut World).unwrap();
        f(&mut world)
    }

    #[test]
    fn save_exists_reports_written_slot() {
        with_temp_manager(|_| {
            let mut table = toml::value::Table::new();
            table.insert("score".to_string(), toml::Value::Integer(5));
            let encoded = encode_fields(&table).unwrap();

            let status = unsafe {
                acacia_save_write(
                    0,
                    1,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            let mut exists = 0;
            let status = unsafe { acacia_save_exists(0, &mut exists) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(exists, 1);
        });
    }

    #[test]
    fn save_ffi_requires_explicit_persistence_manager() {
        let mut world = World::new();
        let _guard = enter_world_ptr(&mut world as *mut World).unwrap();
        let mut table = toml::value::Table::new();
        table.insert("score".to_string(), toml::Value::Integer(5));
        let encoded = encode_fields(&table).unwrap();

        let status = unsafe {
            acacia_save_write(
                0,
                1,
                encoded.as_ptr(),
                encoded.len() as u32,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };

        assert_eq!(status, StatusCode::MissingRequiredComponent);
        assert!(world.get_resource::<PersistenceManager>().is_none());
    }

    #[test]
    fn options_ffi_round_trips_and_resets_type_data() {
        with_temp_manager(|_| {
            let mut table = toml::value::Table::new();
            table.insert("master_volume".to_string(), toml::Value::Float(0.75));
            let encoded = encode_fields(&table).unwrap();

            let status = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
            assert_eq!(status, StatusCode::Ok);

            let mut required = 0;
            let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, &mut required) };
            assert_eq!(status, StatusCode::Ok);
            assert!(required > 0);

            let mut out = vec![0u8; required as usize];
            let status = unsafe {
                acacia_options_load(44, out.as_mut_ptr(), out.len() as u32, &mut required)
            };
            assert_eq!(status, StatusCode::Ok);
            let decoded = decode_fields(&out).unwrap();
            assert_eq!(
                decoded.get("master_volume"),
                Some(&toml::Value::Float(0.75))
            );

            let status = unsafe { acacia_options_reset(44) };
            assert_eq!(status, StatusCode::Ok);
            let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, &mut required) };
            assert_eq!(status, StatusCode::ComponentNotFound);
        });
    }

    #[test]
    fn save_ffi_round_trips_reads_lists_and_deletes_slot() {
        with_temp_manager(|_| {
            let mut table = toml::value::Table::new();
            table.insert("score".to_string(), toml::Value::Integer(42));
            let encoded = encode_fields(&table).unwrap();

            let key = CString::new("character").unwrap();
            let value = CString::new("Aria").unwrap();
            let keys = [key.as_ptr().cast::<u8>()];
            let values = [value.as_ptr().cast::<u8>()];

            let status = unsafe {
                acacia_save_write(
                    1,
                    2,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            let mut required = 0;
            let mut schema_version = 0;
            let status = unsafe {
                acacia_save_read(
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut required,
                    &mut schema_version,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(schema_version, 2);
            assert!(required > 0);

            let mut out = vec![0u8; required as usize];
            let status = unsafe {
                acacia_save_read(
                    1,
                    out.as_mut_ptr(),
                    out.len() as u32,
                    &mut required,
                    &mut schema_version,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            let decoded = decode_fields(&out).unwrap();
            assert_eq!(decoded.get("score"), Some(&toml::Value::Integer(42)));

            let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, &mut required) };
            assert_eq!(status, StatusCode::Ok);
            let mut list = vec![0u8; required as usize];
            let status = unsafe {
                acacia_save_list_slots(list.as_mut_ptr(), list.len() as u32, &mut required)
            };
            assert_eq!(status, StatusCode::Ok);
            let slots: serde_json::Value = serde_json::from_slice(&list).unwrap();
            assert_eq!(slots[0]["slot_index"], 1);
            assert_eq!(slots[0]["schema_version"], 2);
            assert_eq!(slots[0]["metadata"]["character"], "Aria");

            let status = unsafe { acacia_save_delete(1) };
            assert_eq!(status, StatusCode::Ok);
            let mut exists = 1;
            let status = unsafe { acacia_save_exists(1, &mut exists) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(exists, 0);
        });
    }

    #[test]
    fn save_async_write_and_read_complete_through_handles() {
        with_temp_manager(|_| {
            let mut table = toml::value::Table::new();
            table.insert("score".to_string(), toml::Value::Integer(99));
            let encoded = encode_fields(&table).unwrap();

            let write_handle = unsafe {
                acacia_save_write_async(
                    2,
                    7,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
            assert_ne!(write_handle, 0);
            wait_for_async(write_handle);

            let mut required = 0;
            let mut schema_version = 0;
            let mut bool_value = 0;
            let status = unsafe {
                acacia_save_async_take(
                    write_handle,
                    std::ptr::null_mut(),
                    0,
                    &mut required,
                    &mut schema_version,
                    &mut bool_value,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(required, 0);

            let read_handle = acacia_save_read_async(2);
            assert_ne!(read_handle, 0);
            wait_for_async(read_handle);

            let status = unsafe {
                acacia_save_async_take(
                    read_handle,
                    std::ptr::null_mut(),
                    0,
                    &mut required,
                    &mut schema_version,
                    &mut bool_value,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(schema_version, 7);
            assert!(required > 0);

            let mut out = vec![0u8; required as usize];
            let status = unsafe {
                acacia_save_async_take(
                    read_handle,
                    out.as_mut_ptr(),
                    out.len() as u32,
                    &mut required,
                    &mut schema_version,
                    &mut bool_value,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            let decoded = decode_fields(&out).unwrap();
            assert_eq!(decoded.get("score"), Some(&toml::Value::Integer(99)));
        });
    }

    fn wait_for_async(handle: u64) {
        for _ in 0..100 {
            if acacia_save_async_is_complete(handle) != 0 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("save async operation did not complete");
    }
}
