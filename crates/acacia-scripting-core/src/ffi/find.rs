use crate::error_buffer::report;
use crate::ffi::world_ptr::with_world;
use crate::types::FfiEntity;
use acacia_core::engine::EntityBits;
use acacia_ffi_abi::{ArgError, utf8};

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    FfiEntity((e.generation() as u64) << 32 | e.index() as u64)
}

/// Find the first entity whose `Name` component matches `name_ptr`/`name_len`.
///
/// Returns `FfiEntity(0)` if no match is found, or no World is set, and also
/// when the name is null or not UTF-8, which sets the last error. This performs a linear scan over all live entities.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8, or be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_find_by_name(name_ptr: *const u8, name_len: i32) -> FfiEntity {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` bytes of UTF-8, unchanged for
        // the call.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            // A null name matches nothing, even when empty.
            Ok(_) if name_ptr.is_null() => {
                report("name", ArgError::Null { len: Some(0) });
                return FfiEntity(0);
            }
            Ok(name) => name,
            Err(err) => {
                report("name", err);
                return FfiEntity(0);
            }
        };

        with_world(|world| {
            for entity in world.entities() {
                if let Some(n) = world.get_component::<acacia_ecs::tags::Name>(entity)
                    && n.0 == name
                {
                    return entity_to_ffi(entity);
                }
            }
            FfiEntity(0)
        })
        .unwrap_or(FfiEntity(0))
    })
}

#[cfg(test)]
#[path = "../tests/ffi/find/mod.rs"]
mod tests;
