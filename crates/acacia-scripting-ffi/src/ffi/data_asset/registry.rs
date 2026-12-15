use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::data_store::DataAssetStore;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

/// Register a data asset type from C# so the engine knows about it.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable UTF-8 bytes, or `name_len` is 0.
///
/// A negative `name_len`, or a null `name_ptr` with a nonzero `name_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_register_type(type_id: u64, name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name.to_owned(),
            Err(err) => return report("name_ptr", err),
        };

        match with_world_mut(|world| {
            if world.get_resource::<DataAssetStore>().is_none() {
                world.insert_resource(DataAssetStore::new());
            }
            world.resource_mut::<DataAssetStore>().register_type(type_id, name);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
