use crate::ffi::world_ptr::with_world;
use crate::types::FfiEntity;
use acacia_ecs::IncludeInactive;

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    FfiEntity((e.generation() as u64) << 32 | e.index() as u64)
}

/// Find the first entity whose `Name` component matches `name_ptr`/`name_len`.
///
/// Returns `FfiEntity(0)` if no match is found, the name is invalid, or no
/// World is set. This performs a linear scan over all live entities.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_find_entity_by_name(
    name_ptr: *const u8,
    name_len: i32,
) -> FfiEntity {
    if name_ptr.is_null() || name_len < 0 {
        return FfiEntity(0);
    }
    let name = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(name_ptr, name_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => return FfiEntity(0),
    };

    with_world(|world| {
        for entity in world.entities(IncludeInactive) {
            if let Some(n) = world.get_component::<acacia_ecs::tags::Name>(entity) {
                if n.0 == name {
                    return entity_to_ffi(entity);
                }
            }
        }
        FfiEntity(0)
    })
    .unwrap_or(FfiEntity(0))
}

#[cfg(test)]
#[path = "../tests/ffi/find/mod.rs"]
mod tests;
