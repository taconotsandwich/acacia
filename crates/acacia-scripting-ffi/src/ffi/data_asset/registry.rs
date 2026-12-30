use acacia_app::SettingsRegistry;
use acacia_ffi_abi::utf8;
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
    acacia_ffi_abi::guard(|| {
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

/// Claim a project settings key for a managed `[ProjectSettings]` data asset
/// type so `settings/project/<key>.acaciadata` is recognized as script-owned
/// and checked against engine providers and duplicate C# claims.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable UTF-8 bytes and `type_name_ptr`
/// points to `type_name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_register_project_settings(
    key_ptr: *const u8,
    key_len: i32,
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key.to_owned(),
            Err(err) => return report("key_ptr", err),
        };
        // SAFETY: C# passes `type_name_ptr` as `type_name_len` readable UTF-8 bytes.
        let type_name = match unsafe { utf8(type_name_ptr, type_name_len) } {
            Ok(type_name) => type_name.to_owned(),
            Err(err) => return report("type_name_ptr", err),
        };
        if key.trim().is_empty() || key != key.trim() {
            set_last_error("project settings key must be non-empty without surrounding whitespace");
            return StatusCode::InvalidArgument;
        }
        if type_name.trim().is_empty() || type_name != type_name.trim() {
            set_last_error("project settings type name must be non-empty without surrounding whitespace");
            return StatusCode::InvalidArgument;
        }

        match with_world_mut(|world| {
            if let Some(registry) = world.get_resource::<SettingsRegistry>()
                && let Some(descriptor) = registry.get(&key)
            {
                match descriptor.type_name {
                    Some(expected) if expected == type_name => {}
                    Some(expected) => {
                        set_last_error(&format!(
                            "Project settings key '{key}' is owned by engine class '{expected}' \
                             and cannot also be claimed by C# type '{type_name}'"
                        ));
                        return StatusCode::InvalidArgument;
                    }
                    None => {
                        set_last_error(&format!(
                            "Project settings key '{key}' is owned by an engine provider with no \
                             C# class and cannot be claimed by C# type '{type_name}'"
                        ));
                        return StatusCode::InvalidArgument;
                    }
                }
            }

            if world.get_resource::<DataAssetStore>().is_none() {
                world.insert_resource(DataAssetStore::new());
            }
            if let Err(existing) = world
                .resource_mut::<DataAssetStore>()
                .register_project_settings(key.clone(), type_name.clone())
            {
                set_last_error(&format!(
                    "Project settings key '{key}' is claimed by multiple C# types: '{existing}' and '{type_name}'"
                ));
                return StatusCode::InvalidArgument;
            }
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
