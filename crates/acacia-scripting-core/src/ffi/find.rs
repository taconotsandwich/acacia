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

/// Find all entities whose `GameTag` component matches `tag_ptr`/`tag_len`.
///
/// Writes matching entity handles into `out_buf` (up to `buf_len` entries).
/// Returns the **total** number of matching entities, which may exceed
/// `buf_len` -- callers can use this to detect truncation and retry with a
/// larger buffer.
///
/// If `out_buf` is null, only counts matches without writing anything.
///
/// # Safety
///
/// `tag_ptr` must point to `tag_len` bytes of valid UTF-8, or be null.
/// `out_buf` must point to at least `buf_len` writable `FfiEntity` slots, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_find_entities_by_tag(
    tag_ptr: *const u8,
    tag_len: i32,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if tag_ptr.is_null() || tag_len < 0 {
        return 0;
    }
    let tag =
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(tag_ptr, tag_len as usize) })
        {
            Ok(s) => s,
            Err(_) => return 0,
        };

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.entities(IncludeInactive) {
            if let Some(t) = world.get_component::<acacia_ecs::tags::GameTag>(entity) {
                if t.0 == tag {
                    if !out_buf.is_null() && count < buf_len {
                        unsafe {
                            *out_buf.add(count as usize) = entity_to_ffi(entity);
                        }
                    }
                    count += 1;
                }
            }
        }
        count
    })
    .unwrap_or(0)
}

#[cfg(test)]
#[path = "../tests/ffi/find/mod.rs"]
mod tests;
