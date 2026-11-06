use acacia_scripting_core::StatusCode;
use acacia_scripting_core::data_store::DataAssetStore;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

/// Register a data asset type from C# so the engine knows about it.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_register_type(
    type_id: u64,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    if name_ptr.is_null() || name_len < 0 {
        set_last_error("invalid name pointer or length");
        return StatusCode::InvalidArgument;
    }

    // SAFETY: the caller guarantees `name_ptr` points to `name_len` bytes; null
    // and negative lengths returned above.
    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name_bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        world
            .resource_mut::<DataAssetStore>()
            .register_type(type_id, name);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
